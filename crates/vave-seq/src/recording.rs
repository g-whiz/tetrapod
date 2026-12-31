use crate::{
    ClipId, ClipIndex, ClipSettings, LiveNote, Note, NoteLength, NoteSource, SongTime, TrackIndex,
    list::List,
    playing::{Playing, Step},
    reading::{micro_timing_pulses, nearest_micro_timing},
};

/// The largest number of notes that a recorder holds until the song takes them.
const RECORDED_NOTES: usize = 32;

const _: () = {
    assert!(size_of::<Recording>() == 48);
    assert!(size_of::<Recorder>() == 1_552);
};

/// Where live recording puts a note.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects can store the choice, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordQuantization {
    /// A note plays when it was played. The nearest step holds it, and its
    /// micro-timing holds the rest.
    Off,
    /// A note plays on the nearest step.
    Step,
}

/// How a [`Sequencer`](crate::Sequencer) records live notes.
///
/// # Examples
///
/// ```
/// use vave_seq::{RecordQuantization, RecordSettings};
///
/// let settings = RecordSettings::DEFAULT.with_metronome(true);
/// assert_eq!(settings.quantization(), RecordQuantization::Off);
/// assert!(settings.has_count_in() && settings.has_metronome());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordSettings {
    quantization: RecordQuantization,
    has_count_in: bool,
    has_metronome: bool,
}

impl RecordSettings {
    const SNAPS: u8 = 1;
    const COUNTS_IN: u8 = 1 << 1;
    const CLICKS: u8 = 1 << 2;

    /// Notes exactly as they were played, a count-in, and no metronome after it.
    pub const DEFAULT: Self = Self {
        quantization: RecordQuantization::Off,
        has_count_in: true,
        has_metronome: false,
    };

    /// Returns the settings with another place for the notes.
    #[must_use]
    pub const fn with_quantization(mut self, quantization: RecordQuantization) -> Self {
        self.quantization = quantization;
        self
    }

    /// Returns the settings with or without a bar of clicks before a song that starts
    /// from the stop.
    #[must_use]
    pub const fn with_count_in(mut self, has_count_in: bool) -> Self {
        self.has_count_in = has_count_in;
        self
    }

    /// Returns the settings with or without a click on each beat of the song during a
    /// take.
    #[must_use]
    pub const fn with_metronome(mut self, has_metronome: bool) -> Self {
        self.has_metronome = has_metronome;
        self
    }

    /// Returns where a take puts the notes.
    #[must_use]
    pub const fn quantization(self) -> RecordQuantization {
        self.quantization
    }

    /// Returns whether a take that starts the song begins with a bar of clicks.
    #[must_use]
    pub const fn has_count_in(self) -> bool {
        self.has_count_in
    }

    /// Returns whether each beat of the song has a click during a take.
    #[must_use]
    pub const fn has_metronome(self) -> bool {
        self.has_metronome
    }

    /// Returns the settings as bits, which projects store. Bit 0 stands for
    /// [`RecordQuantization::Step`], bit 1 for the count-in, and bit 2 for the metronome.
    #[must_use]
    pub const fn to_bits(self) -> u8 {
        let snaps = match self.quantization {
            RecordQuantization::Off => 0,
            RecordQuantization::Step => Self::SNAPS,
        };
        let counts_in = if self.has_count_in {
            Self::COUNTS_IN
        } else {
            0
        };
        let clicks = if self.has_metronome { Self::CLICKS } else { 0 };
        snaps | counts_in | clicks
    }

    /// Returns the settings of [`to_bits`](Self::to_bits), or `None` if a bit without a meaning
    /// is set.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !(Self::SNAPS | Self::COUNTS_IN | Self::CLICKS) != 0 {
            return None;
        }
        Some(Self {
            quantization: if bits & Self::SNAPS == 0 {
                RecordQuantization::Off
            } else {
                RecordQuantization::Step
            },
            has_count_in: bits & Self::COUNTS_IN != 0,
            has_metronome: bits & Self::CLICKS != 0,
        })
    }
}

