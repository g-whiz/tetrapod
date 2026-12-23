//! An equalizer with a low shelf, two peaks, and a high shelf, and its
//! parameters.
//!
//! A shelf changes the level of everything below or above its frequency, and a
//! peak that of a band around its frequency.

use core::f32::consts::{PI, SQRT_2};

use crate::{SAMPLE_RATE, exp2, parameter::parameter, tan};

parameter! {
    /// The frequency of a band, from 40 to 16,000 Hz.
    ///
    /// It is the centre of a peak. At the frequency of a shelf, the gain has half
    /// its decibels.
    BandFrequency as hertz from 40.0 to 16_000.0
}

parameter! {
    /// The gain of a band, from -18 to 18 dB.
    Gain as decibels from -18.0 to 18.0
}

parameter! {
    /// The quality factor Q of a peak, from 0.25 to 4, without a unit.
    ///
    /// A higher value makes the peak narrower.
    Quality as value from 0.25 to 4.0
}

/// The setting of a shelf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    frequency: BandFrequency,
    gain: Gain,
}

impl Shelf {
    /// Creates the setting from the frequency and the gain of the shelf.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain) -> Self {
        Self { frequency, gain }
    }

    /// Returns the frequency at which the gain has half its decibels.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain far beyond the frequency.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }
}

/// The setting of a peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    frequency: BandFrequency,
    gain: Gain,
    quality: Quality,
}

impl Peak {
    /// Creates the setting from the centre, the gain at the centre, and the
    /// quality factor of the peak.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain, quality: Quality) -> Self {
        Self {
            frequency,
            gain,
            quality,
        }
    }

    /// Returns the centre.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain at the centre.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }

    /// Returns the quality factor.
    #[must_use]
    pub const fn quality(self) -> Quality {
        self.quality
    }
}

const RAMP_FRAMES: u16 = 32;

/// The number of frames that share one set of coefficients during a ramp.
const GROUP_FRAMES: u16 = 8;

/// A stereo equalizer with a low shelf, two peaks, and a high shelf.
///
/// The four bands follow one another. Each is a biquad, which is a filter that
/// remembers two values per channel. The shelves are as steep as they can be
/// without a bump in their response.
///
/// # Examples
///
/// ```
/// use vave_dsp::eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf};
///
/// let flat = Peak::new(BandFrequency::new(1000.0)?, Gain::new(0.0)?, Quality::new(1.0)?);
/// let mut eq = Eq::new(
///     Shelf::new(BandFrequency::new(200.0)?, Gain::new(6.0206)?),
///     flat,
///     flat,
///     Shelf::new(BandFrequency::new(5000.0)?, Gain::new(-12.0)?),
/// );
/// let (mut left, mut right) = ([0.25; 4096], [0.0; 4096]);
/// eq.process(&mut left, &mut right);
/// assert!((left[4095] - 0.5).abs() < 0.001, "the low shelf doubles a constant");
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Eq {
    target: Shape,
    step: Shape,
    remaining: u16,
    states: [[State; 4]; 2],
}

/// Ten numbers from which the coefficients of the bands follow with one division
/// for each band. Any mixture of two shapes is a shape too, and its filters are
/// stable, because every number is above 0.
///
/// A shelf has its frequency and the square root of its gain. A peak has its
/// frequency, the width of its numerator, and that of its denominator.
type Shape = [f32; 10];

#[derive(Clone, Copy, Debug, Default)]
struct State {
    output: f32,
    slope: f32,
}

impl Eq {
    /// Creates an equalizer that has heard only silence.
    #[must_use]
    pub fn new(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Self {
        Self {
            target: shape(low, first, second, high),
            step: [0.0; 10],
            remaining: 0,
            states: [[State::default(); 4]; 2],
        }
    }

    /// Changes all bands, which takes effect gradually over the next 32 frames.
    ///
    /// The function is safe to call in the audio path. It costs four calls each of
    /// [`tan`] and [`exp2`]. The change also makes [`process`](Self::process)
    /// compute the coefficients of the bands four times, once every 8 frames.
    pub fn set(&mut self, low: Shelf, first: Peak, second: Peak, high: Shelf) {
        let target = shape(low, first, second, high);
        let current = self.shape(self.remaining);
        for ((step, target), current) in self.step.iter_mut().zip(target).zip(current) {
            *step = (target - current) * (1.0 / f32::from(RAMP_FRAMES));
        }
        self.target = target;
        self.remaining = RAMP_FRAMES;
    }

    /// Filters one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, mut left: &mut [f32], mut right: &mut [f32]) {
        while !left.is_empty() {
            let group = self.remaining.saturating_sub(1) / GROUP_FRAMES * GROUP_FRAMES;
            let frames = if self.remaining == 0 {
                left.len()
            } else {
                left.len().min(usize::from(self.remaining - group))
            };
            let bands = bands(self.shape(group));
            let (left_group, left_rest) = left.split_at_mut(frames);
            let (right_group, right_rest) = right.split_at_mut(frames.min(right.len()));
            for (samples, states) in [left_group, right_group].into_iter().zip(&mut self.states) {
                for (band, state) in bands.iter().zip(states) {
                    band.process(state, samples);
                }
            }
            self.remaining = self
                .remaining
                .saturating_sub(u16::try_from(frames).unwrap_or(u16::MAX));
            (left, right) = (left_rest, right_rest);
        }
    }

