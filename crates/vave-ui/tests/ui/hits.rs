use vave_seq::RepeatLevel;
use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, black, button, white};

fn drums() -> Stage {
    let mut stage = Stage::new();
    stage.open(0, 0);
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage
}

#[test]
fn a_white_key_sets_a_step_and_removes_it_again() {
    let mut stage = drums();
    stage.press(white(4));
    assert_eq!(stage.notes(0, 0), [(4, 16, 0, 100)]);
    stage.wait(100);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0), [(4, 16, 0, 100)]);
    stage.press(white(4));
    assert_eq!(
        stage.notes(0, 0).len(),
        1,
        "only the release removes a step"
    );
    stage.wait(100);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0), []);
}

#[test]
fn a_long_press_keeps_an_existing_step() {
    let mut stage = drums();
    stage.tap(white(4));
    stage.press(white(4));
    stage.wait(1_000);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0).len(), 1);
}

#[test]
fn select_chooses_the_hit_and_black_keys_do_nothing() {
    let mut stage = drums();
    stage.turn(Knob::Select, 2);
    stage.tap(white(0));
    stage.turn(Knob::Select, 100);
    stage.tap(white(1));
    stage.tap(black(3));
    assert_eq!(stage.notes(0, 0), [(0, 16, 2, 100), (1, 16, 7, 100)]);
    assert_eq!(stage.interface.screen(), Screen::Steps);
}

#[test]
fn the_octave_buttons_move_the_view_by_16_steps() {
    let mut stage = drums();
    let (up, down) = (button(Button::OctaveUp), button(Button::OctaveDown));
    stage.tap(up);
    stage.tap(white(3));
    for _ in 0..5 {
        stage.tap(up);
    }
    stage.tap(white(15));
    let steps = |stage: &Stage| {
        let view = stage.session.song().clip(crate::stage::clip(0, 0));
        view.settings().steps().number()
    };
    assert_eq!(steps(&stage), 64);
    stage.tap(white(15));
    assert_eq!(steps(&stage), 32, "the clip is as long as its notes need");
    for _ in 0..5 {
        stage.tap(down);
    }
    stage.tap(white(0));
    assert_eq!(stage.notes(0, 0), [(0, 16, 0, 100), (19, 16, 0, 100)]);
}

#[test]
fn knobs_change_only_the_held_steps_and_keep_them() {
    let mut stage = drums();
    stage.tap(white(0));
    stage.tap(white(1));
    stage.turn(Knob::One, 1);
    stage.press(white(1));
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Two, 4);
    stage.turn(Knob::Three, -2);
    stage.turn(Knob::Four, -3);
    stage.turn(Knob::Select, 3);
    stage.wait(50);
    stage.release(white(1));
    let notes = stage.raw_notes(0, 0);
    let [first, second] = notes.as_slice() else {
        panic!("both notes stay");
    };
    assert_eq!((first.level().number(), first.pan().number()), (100, 0));
    assert_eq!((second.level().number(), second.pan().number()), (80, 16));
    assert_eq!(second.engine_value().number(), -8);
    assert_eq!(second.chance().number(), 85);
    let lengths = [first, second].map(|note| note.length().number());
    assert_eq!(lengths, [240, 4 * 240]);
}

#[test]
fn select_changes_the_length_of_a_held_step_and_not_the_row() {
    for on in [0, 1] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.press(white(2));
        stage.turn(Knob::Select, 3);
        assert_eq!(stage.notes(on, 0), [(2, 64, 0, 100)]);
        stage.turn(Knob::Select, -1);
        assert_eq!(stage.notes(on, 0), [(2, 48, 0, 100)]);
        stage.turn(Knob::Select, -100);
        stage.release(white(2));
        assert_eq!(stage.notes(on, 0), [(2, 16, 0, 100)], "at least a step");
        stage.turn(Knob::Select, 1);
        stage.tap(white(0));
        assert_eq!(stage.notes(on, 0), [(0, 16, 1, 100), (2, 16, 0, 100)]);
    }
}

#[test]
fn a_longer_step_takes_the_place_of_those_it_covers_when_released() {
    let mut stage = drums();
    stage.tap(white(3));
    stage.tap(white(6));
    stage.press(white(1));
    stage.turn(Knob::Select, 3);
    assert_eq!(stage.notes(0, 0).len(), 3);
    stage.release(white(1));
    assert_eq!(stage.notes(0, 0), [(1, 64, 0, 100), (6, 16, 0, 100)]);
}

/// Returns a stage with a drum hit that lasts from step 2 to step 5.
fn long_hit() -> Stage {
    let mut stage = drums();
    stage.press(white(2));
    stage.turn(Knob::Select, 3);
    stage.release(white(2));
    stage
}

#[test]
fn the_key_of_a_covered_step_means_the_longer_note() {
    let mut stage = long_hit();
    let (white_keys, _) = stage.lit_keys();
    assert_eq!(white_keys, [2, 3, 4, 5]);
    stage.press(white(4));
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Select, 1);
    stage.release(white(4));
    stage.wait(1_000);
    assert_eq!(stage.notes(0, 0), [(2, 80, 0, 80)]);
    stage.tap(white(7));
    assert_eq!(stage.notes(0, 0), [(2, 80, 0, 80), (7, 16, 0, 100)]);
}

