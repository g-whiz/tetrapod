//! The choice of a voice for each note, and the end of a replaced slice.
//!
//! An instrument passes the notes of a control tick to its [`Voices`] before it computes
//! the tick. It gets the voice for each note and, afterwards, the frames at which the
//! notes of a voice start and end. A [`Tail`] is a slice of a break that fades out after
//! another one has taken its voice.

mod tail;

use vave_dsp::{FadeOut, TICK_FRAMES};
use vave_mod::{VOICES, VoiceIndex};
use vave_seq::{Frame, NoteEnd, NoteId, NoteNumber, NoteStart};

pub use tail::Tail;

/// What the voice of a new note did before.
#[expect(
    clippy::exhaustive_enums,
    reason = "an instrument handles each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Previous {
    /// It was free.
    Nothing,
    /// It played a note, which gives way.
    Sounding,
    /// It would have started a note in the same tick. That note is lost.
    Unstarted,
}

/// What became of a new note.
#[expect(
    clippy::exhaustive_enums,
    reason = "an instrument handles each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// The note starts on a voice.
    Started {
        /// The voice.
        voice: VoiceIndex,
        /// What the voice did before.
        previous: Previous,
    },
    /// The note found no voice.
    Dropped,
    /// The note has the level 0, so it neither starts nor counts as lost.
    Silent,
}

impl Placement {
    /// Returns whether a note was lost, which is the new one or one that it replaced
    /// before it could start.
    #[must_use]
    pub const fn has_lost_note(self) -> bool {
        match self {
            Self::Started { previous, .. } => matches!(previous, Previous::Unstarted),
            Self::Dropped => true,
            Self::Silent => false,
        }
    }
}

/// The frames of the present control tick at which the notes of a voice change, counted
/// from the start of the tick.
///
/// They follow each other in the order of the functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteFrames {
    previous_end: Option<u16>,
    start: Option<u16>,
    end: Option<u16>,
}

impl NoteFrames {
    const NONE: Self = Self {
        previous_end: None,
        start: None,
        end: None,
    };

    /// Returns where the note ends that a new one takes over in this tick.
    #[must_use]
    pub const fn previous_end(self) -> Option<u16> {
        self.previous_end
    }

    /// Returns where the note of the voice starts, if it starts in this tick.
    #[must_use]
    pub const fn start(self) -> Option<u16> {
        self.start
    }

    /// Returns where the note of the voice ends, if it ends in this tick.
    #[must_use]
    pub const fn end(self) -> Option<u16> {
        self.end
    }
}

#[derive(Clone, Copy, Debug)]
struct Sounding {
    number: NoteNumber,
    /// The identifier until the end of the note, because another note can have it later.
    held: Option<NoteId>,
    /// The frames from the start of the note to that of the present tick.
    age: u16,
    frames: NoteFrames,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    sounding: Option<Sounding>,
    /// The number of voices on which a note has started since the last one of this voice.
    order: u8,
}

/// The voices of an instrument, and the rules by which a note gets one of them.
///
/// Each instrument uses one of the three functions that start a note. The caller tells
/// how loud a voice is now, which is the level of its envelope times all its gains, and for
/// a voice in its attack the level that the attack leads to.
///
/// # Examples
///
/// ```
/// use vave_engine::voices::{Placement, Previous, Voices};
/// use vave_mod::VoiceIndex;
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut voices = Voices::new();
/// let number = NoteNumber::new(3)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let hit = |frame, id| NoteStart::new(frame, NoteId::new(id), number, pitch, 0);
/// voices.start_hit(hit(Frame::new(5)?, 0), 4, |_| 1.0);
/// voices.finish_tick();
///
/// let voice = VoiceIndex::new(0)?;
/// let placement = voices.start_hit(hit(Frame::new(120)?, 1), 4, |_| 1.0);
/// assert_eq!(placement, Placement::Started { voice, previous: Previous::Sounding });
/// assert_eq!(voices.frames(voice).start(), Some(120 % vave_mod::TICK_FRAMES));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Voices([Voice; VOICES]);

impl Default for Voices {
    fn default() -> Self {
        Self::new()
    }
}