    fn shape(&self, remaining: u16) -> Shape {
        let mut shape = self.target;
        for (value, step) in shape.iter_mut().zip(self.step) {
            *value -= step * f32::from(remaining);
        }
        shape
    }
}

/// A biquad whose coefficients are sums and differences of the usual ones.
///
/// At a low frequency, the usual coefficients nearly cancel out, and rounding
/// them to an `f32` would shift the gain by more than 0.1 dB. These sums are small
/// numbers with all their digits.
struct Biquad {
    direct: f32,
    input: [f32; 2],
    output: [f32; 2],
}

impl Biquad {
    /// Creates the filter from the polynomials in s of its numerator and its
    /// denominator, lowest power last, for the bilinear transform with s = (1 -
    /// 1/z)/(1 + 1/z).
    fn new(numerator: [f32; 3], denominator: [f32; 3]) -> Self {
        let scale = 1.0 / (denominator[0] + denominator[1] + denominator[2]);
        Self {
            direct: (numerator[0] + numerator[1] + numerator[2]) * scale,
            input: [2.0 * numerator[1] * scale, 4.0 * numerator[2] * scale],
            output: [2.0 * denominator[1] * scale, 4.0 * denominator[2] * scale],
        }
    }

    fn process(&self, state: &mut State, samples: &mut [f32]) {
        let State {
            output: mut pending,
            mut slope,
        } = *state;
        for sample in samples {
            let input = *sample;
            let output = self.direct * input + pending;
            slope += self.input[1] * input - self.output[1] * output;
            pending += slope + (self.input[0] * input - self.output[0] * output);
            *sample = output;
        }
        *state = State {
            output: pending,
            slope,
        };
    }
}

fn shape(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Shape {
    let (low_root, high_root) = (fourth_root(low.gain), fourth_root(high.gain));
    let [first_boost, first_cut] = widths(first);
    let [second_boost, second_cut] = widths(second);
    [
        warped(low.frequency) / low_root,
        low_root * low_root,
        warped(first.frequency),
        first_boost,
        first_cut,
        warped(second.frequency),
        second_boost,
        second_cut,
        warped(high.frequency) * high_root,
        high_root * high_root,
    ]
}

fn bands(shape: Shape) -> [Biquad; 4] {
    let [
        low,
        low_gain,
        first,
        first_boost,
        first_cut,
        second,
        second_boost,
        second_cut,
        high,
        high_gain,
    ] = shape;
    let raised = low * low_gain;
    [
        Biquad::new(
            [1.0, SQRT_2 * raised, raised * raised],
            [1.0, SQRT_2 * low, low * low],
        ),
        peak(first, first_boost, first_cut),
        peak(second, second_boost, second_cut),
        Biquad::new(
            [
                high_gain * high_gain,
                SQRT_2 * high_gain * high,
                high * high,
            ],
            [1.0, SQRT_2 * high, high * high],
        ),
    ]
}

fn peak(frequency: f32, boost: f32, cut: f32) -> Biquad {
    let square = frequency * frequency;
    Biquad::new(
        [1.0, frequency * boost, square],
        [1.0, frequency * cut, square],
    )
}

/// Returns the frequency that the bilinear transform moves to `frequency`.
fn warped(frequency: BandFrequency) -> f32 {
    tan(PI / SAMPLE_RATE * frequency.hertz())
}

/// Returns the fourth root of `gain` as a factor.
fn fourth_root(gain: Gain) -> f32 {
    exp2(gain.decibels() * (0.25 / 6.020_6))
}

/// Returns the bandwidths of the numerator and of the denominator of a peak.
fn widths(peak: Peak) -> [f32; 2] {
    let root = fourth_root(peak.gain);
    let square = root * root;
    let cut = 1.0 / (peak.quality.value() * square);
    [cut * square * square, cut]
}
