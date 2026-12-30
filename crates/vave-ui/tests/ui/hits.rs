use vave_seq::{
    ClipSettings, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, RepeatLevel, StepCount,
    StepLength,
};
use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, black, button, clip, white};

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
fn select_and_the_first_8_black_keys_choose_the_hit() {
    let mut stage = drums();
    stage.turn(Knob::Select, 2);
    stage.tap(white(0));
    stage.turn(Knob::Select, 100);
    stage.tap(white(1));
    stage.tap(black(3));
    stage.tap(white(2));
    for key in 8..11 {
        stage.tap(black(key));
    }
    stage.tap(white(3));
    let notes = [
        (0, 16, 2, 100),
        (1, 16, 7, 100),
        (2, 16, 3, 100),
        (3, 16, 3, 100),
    ];
    assert_eq!(stage.notes(0, 0), notes);
    assert_eq!(stage.interface.screen(), Screen::Steps);
}

#[test]
fn the_black_keys_choose_a_chop_and_the_set_of_8_that_is_in_view() {
    let mut stage = Stage::new();
    stage.open(1, 0);
    let mut chosen = Vec::new();
    for (step, key) in (0..).zip([5, 9, 2, 9, 10, 8, 8]) {
        stage.tap(black(key));
        stage.tap(white(step));
        chosen.push(stage.notes(1, 0).last().unwrap().2);
    }
    assert_eq!(chosen, [5, 13, 10, 10, 10, 2, 2]);
}

