//! A delay, which repeats a signal, and its parameters.

use crate::{
    Ramp,
    half_rate::{HalfRate, pack, settled, unpack},
    parameter::parameter,
};

parameter! {
    /// The time until a delay repeats its input, from 64 to 44,100 frames, which
    /// is almost 1 s.
    ///
    /// The time may lie between two frames.
    Time as frames from 64.0 to 44_100.0
}

parameter! {
    /// The gain from one repeat to the next, from 0 to 0.95.
    ///
    /// At 0, the delay repeats its input once.
    Feedback as value from 0.0 to 0.95
}

/// A delay of one sample of the line.
const ONE: u32 = 1 << 16;

/// The delay of an impulse by the filters, by the pairing of the frames, and by the
/// frame that [`Delay`] holds back.
const LATENCY: u32 = 3 * ONE;

/// The number of frames that the interpolation reads on each side of a place.
const REACH: usize = 4;

/// The shortest line, in frames of the line, that holds the shortest delay with
/// its interpolation.
const SHORTEST_LINE: usize = (line_delay(Time::MIN) / ONE) as usize + REACH;

const FEEDBACK_RAMP: u16 = 64;

/// The largest change of the delay in each sample of the line, in samples.
const TOP_SPEED: f32 = 0.5;

/// A stereo delay with feedback, which gives only the repeats.
///
/// The repeats run at half the sample rate in 16-bit memory that the caller
/// lends, so they hold nothing above about 11,000 Hz. They clip at four times the
/// full scale. Without an input, they fall to exactly 0.
///
/// A new time does not click. The delay glides to it like a tape machine and
/// bends the pitch of the repeats meanwhile, by at most a fifth up or an octave
/// down. A change of 1,000 frames takes about 50 ms.
///
/// # Examples
///
/// ```
/// use vave_dsp::delay::{Delay, Feedback, Time};
///
/// let mut delay = Delay::new(Time::new(100.0)?, Feedback::new(0.5)?);
/// let mut line = [0; 1000];
/// let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
/// left[0] = 1.0;
/// delay.process(&mut left, &mut right, &mut line);
/// assert_eq!(left[0], 0.0);
/// assert!(left[100] > 0.3);
/// assert_eq!(right, [0.0; 128]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Delay {
    half_rate: HalfRate<2>,
    /// The output that waits for one frame, which makes the delay by the filters and
    /// the pairing a whole number of samples of the line.
    held: [f32; 2],
    repeats: Repeats,
}

/// The part of a delay that runs at half the sample rate.
#[derive(Clone, Copy, Debug)]
struct Repeats {
    feedback: Ramp,
    target: u32,
    current: u32,
    speed: f32,
    position: usize,
}

impl Delay {
    /// Creates a delay that has heard nothing yet.
    #[must_use]
    pub fn new(time: Time, feedback: Feedback) -> Self {
        let target = line_delay(time);
        Self {
            half_rate: HalfRate::new(),
            held: [0.0; 2],
            repeats: Repeats {
                feedback: Ramp::new(feedback.value()),
                target,
                current: target,
                speed: 0.0,
                position: 0,
            },
        }
    }

    /// Changes the parameters and keeps the sound in the line.
    ///
    /// The function is safe to call in the audio path. It costs one division.
    pub fn set(&mut self, time: Time, feedback: Feedback) {
        self.repeats.target = line_delay(time);
        self.repeats
            .feedback
            .set_target(feedback.value(), FEEDBACK_RAMP);
    }

    /// Replaces the input in `left` and `right` with its repeats.
    ///
    /// `line` holds the sound of both channels. The caller fills it with zeros
    /// before the first call and then lends the same memory each time. It needs
    /// one sample for each frame of the longest time, and eight more. A shorter
    /// line limits the time. One below 72 samples cannot hold the shortest time and
    /// gives silence. The slices have the same length.
    ///
    /// The function is safe to call in the audio path. Its cost does not depend on
    /// the parameters.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], line: &mut [i16]) {
        let (line, _) = line.as_chunks_mut::<2>();
        if line.len() < SHORTEST_LINE {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let limit =
            u32::try_from(line.len() - REACH).map_or(u32::MAX, |frames| frames.saturating_mul(ONE));
        self.repeats.fit(line.len(), limit);
        for (left, right) in left.iter_mut().zip(right) {
            let output = self.half_rate.advance([*left, *right], |sums| {
                self.repeats.exchange(sums, line, limit)
            });
            [*left, *right] = core::mem::replace(&mut self.held, output);
        }
    }
}

