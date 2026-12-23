use crate::{Level, MidiChannel, NOTE_MESSAGES, NoteNumber, Pitch, TrackIndex, list::List};

const _: () = assert!(size_of::<Message>() == 12);

/// A count of frames of the audio output, which wraps around.
///
/// It starts with the first frame of the first block that a
/// [`Sequencer`](crate::Sequencer) computes, and nothing resets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frames(u32);

impl Frames {
    /// Creates a count of frames.
    #[must_use]
    pub const fn new(frames: u32) -> Self {
        Self(frames)
    }

    /// Returns the number of frames.
    #[must_use]
    pub const fn number(self) -> u32 {
        self.0
    }

    pub(crate) const fn plus(self, frames: u32) -> Self {
        Self(self.0.wrapping_add(frames))
    }

    /// Returns the frames from `earlier` to this count, which are negative when
    /// `earlier` is the later one.
    pub(crate) const fn since(self, earlier: Self) -> i32 {
        self.0.wrapping_sub(earlier.0).cast_signed()
    }
}

/// What plays a live note.
///
/// The end of a note names its source, so a change of the octave or the track
/// while a key is down leaves nothing sounding.
#[expect(
    clippy::exhaustive_enums,
    reason = "a live note comes from the device or from MIDI"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteSource {
    /// A key of the device, by its number.
    Key(u8),
    /// A note of a MIDI channel.
    Midi(MidiChannel, NoteNumber),
}

/// A note that the user plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveNote {
    source: NoteSource,
    pitch: Pitch,
    level: Level,
}

impl LiveNote {
    /// Creates a note.
    #[must_use]
    pub const fn new(source: NoteSource, pitch: Pitch, level: Level) -> Self {
        Self {
            source,
            pitch,
            level,
        }
    }

    /// Returns what plays the note.
    #[must_use]
    pub const fn source(self) -> NoteSource {
        self.source
    }

    /// Returns the pitch before the note effects.
    #[must_use]
    pub const fn pitch(self) -> Pitch {
        self.pitch
    }

    /// Returns the level.
    #[must_use]
    pub const fn level(self) -> Level {
        self.level
    }
}

/// The refusal of a note message, because too many already wait.
///
/// The caller passes the message again after the next block.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InboxFull;

impl core::fmt::Display for InboxFull {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("too many note messages in a block")
    }
}

impl core::error::Error for InboxFull {}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    Start(TrackIndex, LiveNote),
    End(NoteSource),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Message {
    pub(crate) arrival: Frames,
    pub(crate) action: Action,
}

/// The note messages of the next block, in the order of their arrival.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inbox(List<Message, NOTE_MESSAGES>);

impl Inbox {
    pub(crate) const fn new() -> Self {
        Self(List::new(Message {
            arrival: Frames::new(0),
            action: Action::End(NoteSource::Key(0)),
        }))
    }

    pub(crate) fn push(&mut self, arrival: Frames, action: Action) -> Result<(), InboxFull> {
        if self.0.is_full() {
            return Err(InboxFull);
        }
        self.0.push(Message { arrival, action });
        Ok(())
    }

    pub(crate) fn get(&self, index: usize) -> Option<Message> {
        self.0.as_slice().get(index).copied()
    }

    pub(crate) fn remove_starts(&mut self, track: TrackIndex) {
        self.0
            .retain(|message| !matches!(message.action, Action::Start(on, _) if on == track));
    }

    pub(crate) const fn clear(&mut self) {
        self.0.clear();
    }
}