/// What the live notes of a [`Sequencer`](crate::Sequencer) do to its clips.
#[expect(
    clippy::exhaustive_enums,
    reason = "a screen has to show each of them in another way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordStatus {
    /// They only sound.
    Off,
    /// They only sound until the track plays a clip.
    Waiting(TrackIndex),
    /// The clicks before the song play. The number is that of the beats until the
    /// song begins, from 4 to 1.
    ///
    /// The notes only sound, but one just before the beginning already goes into the
    /// clip that the track will play.
    CountIn(TrackIndex, u8),
    /// Those on the track go into the clip that it plays.
    Recording(TrackIndex),
}

/// A note that the song can take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Recorded {
    /// The number of the take to which the note belongs.
    pub(crate) take: u16,
    pub(crate) clip: ClipId,
    pub(crate) note: Note,
}

/// The place of a played note in a clip.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    step: Step,
    micro_timing: i8,
    /// The time at which the note plays.
    time: SongTime,
    /// The time from which the length counts.
    start: SongTime,
}

impl Place {
    /// Finds the place in a clip of something that happens at `now`, which is at most
    /// half a step before the clip.
    pub(crate) fn new(playing: &Playing, now: SongTime, quantization: RecordQuantization) -> Self {
        let step_length = playing.settings.step_length();
        let length = u32::from(step_length.pulses());
        let earliest = playing.origin.minus(length / 2);
        let passed = now.offset_in(earliest, length);
        let step = Step::at(
            now.minus(passed).plus(length / 2),
            playing.origin,
            playing.settings,
        );
        match quantization {
            RecordQuantization::Step => Self {
                step,
                micro_timing: 0,
                time: step.start,
                start: now,
            },
            RecordQuantization::Off => {
                let units = nearest_micro_timing(now.pulses_since(step.start), step_length);
                let time = step.start.moved(micro_timing_pulses(units, step_length));
                let (step, micro_timing) = i8::try_from(units).map_or_else(
                    |_| (step.next(playing.settings), i8::MIN),
                    |micro_timing| (step, micro_timing),
                );
                Self {
                    step,
                    micro_timing,
                    time,
                    start: time,
                }
            }
        }
    }
}

/// A note that the user has played into a clip, and that the song does not have yet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Recording {
    /// The clip, and the time at which it began.
    pub(crate) clip: ClipId,
    pub(crate) origin: SongTime,
    /// The time at which the note plays.
    pub(crate) time: SongTime,
    /// The time from which the length counts.
    start: SongTime,
    note: Note,
    settings: ClipSettings,
    /// The source that still holds the note.
    source: Option<NoteSource>,
    take: u16,
    /// Whether the clip could still play the note in the pass in which it was
    /// recorded.
    pub(crate) is_early: bool,
}

/// Turns live notes into notes of a clip.
///
/// A note waits here until the user releases it and until its place in the clip has
/// passed, so the clip first plays it in the next pass.
#[derive(Clone, Debug)]
pub(crate) struct Recorder {
    target: Option<TrackIndex>,
    settings: RecordSettings,
    /// The notes in the order in which they started.
    notes: List<Recording, RECORDED_NOTES>,
    /// The number of the take, which wraps around.
    take: u16,
    lost: u32,
    /// The number of notes that the user holds.
    held: u8,
}

impl Recorder {
    pub(crate) const fn new() -> Self {
        let settings = ClipSettings::DEFAULT;
        Self {
            target: None,
            settings: RecordSettings::DEFAULT,
            notes: List::new(Recording {
                clip: ClipId::new(TrackIndex::FIRST, ClipIndex::FIRST),
                origin: SongTime::START,
                time: SongTime::START,
                start: SongTime::START,
                note: Note::UNUSED,
                settings,
                source: None,
                take: 0,
                is_early: false,
            }),
            take: 0,
            lost: 0,
            held: 0,
        }
    }

    /// Begins a take, and ends the notes of the one before that the user holds.
    pub(crate) fn begin(&mut self, track: TrackIndex, now: SongTime) {
        self.release(now, |_, _| true);
        self.target = Some(track);
        self.take = self.take.wrapping_add(1);
    }

    pub(crate) const fn set_settings(&mut self, settings: RecordSettings) {
        self.settings = settings;
    }

    pub(crate) const fn settings(&self) -> RecordSettings {
        self.settings
    }

