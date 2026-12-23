//! A delay, which repeats a signal, and its parameters.

pub(crate) mod half_band;

use half_band::HalfBand;

use crate::{Ramp, parameter::parameter};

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

/// The line holds twice the full scale, because repeats add up.
const LINE_SCALE: f32 = 16_384.0;

/// A delay of one sample of the line.
const ONE: u32 = 1 << 16;

/// The delay of an impulse by the filters and by the pairing of the frames.
const LATENCY: u32 = 3 * ONE;

const FEEDBACK_RAMP: u16 = 64;

/// The largest change of the delay in each sample of the line, in samples.
const TOP_SPEED: f32 = 0.5;

/// A stereo delay with feedback, which gives only the repeats.
///
/// The repeats run at half the sample rate in 16-bit memory that the caller
/// lends, so they hold nothing above about 11,000 Hz. They clip at twice the full
/// scale. Without an input, they fall to exactly 0.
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
    decimators: [HalfBand; 2],
    interpolators: [HalfBand; 2],
    held: [[f32; 2]; 2],
    feedback: Ramp,
    target: u32,
    current: u32,
    speed: f32,
    position: usize,
    is_second: bool,
}

impl Delay {
    /// Creates a delay that has heard nothing yet.
    #[must_use]
    pub fn new(time: Time, feedback: Feedback) -> Self {
        let target = line_delay(time);
        Self {
            decimators: [HalfBand::new(); 2],
            interpolators: [HalfBand::new(); 2],
            held: [[0.0; 2]; 2],
            feedback: Ramp::new(feedback.value()),
            target,
            current: target,
            speed: 0.0,
            position: 0,
            is_second: false,
        }
    }

    /// Changes the parameters and keeps the sound in the line.
    pub fn set(&mut self, time: Time, feedback: Feedback) {
        self.target = line_delay(time);
        self.feedback.set_target(feedback.value(), FEEDBACK_RAMP);
    }

    /// Replaces the input in `left` and `right` with its repeats.
    ///
    /// `line` holds the sound of both channels. The caller fills it with zeros
    /// before the first call and then lends the same memory each time. It needs
    /// one sample for each frame of the longest time, and two more. A shorter line
    /// limits the time, and an empty one gives silence. The slices have the same
    /// length.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], line: &mut [i16]) {
        let (line, _) = line.as_chunks_mut::<2>();
        let Some(last) = line.len().checked_sub(1) else {
            left.fill(0.0);
            right.fill(0.0);
            return;
        };
        let limit = u32::try_from(last).map_or(u32::MAX, |last| last.saturating_mul(ONE));
        self.current = self.current.min(limit);
        if self.position > last {
            self.position = 0;
        }
        for (left, right) in left.iter_mut().zip(right) {
            let input = [*left, *right];
            let output = self.held[usize::from(self.is_second)];
            if self.is_second {
                let mut sums = self.held[0];
                for channel in 0..2 {
                    sums[channel] += self.decimators[channel].slow(input[channel]);
                }
                let repeat = self.exchange(sums, line, limit);
                for channel in 0..2 {
                    self.held[0][channel] = self.interpolators[channel].slow(repeat[channel]);
                    self.held[1][channel] = self.interpolators[channel].fast(repeat[channel]);
                }
            } else {
                for channel in 0..2 {
                    self.held[0][channel] = self.decimators[channel].fast(input[channel]);
                }
            }
            self.is_second = !self.is_second;
            [*left, *right] = output;
        }
    }

    /// Writes one sample of each channel to the line, given as the sum of the two
    /// paths of its filter, and returns the repeats that are due.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the conversion to 16 bits limits a loud sample and rounds towards 0, so each \
                  repeat is smaller than the last until it is 0"
    )]
    fn exchange(&mut self, sums: [f32; 2], line: &mut [[i16; 2]], limit: u32) -> [f32; 2] {
        self.glide(limit);
        let early = self.current.saturating_sub(LATENCY);
        let output = read(line, self.position, early);
        let repeat = read(line, self.position, self.current);
        let feedback = self.feedback.advance();
        if let Some(frame) = line.get_mut(self.position) {
            for channel in 0..2 {
                let sum = sums[channel] * (LINE_SCALE / 2.0) + feedback * repeat[channel];
                frame[channel] = sum as i16;
            }
        }
        self.position += 1;
        if self.position >= line.len() {
            self.position = 0;
        }
        output.map(|sample| sample / LINE_SCALE)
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
fn line_delay(time: Time) -> u32 {
    (time.frames() * 32_768.0) as u32
}

/// Returns the frame that was written `delay` before the one that is next at
/// `position`.
#[expect(
    clippy::cast_precision_loss,
    reason = "16 bits fit into an f32 without loss"
)]
fn read(line: &[[i16; 2]], position: usize, delay: u32) -> [f32; 2] {
    let whole = usize::try_from(delay / ONE).unwrap_or(usize::MAX);
    let fraction = (delay % ONE) as f32 / ONE as f32;
    let at = |delay: usize| {
        let place = position
            .checked_sub(delay)
            .unwrap_or_else(|| (position + line.len()).saturating_sub(delay));
        line.get(place).copied().unwrap_or_default().map(f32::from)
    };
    let (newer, older) = (at(whole), at(whole + 1));
    [0, 1].map(|channel| newer[channel] + fraction * (older[channel] - newer[channel]))
}
