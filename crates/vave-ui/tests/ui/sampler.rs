//! The grid of the sampler and the editor of a chop.

use vave_engine::chops::Chop;
use vave_ui::{Button, Knob, Screen};

use crate::stage::{BREAK_SAMPLES, Stage, button, white};

const START: Knob = Knob::One;
const FINE: Knob = Knob::Two;
const ZOOM: Knob = Knob::Three;
const SCROLL: Knob = Knob::Four;

fn grid() -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage
}

fn editor(number: u8) -> Stage {
    let mut stage = grid();
    stage.chord(white(number), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    stage
}

fn chop(stage: &Stage, number: u8) -> (u32, u32) {
    let chop = stage.session.chops().get(number).unwrap();
    (chop.start(), chop.end())
}

#[test]
fn edit_opens_the_chop_whose_key_went_down_last() {
    let mut stage = grid();
    stage.press(white(9));
    stage.press(white(4));
    stage.press(white(6));
    stage.release(white(6));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    stage.turn(START, 1);
    let eighth = BREAK_SAMPLES / 16;
    assert!(chop(&stage, 4).0 > 4 * eighth);
    assert_eq!(
        [chop(&stage, 6).0, chop(&stage, 9).0],
        [6 * eighth, 9 * eighth]
    );
    stage.release(white(9));
    stage.release(white(4));
    for screen in [Screen::Track, Screen::Overview] {
        stage.tap(button(Button::Home));
        assert_eq!(stage.interface.screen(), screen);
    }
}

#[test]
fn a_key_plays_its_chop_and_shows_it_in_the_editor() {
    let mut stage = editor(3);
    stage.play(50);
    stage.press(white(7));
    assert_eq!(stage.starts_within(50), [(1, 7)]);
    stage.release(white(7));
    stage.turn(FINE, 1);
    let eighth = BREAK_SAMPLES / 16;
    assert_eq!(chop(&stage, 3).0, 3 * eighth);
    assert!(chop(&stage, 7).0 > 7 * eighth);
}

#[test]
fn select_chooses_the_edge_that_the_first_two_knobs_move() {
    let mut stage = editor(5);
    let (start, end) = chop(&stage, 5);
    stage.turn(START, 1);
    let coarse = chop(&stage, 5).0 - start;
    stage.turn(FINE, 1);
    let fine = chop(&stage, 5).0 - start - coarse;
    assert!(fine > 0 && coarse >= 8 * fine, "{coarse} {fine}");
    stage.turn(START, -1);
    stage.turn(FINE, -1);
    assert_eq!(chop(&stage, 5), (start, end));
    stage.turn(Knob::Select, 1);
    stage.turn(START, -1);
    assert_eq!(chop(&stage, 5), (start, end - coarse));
    stage.turn(Knob::Select, -1);
    stage.turn(START, 1);
    assert_eq!(chop(&stage, 5), (start + coarse, end - coarse));
}

#[test]
fn zoom_and_scrolling_change_the_view_and_no_chop() {
    let mut stage = editor(5);
    let before = stage.session.chops().clone();
    stage.draw();
    for (knob, detents) in [(ZOOM, 3), (SCROLL, 4), (SCROLL, -9), (ZOOM, -20)] {
        stage.turn(knob, detents);
        assert!(stage.draw() > 0, "{knob:?} moves the waveform");
        assert_eq!(*stage.session.chops(), before);
    }
    stage.play(300);
    assert_eq!(stage.starts, [(1, 5)], "only the key played");
}

#[test]
fn the_closest_view_moves_an_edge_by_single_samples() {
    let mut stage = editor(5);
    let (start, end) = chop(&stage, 5);
    stage.turn(ZOOM, 100);
    stage.turn(FINE, 1);
    assert_eq!(chop(&stage, 5), (start + 1, end));
    stage.turn(START, 1);
    assert_eq!(chop(&stage, 5), (start + 9, end));
}

#[test]
fn an_edge_stays_inside_the_recording_and_away_from_the_other_one() {
    let mut stage = editor(5);
    let (start, end) = chop(&stage, 5);
    let far = |stage: &mut Stage, detents: i8| {
        for _ in 0..40 {
            stage.turn(START, detents);
        }
    };
    far(&mut stage, i8::MAX);
    assert_eq!(chop(&stage, 5), (end - Chop::MIN_SAMPLES, end));
    far(&mut stage, i8::MIN);
    assert_eq!(chop(&stage, 5), (0, end));
    stage.turn(Knob::Select, 1);
    far(&mut stage, i8::MAX);
    assert_eq!(chop(&stage, 5), (0, BREAK_SAMPLES));
    far(&mut stage, i8::MIN);
    assert_eq!(chop(&stage, 5), (0, Chop::MIN_SAMPLES));
    assert!(start > 0);
}

#[test]
fn presets_takes_the_same_place_of_another_break_for_this_chop_alone() {
    let mut stage = editor(5);
    let others = |stage: &Stage| {
        (0..16)
            .filter(|number| *number != 5)
            .map(|number| stage.session.chops().get(number))
            .collect::<Vec<_>>()
    };
    let before = (stage.session.chops().get(5).unwrap(), others(&stage));
    stage.turn(Knob::Presets, 1);
    let chop = stage.session.chops().get(5).unwrap();
    assert_eq!(chop.recording(), 1);
    assert_eq!(
        (chop.start(), chop.end()),
        (before.0.start() / 2, before.0.end() / 2)
    );
    stage.turn(Knob::Presets, 1);
    assert_eq!(
        stage.session.chops().get(5),
        Some(chop),
        "there are two breaks"
    );
    stage.turn(Knob::Presets, -1);
    assert_eq!(stage.session.chops().get(5).unwrap().recording(), 0);
    assert_eq!(others(&stage), before.1);
}

#[test]
fn a_moving_edge_plays_the_chop_again_ten_times_a_second_at_most() {
    let mut stage = editor(5);
    stage.play(200);
    stage.starts.clear();
    for _ in 0..50 {
        stage.turn(FINE, 1);
        stage.play(10);
    }
    let during = stage.starts.len();
    assert!((4..=6).contains(&during), "{during} times in 500 ms");
    assert!(stage.starts_within(150).len() <= 1);
    assert_eq!(stage.starts_within(500), []);
    assert_eq!(stage.sounding(), [(1, 5)]);
    stage.tap(button(Button::Home));
    stage.play(20);
    assert_eq!(stage.sounding(), [], "nothing hangs outside the editor");
}

#[test]
fn a_held_home_ends_the_chop_that_plays_again() {
    let mut stage = editor(5);
    stage.play(200);
    stage.turn(FINE, 1);
    stage.play(20);
    assert_eq!(stage.sounding(), [(1, 5)]);
    stage.press(button(Button::Home));
    stage.wait(1_000);
    stage.play(20);
    assert_eq!(stage.sounding(), [], "nothing hangs outside the editor");
}

#[test]
fn a_changed_chop_reads_only_its_own_samples_again() {
    let mut stage = grid();
    let blocks = |stage: &mut Stage| {
        let mut blocks = 0;
        while stage.interface.prepare(&stage.session) {
            blocks += 1;
        }
        blocks
    };
    blocks(&mut stage);
    assert_eq!(blocks(&mut stage), 0);
    let whole = BREAK_SAMPLES.div_ceil(505);
    stage.chord(white(5), button(Button::Edit));
    blocks(&mut stage);
    stage.turn(FINE, 1);
    assert_eq!(blocks(&mut stage), 0, "the editor shows the same samples");
    stage.tap(button(Button::Home));
    let count = blocks(&mut stage);
    assert!((1..whole / 8).contains(&count), "{count} of {whole} blocks");
}

#[test]
fn the_editor_of_a_chop_that_is_not_set_changes_nothing() {
    let mut stage = Stage::without_breaks();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage.chord(white(2), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    for knob in [START, FINE, ZOOM, SCROLL, Knob::Presets, Knob::Select] {
        stage.turn(knob, 3);
    }
    stage.draw();
    assert_eq!(stage.session.chops().get(2), None);
}

/// Returns the rows of the display that show the part in view of a chop.
fn panel(stage: &Stage) -> Vec<[u8; 2]> {
    stage.drawn_from(0)[32 * 240..204 * 240].to_vec()
}

#[test]
fn a_fine_step_moves_the_edge_on_the_display_at_every_zoom() {
    let mut stage = editor(5);
    stage.turn(Knob::Select, 1);
    for zoom in 0..40 {
        stage.turn(ZOOM, 1);
        let before = panel(&stage);
        stage.turn(FINE, -1);
        assert!(panel(&stage) != before, "after {zoom} detents of zoom");
    }
}

#[test]
fn scrolling_moves_the_view_and_shows_nothing_of_a_chop_outside_it() {
    let mut stage = editor(5);
    stage.turn(ZOOM, 9);
    stage.read_waveforms();
    stage.turn(SCROLL, 2);
    stage.read_waveforms();
    let inside = stage.drawn_from(0)[40 * 240 + 120];
    let first_inside = |stage: &mut Stage| {
        stage.read_waveforms();
        let picture = stage.drawn_from(0);
        picture[40 * 240..41 * 240]
            .iter()
            .position(|pixel| *pixel == inside)
    };
    stage.turn(SCROLL, -6);
    let before = first_inside(&mut stage).unwrap();
    stage.turn(SCROLL, 2);
    let after = first_inside(&mut stage).unwrap();
    assert!(
        after < before,
        "the chop moves to the left: {before} {after}"
    );
    for detents in [-100, 100] {
        for _ in 0..20 {
            stage.turn(SCROLL, detents);
        }
        stage.read_waveforms();
        let picture = panel(&stage);
        let place = picture.iter().position(|pixel| *pixel == inside);
        assert_eq!(place, None, "after {detents} detents");
    }
}

#[test]
fn an_undo_shows_the_chop_that_it_changes() {
    let mut stage = editor(2);
    let start = chop(&stage, 2);
    stage.turn(START, 1);
    stage.tap(white(5));
    stage.wait(1_000);
    let other = chop(&stage, 5);
    stage.chord(button(Button::Edit), button(Button::OctaveDown));
    assert_eq!(chop(&stage, 2), start);
    stage.turn(START, 1);
    assert_ne!(chop(&stage, 2), start);
    assert_eq!(chop(&stage, 5), other);
}
