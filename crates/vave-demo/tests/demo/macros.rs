//! The macros and the key tracking, from the controls of the screens to the sound and to the stored
//! project.

use core::num::NonZeroU32;

use vave_demo::Frame;
use vave_mod::{
    ConnectionIndex, Modulator, ModulatorKind, Norm, Patch, PatchChange, Place, SlotIndex, Source,
    StepIndex,
};
use vave_project::{CATALOGUE, PLACE_BYTES, Project, ProjectSlot, StoredCopy, write_copy};
use vave_seq::{ClipIndex, Command, Launch, TrackIndex};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Session, Time, fill_with_demo};

use crate::{KNOBS, SECOND, assign, open_track, peak, press, sound, tap};

type Send<'a> = &'a mut dyn FnMut(Event);
type Way = (&'static str, i8, fn(Send<'_>));

/// The ways from the first screen of a track to a value of knob 2 that a macro can move.
const WAYS: [Way; 5] = [
    ("a value of the synthesizer", 2, |send| {
        tap(send, Button::Edit);
        tap(send, Button::OctaveUp);
    }),
    ("a value of a hit", 0, |send| tap(send, Button::Edit)),
    ("the level of the chops", 1, |send| {
        tap(send, Button::OctaveUp);
    }),
    ("a value of an effect", 2, |send| {
        tap(send, Button::Fx);
        send(Event::Turn(Knob::Algorithm, 1));
        tap(send, Button::Edit);
        send(Event::Turn(Knob::Two, -30));
    }),
    ("the level of a channel", 1, |send| {
        tap(send, Button::Home);
        press(send, Key::black(1).unwrap());
    }),
];

/// Turns a macro of a track that is armed on the overview.
fn turn_macro(send: Send<'_>, track: i8, knob: Knob, detents: i8) {
    for _ in 0..4 {
        tap(send, Button::Home);
    }
    send(Event::Turn(Knob::Select, -3));
    send(Event::Turn(Knob::Select, track));
    tap(send, Button::Rec);
    send(Event::Turn(knob, detents));
}

