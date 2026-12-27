use vave_dsp::{
    StereoGain,
    distortion::{Distortion, Drive},
};

use super::InsertValues;
use crate::TickBuffer;

const DRIVE: u8 = 1;
const LEVEL: u8 = 2;

#[derive(Clone, Debug)]
pub(crate) struct DistortionInsert {
    distortion: Distortion,
    level: StereoGain,
}

impl DistortionInsert {
    pub(super) fn new(values: &InsertValues) -> Self {
        let (drive, level) = read(values);
        Self {
            distortion: Distortion::new(drive),
            level: StereoGain::new(level, level),
        }
    }

    pub(super) fn set(&mut self, values: &InsertValues) {
        let (drive, level) = read(values);
        self.distortion.set(drive);
        self.level.set(level, level);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.distortion
            .process_with_level(&mut self.level, left, right);
    }
}

fn read(values: &InsertValues) -> (Drive, f32) {
    let value = |number| values.get(number);
    (Drive::limited(value(DRIVE)), value(LEVEL))
}
