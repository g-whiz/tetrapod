use vave_dsp::filter::{Cutoff, Resonance, Response, SlopedFilter};

use super::InsertValues;
use crate::{TickBuffer, context::chosen};

const TYPE: u8 = 1;
const CUTOFF: u8 = 2;
const RESONANCE: u8 = 3;
const SLOPE: u8 = 4;

/// The responses of each type, in the order of the slopes. The band-pass has only one.
const RESPONSES: [[Response; 3]; 3] = [
    [Response::Low6, Response::Low12, Response::Low24],
    [Response::Band; 3],
    [Response::High6, Response::High12, Response::High24],
];

#[derive(Clone, Debug)]
pub(crate) struct FilterInsert {
    filter: SlopedFilter,
}

impl FilterInsert {
    pub(super) fn new(values: &InsertValues) -> Self {
        let (response, cutoff, resonance) = read(values);
        Self {
            filter: SlopedFilter::new(response, cutoff, resonance),
        }
    }

    pub(super) fn set(&mut self, values: &InsertValues) {
        let (response, cutoff, resonance) = read(values);
        self.filter.set(response, cutoff, resonance);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.filter.process(left, right);
    }
}

fn read(values: &InsertValues) -> (Response, Cutoff, Resonance) {
    let value = |number| values.get(number);
    let slopes = chosen(&RESPONSES, value(TYPE), [Response::Low12; 3]);
    (
        chosen(&slopes, value(SLOPE), Response::Low12),
        Cutoff::limited(value(CUTOFF)),
        Resonance::limited(value(RESONANCE)),
    )
}
