//! A distortion, which rounds off the peaks of a signal, and its parameter.

use core::hint::cold_path;

use crate::{StereoGain, TICK_FRAMES, decibels_to_gain, parameter::parameter, ramp::Ramps};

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
    drive: Drive,
    gain: Ramps<1, TICK_FRAMES>,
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
            drive,
            gain: Ramps::new([decibels_to_gain(drive.decibels())]),
            channels: [Channel::default(); 2],
        }
    }

    /// Changes the drive, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// The drive that is already set changes nothing, so a change that has begun goes on. A new
    /// one costs one [`decibels_to_gain`]. The function is safe to call in the audio path.
    pub fn set(&mut self, drive: Drive) {
        if drive != self.drive {
            self.drive = drive;
            self.gain.set_target([decibels_to_gain(drive.decibels())]);
        }
    }

    /// Distorts one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.process_with_gains([1.0; 2], left, right);
    }

    /// Distorts one slice of each channel in place, and then applies `level` to them.
    ///
    /// The result is the same as that of [`process`](Self::process) and
    /// [`StereoGain::process`] after it. While `level` rests, the samples are read and written
    /// only once. The function is safe to call in the audio path.
    pub fn process_with_level(
        &mut self,
        level: &mut StereoGain,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        if let Some(gains) = level.resting() {
            self.process_with_gains(gains, left, right);
        } else {
            self.process(left, right);
            level.process(left, right);
        }
    }

    fn process_with_gains(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let moving = self.gain.moving_frames(frames);
        let line = self.gain.line();
        self.gain.skip(frames);
        let [target] = self.gain.target();
        let channels = [left, right].into_iter().zip(&mut self.channels);
        for ((samples, channel), gain) in channels.zip(gains) {
            let (moving, rest) = samples[..frames].split_at_mut(moving);
            if !moving.is_empty() {
                let mut line = line;
                channel.run(moving, gain, || line.advance()[0]);
            }
            channel.run(rest, gain, || target);
        }
    }
}

impl Channel {
    #[inline]
    fn run(&mut self, samples: &mut [f32], gain: f32, mut drive: impl FnMut() -> f32) {
        let mut before = *self;
        let (pairs, last) = samples.as_chunks_mut::<2>();
        for [first, second] in pairs {
            let middle = Self::at(*first * drive());
            let after = Self::at(*second * drive());
            let steps = [middle.input - before.input, after.input - middle.input];
            let sizes = steps.map(f32::abs);
            let means = if sizes[0].min(sizes[1]) < SMALLEST_STEP {
                if sizes[0].max(sizes[1]) < SMALLEST_STEP {
                    [
                        curve(before.input + 0.5 * steps[0]),
                        curve(middle.input + 0.5 * steps[1]),
                    ]
                } else {
                    cold_path();
                    [before.mean(middle), middle.mean(after)]
                }
            } else {
                [
                    (middle.area - before.area) / steps[0],
                    (after.area - middle.area) / steps[1],
                ]
            };
            [*first, *second] = means.map(|mean| mean * gain);
            before = after;
        }
        for sample in last {
            let after = Self::at(*sample * drive());
            *sample = before.mean(after) * gain;
            before = after;
        }
        *self = before;
    }

    #[inline]
    fn at(input: f32) -> Self {
        Self {
            input,
            area: area(input),
        }
    }

    /// Returns the mean of the curve on the way to the input of `after`.
    #[inline]
    fn mean(self, after: Self) -> f32 {
        let step = after.input - self.input;
        if step.abs() < SMALLEST_STEP {
            curve(self.input + 0.5 * step)
        } else {
            (after.area - self.area) / step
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
    let mut area = size - 0.5625;
    if size <= KNEE {
        let square = x * x;
        area = square * (0.5 - square * (1.0 / 27.0));
    }
    area
}
