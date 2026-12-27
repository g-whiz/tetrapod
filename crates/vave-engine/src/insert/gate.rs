use vave_dsp::gate::{Attack, Floor, Gate, Hold, Release, Threshold};

use super::InsertValues;
use crate::TickBuffer;

const THRESHOLD: u8 = 1;
const FLOOR: u8 = 2;
const ATTACK: u8 = 3;
const HOLD: u8 = 4;
const RELEASE: u8 = 5;

#[derive(Clone, Debug)]
pub(crate) struct GateInsert {
    gate: Gate,
}

impl GateInsert {
    pub(super) fn new(values: InsertValues<'_>) -> Self {
        let (threshold, floor, attack, hold, release) = read(values);
        Self {
            gate: Gate::new(threshold, floor, attack, hold, release),
        }
    }

    pub(super) fn start_from(&mut self, left: &TickBuffer, right: &TickBuffer) {
        self.gate.start_from(left, right);
    }

    pub(super) fn set(&mut self, values: InsertValues<'_>) {
        let (threshold, floor, attack, hold, release) = read(values);
        self.gate.set(threshold, floor, attack, hold, release);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.gate.process(left, right);
    }
}

fn read(values: InsertValues<'_>) -> (Threshold, Floor, Attack, Hold, Release) {
    let value = |number| values.get(number);
    (
        Threshold::limited(value(THRESHOLD)),
        Floor::limited(value(FLOOR)),
        Attack::limited(1000.0 * value(ATTACK)),
        Hold::limited(1000.0 * value(HOLD)),
        Release::limited(1000.0 * value(RELEASE)),
    )
}
