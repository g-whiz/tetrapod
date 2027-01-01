//! Finds and changes the notes of a clip for the step editors.

use vave_engine::{KIT, SAMPLER, SYNTHESIZER};
use vave_mod::{Curve, NoteValue, Unit};
use vave_seq::{
    Balance, CLIP_STEPS, Chance, ClipId, ClipSettings, ClipStep, Condition, Edit, HistoryError,
    Level, NOTE_REPEATS, Note, NoteLength, NoteNumber, NoteNumbers, PassSet, Pitch, RepeatLevel,
    Repeats, StepCount, StepLength,
};

use crate::{Session, TrackKind, interface::moved};

/// The length of a step in the step editors.
const STEP: StepLength = StepLength::Sixteenth;
/// The length of a step in pulses.
pub(crate) const STEP_PULSES: u16 = STEP.pulses();
/// The number of steps that a step editor shows.
pub(crate) const PAGE_STEPS: u8 = 16;
/// The number of pages of a clip.
pub(crate) const PAGES: u8 = 4;

const _: () = assert!(PAGES as usize * PAGE_STEPS as usize == CLIP_STEPS);

/// The level of a note that a key enters.
const NEW_LEVEL: u8 = 100;

/// How far a detent moves a level, a balance, or the micro-timing, and how far a chance.
const DETENT: i16 = 4;
const CHANCE_DETENT: i16 = 5;
/// The furthest shift that a knob sets, which is a quarter of a step.
const FURTHEST_TIMING: i16 = 64;

/// The conditions that a knob steps through.
const CONDITIONS: [Condition; 5] = [
    Condition::Always,
    Condition::Fill,
    Condition::NotFill,
    Condition::FirstPass,
    Condition::NotFirstPass,
];

/// The bits of a note that plays in each of the passes of a [`PassSet`].
pub(crate) const ALL_PASSES: u8 = (1 << PassSet::PASSES) - 1;

/// What identifies a note: its clip, the step on which it starts, and its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NotePlace {
    pub(crate) clip: ClipId,
    pub(crate) step: ClipStep,
    pub(crate) number: NoteNumber,
}

/// Four values of a note, one for each of the knobs 1 to 4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ValuePage {
    /// Level, pan, engine value, and chance.
    #[default]
    Sound,
    /// Micro-timing, repeats, condition, and the course of the level of the repeats.
    Rhythm,
    /// Whether the note plays in each of 4 passes through the clip.
    Passes,
}

impl ValuePage {
    pub(crate) const ALL: [Self; 3] = [Self::Sound, Self::Rhythm, Self::Passes];

    /// Returns the page that lies this many pages further, or the last one in this direction.
    pub(crate) fn moved(self, pages: i8) -> Self {
        let page = moved(self as u8, pages, Self::ALL.len());
        Self::ALL.get(usize::from(page)).copied().unwrap_or(self)
    }
}

/// The part of a note that sounds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bar {
    pub(crate) note: Note,
    /// The first pulse after it.
    pub(crate) end: u16,
    pub(crate) is_held: bool,
}

/// The notes with one number on a page, so that a step editor goes through a clip once for
/// all rows that it draws together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lane {
    number: u8,
    first: u16,
    /// The last note that began on an earlier page, or the held one of these.
    before: Option<Note>,
    notes: [Option<Note>; PAGE_STEPS as usize],
    /// A bit for each step of the clip on which a held note begins.
    held: u64,
}

impl Lane {
    pub(crate) fn new(number: u8, page: u8) -> Self {
        Self {
            number,
            first: u16::from(page * PAGE_STEPS) * STEP_PULSES,
            before: None,
            notes: [None; PAGE_STEPS as usize],
            held: 0,
        }
    }

    pub(crate) const fn number(&self) -> u8 {
        self.number
    }

    /// Returns the first pulse of the page.
    pub(crate) const fn first(&self) -> u16 {
        self.first
    }

    /// Marks a note as held if it has the number of the lane.
    pub(crate) fn hold(&mut self, place: NotePlace) {
        if place.number.number() == self.number {
            self.held |= 1 << place.step.number();
        }
    }

    fn is_held(&self, note: Note) -> bool {
        self.held >> note.step().number() & 1 == 1
    }

