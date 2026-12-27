use vave_dsp::filter::{Cutoff, Filter, Output, Resonance};

use super::InsertValues;
use crate::{TickBuffer, context::filter_output};

const TYPE: u8 = 1;
const CUTOFF: u8 = 2;
const RESONANCE: u8 = 3;

#[derive(Clone, Debug)]
pub(crate) struct FilterInsert {
    filter: Filter,
}

impl FilterInsert {
    pub(super) fn new(values: InsertValues<'_>) -> Self {
        let (output, cutoff, resonance) = read(values);
        Self {
            filter: Filter::new(output, cutoff, resonance),
        }
    }

    pub(super) fn set(&mut self, values: InsertValues<'_>) {
        let (output, cutoff, resonance) = read(values);
        self.filter.set(output, cutoff, resonance);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.filter.process(left, right);
    }
}

fn read(values: InsertValues<'_>) -> (Output, Cutoff, Resonance) {
    let value = |number| values.get(number);
    (
        filter_output(value(TYPE)),
        Cutoff::limited(value(CUTOFF)),
        Resonance::limited(value(RESONANCE)),
    )
}
