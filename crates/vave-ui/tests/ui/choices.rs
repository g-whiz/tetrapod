//! How PRESETS and ALGORITHM choose the type and the engine of a drum hit.

use vave_mod::Norm;
use vave_ui::{Button, HitIndex, HitKind, Knob, Screen};

use crate::stage::{Stage, button, white};

/// The number of entries in the list of what a hit can play.
const ENTRIES: u8 = 95;

/// Returns a stage with the first screen of the drum track.
fn kit() -> Stage {
    let mut stage = Stage::new();
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage
}

fn sound(stage: &Stage, hit: u8) -> u8 {
    let kit = stage.session.sounds().kit();
    kit.stored(16 * hit).choice(ENTRIES)
}

fn values(stage: &Stage, hit: u8) -> Vec<Norm> {
    let kit = stage.session.sounds().kit();
    (16 * hit..16 * hit + 15)
        .map(|number| kit.stored(number))
        .collect()
}

/// Turns a knob by single clicks until the sound stays as it is, and returns every sound on the
/// way.
fn sounds_of(stage: &mut Stage, knob: Knob, hit: u8) -> Vec<u8> {
    let mut sounds = vec![sound(stage, hit)];
    loop {
        stage.turn(knob, 1);
        let new = sound(stage, hit);
        if sounds.last() == Some(&new) {
            return sounds;
        }
        sounds.push(new);
    }
}

#[test]
fn presets_goes_through_the_types_and_algorithm_through_their_engines() {
    let mut stage = kit();
    stage.turn(Knob::Algorithm, -1);
    let types = sounds_of(&mut stage, Knob::Presets, 0);
    assert_eq!(types, [66, 70, 79, 75, 76, 77, 68, 72, 74, 78]);
    stage.turn(Knob::Presets, -100);
    let engines = [
        &[66, 67, 81][..],
        &[70, 71, 82, 90],
        &[79, 80, 91],
        &[75, 83, 92],
        &[76, 84, 93],
        &[77, 85, 94],
        &[68, 69, 86],
        &[72, 73, 87],
        &[74, 88],
        &[78, 89],
    ];
    for engines in engines {
        assert_eq!(sounds_of(&mut stage, Knob::Algorithm, 0), engines);
        stage.turn(Knob::Algorithm, -100);
        assert_eq!(sound(&stage, 0), engines[0]);
        stage.turn(Knob::Presets, 1);
    }
}

#[test]
fn a_new_type_keeps_the_engine_if_it_can() {
    let mut stage = kit();
    assert_eq!(sound(&stage, 0), 67, "the kick of the 909");
    stage.turn(Knob::Presets, 1);
    assert_eq!(sound(&stage, 0), 71, "the snare of the 909");
    stage.turn(Knob::Presets, 2);
    assert_eq!(sound(&stage, 0), 75, "the 909 has no hi-hat");
}

#[test]
fn a_new_sound_has_its_own_values_and_keeps_the_place_in_the_mix() {
    let mut stage = kit();
    for (knob, detents) in [(Knob::Two, 9), (Knob::Three, 2), (Knob::Four, -7)] {
        stage.turn(knob, detents);
    }
    let old = values(&stage, 0);
    let others = values(&stage, 1);
    stage.turn(Knob::Algorithm, 1);
    let new = values(&stage, 0);
    for number in [10, 11, 14] {
        assert_eq!(new[number], old[number], "{number}");
    }
    let is_new = |number: &usize| new[*number] != old[*number];
    assert_eq!((0..15).filter(is_new).count(), 12);
    assert_eq!(values(&stage, 1), others);
}

#[test]
fn an_undo_brings_back_every_value_from_before_the_turn() {
    let mut stage = kit();
    stage.tap(white(1));
    stage.tap(button(Button::Edit));
    stage.turn(Knob::Two, 5);
    stage.tap(button(Button::Home));
    let old = values(&stage, 1);
    stage.turn(Knob::Presets, 1);
    stage.turn(Knob::Presets, 1);
    let of_type = values(&stage, 1);
    stage.turn(Knob::Algorithm, 1);
    stage.turn(Knob::Algorithm, 1);
    let of_engine = values(&stage, 1);
    assert!(old != of_type && of_type != of_engine);
    stage.tap(white(4));
    let mut go = |to| stage.chord(button(Button::Edit), button(to));
    go(Button::OctaveDown);
    assert_eq!(values(&stage, 1), of_type);
    let mut other = stage.fork();
    other.turn(Knob::Two, 1);
    assert_ne!(values(&other, 1), of_type, "the undo selects its hit");
    let mut go = |to| stage.chord(button(Button::Edit), button(to));
    go(Button::OctaveDown);
    assert_eq!(values(&stage, 1), old);
    let mut go = |to| stage.chord(button(Button::Edit), button(to));
    go(Button::OctaveUp);
    go(Button::OctaveUp);
    assert_eq!(values(&stage, 1), of_engine);
}

#[test]
fn on_the_pages_only_algorithm_chooses() {
    let mut stage = kit();
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Sound);
    let old = values(&stage, 0);
    stage.turn(Knob::Presets, 1);
    assert_eq!(values(&stage, 0), old);
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(sound(&stage, 0), 81);
    assert_eq!(stage.interface.screen(), Screen::Sound);
}

#[test]
fn no_other_track_and_no_other_screen_changes_a_hit() {
    let mut stage = Stage::new();
    let old = stage.session.sounds().kit().clone();
    let turn = |stage: &mut Stage| {
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::Algorithm, 1);
        assert_eq!(*stage.session.sounds().kit(), old);
    };
    turn(&mut stage);
    for track in 0..4 {
        stage.open(track, 0);
        turn(&mut stage);
        stage.tap(button(Button::Home));
        if track > 0 {
            stage.tap(button(Button::Edit));
            assert_eq!(stage.interface.screen(), Screen::Track);
            turn(&mut stage);
            stage.tap(button(Button::Home));
            if stage.interface.screen() != Screen::Overview {
                stage.tap(button(Button::Home));
            }
        }
    }
}

