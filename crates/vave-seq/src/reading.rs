use crate::{
    ClipSettings, ClipStep, ClipView, Note, Pitch, STEP_NOTES, SongTime, StepLength,
    bits::Bits,
    list::List,
    playing::{Playing, Step},
};

const _: () = assert!(size_of::<Reader>() == 172);

/// The largest number of pulses by which a note can come before its step, so that no
/// early note of a new clip has passed whatever length its steps get.
const EARLIEST: u32 = StepLength::Quarter.pulses() as u32 / 2;

/// Reads the notes of a clip that plays, each at its own time.
///
/// The notes of a step lie less than a step apart around it, from half a step
/// before it on. The reader therefore holds the notes of one step at a time, and
/// goes on to the next step in the middle between the two.
#[derive(Clone, Debug)]
pub(crate) struct Reader {
    step: Step,
    /// The notes of the step that had not played when the reader read it, in the order
    /// in which they start.
    notes: List<Note, STEP_NOTES>,
    /// The number of `notes`, from the first one on, that have played since.
    played: u8,
    /// The pitches of all notes of the step that have played, also before a change.
    /// Edits can let any number of pitches play on it one after the other.
    heard: Bits,
    /// The time of the next note or else of the next step to read.
    due: SongTime,
    /// The first time that had not passed at the last change.
    first: SongTime,
    settings: ClipSettings,
    /// The number of changes of the song at which `notes` were read.
    changes: u32,
    /// The same for the edits that brought notes of the clip to other steps.
    moves: u8,
}

impl Reader {
    /// A reader for a track without a clip.
    pub(crate) const IDLE: Self = Self {
        step: Step::first(SongTime::START),
        notes: List::new(Note::UNUSED),
        played: 0,
        heard: Bits::NONE,
        due: SongTime::START,
        first: SongTime::START,
        settings: ClipSettings::DEFAULT,
        changes: 0,
        moves: 0,
    };

    /// Begins with the first step of a clip that starts now, whose early notes are
    /// all due at once.
    pub(crate) fn start(&mut self, playing: &Playing, clip: ClipView<'_>) {
        self.settings = playing.settings;
        self.step = Step::first(playing.origin);
        self.first = playing.origin.minus(EARLIEST);
        self.heard = Bits::NONE;
        self.read(clip, &List::new(0));
    }

    /// Takes over what has changed in the clip.
    ///
    /// `now` is the next pulse to play. As long as the step that plays stays the same, a
    /// note on it that has played does not play again, and one that has not plays late if
    /// its new time has passed. A new note plays only if its time has not passed. New
    /// ones are also those that a swing or an undo has brought from another step, and all
    /// notes after a change of the step length, or if the clip has another step at this
    /// time because its number of steps has changed.
    pub(crate) fn update(&mut self, playing: &Playing, clip: ClipView<'_>, now: SongTime) {
        let settings = playing.settings;
        if (settings, clip.changes()) == (self.settings, self.changes) {
            return;
        }
        self.first = now;
        let is_new_grid = settings.step_length() != self.settings.step_length();
        self.settings = settings;
        let mut start = self.step.start;
        if is_new_grid {
            let step_length = settings.step_length().pulses().into();
            let earliest = self.first.minus(self.half_step()).plus(1);
            let earliest = earliest.later(playing.origin);
            start = earliest.next_multiple(playing.origin, step_length);
        }
        let step = Step::at(start, playing.origin, settings);
        let mut waiting = List::new(0);
        if is_new_grid || step.number != self.step.number {
            self.heard = Bits::NONE;
        } else {
            let arrivals = clip.arrivals(step.number, self.moves);
            self.heard.remove_all(&arrivals);
            let rest = self.notes.as_slice().iter().skip(self.played.into());
            let rest = rest.map(|note| note.pitch().to_byte());
            rest.filter(|pitch| !arrivals.contains(*pitch))
                .for_each(|pitch| waiting.push(pitch));
        }
        self.step = step;
        self.read(clip, &waiting);
    }

    /// Forgets a note of the step, so that another one with its pitch counts as a new
    /// one at the next [`update`](Self::update), also if the two are equal.
    pub(crate) fn forget(&mut self, step: ClipStep, pitch: Pitch) {
        if step != self.step.number {
            return;
        }
        self.heard.remove(pitch.to_byte());
        self.changes = self.changes.wrapping_sub(1);
        let mut rest = self.notes.as_slice().iter().skip(self.played.into());
        if let Some(place) = rest.position(|note| note.pitch() == pitch) {
            self.notes.remove(usize::from(self.played) + place);
        }
    }