    /// Takes no more notes. Those that the user holds go on.
    pub(crate) const fn end(&mut self) {
        self.target = None;
    }

    /// Forgets the take with all notes that the song does not have yet.
    pub(crate) const fn clear(&mut self) {
        self.target = None;
        self.held = 0;
        self.notes.clear();
    }

    /// Returns whether the user holds a recorded note.
    pub(crate) const fn has_held_notes(&self) -> bool {
        self.held > 0
    }

    /// Returns whether the song does not have all recorded notes yet.
    pub(crate) fn has_notes(&self) -> bool {
        !self.notes.as_slice().is_empty()
    }

    pub(crate) const fn target(&self) -> Option<TrackIndex> {
        self.target
    }

    /// Returns how to place the notes of a track, or `None` if it does not record.
    pub(crate) fn quantization(&self, track: TrackIndex) -> Option<RecordQuantization> {
        (self.target == Some(track)).then_some(self.settings.quantization)
    }

    /// Returns how many notes have found no room.
    pub(crate) const fn lost(&self) -> u32 {
        self.lost
    }

    pub(crate) const fn count_lost(&mut self) {
        self.lost = self.lost.wrapping_add(1);
    }

    /// Takes a note that has started. Its length follows with the release.
    pub(crate) fn press(&mut self, note: LiveNote, clip: ClipId, playing: &Playing, place: Place) {
        if self.notes.is_full() {
            self.count_lost();
            return;
        }
        let length = NoteLength::nearest(1);
        self.held += 1;
        self.notes.push(Recording {
            clip,
            origin: playing.origin,
            time: place.time,
            start: place.start,
            note: Note::new(place.step.number, length, note.pitch())
                .with_level(note.level())
                .with_micro_timing(place.micro_timing),
            settings: playing.settings,
            source: Some(note.source()),
            take: self.take,
            is_early: true,
        });
    }

    /// Ends the held notes for which `ends` returns true.
    pub(crate) fn release(&mut self, now: SongTime, ends: impl Fn(TrackIndex, NoteSource) -> bool) {
        for recording in self.notes.as_mut_slice() {
            let track = recording.clip.track();
            if !recording.source.is_some_and(|source| ends(track, source)) {
                continue;
            }
            recording.source = None;
            self.held -= 1;
            let pulses = now.pulses_since(recording.start);
            let longest = i32::from(recording.settings.pulses());
            let length = NoteLength::nearest(pulses.min(longest));
            recording.note = recording.note.with_length(length);
        }
    }

    /// Ends all notes, and lets the clips play them at once.
    pub(crate) fn finish(&mut self, now: SongTime) {
        self.release(now, |_, _| true);
        for recording in self.notes.as_mut_slice() {
            recording.is_early = false;
        }
    }

    /// Forgets the notes that the clips could still play in the pass in which they were
    /// recorded.
    pub(crate) fn drop_early(&mut self) {
        let _last = self.drop_notes(|recording| recording.is_early);
    }

    /// Forgets the notes for which `is_dropped` returns true. Returns the number of the
    /// take and the clip of the last one, or `None` if there is none.
    pub(crate) fn drop_notes(
        &mut self,
        is_dropped: impl Fn(&Recording) -> bool,
    ) -> Option<(u16, ClipId)> {
        let mut last = None;
        let held = &mut self.held;
        self.notes.retain(|recording| {
            let is_kept = !is_dropped(recording);
            if !is_kept {
                last = Some((recording.take, recording.clip));
                *held -= u8::from(recording.source.is_some());
            }
            is_kept
        });
        last
    }

    /// Takes the first note that has ended and for which `is_ready` returns true. The
    /// notes of a take wait for all notes of the one before.
    pub(crate) fn take(&mut self, is_ready: impl Fn(&Recording) -> bool) -> Option<Recorded> {
        let notes = self.notes.as_slice();
        let take = notes.first()?.take;
        let mut notes = notes.iter().take_while(|note| note.take == take);
        let place = notes.position(|note| note.source.is_none() && is_ready(note))?;
        let Recording {
            take, clip, note, ..
        } = self.notes.remove(place)?;
        Some(Recorded { take, clip, note })
    }
}
