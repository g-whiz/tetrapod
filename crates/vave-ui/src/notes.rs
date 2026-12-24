//! Finds and changes the notes of a clip for the step editors.

use vave_seq::{
    Balance, Chance, ClipId, ClipSettings, ClipStep, Condition, Edit, EditError, FineOffset, Level,
    Note, NoteLength, NoteNumber, PassCycle, Pitch, Repeats, StepCount,
};

use crate::Session;

/// The length of a step, which is a sixteenth note, in pulses.
pub(crate) const STEP_PULSES: u16 = 240;
/// The number of steps that a step editor shows.
pub(crate) const PAGE_STEPS: u8 = 16;
/// The number of pages of a clip.
pub(crate) const PAGES: u8 = 4;

/// The level of a note that a key enters.
const NEW_LEVEL: u8 = 100;

/// The conditions that a knob steps through.
const CONDITIONS: [Condition; 9] = [
    Condition::Always,
    Condition::Fill,
    Condition::NotFill,
    Condition::FirstPass,
    Condition::NotFirstPass,
    cycle(1, 2),
    cycle(2, 2),
    cycle(1, 4),
    cycle(4, 4),
];

const fn cycle(pass: u8, passes: u8) -> Condition {
    match PassCycle::new(pass, passes) {
        Ok(cycle) => Condition::Cycle(cycle),
        Err(_) => Condition::Always,
    }
}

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
    /// Micro-timing, repeats, condition, and fine offset.
    Rhythm,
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
    note.step().number() as u16 * STEP_PULSES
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

/// Returns whether a note starts on a step or still sounds there.
pub(crate) const fn covers(note: Note, step: ClipStep) -> bool {
    let time = step.number() as u16 * STEP_PULSES;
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
        .notes()
        .filter(|note| number(*note) == Some(place.number) && covers(*note, place.step))
        .max_by_key(|note| note.step())
}

/// Adds a note that lasts for a step.
pub(crate) fn add(session: &mut Session, place: NotePlace) -> Result<(), EditError> {
    let Ok(length) = NoteLength::new(STEP_PULSES) else {
        return Ok(());
    };
    let note = Note::new(place.step, length, Pitch::Note(place.number));
    let level = Level::new(NEW_LEVEL).unwrap_or(Level::FULL);
    put(session, place.clip, note.with_level(level))
}

/// Adds a note, or replaces the one at its place.
pub(crate) fn put(session: &mut Session, clip: ClipId, note: Note) -> Result<(), EditError> {
    session.edit(&Edit::Note(clip, note))?;
    fit(session, clip)
}

pub(crate) fn remove(session: &mut Session, place: NotePlace) -> Result<(), EditError> {
    session.edit(&Edit::RemoveNote(
        place.clip,
        place.step,
        Pitch::Note(place.number),
    ))?;
    fit(session, place.clip)
}

/// Makes a clip as many pages long as its notes need, and at least one.
fn fit(session: &mut Session, clip: ClipId) -> Result<(), EditError> {
    let view = session.clip(clip);
    let last = view.notes().map(end).max().unwrap_or(1).saturating_sub(1);
    let pages = (last / (STEP_PULSES * u16::from(PAGE_STEPS)) + 1).min(PAGES.into());
    let steps = u8::try_from(pages).unwrap_or(PAGES) * PAGE_STEPS;
    let old = view.settings();
    if let Ok(steps) = StepCount::new(steps)
        && steps != old.steps()
    {
        let settings = ClipSettings::new(steps, old.step_length(), old.swing());
        session.edit(&Edit::Settings(clip, settings))?;
    }
    Ok(())
}

/// Lets the note at a place last for more steps, or for fewer if `steps` is
/// negative. It keeps at least a step, and ends with the last page.
pub(crate) fn stretch(
    session: &mut Session,
    place: NotePlace,
    steps: i16,
) -> Result<(), EditError> {
    let Some(note) = get(session, place) else {
        return Ok(());
    };
    let shortest = STEP_PULSES.min(note.length().number());
    let longest = STEP_PULSES * u16::from(PAGES * PAGE_STEPS) - start(note);
    let difference = steps.saturating_mul(STEP_PULSES.cast_signed());
    let length = note.length().number().saturating_add_signed(difference);
    NoteLength::new(length.clamp(shortest, longest)).map_or(Ok(()), |length| {
        put(session, place.clip, with_length(note, length))
    })
}