const _: () = assert!(
    FadeOut::FRAMES >= TICK_FRAMES as usize,
    "a slice starts at most once in a tick"
);

impl Voices {
    /// Creates voices that are all free.
    #[must_use]
    pub const fn new() -> Self {
        let mut voices = [Voice {
            sounding: None,
            order: 0,
        }; VOICES];
        let mut place = 0;
        while place < VOICES {
            #[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
            {
                voices[place].order = place as u8;
            }
            place += 1;
        }
        Self(voices)
    }

    /// Finds the voice for a slice of a break, which is always the first one.
    ///
    /// A sounding slice gives way, and the caller moves it into a [`Tail`]. The new slice
    /// is dropped if the sounding one started less than [`FadeOut::FRAMES`] frames before.
    /// A tail therefore always ends before the next one begins. The function is safe to
    /// call in the audio path.
    pub fn start_slice(&mut self, note: NoteStart) -> Placement {
        if is_silent(note) {
            return Placement::Silent;
        }
        let Some((voice, slice)) = self.all().next() else {
            return Placement::Dropped;
        };
        if let Some(sounding) = slice.sounding {
            let start = sounding.frames.start.unwrap_or(0);
            let age = sounding
                .age
                .saturating_add(offset(note.frame()))
                .saturating_sub(start);
            if usize::from(age) < FadeOut::FRAMES {
                return Placement::Dropped;
            }
        }
        self.start(voice, note, None)
    }

    /// Finds the voice for a drum hit, of which at most `limit` sound at once.
    ///
    /// A hit replaces the one with the same number if it sounds. Otherwise it gets the
    /// free voice with the lowest index, and if `limit` hits sound, it replaces the
    /// quietest of them. Of equally loud ones, the oldest gives way. The function is safe
    /// to call in the audio path.
    pub fn start_hit(
        &mut self,
        note: NoteStart,
        limit: u8,
        loudness: impl Fn(VoiceIndex) -> f32,
    ) -> Placement {
        if is_silent(note) {
            return Placement::Silent;
        }
        let same = self
            .sounding()
            .find(|(_, _, sounding)| sounding.number == note.number())
            .map(|(voice, ..)| voice);
        let voice = same
            .or_else(|| self.free(limit))
            .or_else(|| self.quietest(loudness, |_| true));
        voice.map_or(Placement::Dropped, |voice| self.start(voice, note, None))
    }

    /// Finds the voice for a note of a synthesizer, of which at most `limit` sound at once.
    ///
    /// The note gets the free voice with the lowest index. If `limit` voices sound, it
    /// takes over the quietest one whose note has ended, or else the one with the oldest
    /// note. A note that starts in this tick is not taken over. The function is safe to
    /// call in the audio path.
    pub fn start_note(
        &mut self,
        note: NoteStart,
        limit: u8,
        loudness: impl Fn(VoiceIndex) -> f32,
    ) -> Placement {
        if is_silent(note) {
            return Placement::Silent;
        }
        let has_started = |sounding: &Sounding| sounding.frames.start.is_none();
        let voice = self
            .free(limit)
            .or_else(|| {
                self.quietest(loudness, |sounding| {
                    has_started(sounding) && sounding.held.is_none()
                })
            })
            .or_else(|| self.quietest(|_| 0.0, has_started));
        let Some(voice) = voice else {
            return Placement::Dropped;
        };
        let previous_end = self.frames(voice).end;
        self.start(voice, note, previous_end)
    }

    /// Ends a note and returns its voice, which goes on sounding.
    ///
    /// The result is `None` when the note was dropped or replaced, or its voice has ended.
    /// The function is safe to call in the audio path.
    pub fn note_off(&mut self, end: NoteEnd) -> Option<VoiceIndex> {
        let (voice, ..) = self
            .sounding()
            .find(|(_, _, sounding)| sounding.held == Some(end.id()))?;
        let sounding = self.sounding_mut(voice)?;
        sounding.held = None;
        sounding.frames.end = Some(offset(end.frame()));
        Some(voice)
    }

