//! The large view of a held note, which appears while its timing or its repeats change.

use vave_seq::{Condition, Edit, NoteLength, PassSet};
use vave_ui::Knob;

use crate::stage::{Stage, black, clip, white};

/// The colour of a selected note or key with its 5 bits of red, 6 of green, and 5 of blue.
const YELLOW: [u8; 2] = [0xfe, 0x27];
/// The first and the last row of the large view of a hit in the upper half.
const PANEL: [usize; 2] = [137, 235];

type Picture = Vec<[u8; 2]>;

fn panel(stage: &Stage) -> Picture {
    let [first, last] = PANEL;
    stage.drawn_from(0)[first * 240..=last * 240].to_vec()
}

/// Returns an editor whose key 5 is held, with the second page of the values.
fn held(on: u8) -> Stage {
    let mut stage = Stage::new();
    stage.open(on, 0);
    stage.press(white(5));
    stage.turn(Knob::Presets, 1);
    stage
}

fn yellow_columns(picture: &Picture, row: usize) -> Vec<usize> {
    let row = &picture[row * 240..(row + 1) * 240];
    let columns = (0..240).filter(|column| row[*column] == YELLOW);
    columns.collect()
}

#[test]
fn the_timing_and_the_repeats_of_a_held_step_open_the_large_view() {
    let stage = held(0);
    let small = panel(&stage);
    for (knob, opens) in [
        (Knob::One, true),
        (Knob::Two, true),
        (Knob::Three, false),
        (Knob::Four, true),
    ] {
        let mut stage = stage.fork();
        stage.turn(knob, 1);
        assert_eq!(panel(&stage) != small, opens, "{knob:?}");
    }
    let mut stage = held(0);
    stage.turn(Knob::Presets, -1);
    stage.turn(Knob::One, 1);
    assert!(panel(&stage) == small, "the level has no large view");
}

#[test]
fn the_large_view_goes_away_with_the_key_and_with_the_page_of_values() {
    let mut stage = held(0);
    let small = panel(&stage);
    stage.turn(Knob::One, 9);
    stage.turn(Knob::Three, 1);
    stage.turn(Knob::Select, 1);
    assert!(panel(&stage) != small, "it stays while other values change");
    stage.turn(Knob::Presets, -1);
    let [first, last] = PANEL;
    let is_large = |stage: &Stage| {
        let without = {
            let mut stage = stage.fork();
            stage.release(white(5));
            stage.drawn_from(0)
        };
        panel(stage) != without[first * 240..=last * 240]
    };
    assert!(!is_large(&stage));
    stage.turn(Knob::Presets, 1);
    assert!(!is_large(&stage), "only a turn opens it");
    stage.turn(Knob::Two, 1);
    assert!(is_large(&stage));
    stage.release(white(5));
    stage.wait(1_000);
    stage.press(white(5));
    assert!(!is_large(&stage), "a new press begins with the small one");
}

/// It counts no pixels of the values, which are above the hits and below a melody.
#[test]
fn the_large_view_has_a_dot_for_each_pass_of_a_set() {
    let grey = (0x52ac_u16).to_be_bytes();
    let white = (0xef7d_u16).to_be_bytes();
    for (on, rows) in [(0, 25..240), (1, 25..240), (2, 25..210)] {
        let picture = |condition| {
            let mut stage = held(on);
            let note = stage.raw_notes(on, 0)[0].with_condition(condition);
            stage.session.edit(&Edit::Note(clip(on, 0), note)).unwrap();
            stage.turn(Knob::One, 1);
            stage.drawn_from(0)[rows.start * 240..rows.end * 240].to_vec()
        };
        let set = |bits| picture(Condition::Passes(PassSet::new(bits).unwrap()));
        let count = |picture: &Picture, colour| {
            let pixels = picture.iter().filter(|pixel| **pixel == colour);
            pixels.count()
        };
        let (many, few) = (set(0b0111), set(0b0001));
        assert_eq!(count(&many, white) - count(&few, white), 18, "{on}");
        assert_eq!(count(&few, grey) - count(&many, grey), 18, "{on}");
        assert_eq!(picture(Condition::Fill), picture(Condition::Always));
    }
}

#[test]
fn a_note_that_is_narrower_than_a_step_has_no_dots_in_the_large_view() {
    let picture = |condition| {
        let mut stage = held(0);
        let note = stage.raw_notes(0, 0)[0].with_length(NoteLength::new(10).unwrap());
        let note = note.with_condition(condition);
        stage.session.edit(&Edit::Note(clip(0, 0), note)).unwrap();
        stage.turn(Knob::One, 1);
        panel(&stage)
    };
    let set = Condition::Passes(PassSet::new(0b0001).unwrap());
    assert_eq!(picture(set), picture(Condition::Always));
}