#[test]
fn an_octave_button_shows_the_other_8_chops_also_with_seq() {
    let mut stage = Stage::new();
    stage.open(1, 0);
    stage.tap(black(2));
    let (seq, up, down) = (
        button(Button::Seq),
        button(Button::OctaveUp),
        button(Button::OctaveDown),
    );
    stage.press(seq);
    assert_eq!([down, up].map(|name| stage.is_lit(name)), [false, true]);
    stage.tap(up);
    assert_eq!([down, up].map(|name| stage.is_lit(name)), [true, false]);
    stage.tap(up);
    stage.release(seq);
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage.tap(white(0));
    stage.chord(seq, down);
    stage.tap(white(1));
    for (step, name) in [(2, up), (3, up), (4, down), (5, down)] {
        stage.tap(name);
        stage.tap(white(step));
    }
    let chops: Vec<_> = stage.notes(1, 0).iter().map(|note| note.2).collect();
    assert_eq!(chops, [10, 2, 10, 10, 2, 2]);
    stage.tap(seq);
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn seq_leaves_the_editor_when_it_goes_up_unless_it_was_used() {
    let uses: [fn(&mut Stage); 4] = [
        |stage| stage.turn(Knob::One, 1),
        |stage| stage.tap(white(3)),
        |stage| stage.tap(button(Button::Play)),
        |stage| stage.tap(button(Button::OctaveUp)),
    ];
    let mut stage = drums();
    stage.press(button(Button::Seq));
    assert_eq!(stage.interface.screen(), Screen::Steps);
    for use_it in uses {
        let mut stage = stage.fork();
        use_it(&mut stage);
        stage.release(button(Button::Seq));
        assert_eq!(stage.interface.screen(), Screen::Steps);
    }
    stage.release(button(Button::Seq));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn another_row_ends_the_hold_of_a_step() {
    let mut stage = drums();
    stage.press(white(4));
    stage.tap(black(1));
    stage.turn(Knob::One, -20);
    stage.release(white(4));
    assert_eq!(stage.notes(0, 0), [(4, 16, 0, 100)]);
}

#[test]
fn the_octave_buttons_do_nothing_in_the_editor_of_drums() {
    let mut stage = drums();
    let before = stage.drawn_from(0);
    for name in [Button::OctaveUp, Button::OctaveDown] {
        stage.tap(button(name));
        stage.chord(button(Button::Seq), button(name));
        assert!(stage.drawn_from(0) == before, "{name:?}");
    }
    stage.tap(white(0));
    assert_eq!(stage.notes(0, 0), [(0, 16, 0, 100)]);
}

#[test]
fn presets_moves_the_view_by_16_steps_for_each_click() {
    for on in [0, 1] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        for (key, detents) in (0..).zip([-1, 1, 1, 5, -2]) {
            stage.turn(Knob::Presets, detents);
            stage.tap(white(key));
        }
        let steps: Vec<_> = stage.notes(on, 0).iter().map(|note| note.0).collect();
        assert_eq!(steps, [0, 17, 20, 34, 51], "track {on}");
    }
}

#[test]
fn a_clip_is_as_long_as_the_pages_of_its_notes() {
    let mut stage = drums();
    stage.turn(Knob::Presets, 1);
    stage.tap(white(3));
    stage.turn(Knob::Presets, 5);
    stage.tap(white(15));
    let steps = |stage: &Stage| {
        let view = stage.session.song().clip(clip(0, 0));
        view.settings().steps().number()
    };
    assert_eq!(steps(&stage), 64);
    stage.tap(white(15));
    assert_eq!(steps(&stage), 32, "the clip is as long as its notes need");
    stage.turn(Knob::Presets, -5);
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
    assert_eq!(second.engine_value().number(), -2);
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
fn the_key_of_a_covered_step_ends_the_longer_note_and_enters_another() {
    let mut stage = long_hit();
    assert_eq!(stage.lit_keys().0, [2]);
    stage.tap(white(4));
    assert_eq!(stage.notes(0, 0), [(2, 32, 0, 100), (4, 16, 0, 100)]);
    assert_eq!(stage.lit_keys().0, [2, 4]);
    stage.wait(1_000);
    stage.tap(white(4));
    assert_eq!(stage.notes(0, 0), [(2, 32, 0, 100)], "no second tap is due");
    stage.press(white(3));
    stage.turn(Knob::Select, 2);
    stage.release(white(3));
    assert_eq!(stage.notes(0, 0), [(2, 16, 0, 100), (3, 48, 0, 100)]);
}

#[test]
fn the_undo_takes_back_the_cut_with_the_new_note() {
    let mut stage = long_hit();
    stage.tap(white(4));
    stage.chord(button(Button::Edit), button(Button::OctaveDown));
    assert_eq!(stage.notes(0, 0), [(2, 64, 0, 100)]);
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
                stage.turn(Knob::Presets, 1);
            }
        }
        stage.turn(Knob::Presets, -3);
        stage.turn(Knob::Select, 1);
        assert_eq!(hit >= 2, refused > 0, "two hits fill a clip");
    }
    assert_eq!(stage.notes(0, 0).len() + refused as usize, 8 * 64);
    stage.draw();
}

/// Returns a drum clip of 16 steps with a note that lasts from step 14 to step 1.
fn wrapped_hit() -> Stage {
    let mut stage = drums();
    let pitch = Pitch::Note(NoteNumber::MIN);
    let length = NoteLength::new(4 * 240).unwrap();
    let note = Note::new(ClipStep::new(14).unwrap(), length, pitch);
    stage.session.edit(&Edit::Note(clip(0, 0), note)).unwrap();
    assert_eq!(steps(&stage), 16);
    stage
}

fn steps(stage: &Stage) -> u8 {
    let settings = stage.session.song().clip(clip(0, 0)).settings();
    settings.steps().number()
}

#[test]
fn a_new_step_cuts_a_note_that_goes_on_over_the_end_of_the_clip() {
    for (key, rest) in [(0, 32), (1, 48), (15, 16)] {
        let mut stage = wrapped_hit();
        stage.tap(white(key));
        let mut expected = [(14, rest, 0, 128), (key, 16, 0, 100)];
        expected.sort_unstable();
        assert_eq!(stage.notes(0, 0), expected);
        assert_eq!(steps(&stage), 16, "the clip keeps its length, key {key}");
    }
}

