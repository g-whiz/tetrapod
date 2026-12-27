use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};

use super::InsertValues;
use crate::TickBuffer;

const THRESHOLD: u8 = 1;
const RATIO: u8 = 2;
const KNEE: u8 = 3;
const ATTACK: u8 = 4;
const RELEASE: u8 = 5;
const MAKEUP: u8 = 6;

#[derive(Clone, Debug)]
pub(crate) struct CompressorInsert {
    compressor: Compressor,
}

impl CompressorInsert {
    pub(super) fn new(values: InsertValues<'_>) -> Self {
        let (threshold, ratio, knee, attack, release, makeup) = read(values);
        Self {
            compressor: Compressor::new(threshold, ratio, knee, attack, release, makeup),
        }
    }

    pub(super) fn start_from(&mut self, left: &TickBuffer, right: &TickBuffer) {
        self.compressor.start_from(left, right);
    }

    pub(super) fn set(&mut self, values: InsertValues<'_>) {
        let (threshold, ratio, knee, attack, release, makeup) = read(values);
        self.compressor
            .set(threshold, ratio, knee, attack, release, makeup);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.compressor.process(left, right);
    }
}

fn read(values: InsertValues<'_>) -> (Threshold, Ratio, Knee, Attack, Release, Makeup) {
    let value = |number| values.get(number);
    (
        Threshold::limited(value(THRESHOLD)),
        Ratio::limited(value(RATIO)),
        Knee::limited(value(KNEE)),
        Attack::limited(1000.0 * value(ATTACK)),
        Release::limited(1000.0 * value(RELEASE)),
        Makeup::limited(value(MAKEUP)),
    )
}
