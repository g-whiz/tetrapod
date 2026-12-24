use vave_mod::VOICES;
use vave_seq::{Frame, NoteNumber};

use super::{Cycles, costs};

/// How long a voice may still sound.
#[expect(
    clippy::exhaustive_enums,
    reason = "the plan treats each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceState {
    /// Its key is down, or it does not listen to the key, as a drum hit.
    Held,
    /// Its key is up, and it plays its release.
    Released,
    /// It only fades out, because fewer voices may sound than before.
    Leaving,
}

/// A voice that sounds before the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceLoad {
    pub(super) age: u32,
    pub(super) cost: Cycles,
    pub(super) number: NoteNumber,
    pub(super) state: VoiceState,
}

impl VoiceLoad {
    /// Describes a voice that plays the note `number`, which started `age` frames ago, and
    /// costs `cost` in each block.
    #[must_use]
    pub const fn new(age: u32, number: NoteNumber, cost: Cycles, state: VoiceState) -> Self {
        Self {
            age,
            cost,
            number,
            state,
        }
    }
}

/// A note that starts in the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewNote {
    pub(super) frame: Frame,
    pub(super) number: NoteNumber,
    pub(super) cost: Cycles,
}

impl NewNote {
    /// Describes a note that costs `cost` in this block, with all voices that it plays.
    #[must_use]
    pub const fn new(frame: Frame, number: NoteNumber, cost: Cycles) -> Self {
        Self {
            frame,
            number,
            cost,
        }
    }
}

/// How the voices of an instrument give way to a new note.
#[expect(
    clippy::exhaustive_enums,
    reason = "the plan treats each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    /// A drum kit. A hit replaces the one with the same number, and one hit gives way if
    /// too many sound. Each replaced hit ends in the ring-down.
    Hits,
    /// A synthesizer, of which at most so many voices sound. A new note takes over a voice
    /// that has to go, without a ring-down.
    Voices(u8),
    /// A sampler, or a synthesizer in unison. A new note replaces all voices but the leaving
    /// ones. What their end costs is a part of the cost of the note.
    Single,
}

/// What a track asks of its core in the next block.
#[derive(Clone, Copy, Debug)]
pub struct TrackLoad<'a> {
    pub(super) sharing: Sharing,
    pub(super) fixed: Cycles,
    pub(super) first_end: Cycles,
    pub(super) voices: [Option<VoiceLoad>; VOICES],
    pub(super) notes: &'a [NewNote],
}

impl<'a> TrackLoad<'a> {
    /// Describes a track without voices and new notes.
    ///
    /// `fixed` is what the track costs whatever its voices do. This includes its tails and
    /// a ring-down from earlier blocks.
    #[must_use]
    pub const fn new(sharing: Sharing, fixed: Cycles) -> Self {
        Self {
            sharing,
            fixed,
            first_end: costs::RING_DOWN_FIRST,
            voices: [None; VOICES],
            notes: &[],
        }
    }

    /// Says that a ring-down already sounds. The first voice that ends then costs less,
    /// because `fixed` holds the [cost](costs::RING_DOWN_LATER) of what sounds.
    #[must_use]
    pub const fn with_ring_down(self) -> Self {
        Self {
            first_end: costs::RING_DOWN_FIRST.minus(costs::RING_DOWN_LATER),
            ..self
        }
    }

    /// Sets the voices that sound, each at the place of its index.
    #[must_use]
    pub const fn with_voices(self, voices: [Option<VoiceLoad>; VOICES]) -> Self {
        Self { voices, ..self }
    }

    /// Sets the notes that start in the block, in the order of their frames.
    ///
    /// The caller leaves out notes that make no sound. A track gets at most
    /// [`NOTE_STARTS`](vave_seq::NOTE_STARTS) notes in a block, and the plan ignores more.
    #[must_use]
    pub const fn with_notes(self, notes: &'a [NewNote]) -> Self {
        Self { notes, ..self }
    }
}