#[test]
fn a_new_sound_plays_once_and_a_fast_turn_plays_it_ten_times_a_second_at_most() {
    let mut stage = kit();
    stage.tap(white(5));
    stage.play(200);
    stage.starts.clear();
    stage.turn(Knob::Presets, 1);
    assert_eq!(stage.starts_within(500), [(0, 5)]);
    stage.starts.clear();
    for _ in 0..20 {
        stage.turn(Knob::Presets, -1);
        stage.turn(Knob::Presets, 1);
        stage.play(10);
    }
    stage.play(300);
    let count = stage.starts.len();
    assert!((2..=4).contains(&count), "{count}");
    stage.turn(Knob::Algorithm, -100);
    stage.play(500);
    stage.starts.clear();
    stage.turn(Knob::Algorithm, -1);
    assert_eq!(stage.starts_within(500), [], "the sound is the same");
}

#[test]
fn a_running_clip_plays_the_new_sound_instead_of_an_extra_hit() {
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.tap(white(0));
    stage.tap(button(Button::Seq));
    stage.tap(button(Button::Play));
    stage.play(300);
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage.starts.clear();
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(stage.starts_within(300), [], "the clip holds the hit");
    stage.tap(white(1));
    stage.play(100);
    stage.starts.clear();
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(stage.starts_within(300), [(0, 1)], "no clip holds the hit");
}

#[test]
fn the_page_in_view_exists_for_every_engine() {
    let mut stage = kit();
    stage.tap(white(1));
    stage.tap(button(Button::Edit));
    for _ in 0..3 {
        stage.tap(button(Button::OctaveUp));
    }
    let kind = |stage: &Stage| {
        let kit = stage.session.sounds().kit();
        kit.kind(HitIndex::new(1).unwrap())
    };
    for expected in [HitKind::Fm, HitKind::Noise, HitKind::Noise] {
        stage.turn(Knob::Algorithm, 1);
        assert_eq!(kind(&stage), expected);
        stage.draw();
        let level = values(&stage, 1)[10];
        stage.turn(Knob::Four, -1);
        assert!(values(&stage, 1)[10] < level, "the last page has the level");
    }
}

#[test]
fn an_undo_and_a_redo_bring_back_all_values_of_a_step_in_any_order() {
    let change =
        |stage: &mut Stage, knob: Knob| stage.turn(knob, if knob == Knob::Two { 9 } else { 1 });
    let orders = [
        &[Knob::Two, Knob::Algorithm][..],
        &[Knob::Algorithm, Knob::Two],
        &[Knob::Two, Knob::Algorithm, Knob::Two],
        &[Knob::Algorithm, Knob::Two, Knob::Algorithm],
    ];
    for page in 0..2 {
        for order in orders {
            let mut stage = kit();
            stage.tap(white(1));
            stage.tap(button(Button::Edit));
            for _ in 0..page {
                stage.tap(button(Button::OctaveUp));
            }
            let old = values(&stage, 1);
            stage.press(white(1));
            for knob in order {
                let before = values(&stage, 1);
                change(&mut stage, *knob);
                assert_ne!(values(&stage, 1), before, "{knob:?} of {order:?}");
            }
            stage.release(white(1));
            let new = values(&stage, 1);
            for _ in 0..2 {
                stage.chord(button(Button::Edit), button(Button::OctaveDown));
                assert_eq!(values(&stage, 1), old, "undo of {order:?}");
                stage.chord(button(Button::Edit), button(Button::OctaveUp));
                assert_eq!(values(&stage, 1), new, "redo of {order:?}");
            }
        }
    }
}

#[test]
fn a_waiting_preview_ends_with_a_press_and_with_another_hit() {
    let heard = |stage: &mut Stage| {
        stage.play(150);
        stage.play(150);
        stage.starts.clone()
    };
    let mut waiting = kit();
    waiting.tap(white(5));
    waiting.play(500);
    waiting.turn(Knob::Presets, 1);
    waiting.play(10);
    waiting.turn(Knob::Presets, 1);
    waiting.starts.clear();
    assert_eq!(heard(&mut waiting.fork()), [(0, 5)]);
    let mut stage = waiting.fork();
    stage.turn(Knob::Select, 1);
    assert_eq!(heard(&mut stage), [], "SELECT");
    for name in [Button::Home, Button::Edit] {
        let mut stage = waiting.fork();
        stage.tap(button(name));
        assert_eq!(heard(&mut stage), [], "{name:?}");
    }
    let mut stage = waiting.fork();
    stage.press(white(2));
    assert_eq!(heard(&mut stage), [(0, 2)]);
}

#[test]
fn env_opens_the_decay_of_every_engine() {
    let mut stage = kit();
    stage.tap(white(1));
    for (expected, decay) in [(HitKind::Fm, 9), (HitKind::Noise, 12)] {
        stage.turn(Knob::Algorithm, 1);
        let hit = HitIndex::new(1).unwrap();
        assert_eq!(stage.session.sounds().kit().kind(hit), expected);
        assert!(stage.is_lit(button(Button::Env)));
        stage.tap(button(Button::Env));
        assert_eq!(stage.interface.screen(), Screen::Sound);
        let old = values(&stage, 1)[decay];
        for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
            stage.turn(knob, 1);
            stage.turn(knob, -2);
        }
        assert_ne!(values(&stage, 1)[decay], old, "{expected:?}");
        stage.tap(button(Button::Home));
    }
}
