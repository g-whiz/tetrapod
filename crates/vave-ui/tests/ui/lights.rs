//! Which controls are lit on each screen.

use vave_seq::{ClipSettings, Edit, StepCount, StepLength};
use vave_ui::{Button, Control, Knob, Screen};

use crate::stage::{Stage, black, button, clip, white};

fn octave_lights(stage: &Stage) -> (bool, bool) {
    let lit = |name| stage.is_lit(button(name));
    (lit(Button::OctaveDown), lit(Button::OctaveUp))
}

/// A quarter note at 165 BPM lasts 364 ms.
const BEAT_MILLIS: u32 = 364;

/// Returns how often the light of a control goes on in four beats.
fn flashes(stage: &mut Stage, control: Control) -> usize {
    let mut seen = vec![stage.is_lit(control)];
    for _ in 0..4 * BEAT_MILLIS / 13 {
        stage.play(12);
        seen.push(stage.is_lit(control));
    }
    seen.windows(2).filter(|pair| !pair[0] && pair[1]).count()
}

#[test]
fn the_overview_lights_the_clips_with_notes_and_its_own_screen_key() {
    let mut stage = Stage::new();
    assert_eq!(stage.lit_keys(), (vec![], vec![0]));
    vave_ui::fill_with_demo(&mut stage.session).unwrap();
    let clip = Edit::Clear(clip(1, 2));
    stage.session.edit(&clip).unwrap();
    let filled: Vec<u8> = (0..16).filter(|key| *key != 6).collect();
    assert_eq!(stage.lit_keys(), (filled.clone(), vec![0]));
    assert!(stage.is_lit(button(Button::Play)));
    stage.tap(black(6));
    stage.play(50);
    assert_eq!(stage.lit_keys(), (filled, vec![0, 6]));
    assert!(stage.is_lit(button(Button::Play)));
    stage.press(black(10));
    assert_eq!(stage.lit_keys().1, [0, 6, 10]);
    stage.release(black(10));
    assert_eq!(octave_lights(&stage), (false, false));
}

#[test]
fn a_clip_flashes_with_the_beat_and_twice_as_fast_while_it_waits() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(20);
    assert!((3..=4).contains(&flashes(&mut stage, white(0))));
    assert_eq!(flashes(&mut stage, white(1)), 0);
    for key in [1, 4] {
        let mut stage = Stage::with_demo();
        stage.tap(black(6));
        stage.play(20);
        stage.tap(white(key));
        assert!(
            (6..=8).contains(&flashes(&mut stage, white(key))),
            "key {key}"
        );
    }
}

#[test]
fn a_waiting_scene_blinks_with_its_clips() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(50);
    stage.tap(black(7));
    let mut seen = Vec::new();
    for _ in 0..20 {
        seen.push((stage.is_lit(black(7)), stage.is_lit(white(1))));
        stage.play(40);
    }
    assert!(seen.contains(&(true, true)) && seen.contains(&(false, false)));
    assert!(seen.iter().all(|(scene, clip)| scene == clip));
}

#[test]
fn the_mixer_lights_mutes_solos_and_throws() {
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    assert_eq!(stage.lit_keys(), (vec![], vec![1]));
    stage.tap(white(0));
    stage.tap(white(5));
    stage.press(white(10));
    stage.press(white(15));
    assert_eq!(stage.lit_keys().0, [0, 5, 10, 15]);
    stage.release(white(10));
    stage.release(white(15));
    assert_eq!(stage.lit_keys().0, [0, 5]);
}

#[test]
fn a_step_editor_pulses_the_black_key_of_the_selected_sound() {
    for (on, turns, pulsing, solid) in [
        (0, 3, vec![3], vec![0, 1, 2, 4, 5, 6, 7]),
        (1, 3, vec![3, 8], vec![0, 1, 2, 4, 5, 6, 7, 9]),
        (1, 12, vec![4, 9], vec![0, 1, 2, 3, 5, 6, 7, 8]),
    ] {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.turn(Knob::Select, turns);
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for _ in 0..25 {
            stage.wait(100);
            seen.push(stage.lit_keys().1);
        }
        let is_lit = |key: u8| seen.iter().filter(|lit| lit.contains(&key)).count();
        let always: Vec<u8> = (0..11).filter(|key| is_lit(*key) == 25).collect();
        let sometimes: Vec<u8> = (0..11)
            .filter(|key| (1..25).contains(&is_lit(*key)))
            .collect();
        assert_eq!((sometimes, always), (pulsing, solid), "track {on}, {turns}");
    }
}

