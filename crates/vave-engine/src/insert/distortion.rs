use vave_dsp::{
    StereoGain,
    distortion::{Bias, Distortion, Drive, Kind, Mix, Options, Tone},
};

use super::InsertValues;
use crate::{TickBuffer, context::chosen};

#[derive(Clone, Debug)]
pub(crate) struct DistortionInsert {
    distortion: Distortion,
    level: StereoGain,
    /// The bits of the values from which the kernel got its options.
    options: [u32; 4],
}

/// The values of a tick: the drive, the level, and those of the options.
struct Values {
    drive: f32,
    level: f32,
    options: [f32; 4],
}

impl Values {
    /// Takes the values in the order of the numbers of their parameters.
    #[inline]
    fn read(values: &InsertValues) -> Self {
        let ([_, kind, drive, bias], [tone, mix, level, _]) = values.first_groups();
        Self {
            drive,
            level,
            options: [kind, bias, tone, mix],
        }
    }
}

impl DistortionInsert {
    pub(super) fn new(values: &InsertValues) -> Self {
        let Values {
            drive,
            level,
            options,
        } = Values::read(values);
        Self {
            distortion: Distortion::with_options(Drive::limited(drive), convert(options)),
            level: StereoGain::new(level, level),
            options: options.map(f32::to_bits),
        }
    }

    pub(super) fn set(&mut self, values: &InsertValues) {
        let Values {
            drive,
            level,
            options,
        } = Values::read(values);
        self.distortion.set(Drive::limited(drive));
        let bits = options.map(f32::to_bits);
        let difference = |bits: u32, (new, old)| bits | (new ^ old);
        if bits.into_iter().zip(self.options).fold(0, difference) != 0 {
            self.options = bits;
            self.distortion.set_options(convert(options));
        }
        self.level.set(level, level);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.distortion
            .process_with_level(&mut self.level, left, right);
    }
}

fn convert([kind, bias, tone, mix]: [f32; 4]) -> Options {
    Options::new(
        chosen(&Kind::ALL, kind, Kind::Soft),
        Bias::limited(bias),
        Tone::limited(tone),
        Mix::limited(mix),
    )
}
