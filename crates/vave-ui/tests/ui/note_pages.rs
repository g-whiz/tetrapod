//! The pages with all values of a note.

use std::collections::HashSet;

use vave_seq::{
    ClipSettings, Condition, Edit, PassCycle, PassSet, RepeatLevel, StepCount, StepLength,
};
use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, black, button, clip, white};

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];

/// Returns the pages of a note that begins on the second page of a clip.
fn opened(on: u8) -> Stage {
    let mut stage = Stage::new();
    stage.open(on, 0);
    stage.turn(Knob::Presets, 1);
    stage.chord(white(5), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Note);
    stage
}

#[test]
fn edit_with_a_held_note_opens_its_pages_in_every_step_editor() {
    for on in 0..4 {
        let mut stage = opened(on);
        let [before] = stage.raw_notes(on, 0)[..] else {
            panic!("one note");
        };
        for (knob, detents) in [
            (Knob::One, -10),
            (Knob::Two, 5),
            (Knob::Three, 3),
            (Knob::Four, -2),
        ] {
            stage.turn(knob, detents);
        }
        stage.tap(button(Button::OctaveUp));
        for (knob, detents) in [
            (Knob::One, 3),
            (Knob::Two, 2),
            (Knob::Three, 1),
            (Knob::Four, -4),
        ] {
            stage.turn(knob, detents);
        }
        let [after] = stage.raw_notes(on, 0)[..] else {
            panic!("one note");
        };
        assert_eq!(after.step(), before.step());
        assert_eq!(after.length(), before.length());
        assert_eq!(after.level().number(), before.level().number() - 40);
        assert_eq!(after.pan().number(), 20);
        let engine_value = if on < 2 { 3 } else { 12 };
        assert_eq!(after.engine_value().number(), engine_value);
        assert_eq!(after.chance().number(), 90);
        assert_eq!(after.micro_timing(), 12);
        assert_eq!(after.repeats().count(), 3);
        assert_eq!(after.repeats().level(), RepeatLevel::Falls);
        assert_ne!(after.condition(), before.condition());
    }
}

#[test]
fn the_page_of_the_held_note_that_was_in_view_opens() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(2));
    stage.turn(Knob::Presets, 1);
    stage.tap(button(Button::Edit));
    let lit = |stage: &Stage, name| stage.is_lit(button(name));
    assert!(lit(&stage, Button::OctaveDown) && lit(&stage, Button::OctaveUp));
    stage.release(white(2));
    assert_eq!(stage.interface.screen(), Screen::Note);
    assert_eq!(stage.notes(0, 0).len(), 1, "the key removes nothing");
}

#[test]
fn home_leads_back_to_the_same_page_of_steps() {
    for on in [0, 2] {
        let mut stage = opened(on);
        stage.tap(button(Button::Home));
        assert_eq!(stage.interface.screen(), Screen::Steps);
        let key = if on == 0 { 6 } else { 7 };
        stage.tap(white(key));
        let steps: Vec<u8> = stage.notes(on, 0).iter().map(|note| note.0).collect();
        let expected = if on == 0 { [21, 22] } else { [16, 16] };
        assert_eq!(steps, expected, "track {on}");
    }
}

#[test]
fn the_pages_close_when_an_undo_takes_the_note_away() {
    let mut stage = opened(0);
    stage.turn(Knob::One, -3);
    let undo = |stage: &mut Stage| stage.chord(button(Button::Glo), button(Button::OctaveDown));
    undo(&mut stage);
    assert_eq!(stage.interface.screen(), Screen::Note);
    assert_eq!(stage.notes(0, 0), [(21, 16, 0, 100)]);
    undo(&mut stage);
    assert_eq!(stage.interface.screen(), Screen::Steps);
    assert_eq!(stage.notes(0, 0), []);
}

#[test]
fn keys_and_the_other_knobs_change_nothing_on_the_pages() {
    let mut stage = opened(0);
    let before = stage.notes(0, 0);
    stage.tap(white(5));
    stage.tap(white(9));
    for knob in [Knob::Select, Knob::Presets, Knob::Algorithm] {
        stage.turn(knob, 3);
    }
    assert_eq!(stage.interface.screen(), Screen::Note);
    assert_eq!(stage.notes(0, 0), before);
    assert!(stage.is_lit(button(Button::OctaveUp)));
}

#[test]
fn the_keys_are_dark() {
    let mut stage = opened(0);
    stage.press(white(2));
    stage.press(black(2));
    assert_eq!(stage.lit_keys(), (vec![], vec![]));
}

/// Turns a knob through its range, and returns how many pictures differ.
fn pictures_of_range(stage: &mut Stage, knob: Knob) -> usize {
    stage.turn(knob, -127);
    let mut pictures = HashSet::new();
    for _ in 0..48 {
        stage.draw();
        pictures.insert(stage.drawn_from(0));
        stage.turn(knob, 1);
    }
    pictures.len()
}

