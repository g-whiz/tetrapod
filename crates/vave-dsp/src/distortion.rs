//! A distortion, which rounds off the peaks of a signal, and its parameter.

use crate::{Ramp, decibels_to_gain, parameter::parameter};

parameter! {
    /// The gain ahead of the curve of a distortion, from 0 to 36 dB.
    ///
    /// At 0 dB, a small signal passes with its level unchanged.
    Drive as decibels from 0.0 to 36.0
}

/// The driven level from which the output stays at full scale.
const KNEE: f32 = 1.5;

/// The step of the driven input below which the difference of two areas would
/// have too few digits.
const SMALLEST_STEP: f32 = 0.01;

const RAMP_FRAMES: u16 = 32;

/// A stereo distortion with a soft curve.
///
/// The curve is x - 4x^3/27 up to a driven level of 1.5 and stays at full scale
/// beyond. A curve adds overtones, and those above half the sample rate come back
/// as aliases, which are tones that do not fit the note. The distortion weakens
/// them because it does not take the curve at each sample. It takes the mean of the
/// curve along the straight line from the sample before. The mean delays the sound
/// by half a sample and also dampens the treble of a small signal, by 0.6 dB at 5
/// kHz and 2.4 dB at 10 kHz.
///
/// # Examples
///
/// ```
/// use vave_dsp::distortion::{Distortion, Drive};
///
/// let mut distortion = Distortion::new(Drive::new(20.0)?);
/// let (mut left, mut right) = ([0.5; 8], [-0.5; 8]);
/// distortion.process(&mut left, &mut right);
/// assert_eq!((left[7], right[7]), (1.0, -1.0));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Distortion {
    gain: Ramp,
    channels: [Channel; 2],
}

/// The driven input of the last frame, and the area under the curve up to it.
#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    input: f32,
    area: f32,
}

impl Distortion {
    /// Creates a distortion that has heard only silence.
    #[must_use]
    pub fn new(drive: Drive) -> Self {
        Self {
            gain: Ramp::new(decibels_to_gain(drive.decibels())),
            channels: [Channel::default(); 2],
        }
    }

    /// Changes the drive, which takes effect gradually over the next 32 frames.
    ///
    /// The function is safe to call in the audio path. It costs one
    /// [`decibels_to_gain`] and one division.
    pub fn set(&mut self, drive: Drive) {
        self.gain
            .set_target(decibels_to_gain(drive.decibels()), RAMP_FRAMES);
    }

    /// Distorts one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let [left_channel, right_channel] = &mut self.channels;
        for (left, right) in left.iter_mut().zip(right) {
            let gain = self.gain.advance();
            *left = left_channel.advance(*left * gain);
            *right = right_channel.advance(*right * gain);
        }
    }
}

impl Channel {
    #[inline]
    fn advance(&mut self, input: f32) -> f32 {
        let before = core::mem::replace(
            self,
            Self {
                input,
                area: area(input),
            },
        );
        let step = input - before.input;
        if step.abs() < SMALLEST_STEP {
            curve(before.input + 0.5 * step)
        } else {
            (self.area - before.area) / step
        }
    }
}

#[inline]
fn curve(x: f32) -> f32 {
    if x > KNEE {
        1.0
    } else if x < -KNEE {
        -1.0
    } else {
        x * (1.0 - x * x * (4.0 / 27.0))
    }
}

/// Returns the integral of the curve from 0 to `x`.
#[inline]
fn area(x: f32) -> f32 {
    let size = x.abs();
    if size > KNEE {
        size - 0.5625
    } else {
        let square = x * x;
        square * (0.5 - square * (1.0 / 27.0))
    }
}
