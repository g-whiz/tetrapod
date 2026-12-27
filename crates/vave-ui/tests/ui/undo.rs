//! What EDIT with an octave button takes back and does again.

use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, button, white};

const LOWEST: u8 = 29;

fn undo(stage: &mut Stage) {
    stage.chord(button(Button::Edit), button(Button::OctaveDown));
}

fn redo(stage: &mut Stage) {
    stage.chord(button(Button::Edit), button(Button::OctaveUp));
}

#[test]
fn a_step_lasts_while_any_key_is_down() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(0));
    stage.press(white(1));
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Select, 1);
    stage.release(white(0));
    stage.release(white(1));
    let chord = stage.notes(2, 0);
    assert_eq!(chord.len(), 2);
    stage.tap(white(4));
    let all = stage.notes(2, 0);
    assert_eq!(all.len(), 3);
    undo(&mut stage);
    assert_eq!(stage.notes(2, 0), chord);
    undo(&mut stage);
    assert_eq!(stage.notes(2, 0), []);
    undo(&mut stage);
    redo(&mut stage);
    assert_eq!(stage.notes(2, 0), chord);
    redo(&mut stage);
    redo(&mut stage);
    assert_eq!(stage.notes(2, 0), all);
    assert_eq!(
        stage.interface.screen(),
        Screen::Steps,
        "EDIT opens nothing"
    );
}

#[test]
fn a_tap_that_waits_for_a_second_one_is_taken_back_alone() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(0));
    stage.turn(Knob::Select, 3);
    stage.release(white(0));
    let long = [(0, 64, LOWEST, 100)];
    stage.tap(white(0));
    stage.tap(white(5));
    assert_eq!(stage.notes(2, 0).len(), 1);
    undo(&mut stage);
    assert_eq!(stage.notes(2, 0), []);
    undo(&mut stage);
    assert_eq!(stage.notes(2, 0), long);
    stage.tap(white(0));
    undo(&mut stage);
    assert_eq!(stage.notes(2, 0), long);
}

#[test]
fn an_undo_leaves_the_held_note_alone() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(3));
    undo(&mut stage);
    assert_eq!(stage.notes(0, 0), []);
    stage.turn(Knob::One, -5);
    stage.release(white(3));
    assert_eq!(stage.notes(0, 0), []);
}

#[test]
fn an_undo_shows_the_clip_that_it_changes() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(3));
    stage.open(2, 1);
    undo(&mut stage);
    assert_eq!(stage.notes(0, 0), []);
    stage.tap(white(5));
    assert_eq!(stage.notes(0, 0).len(), 1, "the editor shows the drums");
}

#[test]
fn the_demo_is_no_step() {
    let mut stage = Stage::with_demo();
    let before = stage.notes(0, 0);
    undo(&mut stage);
    assert_eq!(stage.notes(0, 0), before);
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

#[test]
fn a_knob_makes_one_step_until_it_pauses_or_another_one_turns() {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage.chord(white(2), button(Button::Edit));
    let chop = |stage: &Stage| stage.session.chops().get(2);
    let mut seen = vec![chop(&stage)];
    for (knob, pause) in [(Knob::One, 0), (Knob::Two, 0), (Knob::Two, 1_000)] {
        stage.wait(pause);
        for _ in 0..3 {
            stage.turn(knob, 1);
            stage.wait(300);
        }
        seen.push(chop(&stage));
    }
    let last = seen.pop().unwrap();
    for before in seen.into_iter().rev() {
        assert_ne!(chop(&stage), before);
        undo(&mut stage);
        assert_eq!(chop(&stage), before);
    }
    for _ in 0..3 {
        redo(&mut stage);
    }
    assert_eq!(chop(&stage), last);
    assert_eq!(stage.interface.screen(), Screen::Chop);
}

#[test]
fn an_undo_shows_the_chop_that_it_changes() {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage.chord(white(2), button(Button::Edit));
    let chop = |stage: &Stage, number| stage.session.chops().get(number);
    let before = [2, 7].map(|number| chop(&stage, number));
    stage.turn(Knob::One, 1);
    let changed = chop(&stage, 2);
    assert_ne!(changed, before[0]);
    for go_back in [undo, redo] {
        stage.tap(white(7));
        go_back(&mut stage);
        let present = chop(&stage, 2);
        stage.wait(1_000);
        stage.turn(Knob::One, 1);
        assert_ne!(
            chop(&stage, 2),
            present,
            "the knob moves the chop on the screen"
        );
        assert_eq!(chop(&stage, 7), before[1]);
        undo(&mut stage);
        assert_eq!(chop(&stage, 2), present);
    }
}