#[test]
fn every_value_of_a_note_has_a_picture_of_its_own() {
    let mut stage = opened(2);
    let sound = KNOBS.map(|knob| pictures_of_range(&mut stage, knob));
    stage.tap(button(Button::OctaveUp));
    let rhythm = KNOBS.map(|knob| pictures_of_range(&mut stage, knob));
    assert_eq!((sound, rhythm), ([32, 33, 33, 21], [33, 8, 5, 3]));
}

/// Returns the condition of the only note of a clip.
fn condition(stage: &Stage, on: u8) -> Condition {
    let [note] = stage.raw_notes(on, 0)[..] else {
        panic!("one note");
    };
    note.condition()
}

fn passes(bits: u8) -> Condition {
    Condition::Passes(PassSet::new(bits).unwrap())
}

#[test]
fn knobs_1_to_4_switch_the_passes_of_a_held_note_in_every_step_editor() {
    for on in 0..4 {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.press(white(5));
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::Presets, 1);
        for (knob, detents, expected) in [
            (Knob::One, 1, Condition::Always),
            (Knob::One, -1, passes(0b1110)),
            (Knob::One, -5, passes(0b1110)),
            (Knob::Three, -1, passes(0b1010)),
            (Knob::Two, -1, passes(0b1000)),
            (Knob::Four, -1, passes(0b0000)),
            (Knob::Two, -1, passes(0b0000)),
            (Knob::Three, 1, passes(0b0100)),
            (Knob::One, 1, passes(0b0101)),
            (Knob::Two, 1, passes(0b0111)),
            (Knob::Four, 1, Condition::Always),
        ] {
            stage.turn(knob, detents);
            assert_eq!(condition(&stage, on), expected, "{on}: {knob:?} {detents}");
        }
        stage.release(white(5));
        assert_eq!(stage.raw_notes(on, 0).len(), 1, "the key removes nothing");
    }
}

#[test]
fn presets_and_the_octave_buttons_turn_three_pages() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(2));
    let mut pictures = vec![stage.drawn_from(0)];
    for detents in [1, 1, 1, -1, -1, -1] {
        stage.turn(Knob::Presets, detents);
        pictures.push(stage.drawn_from(0));
    }
    let [sound, rhythm, passes, end, back, first, start] = &pictures[..] else {
        panic!("seven pictures");
    };
    assert!(sound != rhythm && rhythm != passes && sound != passes);
    assert!(passes == end && rhythm == back && sound == first && sound == start);
    stage.turn(Knob::Presets, 2);
    stage.tap(button(Button::Edit));
    let lit = |stage: &Stage| {
        [Button::OctaveDown, Button::OctaveUp].map(|name| stage.is_lit(button(name)))
    };
    assert_eq!(lit(&stage), [true, false]);
    stage.tap(button(Button::OctaveDown));
    assert_eq!(lit(&stage), [true, true]);
    stage.tap(button(Button::OctaveDown));
    assert_eq!(lit(&stage), [false, true]);
}

#[test]
fn a_pass_that_is_switched_off_replaces_another_condition() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(2));
    stage.turn(Knob::Presets, 1);
    stage.turn(Knob::Three, 1);
    assert_eq!(condition(&stage, 0), Condition::Fill);
    stage.turn(Knob::Presets, 1);
    stage.turn(Knob::Two, 1);
    assert_eq!(condition(&stage, 0), Condition::Fill, "all passes are on");
    stage.turn(Knob::Two, -1);
    assert_eq!(condition(&stage, 0), passes(0b1101));
    stage.turn(Knob::Presets, -1);
    stage.turn(Knob::Three, -1);
    assert_eq!(condition(&stage, 0), Condition::Always);
}

#[test]
fn the_condition_knob_leaves_a_set_and_a_cycle_for_fill_or_always() {
    let mut stage = opened(0);
    stage.tap(button(Button::OctaveUp));
    let note = stage.raw_notes(0, 0)[0];
    let cycle = Condition::Cycle(PassCycle::new(1, 2).unwrap());
    for present in [passes(0b1101), cycle] {
        for (detents, next) in [(1, Condition::Fill), (-1, Condition::Always)] {
            let changed = Edit::Note(clip(0, 0), note.with_condition(present));
            stage.session.edit(&changed).unwrap();
            stage.turn(Knob::Three, detents);
            assert_eq!(condition(&stage, 0), next, "{present:?}");
        }
    }
}

#[test]
fn an_undo_takes_back_the_passes_of_a_note() {
    let mut stage = opened(0);
    stage.tap(button(Button::OctaveUp));
    stage.tap(button(Button::OctaveUp));
    stage.turn(Knob::Two, -1);
    assert_eq!(condition(&stage, 0), passes(0b1101));
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert_eq!(condition(&stage, 0), Condition::Always);
}

