//! A reverb, which imitates the echoes of a room, and its parameter.

use crate::{
    SAMPLE_RATE,
    delay::half_band::{HalfBand, settled},
    exp2,
    parameter::parameter,
    sine,
};

parameter! {
    /// The time in which the sound of a reverb falls by 60 dB at 1,000 Hz, from
    /// 0.2 to 20 s.
    Decay as seconds from 0.2 to 20.0
}

/// A piece of the line that delays a signal by `length` samples.
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    length: usize,
}

/// The peak movement of the first diffuser in each half of the tank, in samples.
const EXCURSION: usize = 6;

/// The lengths for a sample rate of 29,761 Hz: the four input diffusers, and then
/// the first diffuser, the first delay, the second diffuser, and the second delay
/// of each half of the tank.
const PLATE: [usize; 12] = [
    142, 107, 379, 277, 672, 4453, 1800, 3720, 908, 4217, 2656, 3163,
];

/// Converts a length to half the sample rate of the crate and shortens it by 2%,
/// so that all lengths fit into the line.
const fn shortened(length: usize) -> usize {
    (length * 726_375 + 500_000) / 1_000_000
}

const SPANS: [Span; PLATE.len()] = {
    let mut spans = [Span {
        start: 0,
        length: 0,
    }; PLATE.len()];
    let (mut place, mut start) = (0, 0);
    while place < PLATE.len() {
        let length = shortened(PLATE[place]);
        spans[place] = Span { start, length };
        start += length + 1;
        if place == 4 || place == 8 {
            start += EXCURSION + 1;
        }
        place += 1;
    }
    assert!(start <= Reverb::LINE_SAMPLES, "the line is too short");
    spans
};

const INPUT: [Span; 4] = [SPANS[0], SPANS[1], SPANS[2], SPANS[3]];
const LEFT: [Span; 4] = [SPANS[4], SPANS[5], SPANS[6], SPANS[7]];
const RIGHT: [Span; 4] = [SPANS[8], SPANS[9], SPANS[10], SPANS[11]];

const FIRST: usize = 1;
const DIFFUSER: usize = 2;
const SECOND: usize = 3;

/// The outputs, each a sum of seven places in the tank: a piece of the line, the
/// place in it, and the sign.
const TAPS: [[(Span, usize, f32); 7]; 2] = [
    [
        tap(RIGHT[FIRST], 266, 1.0),
        tap(RIGHT[FIRST], 2974, 1.0),
        tap(RIGHT[DIFFUSER], 1913, -1.0),
        tap(RIGHT[SECOND], 1996, 1.0),
        tap(LEFT[FIRST], 1990, -1.0),
        tap(LEFT[DIFFUSER], 187, -1.0),
        tap(LEFT[SECOND], 1066, -1.0),
    ],
    [
        tap(LEFT[FIRST], 353, 1.0),
        tap(LEFT[FIRST], 3627, 1.0),
        tap(LEFT[DIFFUSER], 1228, -1.0),
        tap(LEFT[SECOND], 2673, 1.0),
        tap(RIGHT[FIRST], 2111, -1.0),
        tap(RIGHT[DIFFUSER], 335, -1.0),
        tap(RIGHT[SECOND], 121, -1.0),
    ],
];

/// Makes an entry of [`TAPS`] from a `place` at 29,761 Hz.
const fn tap(span: Span, place: usize, sign: f32) -> (Span, usize, f32) {
    (span, shortened(place), sign)
}

const INPUT_DIFFUSION: [f32; 2] = [0.75, 0.625];
const MOVING_DIFFUSION: f32 = -0.7;
const TANK_DIFFUSION: f32 = 0.5;

/// The share of the last value in the low-pass filter of each half of the tank,
/// which makes high frequencies decay faster.
const DAMPING: f32 = 0.2;

/// The octaves by which the filters and the moving diffusers lower a sound of
/// 1,000 Hz in each sample.
const OWN_LOSS: f32 = 0.000_004_9;

/// The tank holds four times the full scale, because echoes add up over a long
/// decay.
const TANK_SCALE: f32 = 8192.0;

const TAP_GAIN: f32 = 0.6;

/// The change of the phase of the moving diffusers in each sample, for 1 Hz.
const MOVEMENT: u32 = 194_705;

const QUARTER_TURN: u32 = 1 << 30;

const RAMP: u16 = 256;

/// The gains that make every path through the reverb lose the same level in the
/// same time.
///
/// Both halves of the tank share the gains of their pieces, which belong to the
/// mean of the two lengths, and so do the input diffusers of each pair.
#[derive(Clone, Copy, Debug)]
struct Gains {
    input: [f32; 2],
    moving: f32,
    first: f32,
    diffuser: f32,
    second: f32,
    taps: [[f32; 7]; 2],
}