#[test]
fn the_dot_shows_how_far_the_note_moves_from_its_step() {
    const DOT: usize = PANEL[0] + 12;
    for on in [0, 1] {
        let mut stage = held(on);
        let mut middles = Vec::new();
        for detents in [16, -32] {
            stage.turn(Knob::One, detents);
            let picture = stage.drawn_from(0);
            let columns = yellow_columns(&picture, DOT);
            middles.push(columns[0] + columns[columns.len() - 1]);
        }
        let [late, early] = middles[..] else {
            panic!("two turns");
        };
        assert!(late > 2 * 66 && early < 2 * 66, "{late} {early}");
        assert!(late.abs_diff(2 * 66).abs_diff(early.abs_diff(2 * 66)) < 4);
    }
}

#[test]
fn a_long_note_and_every_shift_fit_into_the_large_view() {
    for on in [0, 1, 2] {
        for steps in [0, 1, 15, 100] {
            let mut stage = held(on);
            stage.turn(Knob::Select, steps);
            for (knob, detents) in [(Knob::One, 100), (Knob::Two, 9), (Knob::One, -100)] {
                stage.turn(knob, detents);
                let picture = stage.drawn_from(0);
                for first in [-5, -2] {
                    assert!(stage.drawn_from(first) == picture, "{on}, {steps}");
                }
                let (rows, _) = picture.as_chunks::<240>();
                let edge = |row: &[[u8; 2]; 240]| row[1] == picture[0] && row[238] == picture[0];
                assert!(rows.iter().skip(140).step_by(9).all(edge));
            }
        }
    }
}

#[test]
fn the_large_view_leaves_the_row_of_the_note_in_sight() {
    for (on, sounds) in [(0, 8), (1, 16)] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        for _ in 0..sounds {
            stage.tap(white(0));
            stage.turn(Knob::Select, 1);
        }
        stage.turn(Knob::Select, -100);
        for sound in 0..sounds {
            let head = |stage: &Stage| {
                let picture = stage.drawn_from(0);
                let rows = (24..240).filter(|row| picture[row * 240 + 7] == YELLOW);
                rows.collect::<Vec<_>>()
            };
            let before = head(&stage);
            stage.press(white(0));
            stage.turn(Knob::Presets, 1);
            stage.turn(Knob::Two, 1);
            assert_eq!(head(&stage), before, "track {on}, sound {sound}");
            stage.release(white(0));
            stage.turn(Knob::Select, 1);
        }
    }
    let mut stage = Stage::new();
    stage.open(2, 0);
    for key in 0..16 {
        stage.press(white(key));
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::Two, 1);
        let picture = stage.drawn_from(0);
        let is_key = |row: &usize| picture[row * 240 + 7] == YELLOW;
        assert!((26..208).filter(is_key).count() >= 10, "key {key}");
        stage.release(white(key));
        stage.turn(Knob::Select, 1);
    }
}

#[test]
fn the_rows_stay_in_sight_when_the_held_note_is_gone() {
    for on in [0, 1, 2] {
        let mut stage = held(on);
        stage.turn(Knob::One, 1);
        let [note] = stage.raw_notes(on, 0)[..] else {
            panic!("one note");
        };
        let edit = Edit::RemoveNote(clip(on, 0), note.step(), note.pitch());
        stage.session.edit(&edit).unwrap();
        let after = stage.drawn_from(0);
        stage.release(white(5));
        assert!(after == stage.drawn_from(0), "track {on}: rows are missing");
    }
}

#[test]
fn a_black_key_closes_the_large_view_also_without_another_row() {
    for (on, key) in [(0, 0), (0, 10), (1, 0), (1, 8)] {
        let mut stage = held(on);
        let small = panel(&stage);
        stage.turn(Knob::Three, 1);
        stage.turn(Knob::Three, -1);
        stage.turn(Knob::Four, 1);
        stage.turn(Knob::Four, -1);
        assert_ne!(panel(&stage), small);
        stage.press(black(key));
        assert!(panel(&stage) == small, "track {on}, black key {key}");
    }
}

#[test]
fn a_neighbour_with_many_repeats_stays_in_the_grid() {
    let mut stage = held(0);
    stage.turn(Knob::Two, 7);
    stage.release(white(5));
    stage.wait(1_000);
    stage.press(white(6));
    stage.turn(Knob::One, 1);
    let picture = stage.drawn_from(0);
    for row in (PANEL[0] + 25..PANEL[1] - 12).step_by(3) {
        let (edge, inside) = (picture[row * 240 + 8], picture[row * 240 + 11]);
        assert_eq!(inside, edge, "row {row}");
    }
}

#[test]
fn a_new_press_begins_with_the_small_view_in_every_step_editor() {
    for on in [0, 1, 2] {
        let mut stage = held(on);
        stage.release(white(5));
        stage.wait(1_000);
        stage.press(white(5));
        let small = stage.drawn_from(0);
        stage.turn(Knob::Two, 1);
        stage.turn(Knob::Two, -1);
        assert_ne!(stage.drawn_from(0), small, "track {on}");
        stage.release(white(5));
        stage.wait(1_000);
        stage.press(white(5));
        assert_eq!(stage.drawn_from(0), small, "track {on}");
    }
}