    /// Takes a note if it has the number of the lane and does not begin after its page. The
    /// held notes come first.
    pub(crate) fn add(&mut self, note: Note) {
        if number(note).map(NoteNumber::number) != Some(self.number) {
            return;
        }
        if let Some(since) = start(note).checked_sub(self.first) {
            if let Some(place) = self.notes.get_mut(usize::from(since / STEP_PULSES)) {
                *place = Some(note);
            }
            return;
        }
        let is_later = |old| self.is_held(note) || start(old) < start(note) && !self.is_held(old);
        if self.before.is_none_or(is_later) {
            self.before = Some(note);
        }
    }

    /// Returns the notes that sound on the page, from the left to the right.
    ///
    /// The next note ends the one before it, as when the clip plays. Only a held note takes the
    /// place of those that it covers, because its release removes them.
    pub(crate) fn bars(&self) -> impl Iterator<Item = Bar> {
        let notes = self.before.iter().chain(self.notes.iter().flatten());
        let mut notes = notes.peekable();
        core::iter::from_fn(move || {
            let note = *notes.next()?;
            let (own, is_held) = (end(note), self.is_held(note));
            let end = if is_held {
                while notes.next_if(|next| start(**next) < own).is_some() {}
                own
            } else {
                notes.peek().map_or(own, |next| own.min(start(**next)))
            };
            Some(Bar { note, end, is_held })
        })
        .filter(|bar| bar.end > self.first)
    }
}

/// Returns the step with this number, or the last one.
pub(crate) fn step(number: u8) -> ClipStep {
    let fallback = || ClipStep::all().last();
    let step = ClipStep::new(number).ok().or_else(fallback);
    step.unwrap_or_else(first_step)
}

#[expect(
    clippy::expect_used,
    reason = "a clip has at least one step, so the first one exists"
)]
fn first_step() -> ClipStep {
    ClipStep::new(0).expect("every clip has a first step")
}

pub(crate) const fn start(note: Note) -> u16 {
    start_of(note.step())
}

/// Returns the pulse at which a step begins.
pub(crate) const fn start_of(step: ClipStep) -> u16 {
    step.number() as u16 * STEP_PULSES
}

/// Returns how many pulses after its step a note plays, or before it if the result is
/// negative.
pub(crate) fn shift(note: Note) -> i32 {
    note.shift(STEP)
}

/// Returns the first pulse after a note, which may lie after the end of the clip.
pub(crate) const fn end(note: Note) -> u16 {
    start(note).saturating_add(note.length().number())
}

/// Returns the number of steps in which a note sounds, of which the last one may
/// be a part.
pub(crate) const fn steps(note: Note) -> u16 {
    note.length().number().div_ceil(STEP_PULSES)
}

pub(crate) const fn number(note: Note) -> Option<NoteNumber> {
    match note.pitch() {
        Pitch::Note(number) => Some(number),
        Pitch::Degree(_) => None,
    }
}

/// The numbers of the notes that the small picture of a clip spans: all sounds of a drum kit
/// or a sampler, or those from the lowest to the highest note of a melody.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NumberRange {
    lowest: u8,
    highest: u8,
    /// Whether the highest number is at the top.
    is_melody: bool,
}

impl NumberRange {
    /// `numbers` finds the numbers of the notes, which only a melody needs.
    pub(crate) fn of(kind: TrackKind, numbers: impl FnOnce() -> NoteNumbers) -> Self {
        if let Some(highest) = kind.sounds().checked_sub(1) {
            return Self {
                lowest: 0,
                highest,
                is_melody: false,
            };
        }
        let range = numbers().range();
        let (lowest, highest) = range.map_or((0, 0), |(lowest, highest)| {
            (lowest.number(), highest.number())
        });
        Self {
            lowest,
            highest,
            is_melody: true,
        }
    }

    /// Returns the number of rows of the picture. A melody has at least `least`.
    pub(crate) fn rows(self, least: u8) -> u8 {
        let count = self.highest - self.lowest + 1;
        if self.is_melody {
            count.max(least)
        } else {
            count
        }
    }

    /// Returns the row of a number from the top, if the range lies in the middle of `rows`.
    pub(crate) fn row(self, number: NoteNumber, rows: u8) -> u8 {
        let number = number.number().max(self.lowest).min(self.highest);
        let row = if self.is_melody {
            self.highest - number
        } else {
            number - self.lowest
        };
        row + rows.saturating_sub(self.highest - self.lowest + 1) / 2
    }
}