/// A stereo reverb, which gives only the echoes.
///
/// Diffusers spread the mean of both channels over time and feed it into a loop
/// of delays, from which each channel takes echoes at places of its own. High
/// frequencies decay faster than low ones. The echoes run at half the sample rate
/// in 16-bit memory that the caller lends, so they hold nothing above about
/// 11,000 Hz. Without an input, they fall to exactly 0. A new decay time takes
/// effect over 12 ms.
///
/// The rounding to 16 bits shortens the decay of a quiet sound. A sound at -40
/// dBFS loses 60 dB in about 0.7 times a decay time of 2 s, and in about 0.4 times
/// one of 20 s.
///
/// # Examples
///
/// ```
/// use vave_dsp::reverb::{Decay, Reverb};
///
/// let mut reverb = Reverb::new(Decay::new(1.5)?);
/// let mut line = vec![0; Reverb::LINE_SAMPLES];
/// let (mut left, mut right) = ([0.0; 4410], [0.0; 4410]);
/// (left[0], right[0]) = (1.0, 1.0);
/// reverb.process(&mut left, &mut right, &mut line);
/// assert!(left[1000..].iter().any(|sample| *sample != 0.0));
/// assert_ne!(left, right);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Reverb {
    decimator: HalfBand,
    interpolators: [HalfBand; 2],
    held: [f32; 2],
    damped: [f32; 2],
    gains: Gains,
    steps: Gains,
    decay: Decay,
    movement: u32,
    position: usize,
    remaining: u16,
    is_second: bool,
}

impl Reverb {
    /// The number of 16-bit samples that a reverb needs as its line, which are
    /// 32 KiB.
    pub const LINE_SAMPLES: usize = 16_384;

    /// Creates a reverb that has heard nothing yet.
    #[must_use]
    pub fn new(decay: Decay) -> Self {
        Self {
            decimator: HalfBand::new(),
            interpolators: [HalfBand::new(); 2],
            held: [0.0; 2],
            damped: [0.0; 2],
            gains: Gains::new(decay),
            steps: Gains::ZERO,
            decay,
            movement: 0,
            position: 0,
            remaining: 0,
            is_second: false,
        }
    }

    /// Changes the decay time, also that of the sound in the line.
    pub fn set(&mut self, decay: Decay) {
        if decay != self.decay {
            self.decay = decay;
            self.steps = Gains::new(decay).zip(&self.gains, |target, gain| {
                (target - gain) / f32::from(RAMP)
            });
            self.remaining = RAMP;
        }
    }

    /// Replaces the input in `left` and `right` with its echoes.
    ///
    /// The caller fills `line` with zeros before the first call and then lends the
    /// same memory each time. The reverb uses the first
    /// [`LINE_SAMPLES`](Self::LINE_SAMPLES) samples, and a shorter line gives
    /// silence. The slices have the same length.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], line: &mut [i16]) {
        let Some(line) = line.first_chunk_mut() else {
            left.fill(0.0);
            right.fill(0.0);
            return;
        };
        for (left, right) in left.iter_mut().zip(right) {
            let input = *left + *right;
            let mut output = self.held;
            if self.is_second {
                let sum = self.held[0] + self.decimator.slow(input);
                let echoes = self.exchange(sum, line);
                for channel in 0..2 {
                    output[channel] = self.interpolators[channel].slow(echoes[channel]);
                    self.held[channel] = self.interpolators[channel].fast(echoes[channel]);
                }
            } else {
                self.held[0] = self.decimator.fast(input);
            }
            self.is_second = !self.is_second;
            [*left, *right] = output;
        }
    }

    /// Feeds one sample to the tank, given as the sum of both channels and of both
    /// paths of the filter, and returns the echoes of each channel.
    fn exchange(&mut self, sum: f32, line: &mut [i16; Self::LINE_SAMPLES]) -> [f32; 2] {
        self.position = self.position.wrapping_sub(1);
        self.movement = self.movement.wrapping_add(MOVEMENT);
        if self.remaining > 0 {
            self.remaining -= 1;
            self.gains = self.gains.zip(&self.steps, |gain, step| gain + step);
        }
        let mut line = Line {
            samples: line,
            position: self.position,
        };
        let gains = &self.gains;

        let mut sample = sum * (TANK_SCALE / 4.0);
        for (place, span) in INPUT.into_iter().enumerate() {
            let pair = place / 2;
            let delayed = gains.input[pair] * line.end(span);
            sample = line.diffuse(span, INPUT_DIFFUSION[pair], delayed, sample);
        }

        let crossed = [RIGHT, LEFT].map(|half| gains.second * line.end(half[SECOND]));
        for (half, [moving, first, diffuser, second]) in [LEFT, RIGHT].into_iter().enumerate() {
            let phase = if half == 0 {
                self.movement
            } else {
                self.movement.wrapping_add(QUARTER_TURN)
            };
            let delayed = gains.moving * line.near_end(moving, sine(phase));
            let sum = sample + crossed[half];
            let sum = line.diffuse(moving, MOVING_DIFFUSION, delayed, sum);
            let delayed = gains.first * line.end(first);
            line.write(first, sum);
            let damped = delayed + DAMPING * (self.damped[half] - delayed);
            self.damped[half] = settled(damped);
            let delayed = gains.diffuser * line.end(diffuser);
            let sum = line.diffuse(diffuser, TANK_DIFFUSION, delayed, damped);
            line.write(second, sum);
        }

        [0, 1].map(|channel| {
            let taps = TAPS[channel].iter().zip(&gains.taps[channel]);
            taps.map(|((span, place, _), gain)| gain * line.read(*span, *place))
                .sum::<f32>()
                / TANK_SCALE
        })
    }
}