#[test]
fn a_knob_leaves_the_length_of_a_clip_whose_note_goes_on_over_its_end() {
    let mut stage = wrapped_hit();
    stage.press(white(14));
    stage.turn(Knob::One, -1);
    assert_eq!(stage.notes(0, 0), [(14, 64, 0, 124)]);
    assert_eq!(steps(&stage), 16);
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.notes(0, 0), [(14, 64, 0, 124)]);
    assert_eq!(steps(&stage), 16);
}

#[test]
fn the_length_of_a_step_never_changes_that_of_its_clip() {
    for on in [0, 1] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        let length = |stage: &Stage| {
            let settings = stage.session.song().clip(clip(on, 0)).settings();
            settings.steps().number()
        };
        for key in [0, 4, 8, 12, 15] {
            stage.tap(white(key));
        }
        stage.press(white(15));
        stage.turn(Knob::Select, 1);
        stage.release(white(15));
        assert_eq!(length(&stage), 16);
        assert_eq!(
            stage.notes(on, 0)[4],
            (15, 16, 0, 100),
            "it ends with the clip"
        );
        stage.turn(Knob::Presets, 1);
        stage.tap(white(3));
        stage.turn(Knob::Presets, -1);
        assert_eq!(length(&stage), 32);
        stage.press(white(12));
        stage.turn(Knob::Select, 100);
        stage.release(white(12));
        assert_eq!(stage.notes(on, 0)[3], (12, 20 * 16, 0, 100));
        assert_eq!(length(&stage), 32, "track {on}");
        stage.press(white(12));
        stage.turn(Knob::Select, -100);
        stage.release(white(12));
        assert_eq!(length(&stage), 32, "track {on}");
    }
}

#[test]
fn held_steps_end_at_the_next_held_one_and_stay() {
    for on in [0, 1] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.press(white(0));
        stage.press(white(1));
        stage.turn(Knob::Select, 1);
        stage.release(white(0));
        stage.release(white(1));
        assert_eq!(stage.notes(on, 0), [(0, 16, 0, 100), (1, 32, 0, 100)]);

        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.press(white(0));
        stage.turn(Knob::Select, 7);
        stage.press(white(4));
        stage.turn(Knob::Select, 1);
        stage.release(white(0));
        stage.release(white(4));
        assert_eq!(stage.notes(on, 0), [(0, 64, 0, 100), (4, 32, 0, 100)]);
    }
}

#[test]
fn a_cut_keeps_the_times_of_the_repeats_before_it() {
    for (steps, repeats, cut, expected) in [(8, 8, 2, 2), (8, 4, 2, 1), (4, 8, 3, 6), (8, 3, 4, 2)]
    {
        let mut stage = drums();
        stage.press(white(0));
        stage.turn(Knob::Select, steps - 1);
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::Two, repeats - 1);
        stage.release(white(0));
        stage.tap(white(cut));
        let notes = stage.raw_notes(0, 0);
        let first = notes.iter().find(|note| note.step().number() == 0).unwrap();
        assert_eq!(first.length().number(), u16::from(cut) * 240);
        assert_eq!(
            first.repeats().count(),
            expected,
            "{repeats} in {steps}, cut at {cut}"
        );
    }
}

#[test]
fn a_cut_in_a_clip_of_12_steps_keeps_its_length() {
    let mut stage = drums();
    let settings = ClipSettings::new(StepCount::new(12).unwrap(), StepLength::Sixteenth);
    let edit = Edit::Settings(clip(0, 0), settings);
    stage.session.edit(&edit).unwrap();
    let length = NoteLength::new(4 * 240).unwrap();
    let pitch = Pitch::Note(NoteNumber::MIN);
    let note = Note::new(ClipStep::new(10).unwrap(), length, pitch);
    stage.session.edit(&Edit::Note(clip(0, 0), note)).unwrap();
    stage.tap(white(1));
    assert_eq!(stage.notes(0, 0), [(1, 16, 0, 100), (10, 48, 0, 128)]);
    assert_eq!(steps(&stage), 12);
}