/// Returns whether a note starts on a step or still sounds there.
pub(crate) const fn covers(note: Note, step: ClipStep) -> bool {
    let time = start_of(step);
    start(note) <= time && time < end(note)
}

/// Returns the note that starts at a place.
pub(crate) fn get(session: &Session, place: NotePlace) -> Option<Note> {
    session
        .clip(place.clip)
        .notes()
        .find(|note| note.step() == place.step && number(*note) == Some(place.number))
}

/// Returns the note with this number that sounds on a step. One that starts there
/// comes before one that began earlier.
pub(crate) fn sounding(session: &Session, place: NotePlace) -> Option<Note> {
    session
        .clip(place.clip)
        .note_at(place.step, Pitch::Note(place.number))
}

/// Adds a note that lasts for a step. If it begins after the end of the clip, the clip grows
/// by whole pages.
pub(crate) fn add(session: &mut Session, place: NotePlace) -> Result<(), HistoryError> {
    let Ok(length) = NoteLength::new(STEP_PULSES) else {
        return Ok(());
    };
    let level = Level::new(NEW_LEVEL).unwrap_or(Level::FULL);
    let note = Note::new(place.step, length, Pitch::Note(place.number)).with_level(level);
    let old = session.clip(place.clip).settings().steps().number();
    if place.step.number() < old {
        return put(session, place.clip, note);
    }
    set_steps(session, place.clip, steps_up_to(end(note)))?;
    let result = put(session, place.clip, note);
    if result.is_err() {
        return set_steps(session, place.clip, old).and(result);
    }
    result
}

/// Replaces the note at its place. The length of the clip stays, also if the note goes on
/// after its end.
pub(crate) fn put(session: &mut Session, clip: ClipId, note: Note) -> Result<(), HistoryError> {
    if session.clip(clip).notes().any(|old| old == note) {
        return Ok(());
    }
    session.change(&Edit::Note(clip, note))
}

/// Removes a note, and lets the clip end with the last page that the others need.
///
/// A clip that was longer than its notes needed keeps its length. A clip also keeps it if
/// the undo has no room for a shorter one.
pub(crate) fn remove(session: &mut Session, place: NotePlace) -> Result<(), HistoryError> {
    let clip = place.clip;
    let before = needed_steps(session, clip);
    session.change(&removal(place))?;
    let after = needed_steps(session, clip);
    if before == session.clip(clip).settings().steps().number() && after < before {
        return set_steps(session, clip, after).or(Ok(()));
    }
    Ok(())
}

const fn removal(place: NotePlace) -> Edit {
    Edit::RemoveNote(place.clip, place.step, Pitch::Note(place.number))
}

fn set_steps(session: &mut Session, clip: ClipId, steps: u8) -> Result<(), HistoryError> {
    let old = session.clip(clip).settings();
    let steps = StepCount::new(steps).unwrap_or(old.steps());
    let settings = ClipSettings::new(steps, old.step_length());
    session.change(&Edit::Settings(clip, settings))
}

/// Returns the number of steps up to the end of the last page that holds a part of a note, or
/// for drums the start of one, and at least one page.
fn needed_steps(session: &Session, clip: ClipId) -> u8 {
    let is_drums = Session::kind(clip.track()) == TrackKind::Drums;
    let end = |note| {
        if is_drums {
            start(note) + STEP_PULSES
        } else {
            end(note)
        }
    };
    let last = session.clip(clip).notes().map(end).max();
    steps_up_to(last.unwrap_or_default())
}

/// Returns the number of steps in the pages up to a time in pulses, and at least one page.
fn steps_up_to(end: u16) -> u8 {
    let last = end.saturating_sub(1);
    let pages = (last / (STEP_PULSES * u16::from(PAGE_STEPS)) + 1).min(PAGES.into());
    u8::try_from(pages).unwrap_or(PAGES) * PAGE_STEPS
}

/// Lets the note at a place last for more steps, or for fewer if `steps` is negative. It
/// keeps at least a step, and ends with the clip or at `next`, the next held note.
pub(crate) fn stretch(
    session: &mut Session,
    place: NotePlace,
    steps: i16,
    next: Option<ClipStep>,
) -> Result<(), HistoryError> {
    let Some(note) = get(session, place) else {
        return Ok(());
    };
    let old = note.length().number();
    let pulses = session.clip(place.clip).settings().pulses();
    let longest = pulses.saturating_sub(start(note)).max(old);
    let longest = next.map_or(longest, |next| longest.min(start_of(next) - start(note)));
    let difference = steps.saturating_mul(STEP_PULSES.cast_signed());
    let length = old.saturating_add_signed(difference);
    NoteLength::new(length.max(STEP_PULSES.min(old)).min(longest)).map_or(Ok(()), |length| {
        put(session, place.clip, note.with_length(length))
    })
}