impl Repeats {
    /// Keeps the delay and the position inside a line of `length` frames.
    fn fit(&mut self, length: usize, limit: u32) {
        self.current = self.current.min(limit);
        if self.position >= length {
            self.position = 0;
        }
    }

    /// Writes one sample of each channel to the line, given as twice its value, and returns the repeats that are due.
    fn exchange(&mut self, sums: [f32; 2], line: &mut [[i16; 2]], limit: u32) -> [f32; 2] {
        self.glide(limit);
        let early = self.current.saturating_sub(LATENCY);
        let weights = weights(self.current);
        let output = read(line, self.position, early, &weights);
        let repeat = read(line, self.position, self.current, &weights);
        let feedback = self.feedback.advance();
        if let Some(frame) = line.get_mut(self.position) {
            for channel in 0..2 {
                let sum = 0.5 * settled(sums[channel]) + feedback * repeat[channel];
                frame[channel] = pack(sum);
            }
        }
        self.position += 1;
        if self.position >= line.len() {
            self.position = 0;
        }
        output
    }

    /// Moves the delay towards its target, with a speed that itself changes
    /// smoothly.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "the speed is below 1, and the distance needs no more than the digits of an f32"
    )]
    fn glide(&mut self, limit: u32) {
        const UNIT: f32 = 65_536.0;
        let distance = self.target.min(limit).cast_signed() - self.current.cast_signed();
        let wanted = (distance as f32 / (64.0 * UNIT)).clamp(-TOP_SPEED, TOP_SPEED);
        self.speed += (wanted - self.speed) / 16.0;
        self.current = self
            .current
            .saturating_add_signed((self.speed * UNIT) as i32)
            .min(limit);
    }
}

/// Returns `time` in samples of the line, with 16 bits after the point.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a time is positive, and the largest one gives less than 2 to the power of 31"
)]
const fn line_delay(time: Time) -> u32 {
    (time.frames() * 32_768.0) as u32
}

/// Returns the weights of the eight frames around the end of `delay`, the newest
/// first, for the part of `delay` after the point.
///
/// The weights are those of a linear interpolation plus a correction, which is 0
/// at a whole number and does not change the gain at 0 Hz. The constants minimize
/// the largest error up to 8,000 Hz, with more weight on low frequencies, where a
/// gain that varies during a glide would be heard first. The gain is at most 0.01
/// dB, so with the largest feedback every repeat is smaller than the last. The
/// loss is at most 0.04 dB up to 6,000 Hz and 0.93 dB at 8,000 Hz.
#[expect(
    clippy::cast_precision_loss,
    reason = "16 bits fit into an f32 without loss"
)]
fn weights(delay: u32) -> [f32; 2 * REACH] {
    const EVEN: [f32; REACH] = [-0.010_875_73, 0.051_085_16, -0.154_446_42, 0.114_236_99];
    const ODD: [f32; REACH] = [-0.008_023_885, 0.044_235_76, -0.050_413_73, -0.006_505_917];
    let fraction = (delay % ONE) as f32 / ONE as f32;
    let centred = fraction - 0.5;
    let correction = 4.0 * fraction * (1.0 - fraction);
    let slope = correction * centred;
    let mut weights = [0.0; 2 * REACH];
    for place in 0..REACH {
        let (even, odd) = (correction * EVEN[place], slope * ODD[place]);
        weights[place] = even + odd;
        weights[2 * REACH - 1 - place] = even - odd;
    }
    weights[REACH - 1] += 1.0 - fraction;
    weights[REACH] += fraction;
    weights
}

/// Returns the frame that was written `delay` before the one that is next at
/// `position`, with the `weights` of that delay.
fn read(line: &[[i16; 2]], position: usize, delay: u32, weights: &[f32; 2 * REACH]) -> [f32; 2] {
    let whole = usize::try_from(delay / ONE).unwrap_or(usize::MAX);
    let newest = whole.saturating_sub(REACH - 1);
    let mut sums = [0.0; 2];
    for (delay, weight) in (newest..).zip(weights) {
        let place = position
            .checked_sub(delay)
            .unwrap_or_else(|| (position + line.len()).saturating_sub(delay));
        let frame = line.get(place).copied().unwrap_or_default();
        for (sum, packed) in sums.iter_mut().zip(frame) {
            *sum += weight * unpack(packed);
        }
    }
    sums
}
