use vave_mod::{LaneIndex, Segment, SongPosition};

use crate::{Balance, Frame, Level, NoteNumber, TickIndex, TunedPitch};

const _: () = {
    assert!(size_of::<NoteEnd>() == 4);
    assert!(size_of::<ClipStart>() == 12);
    assert!(size_of::<LaneSegment>() == 20);
    assert!(size_of::<NoteStart>() == 24);
};

/// Joins the end of a note to its start, within a track.
///
/// The numbers wrap around, so one is used again after the note has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoteId(u16);

impl NoteId {
    /// Creates an identifier from its number.
    #[must_use]
    pub const fn new(number: u16) -> Self {
        Self(number)
    }

    /// Returns the number.
    #[must_use]
    pub const fn number(self) -> u16 {
        self.0
    }
}

/// The end of a sounding note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteEnd {
    id: NoteId,
    frame: Frame,
}

impl NoteEnd {
    /// Creates the end of the note `id`.
    #[must_use]
    pub const fn new(frame: Frame, id: NoteId) -> Self {
        Self { id, frame }
    }

    /// Returns the frame.
    #[must_use]
    pub const fn frame(self) -> Frame {
        self.frame
    }

    /// Returns the identifier of the note.
    #[must_use]
    pub const fn id(self) -> NoteId {
        self.id
    }
}

/// The start of a clip, for the modulators that restart with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipStart {
    origin: SongPosition,
    frame: Frame,
}

impl ClipStart {
    /// Creates the start of a clip whose first pass began at `origin`.
    #[must_use]
    pub const fn new(frame: Frame, origin: SongPosition) -> Self {
        Self { origin, frame }
    }

    /// Returns the frame.
    #[must_use]
    pub const fn frame(self) -> Frame {
        self.frame
    }

    /// Returns the position at which the first pass began, or would have begun.
    #[must_use]
    pub const fn origin(self) -> SongPosition {
        self.origin
    }
}

/// A click of the count-in or of the metronome, which helps the user to play in time.
///
/// It belongs to no track and to no project. The engine adds it to what the user hears,
/// and an export leaves it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Click {
    frame: Frame,
    is_accented: bool,
}

impl Click {
    /// Creates a click.
    #[must_use]
    pub const fn new(frame: Frame, is_accented: bool) -> Self {
        Self { frame, is_accented }
    }

    /// Returns the frame.
    #[must_use]
    pub const fn frame(self) -> Frame {
        self.frame
    }

    /// Returns whether the click lies on the first beat of a bar.
    #[must_use]
    pub const fn is_accented(self) -> bool {
        self.is_accented
    }
}

/// A new movement of an automation lane, or the end of its movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneSegment {
    segment: Option<Segment>,
    tick: TickIndex,
    lane: LaneIndex,
}

impl LaneSegment {
    /// Creates the movement of `lane` from `tick` on. Without a segment, the
    /// parameter returns to its base value.
    #[must_use]
    pub const fn new(tick: TickIndex, lane: LaneIndex, segment: Option<Segment>) -> Self {
        Self {
            segment,
            tick,
            lane,
        }
    }

    /// Returns the control tick, to whose end the phase of the segment belongs.
    #[must_use]
    pub const fn tick(self) -> TickIndex {
        self.tick
    }

    /// Returns the lane.
    #[must_use]
    pub const fn lane(self) -> LaneIndex {
        self.lane
    }

    /// Returns the segment.
    #[must_use]
    pub const fn segment(self) -> Option<Segment> {
        self.segment
    }
}

/// What the note from which another one glides does when the other starts.
#[expect(clippy::exhaustive_enums, reason = "a note either sounds or has ended")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PreviousNote {
    /// It still sounds, or ends in the same frame.
    Connected,
    /// It ended before.
    Ended,
}

/// Where the glide of a note begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glide {
    from: TunedPitch,
    previous: PreviousNote,
}

impl Glide {
    /// Creates a glide that begins at the pitch of an earlier note.
    #[must_use]
    pub const fn new(from: TunedPitch, previous: PreviousNote) -> Self {
        Self { from, previous }
    }

    /// Returns the pitch of the earlier note.
    #[must_use]
    pub const fn from(self) -> TunedPitch {
        self.from
    }

    /// Returns whether the earlier note still sounds.
    #[must_use]
    pub const fn previous(self) -> PreviousNote {
        self.previous
    }
}

/// The start of a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteStart {
    pitch: TunedPitch,
    glide: Option<Glide>,
    count: u32,
    id: NoteId,
    frame: Frame,
    number: NoteNumber,
    level: Level,
    pan: Balance,
    engine_value: Balance,
}

impl NoteStart {
    /// Creates the start of the note `id` at full level and in the middle,
    /// without a glide.
    ///
    /// All random values of the note depend on `count`.
    #[must_use]
    pub const fn new(
        frame: Frame,
        id: NoteId,
        number: NoteNumber,
        pitch: TunedPitch,
        count: u32,
    ) -> Self {
        Self {
            pitch,
            glide: None,
            count,
            id,
            frame,
            number,
            level: Level::FULL,
            pan: Balance::CENTRE,
            engine_value: Balance::CENTRE,
        }
    }

    /// Moves the start to another frame, for a caller that plays the note later.
    #[must_use]
    pub const fn with_frame(self, frame: Frame) -> Self {
        Self { frame, ..self }
    }

    /// Sets the level.
    #[must_use]
    pub const fn with_level(self, level: Level) -> Self {
        Self { level, ..self }
    }

    /// Sets the place between left and right, where -64 is left.
    #[must_use]
    pub const fn with_pan(self, pan: Balance) -> Self {
        Self { pan, ..self }
    }

    /// Sets the value whose meaning the instrument chooses.
    #[must_use]
    pub const fn with_engine_value(self, engine_value: Balance) -> Self {
        Self {
            engine_value,
            ..self
        }
    }

    pub(crate) const fn with_glide(self, glide: Option<Glide>) -> Self {
        Self { glide, ..self }
    }

    pub(crate) const fn with_id(self, id: NoteId) -> Self {
        Self { id, ..self }
    }

    /// Returns the frame.
    #[must_use]
    pub const fn frame(self) -> Frame {
        self.frame
    }

    /// Returns the identifier of the note.
    #[must_use]
    pub const fn id(self) -> NoteId {
        self.id
    }

    /// Returns the number of the note before tuning, which selects a drum hit or
    /// a slice of a break.
    #[must_use]
    pub const fn number(self) -> NoteNumber {
        self.number
    }

    /// Returns the pitch after tuning.
    #[must_use]
    pub const fn pitch(self) -> TunedPitch {
        self.pitch
    }

    /// Returns the number on which all random values of the note depend.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.count
    }

    /// Returns the level.
    #[must_use]
    pub const fn level(self) -> Level {
        self.level
    }

    /// Returns the place between left and right.
    #[must_use]
    pub const fn pan(self) -> Balance {
        self.pan
    }

    /// Returns the value whose meaning the instrument chooses.
    #[must_use]
    pub const fn engine_value(self) -> Balance {
        self.engine_value
    }

    /// Returns where the glide of the note begins, if it glides.
    #[must_use]
    pub const fn glide(self) -> Option<Glide> {
        self.glide
    }
}