/// Enters a note in the place of the rest of a longer one that covers its step.
pub(crate) fn cut_in(session: &mut Session, place: NotePlace) -> Result<(), HistoryError> {
    let pulses = session.clip(place.clip).settings().pulses();
    let covering = sounding(session, place);
    let cut = covering.and_then(|note| cut_before(note, place.step, pulses));
    add(session, place)?;
    let Some(note) = cut else {
        return Ok(());
    };
    let result = put(session, place.clip, note);
    if result.is_err() {
        return remove(session, place).and(result);
    }
    result
}

/// Returns the part of a note before a step, in a clip of this many pulses, in which the note
/// can go on over the end.
///
/// The repeats before the step keep their times if they divide the part evenly. Otherwise,
/// the note has the number of them that comes nearest to these times.
fn cut_before(note: Note, step: ClipStep, pulses: u16) -> Option<Note> {
    let since = start_of(step).checked_sub(start(note));
    let since = since.unwrap_or_else(|| (start_of(step) + pulses).saturating_sub(start(note)));
    let repeats = note.repeats();
    let whole = u32::from(note.length().number().min(pulses));
    let before = 2 * u32::from(since) * u32::from(repeats.count()) + whole;
    let count = before.checked_div(2 * whole)?.max(1);
    let count = u8::try_from(count).unwrap_or(1).min(repeats.count());
    let repeats = Repeats::new(count, repeats.level()).unwrap_or(repeats);
    let length = NoteLength::new(since).ok()?;
    Some(note.with_length(length).with_repeats(repeats))
}

/// Removes the notes of the same number that start while the note at a place sounds, except
/// those that a key holds. The length of the clip stays.
pub(crate) fn remove_covered(
    session: &mut Session,
    place: NotePlace,
    is_held: impl Fn(NotePlace) -> bool,
) -> Result<(), HistoryError> {
    let Some(note) = get(session, place) else {
        return Ok(());
    };
    for step in ClipStep::all().filter(|step| *step > place.step && covers(note, *step)) {
        let covered = NotePlace { step, ..place };
        if get(session, covered).is_some() && !is_held(covered) {
            session.change(&removal(covered))?;
        }
    }
    Ok(())
}

/// Returns how far a note on a kind of track moves its pitch to each side, in semitones, or
/// `None` if the engine value of the note moves something else.
pub(crate) fn furthest_pitch(kind: TrackKind) -> Option<i16> {
    let module = match kind {
        TrackKind::Drums => &KIT,
        TrackKind::Sampler => &SAMPLER,
        TrackKind::Synthesizer => &SYNTHESIZER,
    };
    let mut parameters = module.parameters().iter();
    let moved = parameters.find(|parameter| parameter.note_value() == Some(NoteValue::Engine))?;
    match (moved.unit(), moved.curve()) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a pitch has a range of a few octaves"
        )]
        (Unit::Semitones, Curve::Linear { max, .. }) => Some(max as i16),
        _ => None,
    }
}

/// Returns the passes of each 4 in which a note plays, or `None` if it has a condition that they
/// cannot stand for.
pub(crate) fn passes(note: Note) -> Option<PassSet> {
    let bits = match note.condition() {
        Condition::Always => ALL_PASSES,
        Condition::Passes(passes) => return Some(passes),
        Condition::Cycle(cycle) => match cycle.passes() {
            2 => 0b0101 << (cycle.pass() - 1),
            4 => 1 << (cycle.pass() - 1),
            _ => return None,
        },
        Condition::FirstPass | Condition::NotFirstPass | Condition::Fill | Condition::NotFill => {
            return None;
        }
    };
    PassSet::new(bits).ok()
}