#[test]
fn two_keys_on_the_same_note_change_it_once() {
    let mut stage = long_hit();
    stage.press(white(2));
    stage.press(white(4));
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Select, -1);
    stage.release(white(2));
    stage.release(white(4));
    stage.wait(1_000);
    assert_eq!(stage.notes(0, 0), [(2, 48, 0, 80)]);
}

#[test]
fn short_presses_of_two_keys_on_the_same_note_remove_it() {
    for keys in [[2, 4], [4, 2], [3, 4]] {
        let mut stage = long_hit();
        stage.press(white(keys[0]));
        stage.press(white(keys[1]));
        stage.release(white(keys[0]));
        stage.release(white(keys[1]));
        stage.wait(1_000);
        assert_eq!(stage.notes(0, 0), [], "keys {keys:?}");
        assert!(stage.interface.take_refusal().is_none());
    }
}

#[test]
fn a_tap_on_a_covered_step_removes_the_note_and_a_double_tap_splits_it() {
    let mut stage = long_hit();
    stage.tap(white(4));
    stage.wait(100);
    assert_eq!(stage.notes(0, 0).len(), 1, "a second tap may follow");
    stage.tap(white(4));
    stage.wait(1_000);
    assert_eq!(stage.notes(0, 0), [(2, 32, 0, 100), (4, 32, 0, 100)]);
    stage.tap(white(3));
    stage.wait(1_000);
    assert_eq!(stage.notes(0, 0), [(4, 32, 0, 100)]);
}

#[test]
fn taps_on_two_covered_steps_do_not_split() {
    let mut stage = long_hit();
    stage.tap(white(4));
    stage.tap(white(3));
    stage.wait(1_000);
    assert_eq!(
        stage.notes(0, 0),
        [(3, 16, 0, 100)],
        "the first tap removes the note before the second one enters another"
    );
}

#[test]
fn presets_shows_the_other_values_of_a_held_step() {
    let mut stage = drums();
    stage.press(white(2));
    stage.turn(Knob::Presets, 1);
    stage.turn(Knob::One, 3);
    stage.turn(Knob::Two, 2);
    stage.turn(Knob::Three, 1);
    stage.turn(Knob::Four, 4);
    let [note] = stage.raw_notes(0, 0)[..] else {
        panic!("one note");
    };
    assert_eq!((note.micro_timing(), note.repeats().count()), (12, 3));
    assert_eq!(note.condition(), vave_seq::Condition::Fill);
    assert_eq!(note.repeats().level(), RepeatLevel::Rises);
}

#[test]
fn the_repeats_get_quieter_on_the_left_and_louder_on_the_right() {
    let mut stage = drums();
    stage.press(white(2));
    stage.turn(Knob::Presets, 1);
    let level = |stage: &Stage| stage.raw_notes(0, 0)[0].repeats().level();
    assert_eq!(level(&stage), RepeatLevel::Stays);
    let turns = [
        (-1, RepeatLevel::Falls),
        (-9, RepeatLevel::Falls),
        (1, RepeatLevel::Stays),
        (1, RepeatLevel::Rises),
        (1, RepeatLevel::Rises),
        (-2, RepeatLevel::Falls),
    ];
    for (detents, course) in turns {
        stage.turn(Knob::Four, detents);
        assert_eq!(level(&stage), course);
    }
    let picture = stage.drawn_from(0);
    stage.turn(Knob::Two, 3);
    let rolled = stage.drawn_from(0);
    let top = |picture: &[[u8; 2]]| picture[..20 * 240].to_vec();
    assert_ne!(top(&picture), top(&rolled));
    stage.turn(Knob::Four, 2);
    assert!(
        top(&stage.drawn_from(0)) != top(&rolled),
        "the icon shows the course"
    );
}

#[test]
fn values_stop_at_their_ends() {
    let mut stage = drums();
    stage.press(white(2));
    for page in [-1, 1] {
        stage.turn(Knob::Presets, page);
        for detents in [i8::MIN, i8::MAX, i8::MAX, i8::MIN, i8::MIN] {
            for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                stage.turn(knob, detents);
            }
        }
    }
    let [note] = stage.raw_notes(0, 0)[..] else {
        panic!("one note");
    };
    assert_eq!((note.level().number(), note.chance().number()), (4, 1));
    assert_eq!((note.pan().number(), note.micro_timing()), (-64, -64));
}

#[test]
fn a_full_song_refuses_steps_and_stays_whole() {
    let mut stage = drums();
    let mut refused = 0;
    for hit in 0..8 {
        for page in 0..4 {
            for key in 0..16 {
                stage.tap(white(key));
                refused += u32::from(stage.interface.take_refusal().is_some());
            }
            if page < 3 {
                stage.tap(button(Button::OctaveUp));
            }
        }
        for _ in 0..3 {
            stage.tap(button(Button::OctaveDown));
        }
        stage.turn(Knob::Select, 1);
        assert_eq!(hit >= 2, refused > 0, "two hits fill a clip");
    }
    assert_eq!(stage.notes(0, 0).len() + refused as usize, 8 * 64);
    stage.draw();
}
