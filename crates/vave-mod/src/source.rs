use crate::{
    MACROS, SLOTS, Source,
    counts::{NOTE_VALUES, SOURCES},
};

const MACRO: usize = SLOTS;
const NOTE: usize = MACRO + MACROS;
const ONE: usize = NOTE + NOTE_VALUES;

const _: () = assert!(ONE < SOURCES && SOURCES <= 32);

/// The place of a source in [`Sources`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceIndex(u8);

impl SourceIndex {
    /// The place of the number 1, which scales nothing.
    pub(crate) const ONE: Self = Self::at(ONE);

    pub(crate) fn of(source: Source) -> Self {
        Self::at(match source {
            Source::Slot(slot) => slot.position(),
            Source::Macro(number) => MACRO + number.position(),
            Source::NoteLevel => NOTE,
            Source::KeyTracking => NOTE + 1,
            Source::NoteRandom => NOTE + 2,
        })
    }

    #[expect(clippy::cast_possible_truncation, reason = "every place lies below 32")]
    const fn at(position: usize) -> Self {
        Self(position as u8)
    }

    pub(crate) const fn bit(self) -> u32 {
        1 << (self.0 % 32)
    }
}

/// The value of every source, for the track or for one voice.
///
/// A connection finds each of its sources by one place, whatever it is, so the
/// evaluation makes no decision for each connection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sources([f32; SOURCES]);

impl Sources {
    pub(crate) const INITIAL: Self = {
        let mut values = [0.0; SOURCES];
        values[ONE] = 1.0;
        Self(values)
    };

    pub(crate) const fn read(&self, source: SourceIndex) -> f32 {
        self.0[source.0 as usize % SOURCES]
    }

    pub(crate) const fn set(&mut self, source: SourceIndex, value: f32) {
        self.0[source.0 as usize % SOURCES] = value;
    }

    pub(crate) fn set_note(&mut self, values: [f32; NOTE_VALUES]) {
        let note = [Source::NoteLevel, Source::KeyTracking, Source::NoteRandom];
        for (source, value) in note.into_iter().zip(values) {
            self.set(SourceIndex::of(source), value);
        }
    }
}