/// Switches a pass of a note on or off. A condition that the passes cannot stand for counts as
/// all of them, and goes when one is switched off.
fn with_pass(note: Note, pass: u8, is_on: bool) -> Note {
    let old = passes(note).map_or(ALL_PASSES, PassSet::bits);
    let bits = if is_on {
        old | 1 << pass
    } else {
        old & !(1 << pass)
    };
    if bits == old {
        return note;
    }
    let passes = PassSet::new(bits).ok();
    let passes = passes.filter(|passes| passes.bits() != ALL_PASSES);
    note.with_condition(passes.map_or(Condition::Always, Condition::Passes))
}

/// Returns a note on a kind of track after a turn of the knob with this number, counted from 0.
pub(crate) fn turned(
    note: Note,
    (kind, page): (TrackKind, ValuePage),
    knob: u8,
    detents: i8,
) -> Note {
    let detents = i16::from(detents);
    match (page, knob) {
        (ValuePage::Sound, 0) => {
            let level = i16::from(note.level().number()) + DETENT * detents;
            let highest = i16::from(Level::FULL.number());
            let level = u8::try_from(level.clamp(DETENT, highest)).map(Level::new);
            level.map_or(note, |level| note.with_level(level.unwrap_or(note.level())))
        }
        (ValuePage::Sound, 1) => note.with_pan(balance(note.pan(), detents)),
        (ValuePage::Sound, 2) => {
            let old = note.engine_value();
            let Some(furthest) = furthest_pitch(kind) else {
                return note.with_engine_value(balance(old, detents));
            };
            let pitch = (i16::from(old.number()) + detents).clamp(-furthest, furthest);
            let pitch = i8::try_from(pitch).map(Balance::new);
            pitch.map_or(note, |pitch| note.with_engine_value(pitch.unwrap_or(old)))
        }
        (ValuePage::Sound, _) => {
            let chance = i16::from(note.chance().number()) + CHANCE_DETENT * detents;
            let chance = chance - chance.rem_euclid(CHANCE_DETENT);
            let (lowest, highest) = (Chance::MIN.number().into(), Chance::MAX.number().into());
            let chance = u8::try_from(chance.clamp(lowest, highest));
            let chance = chance.map(Chance::new);
            chance.map_or(note, |chance| {
                note.with_chance(chance.unwrap_or(note.chance()))
            })
        }
        (ValuePage::Rhythm, 0) => {
            let timing = i16::from(note.micro_timing()) + DETENT * detents;
            let timing = timing.clamp(-FURTHEST_TIMING, FURTHEST_TIMING);
            note.with_micro_timing(i8::try_from(timing).unwrap_or_default())
        }
        (ValuePage::Rhythm, 1) => {
            let repeats = note.repeats();
            let most = i16::try_from(NOTE_REPEATS).unwrap_or(1);
            let count = (i16::from(repeats.count()) + detents).clamp(1, most);
            let count = u8::try_from(count).unwrap_or(1);
            note.with_repeats(Repeats::new(count, repeats.level()).unwrap_or(repeats))
        }
        (ValuePage::Rhythm, 2) => {
            let conditions = (1..).zip(CONDITIONS);
            let present = conditions
                .clone()
                .find(|(_, condition)| *condition == note.condition());
            let place = present.map_or(1, |(place, _)| place) + detents;
            let last = (1..).zip(CONDITIONS).last().map_or(1, |(place, _)| place);
            let place = place.clamp(1, last);
            let next = conditions.clone().find(|(number, _)| *number == place);
            next.map_or(note, |(_, condition)| note.with_condition(condition))
        }
        (ValuePage::Rhythm, _) => {
            let repeats = note.repeats();
            let place = match repeats.level() {
                RepeatLevel::Falls => -1,
                RepeatLevel::Stays => 0,
                RepeatLevel::Rises => 1,
            };
            let level = match (place + detents).signum() {
                ..=-1 => RepeatLevel::Falls,
                0 => RepeatLevel::Stays,
                1.. => RepeatLevel::Rises,
            };
            note.with_repeats(Repeats::new(repeats.count(), level).unwrap_or(repeats))
        }
        (ValuePage::Passes, pass) => with_pass(note, pass, detents > 0),
    }
}

fn balance(value: Balance, detents: i16) -> Balance {
    let (lowest, highest) = (Balance::MIN.number().into(), Balance::MAX.number().into());
    let moved = (i16::from(value.number()) + DETENT * detents).clamp(lowest, highest);
    let moved = i8::try_from(moved).map(Balance::new);
    moved.map_or(value, |moved| moved.unwrap_or(value))
}
