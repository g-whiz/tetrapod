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
    pub(super) fn new(values: InsertValues<'_>) -> Self {
        let (drive, level) = read(values);
        Self {
            distortion: Distortion::new(drive),
            level: StereoGain::new(level, level),
        }
    }

    pub(super) fn set(&mut self, values: InsertValues<'_>) {
        let (drive, level) = read(values);
        self.distortion.set(drive);
        self.level.set(level, level);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.distortion.process(left, right);
        self.level.process(left, right);
    }
}

fn read(values: InsertValues<'_>) -> (Drive, f32) {
    let value = |number| values.get(number);
    (Drive::limited(value(DRIVE)), value(LEVEL))
}