#[test]
fn every_set_of_passes_has_a_picture_of_its_own_on_the_page() {
    for on in 0..3 {
        let mut stage = opened(on);
        stage.tap(button(Button::OctaveUp));
        stage.tap(button(Button::OctaveUp));
        let note = stage.raw_notes(on, 0)[0];
        let mut pages = HashSet::new();
        let sets = (0..=15).map(passes);
        for condition in sets.chain([Condition::Always, Condition::Fill]) {
            let changed = Edit::Note(clip(on, 0), note.with_condition(condition));
            stage.session.edit(&changed).unwrap();
            pages.insert(stage.drawn_from(0));
        }
        assert_eq!(pages.len(), 17, "all passes look like always: {on}");
    }
}

#[test]
fn a_cycle_of_2_or_4_passes_shows_as_its_passes_and_becomes_a_set_with_a_turn() {
    let mut stage = opened(0);
    stage.tap(button(Button::OctaveUp));
    stage.tap(button(Button::OctaveUp));
    let note = stage.raw_notes(0, 0)[0];
    let put = |stage: &mut Stage, condition| {
        let changed = Edit::Note(clip(0, 0), note.with_condition(condition));
        stage.session.edit(&changed).unwrap();
        stage.drawn_from(0)
    };
    let cards = |stage: &Stage| {
        let mut stage = stage.fork();
        stage.tap(button(Button::OctaveDown));
        stage.drawn_from(0)
    };
    for (pass, passes_in_cycle, bits) in [
        (1, 2, 0b0101),
        (2, 2, 0b1010),
        (1, 4, 0b0001),
        (3, 4, 0b0100),
        (4, 4, 0b1000),
    ] {
        let cycle = Condition::Cycle(PassCycle::new(pass, passes_in_cycle).unwrap());
        let of_set = (put(&mut stage, passes(bits)), cards(&stage));
        let of_cycle = (put(&mut stage, cycle), cards(&stage));
        assert!(of_cycle == of_set, "{pass}:{passes_in_cycle}");
        stage.turn(Knob::One, if bits & 1 == 1 { -1 } else { 1 });
        assert_eq!(condition(&stage, 0), passes(bits ^ 1));
    }
    let other = Condition::Cycle(PassCycle::new(3, 8).unwrap());
    assert_eq!(put(&mut stage, other), put(&mut stage, Condition::Fill));
}

/// The song has 120 BPM, so a pass of 16 steps takes 2 s.
#[test]
fn a_line_marks_the_pass_that_plays() {
    for is_page in [false, true] {
        for on in 0..3 {
            let mut stage = Stage::new();
            stage.open(on, 0);
            stage.tap(white(5));
            stage.tap(button(Button::Home));
            stage.tap(white(4 * on));
            stage.play(20);
            stage.open(on, 0);
            stage.press(white(9));
            stage.turn(Knob::Presets, 2);
            if is_page {
                stage.tap(button(Button::Edit));
            }
            let mut places = Vec::new();
            for _ in 0..5 {
                stage.play_without_advance(1_000);
                stage.draw();
                assert_eq!(stage.drawn_from(0), stage.display);
                places.push(line(&stage, on, is_page));
                stage.play_without_advance(1_000);
            }
            assert!(places[..4].is_sorted_by(|a, b| a < b), "{places:?}");
            assert_eq!(places[4], places[0]);
        }
    }
}

#[test]
fn the_line_moves_also_while_the_played_steps_are_out_of_view() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    let settings = ClipSettings::new(StepCount::new(48).unwrap(), StepLength::Sixteenth);
    stage
        .session
        .edit(&Edit::Settings(clip(2, 0), settings))
        .unwrap();
    stage.tap(white(5));
    stage.tap(button(Button::Home));
    stage.tap(white(8));
    stage.play(20);
    stage.open(2, 0);
    stage.turn(Knob::Presets, 1);
    stage.press(white(9));
    stage.turn(Knob::Presets, 2);
    stage.play_without_advance(5_800);
    stage.draw();
    let before = line(&stage, 2, false);
    stage.play_without_advance(300);
    stage.draw();
    assert_eq!(stage.drawn_from(0), stage.display);
    assert!(line(&stage, 2, false) > before);
}

/// Returns the first column of the line below the square of the pass that plays.
fn line(stage: &Stage, on: u8, is_page: bool) -> usize {
    let row = match (is_page, on) {
        (true, _) => 147,
        (false, 2) => 230,
        (false, _) => 18,
    };
    let mut pixels = stage.display[row * 240..][..240].iter();
    let is_white = |pixel: &[u8; 2]| u16::from_be_bytes(*pixel) == 0xef7d;
    pixels.position(is_white).unwrap()
}
