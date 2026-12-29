use super::{
    Bias, Drive, Kind, LEVELS,
    curve::{Curve, Fold, Hard, Rectified, SineFold, Soft, Tube, nearest},
};
use crate::decibels_to_gain;

/// What a distortion makes of a wave, for a screen that draws it.
///
/// It comes from the same curves as the sound, without the antialiasing, the tone, and the mix.
/// The output at rest is that of the curve for the bias, which the sound does not have.
///
/// # Examples
///
/// ```
/// use vave_dsp::distortion::{BentWave, Bias, Drive, Kind};
///
/// let wave = BentWave::new(Kind::Hard, Drive::new(20.0)?, Bias::new(0.0)?);
/// assert_eq!(wave.output(0.5), 1.0);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct BentWave {
    kind: Kind,
    gain: f32,
    bias: f32,
}

impl BentWave {
    /// Takes the settings of a distortion.
    #[must_use]
    pub fn new(kind: Kind, drive: Drive, bias: Bias) -> Self {
        Self {
            kind,
            gain: decibels_to_gain(drive.decibels()),
            bias: bias.value(),
        }
    }

    /// Returns the frame whose sample sounds at `frame`, counted from 0. Only [`Kind::Rate`]
    /// repeats an earlier one.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a picture shows few frames"
    )]
    #[must_use]
    pub fn sounding(&self, frame: f32) -> f32 {
        match self.kind {
            Kind::Rate => (frame / self.gain) as u32 as f32 * self.gain,
            _ => frame,
        }
    }

    /// Returns the output for a sample, from -1 to 1.
    #[must_use]
    pub fn output(&self, sample: f32) -> f32 {
        let level = sample * self.gain + self.bias;
        match self.kind {
            Kind::Soft => Soft::at(level),
            Kind::Tube => Tube::at(level),
            Kind::Hard => Hard::at(level),
            Kind::Fold => Fold::at(level),
            Kind::SineFold => SineFold::at(level),
            Kind::Rectify => Rectified::at(level),
            Kind::Bits => {
                let steps = LEVELS / self.gain;
                nearest(sample * steps + 0.5 * self.bias) / steps
            }
            Kind::Rate => sample,
        }
    }
}