#[test]
fn a_step_editor_lights_the_steps_of_the_selected_sound() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(4));
    stage.turn(Knob::Select, 1);
    stage.tap(white(6));
    assert_eq!(stage.lit_keys().0, [6]);
    stage.turn(Knob::Select, -1);
    assert_eq!(stage.lit_keys().0, [4]);
    stage.turn(Knob::Presets, 1);
    assert_eq!(stage.lit_keys().0, []);
}

#[test]
fn the_octave_lights_show_the_set_of_chops_and_stay_dark_for_drums() {
    for page in 0..4 {
        for (on, sets) in [
            (0, [(false, false); 2]),
            (1, [(false, true), (true, false)]),
        ] {
            let mut stage = Stage::new();
            stage.open(on, 0);
            stage.turn(Knob::Presets, page);
            assert_eq!(octave_lights(&stage), sets[0], "track {on}, page {page}");
            stage.tap(button(Button::OctaveUp));
            assert_eq!(octave_lights(&stage), sets[1], "track {on}, page {page}");
            stage.tap(button(Button::OctaveDown));
            assert_eq!(octave_lights(&stage), sets[0], "track {on}, page {page}");
        }
    }
}

#[test]
fn edit_lights_the_octave_buttons_for_the_undo_in_every_step_editor() {
    for on in 0..4 {
        let mut stage = Stage::new();
        stage.open(on, 0);
        stage.tap(white(0));
        stage.press(button(Button::Edit));
        assert_eq!(octave_lights(&stage), (true, false), "track {on}");
        stage.tap(button(Button::OctaveDown));
        assert_eq!(stage.notes(on, 0), [], "track {on}");
        assert_eq!(octave_lights(&stage), (false, true), "track {on}");
        stage.tap(button(Button::OctaveUp));
        assert_eq!(stage.notes(on, 0).len(), 1, "track {on}");
    }
}

#[test]
fn the_step_that_plays_inverts_its_light() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(0));
    stage.tap(button(Button::Play));
    stage.play(10);
    assert_eq!(stage.lit_keys().0, []);
    stage.play(140);
    assert_eq!(stage.lit_keys().0, [0, 1]);
}

#[test]
fn a_melody_lights_the_notes_at_the_selected_step() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    assert_eq!(octave_lights(&stage), (true, true));
    stage.press(white(0));
    stage.press(black(3));
    stage.turn(Knob::Select, 1);
    stage.release(white(0));
    stage.release(black(3));
    assert_eq!(stage.lit_keys(), (vec![0], vec![3]));
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.lit_keys(), (vec![], vec![]));
}

#[test]
fn the_octave_lights_go_out_at_the_ends_of_the_range_of_the_keys() {
    for screen in [Screen::Steps, Screen::Track] {
        let mut stage = Stage::new();
        stage.open(2, 0);
        if screen == Screen::Track {
            stage.tap(button(Button::Seq));
        }
        assert_eq!(stage.interface.screen(), screen);
        assert_eq!(octave_lights(&stage), (true, true));
        stage.tap(button(Button::OctaveDown));
        assert_eq!(octave_lights(&stage), (false, true), "the lowest octave");
        for _ in 0..6 {
            assert!(stage.is_lit(button(Button::OctaveUp)));
            stage.tap(button(Button::OctaveUp));
        }
        assert_eq!(octave_lights(&stage), (true, false), "the highest octave");
    }
}

#[test]
fn a_track_lights_the_keys_that_are_down() {
    let mut stage = Stage::new();
    stage.turn(Knob::Select, 2);
    stage.tap(button(Button::Edit));
    stage.press(white(3));
    stage.press(black(7));
    assert_eq!(stage.lit_keys(), (vec![3], vec![7]));
    stage.release(white(3));
    assert_eq!(stage.lit_keys(), (vec![], vec![7]));
}

#[test]
fn a_clip_with_long_steps_flashes_with_the_beat_too() {
    for (steps, length) in [
        (8, StepLength::Quarter),
        (12, StepLength::EighthTriplet),
        (16, StepLength::Sixteenth),
    ] {
        let mut stage = Stage::with_demo();
        let steps = StepCount::new(steps).unwrap();
        let settings = ClipSettings::new(steps, length);
        let edit = Edit::Settings(clip(0, 0), settings);
        stage.session.edit(&edit).unwrap();
        stage.tap(white(0));
        stage.play(20);
        assert_eq!(flashes(&mut stage, white(0)), 4, "{length:?}");
    }
}
