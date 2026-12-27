use vave_dsp::{
    Frequency,
    ring_modulator::{Mix, RingModulator},
};

use super::InsertValues;
use crate::TickBuffer;

const FREQUENCY: u8 = 1;
const MIX: u8 = 2;

#[derive(Clone, Debug)]
pub(crate) struct RingModulatorInsert {
    modulator: RingModulator,
}

impl RingModulatorInsert {
    pub(super) fn new(values: InsertValues<'_>) -> Self {
        let (frequency, mix) = read(values);
        Self {
            modulator: RingModulator::new(frequency, mix),
        }
    }

    pub(super) fn set(&mut self, values: InsertValues<'_>) {
        let (frequency, mix) = read(values);
        self.modulator.set(frequency, mix);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.modulator.process(left, right);
    }
}

fn read(values: InsertValues<'_>) -> (Frequency, Mix) {
    let value = |number| values.get(number);
    (
        Frequency::limited(value(FREQUENCY)),
        Mix::limited(value(MIX)),
    )
}
