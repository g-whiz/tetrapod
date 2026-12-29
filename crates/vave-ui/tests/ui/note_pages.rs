//! The pages with all values of a note.

use std::collections::HashSet;

use vave_seq::RepeatLevel;
use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, black, button, white};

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
        let engine_value = if on == 1 { 3 } else { 12 };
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
    assert!(lit(&stage, Button::OctaveDown) && !lit(&stage, Button::OctaveUp));
    stage.release(white(2));
    assert_eq!(stage.interface.screen(), Screen::Note);
    assert_eq!(stage.notes(0, 0).len(), 1, "the key removes nothing");
}

#[test]
fn home_and_seq_lead_back_to_the_same_page_of_steps() {
    for way in [Button::Home, Button::Seq] {
        for on in [0, 2] {
            let mut stage = opened(on);
            stage.tap(button(way));
            assert_eq!(stage.interface.screen(), Screen::Steps);
            let key = if on == 0 { 6 } else { 7 };
            stage.tap(white(key));
            let steps: Vec<u8> = stage.notes(on, 0).iter().map(|note| note.0).collect();
            let expected = if on == 0 { [21, 22] } else { [16, 16] };
            assert_eq!(steps, expected, "{way:?} on {on}");
        }
    }
}

#[test]
fn the_pages_close_when_an_undo_takes_the_note_away() {
    let mut stage = opened(0);
    stage.turn(Knob::One, -3);
    let undo = |stage: &mut Stage| stage.chord(button(Button::Edit), button(Button::OctaveDown));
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
    assert_eq!((sound, rhythm), ([32, 33, 33, 21], [33, 8, 9, 3]));
}