/// Removes the notes of the same number that start while the note at a place
/// sounds.
pub(crate) fn remove_covered(session: &mut Session, place: NotePlace) -> Result<(), EditError> {
    let Some(note) = get(session, place) else {
        return Ok(());
    };
    for step in ClipStep::all().filter(|step| *step > place.step && covers(note, *step)) {
        let covered = NotePlace { step, ..place };
        if get(session, covered).is_some() {
            remove(session, covered)?;
        }
    }
    Ok(())
}

/// Divides the note at a place at a later step, so that one part ends there and
/// the other begins. Both keep all other values.
///
/// A refusal of the second note leaves the first one whole.
pub(crate) fn split(
    session: &mut Session,
    place: NotePlace,
    at: ClipStep,
) -> Result<(), EditError> {
    let Some(note) = get(session, place).filter(|note| at > place.step && covers(*note, at)) else {
        return Ok(());
    };
    let time = u16::from(at.number()) * STEP_PULSES;
    let lengths = (
        NoteLength::new(time - start(note)),
        NoteLength::new(end(note) - time),
    );
    let (Ok(first), Ok(second)) = lengths else {
        return Ok(());
    };
    put(session, place.clip, moved(note, at, second))?;
    put(session, place.clip, with_length(note, first))
}

fn with_length(note: Note, length: NoteLength) -> Note {
    moved(note, note.step(), length)
}

fn moved(note: Note, step: ClipStep, length: NoteLength) -> Note {
    Note::new(step, length, note.pitch())
        .with_fine_offset(note.fine_offset())
        .with_micro_timing(note.micro_timing())
        .with_level(note.level())
        .with_pan(note.pan())
        .with_engine_value(note.engine_value())
        .with_chance(note.chance())
        .with_condition(note.condition())
        .with_repeats(note.repeats())
}

/// Returns a note after a turn of the knob with this number, counted from 0.
pub(crate) fn turned(note: Note, page: ValuePage, knob: u8, detents: i8) -> Note {
    let detents = i16::from(detents);
    match (page, knob) {
        (ValuePage::Sound, 0) => {
            let level = i16::from(note.level().number()) + 4 * detents;
            let level = u8::try_from(level.clamp(4, 128)).map(Level::new);
            level.map_or(note, |level| note.with_level(level.unwrap_or(note.level())))
        }
        (ValuePage::Sound, 1) => note.with_pan(balance(note.pan(), detents)),
        (ValuePage::Sound, 2) => note.with_engine_value(balance(note.engine_value(), detents)),
        (ValuePage::Sound, _) => {
            let chance = i16::from(note.chance().number()) + 5 * detents;
            let chance = u8::try_from((chance - chance.rem_euclid(5)).clamp(1, 100));
            let chance = chance.map(Chance::new);
            chance.map_or(note, |chance| {
                note.with_chance(chance.unwrap_or(note.chance()))
            })
        }
        (ValuePage::Rhythm, 0) => {
            let timing = (i16::from(note.micro_timing()) + 4 * detents).clamp(-64, 64);
            note.with_micro_timing(i8::try_from(timing).unwrap_or_default())
        }
        (ValuePage::Rhythm, 1) => {
            let repeats = note.repeats();
            let count = (i16::from(repeats.count()) + detents).clamp(1, 8);
            let count = u8::try_from(count).unwrap_or(1);
            note.with_repeats(Repeats::new(count, repeats.level()).unwrap_or(repeats))
        }
        (ValuePage::Rhythm, 2) => {
            let conditions = (0..).zip(CONDITIONS);
            let present = conditions
                .clone()
                .find(|(_, condition)| *condition == note.condition());
            let place = present.map_or(0, |(place, _)| place) + detents;
            let last = (0..).zip(CONDITIONS).last().map_or(0, |(place, _)| place);
            let place = place.clamp(0, last);
            let next = conditions.clone().find(|(number, _)| *number == place);
            next.map_or(note, |(_, condition)| note.with_condition(condition))
        }
        (ValuePage::Rhythm, _) => {
            let offset = (i16::from(note.fine_offset().number()) + 5 * detents).clamp(-100, 100);
            let offset = i8::try_from(offset).map(FineOffset::new);
            offset.map_or(note, |offset| {
                note.with_fine_offset(offset.unwrap_or(note.fine_offset()))
            })
        }
    }
}

fn balance(value: Balance, detents: i16) -> Balance {
    let moved = (i16::from(value.number()) + 4 * detents).clamp(-64, 64);
    let moved = i8::try_from(moved).map(Balance::new);
    moved.map_or(value, |moved| moved.unwrap_or(value))
}