    /// Returns the step of the notes that are due at `now`, or `None` when no note
    /// is.
    ///
    /// `launch` is the time at which another clip replaces this one. The notes of
    /// a step that lies there or later wait. The function reads at most one step.
    pub(crate) fn due_step(
        &mut self,
        clip: ClipView<'_>,
        now: SongTime,
        launch: Option<SongTime>,
    ) -> Option<Step> {
        if !self.is_due(now) {
            return None;
        }
        if self.next().is_none() {
            self.step = self.step.next(self.settings);
            self.heard = Bits::NONE;
            self.read(clip, &List::new(0));
        }
        let is_replaced = launch.is_some_and(|launch| self.step.start.pulses_since(launch) >= 0);
        (self.next().is_some() && self.is_due(now) && !is_replaced).then_some(self.step)
    }

    /// Takes the next note if it is due at `now`, with the pulses for which it sounds.
    pub(crate) fn take(&mut self, now: SongTime) -> Option<(Note, u16)> {
        let note = *self.next().filter(|_| self.is_due(now))?;
        self.played += 1;
        self.heard.insert(note.pitch().to_byte());
        self.set_due();
        Some((note, note.length().number().min(self.settings.pulses())))
    }

    /// Returns the time of the step whose notes wait.
    pub(crate) const fn step_time(&self) -> SongTime {
        self.step.start
    }

    /// Returns whether the next note, or else the next step to read, is due at `now`.
    #[inline]
    pub(crate) const fn is_due(&self, now: SongTime) -> bool {
        now.pulses_since(self.due) >= 0
    }

    fn next(&self) -> Option<&Note> {
        self.notes.as_slice().get(usize::from(self.played))
    }

    fn half_step(&self) -> u32 {
        u32::from(self.settings.step_length().pulses()) / 2
    }

    /// Finds the time of the next note or else of the next step to read.
    fn set_due(&mut self) {
        let shift = self
            .next()
            .map(|note| shift(note, self.settings.step_length()));
        let shift = shift.unwrap_or_else(|| self.half_step().cast_signed());
        self.due = self.step.start.moved(shift);
    }

    /// Reads the notes of the step that have not played and whose time has not passed,
    /// and those with a pitch in `waiting`, whatever their time is.
    fn read(&mut self, clip: ClipView<'_>, waiting: &List<u8, STEP_NOTES>) {
        self.changes = clip.changes();
        self.moves = clip.moves();
        self.notes.clear();
        self.played = 0;
        let earliest = self.first.pulses_since(self.step.start);
        let step = self.step.number;
        for notes in clip.note_groups() {
            for note in notes.iter().filter(|note| note.step() == step) {
                let pitch = note.pitch().to_byte();
                if waiting.as_slice().contains(&pitch) {
                    self.insert(*note, i32::MIN);
                } else if !self.heard.contains(pitch) {
                    self.insert(*note, earliest);
                }
            }
        }
        self.set_due();
    }

    /// Adds a note in its order, unless it lies earlier than `earliest` pulses after
    /// the step.
    fn insert(&mut self, note: Note, earliest: i32) {
        let step_length = self.settings.step_length();
        let new = order(&note, step_length);
        if new.0 < earliest {
            return;
        }
        let notes = self.notes.as_slice();
        let is_before = |other: &Note| order(other, step_length) < new;
        if notes.last().is_none_or(is_before) {
            self.notes.push(note);
        } else {
            let place = notes.partition_point(is_before);
            self.notes.insert(place, note);
        }
    }
}

/// Returns the pulses in `units` of 1/256 of a step, rounded down.
pub(crate) fn micro_timing_pulses(units: i32, step_length: StepLength) -> i32 {
    (units * i32::from(step_length.pulses())) >> 8
}

/// Returns the micro-timing that moves a note the nearest to `pulses` from its step.
///
/// For up to half a step, the result is at most 128, which is the first one of the next
/// step.
pub(crate) fn nearest_micro_timing(pulses: i32, step_length: StepLength) -> i32 {
    let length = i32::from(step_length.pulses());
    let below = (pulses * 256)
        .checked_div_euclid(length)
        .unwrap_or_default();
    let distance = |units: i32| (micro_timing_pulses(units, step_length) - pulses).abs();
    if distance(below + 1) < distance(below) {
        below + 1
    } else {
        below
    }
}

/// Returns the pulses from the step of a note to the note.
fn shift(note: &Note, step_length: StepLength) -> i32 {
    micro_timing_pulses(note.micro_timing().into(), step_length)
}

/// Returns the key by which the notes of a step are sorted, which decides their
/// order in a frame.
fn order(note: &Note, step_length: StepLength) -> (i32, u8) {
    (shift(note, step_length), note.pitch().to_byte())
}