/// Plays the first clip of a track of the demo song for half a second after `change`, which starts
/// on the first screen of the track.
fn play(track: i8, change: impl FnOnce(Send<'_>)) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut interface = Interface::new();
    open_track(&mut interface, &mut session, track);
    change(&mut |event| interface.handle(event, &mut session, Time::from_millis(0)));
    let track = TrackIndex::new(track.unsigned_abs()).unwrap();
    let launch = Launch::Start(ClipIndex::new(0).unwrap());
    session.command(Command::Launch(track, launch));
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; SECOND / 2];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

#[test]
fn a_macro_moves_each_kind_of_value_as_far_as_its_knob_is_turned() {
    for (name, track, way) in WAYS {
        let with = |amount: i8, value: i8| {
            play(track, |send| {
                way(send);
                let first_macro = (Knob::Algorithm, 4);
                assign(send, &[first_macro, (Knob::Two, amount)]);
                turn_macro(send, track, Knob::One, value);
            })
        };
        let plain = play(track, way);
        assert!(peak(&plain) > 1 << 12, "{name}");
        assert!(with(-30, 0) == plain, "{name}: a macro at 0 moves nothing");
        assert!(with(0, 100) == plain, "{name}: nothing is assigned");
        let [half, whole] = [with(-30, 50), with(-30, 100)];
        assert!(half != plain && whole != half, "{name}");
        assert!(whole == with(-30, 127), "{name}: it stops at 100%");
    }
}

/// Plays white keys of the pads together, each for half a second, after `change`.
fn play_chord(keys: &[u8], change: impl FnOnce(Send<'_>)) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    open_track(&mut interface, &mut session, 3);
    let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
    change(&mut send);
    let mut start = vec![[0; 2]; 1_024];
    sound.render(&mut session, &mut start);
    let mut frames = Vec::new();
    for key in keys {
        let key = Control::Key(Key::white(*key).unwrap());
        interface.handle(Event::Press(key), &mut session, Time::from_millis(0));
    }
    frames.resize(SECOND / 2, [0; 2]);
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

fn energy(frames: impl Iterator<Item = i32>) -> f64 {
    frames.map(|sample| f64::from(sample).powi(2)).sum()
}

/// The voices of a synthesizer are added up, so a chord sounds like its notes one by one if each of
/// them keeps its own value.
#[test]
fn two_notes_at_the_same_time_keep_their_own_key_tracking() {
    let track_keys = |send: Send<'_>| assign(send, &[(Knob::Algorithm, 8), (Knob::Three, 100)]);
    let [low, high] = [0, 15];
    let [first, second, chord] =
        [&[low][..], &[high], &[low, high]].map(|keys| play_chord(keys, track_keys));
    let sum = first.as_flattened().iter().zip(second.as_flattened());
    let sum: Vec<i32> = sum.map(|(first, second)| first + second).collect();
    let far_from_sum = |frames: &[Frame]| {
        let differences = frames.as_flattened().iter().zip(&sum);
        energy(differences.map(|(sample, sum)| sample - sum)) / energy(sum.iter().copied())
    };
    let error = far_from_sum(&chord);
    assert!(error < 1e-4, "the notes change each other by {error}");
    let without = far_from_sum(&play_chord(&[low, high], |_| {}));
    assert!(without > 1e-2, "the key tracking changes only {without}");
}

/// Puts everything that a patch holds, apart from its seed, into the same track of a project.
fn store_patch(project: &mut Project, track: TrackIndex, patch: &Patch) {
    let mut change = |change| project.change_patch(track, &change).unwrap();
    let inserts = vave_mod::InsertIndex::all().map(Place::Insert);
    let places = [Place::Channel, Place::Instrument]
        .into_iter()
        .chain(inserts);
    let places: Vec<_> = places.collect();
    for place in places.iter().copied() {
        change(PatchChange::Module(place, patch.module(place)));
    }
    for slot in SlotIndex::all() {
        change(PatchChange::Slot(slot, patch.slot(slot)));
        if patch.slot(slot) != Some(Modulator::new(ModulatorKind::Steps)) {
            continue;
        }
        for (step, amount) in StepIndex::all().zip(patch.steps(slot)) {
            change(PatchChange::Step(slot, step, *amount));
        }
    }
    for place in places.into_iter().chain(SlotIndex::all().map(Place::Slot)) {
        for parameter in (0..=u8::MAX).map_while(|number| patch.parameter(place, number)) {
            change(PatchChange::Base(parameter, patch.base(parameter)));
        }
    }
    for index in ConnectionIndex::all() {
        change(PatchChange::Connection(index, patch.connection(index)));
    }
}

#[test]
fn a_stored_project_brings_the_macros_and_their_connections_back() {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
    send(Event::Turn(Knob::Select, 2));
    tap(&mut send, Button::Edit);
    for source in [4, 1, 1, 1, 1] {
        assign(&mut send, &[(Knob::Algorithm, source)]);
        assign(&mut send, &KNOBS.map(|knob| (knob, 20)));
    }
    tap(&mut send, Button::Home);
    tap(&mut send, Button::Rec);
    for (knob, detents) in KNOBS.into_iter().zip([10, 50, 0, 100]) {
        send(Event::Turn(knob, detents));
    }
    sound.render(&mut session, &mut [[0; 2]; 1_024]);
    assert!(!sound.take_refusal());
    let synthesizer = TrackIndex::new(2).unwrap();
    let mut project = Box::new(Project::new());
    store_patch(&mut project, synthesizer, &sound.patches()[2]);

    let mut place = Box::new([0xff; PLACE_BYTES]);
    let slot = ProjectSlot::new(0).unwrap();
    assert!(write_copy(&project, slot, NonZeroU32::MIN, &mut place));
    let mut loaded = Box::new(Project::new());
    let copy = StoredCopy::read(&place).unwrap();
    copy.load(&CATALOGUE, &mut Patch::new(), &mut loaded)
        .unwrap();

    let patch = &loaded.patches()[2];
    let modulators = session.modulation().track(synthesizer);
    let macros = [0, 1, 2, 3].map(|number| {
        let parameter = patch.parameter(Place::Channel, number).unwrap();
        patch.base(parameter)
    });
    assert_eq!(macros, *modulators.macros());
    let percent = macros.map(|value| (value.to_f32() * 100.0).round());
    assert_eq!(percent, [10.0, 50.0, 0.0, 100.0]);
    assert_eq!(macros[3], Norm::ONE);
    let mut count = 0;
    for (index, assignment) in ConnectionIndex::all().zip(modulators.assignments()) {
        assert_eq!(
            patch.connection(index),
            crate::connection_of(patch, *assignment)
        );
        count += usize::from(assignment.is_some_and(|assignment| {
            matches!(assignment.source(), Source::Macro(_) | Source::KeyTracking)
        }));
    }
    assert_eq!(count, 5 * KNOBS.len());
}

/// Lets macro 1 of the sampler move the values of a page of the chop on two knobs, arms the track,
/// and presses the key of the chop for a moment if `is_played`. Turns the macro by `value` after
/// `blocks` blocks, and returns the sound from the turn on.
fn turn_over_chop(
    page: u8,
    knobs: [Knob; 2],
    is_played: bool,
    blocks: u8,
    value: i8,
) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut interface = Interface::new();
    open_track(&mut interface, &mut session, 1);
    let mut send = |session: &mut Session, event| {
        interface.handle(event, session, Time::from_millis(0));
    };
    {
        let send = &mut |event| send(&mut session, event);
        for _ in 0..page {
            tap(send, Button::OctaveUp);
        }
        let assigned = knobs.map(|knob| (knob, -30));
        assign(send, &[(Knob::Algorithm, 4), assigned[0], assigned[1]]);
        turn_macro(send, 1, Knob::One, 0);
    }
    let mut block = [[0; 2]; 128];
    sound.render(&mut session, &mut block);
    let key = Control::Key(Key::white(0).unwrap());
    if is_played {
        send(&mut session, Event::Press(key));
        sound.render(&mut session, &mut block);
        send(&mut session, Event::Release(key));
    }
    for _ in 0..blocks {
        sound.render(&mut session, &mut block);
    }
    send(&mut session, Event::Turn(Knob::One, value));
    let mut frames = vec![[0; 2]; SECOND / 2];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

#[test]
fn a_turned_macro_starts_no_chop() {
    let pages = [
        (1, [Knob::Three, Knob::Four]),
        (2, [Knob::Two, Knob::Three]),
        (2, [Knob::Two, Knob::Four]),
    ];
    for (page, knobs) in pages {
        let stays_silent = turn_over_chop(page, knobs, false, 0, 100);
        assert_eq!(peak(&stays_silent), 0, "page {page}");
    }
}

#[test]
fn a_chop_that_sounds_plays_on_from_its_place_while_a_macro_turns() {
    let knobs = [Knob::Three; 2];
    let [before, turned] = [0, 20].map(|value| turn_over_chop(1, knobs, true, 40, value));
    let late = 2_000..6_000;
    let left = |frames: &[Frame]| -> Vec<f64> {
        let frames = frames[late.clone()].iter();
        frames.map(|frame| f64::from(frame[0])).collect()
    };
    let [before, turned] = [&before, &turned].map(|frames| left(frames));
    let product = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let gain = product(&before, &turned) / product(&before, &before);
    assert!((0.1..0.95).contains(&gain), "{gain}");
    let likeness = |a: &[f64], b: &[f64]| product(a, b) / (product(a, a) * product(b, b)).sqrt();
    let same = likeness(&before, &turned);
    assert!(same > 0.99, "the same place in the recording, {same}");
    let new_start = left(&turn_over_chop(1, knobs, true, 0, 0));
    let other = likeness(&before, &new_start);
    assert!(other.abs() < 0.5, "a new start would show, {other}");
}