impl Gains {
    const ZERO: Self = Self {
        input: [0.0; 2],
        moving: 0.0,
        first: 0.0,
        diffuser: 0.0,
        second: 0.0,
        taps: [[0.0; 7]; 2],
    };

    fn new(decay: Decay) -> Self {
        const OCTAVES_OF_60_DB: f32 = 9.965_784;
        let loss = OCTAVES_OF_60_DB / (decay.seconds() * 0.5 * SAMPLE_RATE) - OWN_LOSS;
        let after = |length: usize| exp2(-loss * as_f32(length));
        let mean = |one: Span, other: Span| after(usize::midpoint(one.length, other.length));
        let [moving, first, diffuser, second] = [0, 1, 2, 3].map(|i| mean(LEFT[i], RIGHT[i]));
        Self {
            input: [mean(INPUT[0], INPUT[1]), mean(INPUT[2], INPUT[3])],
            moving,
            first,
            diffuser,
            second,
            taps: TAPS.map(|taps| taps.map(|(_, place, sign)| sign * TAP_GAIN * after(place))),
        }
    }

    fn zip(&self, other: &Self, combine: impl Fn(f32, f32) -> f32) -> Self {
        let pair = |one: [f32; 2], other: [f32; 2]| [0, 1].map(|i| combine(one[i], other[i]));
        Self {
            input: pair(self.input, other.input),
            moving: combine(self.moving, other.moving),
            first: combine(self.first, other.first),
            diffuser: combine(self.diffuser, other.diffuser),
            second: combine(self.second, other.second),
            taps: [0, 1].map(|channel| {
                let (one, other) = (self.taps[channel], other.taps[channel]);
                [0, 1, 2, 3, 4, 5, 6].map(|tap| combine(one[tap], other[tap]))
            }),
        }
    }
}

/// The line at one moment. All pieces move through the memory together, so a
/// sample stays where it was written while the start of its piece moves on.
struct Line<'a> {
    samples: &'a mut [i16; Reverb::LINE_SAMPLES],
    position: usize,
}

impl Line<'_> {
    /// Returns the sample that was written to `span` `delay` samples ago.
    fn read(&self, span: Span, delay: usize) -> f32 {
        let place = self.position.wrapping_add(span.start + delay);
        f32::from(self.samples[place % Reverb::LINE_SAMPLES])
    }

    fn end(&self, span: Span) -> f32 {
        self.read(span, span.length)
    }

    /// Returns the signal up to [`EXCURSION`] samples before or after the end of
    /// `span`, for a `movement` from -1 to 1.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "each piece is far longer than its movement, so the delay is positive"
    )]
    fn near_end(&self, span: Span, movement: f32) -> f32 {
        let delay = as_f32(span.length) + as_f32(EXCURSION) * movement;
        let whole = delay as usize;
        let newer = self.read(span, whole);
        newer + (delay - as_f32(whole)) * (self.read(span, whole + 1) - newer)
    }

    /// Writes the next sample of `span`.
    ///
    /// Rounding towards 0 takes energy out of the loop, so without an input every
    /// sample reaches 0. Rounding to the nearest number would leave a faint tone.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the conversion limits a loud sample and rounds towards 0"
    )]
    fn write(&mut self, span: Span, sample: f32) {
        let place = self.position.wrapping_add(span.start);
        self.samples[place % Reverb::LINE_SAMPLES] = sample as i16;
    }

    /// Passes `sample` through an all-pass lattice, whose delay `span` now gives
    /// `delayed`.
    fn diffuse(&mut self, span: Span, coefficient: f32, delayed: f32, sample: f32) -> f32 {
        let sum = sample - coefficient * delayed;
        self.write(span, sum);
        delayed + coefficient * sum
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a place in the line fits into an f32 without loss"
)]
const fn as_f32(length: usize) -> f32 {
    length as f32
}
