use vave_dsp::eq::{
    BandFrequency, BandTypes, Bell, EdgeType, Eq, Gain, MiddleType, Quality, Shelf,
};

use super::InsertValues;
use crate::{TickBuffer, context::entry_of};

/// The first number of each band, which is that of its frequency. The gain and the quality
/// factor follow it.
const LOW: u8 = 1;
const FIRST: u8 = 3;
const SECOND: u8 = 6;
const HIGH: u8 = 9;

#[derive(Clone, Debug)]
pub(crate) struct EqInsert {
    eq: Eq,
    /// The entries of the types in their lists, which stay the same for the life of the kernel.
    entries: [u8; 4],
    /// The types that sound, of which not all are steep.
    types: BandTypes,
}

impl EqInsert {
    pub(super) fn new(values: &InsertValues) -> Self {
        let entries = entries(values);
        let types = types(entries).limited();
        let (low, first, second, high) = read(values, types);
        Self {
            eq: Eq::new(low, first, second, high),
            entries,
            types,
        }
    }

    /// Returns whether every band has the type that `values` ask for. A slot fades to a new
    /// equalizer otherwise.
    #[inline]
    #[expect(
        clippy::float_cmp,
        reason = "the value of a choice is the exact number of its entry"
    )]
    pub(super) fn has_types_of(&self, values: &InsertValues) -> bool {
        let wanted = values.fourth.unwrap_or_default();
        wanted == self.entries.map(f32::from)
    }

    pub(super) fn set(&mut self, values: &InsertValues) {
        let (low, first, second, high) = read(values, self.types);
        self.eq.set(low, first, second, high);
    }

    pub(super) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.eq.process(left, right);
    }
}

/// Returns whether an equalizer whose bands have these entries in the lists of their types has a
/// second filter.
pub(crate) fn is_steep(entries: [u8; 4]) -> bool {
    types(entries).is_steep()
}

#[inline]
fn entries(values: &InsertValues) -> [u8; 4] {
    values.fourth.unwrap_or_default().map(entry_of)
}

fn types([low, first, second, high]: [u8; 4]) -> BandTypes {
    fn chosen<T: Copy + Default>(types: &[T], entry: u8) -> T {
        types.get(usize::from(entry)).copied().unwrap_or_default()
    }
    BandTypes {
        low: chosen(&EdgeType::ALL, low),
        middle: [first, second].map(|entry| chosen(&MiddleType::ALL, entry)),
        high: chosen(&EdgeType::ALL, high),
    }
}

fn read(values: &InsertValues, types: BandTypes) -> (Shelf, Bell, Bell, Shelf) {
    let value = |number| values.get(number);
    let frequency = |band| BandFrequency::limited(value(band));
    let gain = |band| Gain::limited(value(band + 1));
    let quality = |band| Quality::limited(value(band + 2));
    let shelf = |band| Shelf::new(frequency(band), gain(band));
    let bell = |band| Bell::new(frequency(band), gain(band), quality(band));
    let [first, second] = types.middle;
    (
        shelf(LOW).with_type(types.low),
        bell(FIRST).with_type(first),
        bell(SECOND).with_type(second),
        shelf(HIGH).with_type(types.high),
    )
}
