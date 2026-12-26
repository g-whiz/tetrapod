//! How long ago the notes of a chunk came to their steps.

use crate::NOTES_PER_CHUNK;

/// For each note of a chunk, how many times notes of its clip have moved to other steps
/// since this one came to its step in that way.
///
/// An age takes 2 bits, and the highest one means that the user put the note on its
/// step, or that it moved there too long ago to matter.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ages(u16);

impl Ages {
    pub(crate) const SETTLED: u8 = 3;

    pub(crate) const ALL_SETTLED: Self = Self(u16::MAX);

    pub(crate) const fn age(self, place: usize) -> u8 {
        (self.0 >> (place % NOTES_PER_CHUNK * 2)).to_le_bytes()[0] & 3
    }

    pub(crate) const fn set(&mut self, place: usize, age: u8) {
        let shift = place % NOTES_PER_CHUNK * 2;
        self.0 = self.0 & !(3 << shift) | ((age & 3) as u16) << shift;
    }

    /// Adds 1 to each age that is not [`SETTLED`](Self::SETTLED).
    pub(crate) const fn increase(&mut self) {
        let is_settled = self.0 & self.0 >> 1;
        self.0 += !is_settled & 0x5555;
    }
}
