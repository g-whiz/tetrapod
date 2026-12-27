use vave_dsp::eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf};

use super::InsertValues;
use crate::TickBuffer;

/// The first number of each band, which is that of its frequency. The gain and the quality
/// factor follow it.
const LOW: u8 = 1;
const FIRST: u8 = 3;
const SECOND: u8 = 6;
const HIGH: u8 = 9;

#[derive(Clone, Debug)]
pub(crate) struct EqInsert {
    eq: Eq,
}

impl EqInsert {
    pub(super) fn new(values: InsertValues<'_>) -> Self {
        let (low, first, second, high) = read(values);
        Self {
            eq: Eq::new(low, first, second, high),
        }
    }

    pub(super) fn set(&mut self, values: InsertValues<'_>) {
        let (low, first, second, high) = read(values);
        self.eq.set(low, first, second, high);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.eq.process(left, right);
    }
}

fn read(values: InsertValues<'_>) -> (Shelf, Peak, Peak, Shelf) {
    let value = |number| values.get(number);
    let frequency = |band| BandFrequency::limited(value(band));
    let gain = |band| Gain::limited(value(band + 1));
    let quality = |band| Quality::limited(value(band + 2));
    let shelf = |band| Shelf::new(frequency(band), gain(band));
    let peak = |band| Peak::new(frequency(band), gain(band), quality(band));
    (shelf(LOW), peak(FIRST), peak(SECOND), shelf(HIGH))
}