    /// Frees a voice that has become silent.
    ///
    /// The function is safe to call in the audio path.
    pub fn end_voice(&mut self, voice: VoiceIndex) {
        if let Some(voice) = self.0.get_mut(usize::from(voice.number())) {
            voice.sounding = None;
        }
    }

    /// Goes on to the next control tick, after the instrument has computed this one.
    ///
    /// The function is safe to call in the audio path.
    pub fn finish_tick(&mut self) {
        for sounding in self
            .0
            .iter_mut()
            .filter_map(|voice| voice.sounding.as_mut())
        {
            let start = sounding.frames.start.unwrap_or(0);
            sounding.age = sounding.age.saturating_add(TICK_FRAMES - start);
            sounding.frames = NoteFrames::NONE;
        }
    }

    /// Returns the frames at which the notes of a voice change in this tick.
    #[must_use]
    pub fn frames(&self, voice: VoiceIndex) -> NoteFrames {
        self.get(voice)
            .map_or(NoteFrames::NONE, |sounding| sounding.frames)
    }

    /// Returns the number of the note that a voice plays, or `None` for a free voice.
    #[must_use]
    pub fn number(&self, voice: VoiceIndex) -> Option<NoteNumber> {
        self.get(voice).map(|sounding| sounding.number)
    }

    fn get(&self, voice: VoiceIndex) -> Option<&Sounding> {
        self.0.get(usize::from(voice.number()))?.sounding.as_ref()
    }

    fn sounding_mut(&mut self, voice: VoiceIndex) -> Option<&mut Sounding> {
        let voice = self.0.get_mut(usize::from(voice.number()))?;
        voice.sounding.as_mut()
    }

    fn all(&self) -> impl Iterator<Item = (VoiceIndex, &Voice)> {
        VoiceIndex::all().zip(&self.0)
    }

    fn sounding(&self) -> impl Iterator<Item = (VoiceIndex, u8, &Sounding)> {
        self.all()
            .filter_map(|(index, voice)| Some((index, voice.order, voice.sounding.as_ref()?)))
    }

    fn free(&self, limit: u8) -> Option<VoiceIndex> {
        if self.sounding().count() >= usize::from(limit) {
            return None;
        }
        let mut free = self.all().filter(|(_, voice)| voice.sounding.is_none());
        free.next().map(|(index, _)| index)
    }

    /// Returns the quietest of the voices that `may_give_way`, and the oldest of equal ones.
    fn quietest(
        &self,
        loudness: impl Fn(VoiceIndex) -> f32,
        may_give_way: impl Fn(&Sounding) -> bool,
    ) -> Option<VoiceIndex> {
        self.sounding()
            .filter(|(_, _, sounding)| may_give_way(sounding))
            .map(|(voice, order, _)| (voice, order, loudness(voice)))
            .min_by(|(_, first_order, first), (_, second_order, second)| {
                first.total_cmp(second).then(second_order.cmp(first_order))
            })
            .map(|(voice, ..)| voice)
    }

    fn start(
        &mut self,
        voice: VoiceIndex,
        note: NoteStart,
        previous_end: Option<u16>,
    ) -> Placement {
        let Some(chosen) = self.0.get_mut(usize::from(voice.number())) else {
            return Placement::Dropped;
        };
        let previous = match chosen.sounding {
            None => Previous::Nothing,
            Some(sounding) if sounding.frames.start.is_some() => Previous::Unstarted,
            Some(_) => Previous::Sounding,
        };
        chosen.sounding = Some(Sounding {
            number: note.number(),
            held: Some(note.id()),
            age: 0,
            frames: NoteFrames {
                previous_end,
                start: Some(offset(note.frame())),
                end: None,
            },
        });
        let order = core::mem::replace(&mut chosen.order, 0);
        for (index, other) in VoiceIndex::all().zip(&mut self.0) {
            if index != voice && other.order < order {
                other.order += 1;
            }
        }
        Placement::Started { voice, previous }
    }
}

fn is_silent(note: NoteStart) -> bool {
    note.level().number() == 0
}

/// Returns the place of a frame of a block in its control tick.
fn offset(frame: Frame) -> u16 {
    u16::from(frame.number()) % TICK_FRAMES
}
