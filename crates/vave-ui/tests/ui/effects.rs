//! The screens of the insert effects, and those of the delay and the reverb.

use vave_ui::{Button, EffectKind, Knob, Screen};

use crate::{
    note_looks::brightness,
    stage::{Stage, button, track, white},
};

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
const KINDS: [EffectKind; 6] = [
    EffectKind::Filter,
    EffectKind::Distortion,
    EffectKind::Eq,
    EffectKind::Compressor,
    EffectKind::Gate,
    EffectKind::RingModulator,
];

/// Returns a device with the chain of a track.
fn chain(on: i8) -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Fx));
    assert_eq!(stage.interface.screen(), Screen::Inserts);
    stage
}

/// Returns the kind of each slot of a track, and whether its effect is on.
fn slots(stage: &Stage, on: u8) -> Vec<(Option<EffectKind>, bool)> {
    let slots = stage.session.effects().slots(track(on));
    slots
        .map(|(_, effect)| (effect.kind(), effect.is_on()))
        .collect()
}

/// Returns the numbers and the values of a slot.
fn values(stage: &Stage, on: u8, slot: usize) -> Vec<(u8, u16)> {
    let mut slots = stage.session.effects().slots(track(on));
    let (_, effect) = slots.nth(slot).unwrap();
    let parameters = effect.parameters();
    parameters
        .map(|(number, value)| (number, value.steps()))
        .collect()
}

fn undo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
}

fn redo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveUp));
}

#[test]
fn the_chain_puts_a_kind_into_each_slot_and_switches_it() {
    let mut stage = chain(2);
    let empty = (None, false);
    assert_eq!(slots(&stage, 2), [empty; 3]);
    assert!(!stage.is_lit(button(Button::Edit)), "a slot is empty");
    for knob in KNOBS {
        stage.turn(knob, -1);
    }
    assert_eq!(slots(&stage, 2), [empty; 3], "it has no values");

    stage.turn(Knob::Algorithm, 2);
    stage.turn(Knob::Select, 2);
    stage.turn(Knob::Algorithm, 9);
    let (drive, ring) = (EffectKind::Distortion, EffectKind::RingModulator);
    let both = [(Some(drive), true), empty, (Some(ring), true)];
    assert_eq!(slots(&stage, 2), both);
    stage.turn(Knob::Four, -3);
    let off = [both[0], empty, (Some(ring), false)];
    assert_eq!(slots(&stage, 2), off);
    stage.turn(Knob::Four, 1);
    assert_eq!(slots(&stage, 2), both);
    for on in [0, 1, 3] {
        assert_eq!(slots(&stage, on), [empty; 3], "track {on}");
    }
    stage.turn(Knob::Algorithm, -6);
    assert_eq!(slots(&stage, 2)[2], empty);
}

/// The numbers of `Mix` in the order of the kinds.
const MIXES: [usize; 6] = [5, 5, 11, 7, 6, 2];

#[test]
fn the_chain_turns_the_mix_of_the_slot_above_each_knob() {
    for ((kinds, slot), knob) in [[1, 4], [2, 5], [3, 6]].into_iter().zip(0..).zip(KNOBS) {
        for kind in kinds {
            let mut stage = chain(1);
            stage.turn(Knob::Select, i8::try_from(slot).unwrap());
            stage.turn(Knob::Algorithm, kind);
            stage.turn(Knob::Select, -2);
            let place = MIXES[usize::try_from(kind).unwrap() - 1];
            let start = values(&stage, 1, slot);
            stage.turn(knob, if kind == 6 { 30 } else { -30 });
            let turned = values(&stage, 1, slot);
            assert_ne!(turned[place], start[place]);
            let differs = turned.iter().zip(&start).filter(|(new, old)| new != old);
            assert_eq!(differs.count(), 1, "kind {kind}");

            stage.turn(Knob::Select, i8::try_from(slot).unwrap());
            stage.turn(Knob::Four, -1);
            let off = values(&stage, 1, slot);
            stage.turn(knob, 5);
            assert_eq!(values(&stage, 1, slot), off, "it is off");
            undo(&mut stage);
            undo(&mut stage);
            assert_eq!(values(&stage, 1, slot), start);
        }
    }
}

/// The way of the sound past the first slot becomes brighter as its mix falls, and that through
/// the slot darker.
#[test]
fn a_mix_shows_on_the_way_of_the_sound() {
    let mut stage = chain(1);
    stage.turn(Knob::Algorithm, 1);
    let way = |stage: &Stage| {
        let picture = stage.drawn_from(0);
        [(30, 19), (16, 30)].map(|(column, row)| brightness(picture[row * 240 + column]))
    };
    let mut last = way(&stage);
    let [whole_past, whole_through] = last;
    for _ in 0..4 {
        stage.turn(Knob::One, -12);
        let [past, through] = way(&stage);
        assert!(
            past > last[0] && through < last[1],
            "{last:?}, then {past} and {through}"
        );
        last = [past, through];
    }
    stage.turn(Knob::One, -12);
    assert_eq!(way(&stage), [whole_through, whole_past], "at 0%");
}

#[test]
fn each_page_gives_each_knob_its_value() {
    let pages: [&[[u8; 4]]; 6] = [
        &[[1, 2, 3, 4], [0, 0, 0, 5]],
        &[[2, 3, 4, 5], [6, 0, 0, 0]],
        &[[2, 4, 7, 10], [1, 3, 6, 9], [0, 5, 8, 11], [12, 13, 14, 15]],
        &[[1, 2, 3, 6], [4, 5, 0, 7]],
        &[[1, 3, 4, 5], [2, 0, 0, 6]],
        &[[1, 2, 0, 0]],
    ];
    for ((detents, kind), pages) in (1..).zip(KINDS).zip(pages) {
        let mut stage = chain(1);
        stage.turn(Knob::Algorithm, detents);
        assert_eq!(slots(&stage, 1)[0], (Some(kind), true));
        stage.tap(button(Button::Edit));
        assert_eq!(stage.interface.screen(), Screen::Insert);
        for (place, page) in pages.iter().enumerate() {
            let lit = [Button::OctaveDown, Button::OctaveUp].map(|side| stage.is_lit(button(side)));
            assert_eq!(lit, [place > 0, place + 1 < pages.len()], "{kind:?}");
            for (knob, number) in KNOBS.into_iter().zip(page) {
                let mut changed = Vec::new();
                for detents in [1, -2, 1] {
                    let before = values(&stage, 1, 0);
                    stage.turn(knob, detents);
                    let pairs = before.iter().zip(values(&stage, 1, 0));
                    changed.extend(pairs.filter(|(old, new)| *old != new).map(|(old, _)| old.0));
                }
                changed.dedup();
                let expected: Vec<u8> = Some(*number)
                    .filter(|number| *number > 0)
                    .into_iter()
                    .collect();
                assert_eq!(changed, expected, "{kind:?}, page {place}, {knob:?}");
            }
            stage.tap(button(Button::OctaveUp));
        }
    }
}

/// The picture leaves out the knobs. A gain that a type does not have moves nothing there.
#[test]
fn each_type_of_a_band_has_its_own_curve_and_undo_brings_it_back() {
    let mut stage = chain(1);
    stage.turn(Knob::Algorithm, 3);
    stage.tap(button(Button::Edit));
    for knob in KNOBS {
        stage.turn(knob, 20);
    }
    let picture = |stage: &Stage| stage.drawn_from(0)[..240 * 130].to_vec();
    for (column, knob) in KNOBS.into_iter().enumerate() {
        let is_edge = column % 3 == 0;
        let start = values(&stage, 1, 0);
        stage.turn(knob, 1);
        undo(&mut stage);
        assert_eq!(values(&stage, 1, 0), start);
        let first = picture(&stage);
        let mut pictures = vec![first.clone()];
        for kind in 1..4 {
            for _ in 0..3 {
                stage.tap(button(Button::OctaveUp));
            }
            stage.turn(knob, 1);
            for _ in 0..3 {
                stage.tap(button(Button::OctaveDown));
            }
            let before = picture(&stage);
            stage.turn(knob, -9);
            let has_gain = !is_edge && kind == 1;
            assert_eq!(picture(&stage) != before, has_gain, "{knob:?}, type {kind}");
            stage.turn(knob, 9);
            pictures.push(before);
        }
        pictures.sort_unstable();
        pictures.dedup();
        assert_eq!(pictures.len(), 4, "{knob:?}");
        while values(&stage, 1, 0) != start {
            undo(&mut stage);
        }
        assert_eq!(picture(&stage), first);
    }
}

#[test]
fn select_chooses_the_type_of_a_distortion_and_undo_brings_it_back() {
    let mut stage = chain(1);
    stage.turn(Knob::Algorithm, 2);
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::OctaveUp));
    let start = values(&stage, 1, 0);
    let mut pictures = vec![stage.drawn_from(0)];
    for _ in 0..7 {
        stage.turn(Knob::Select, 1);
        pictures.push(stage.drawn_from(0));
        assert_eq!(values(&stage, 1, 0)[2..], start[2..]);
    }
    let last = values(&stage, 1, 0);
    assert_eq!(last[1], (1, 30_720));
    stage.turn(Knob::Select, 1);
    assert_eq!(values(&stage, 1, 0), last);
    pictures.sort_unstable();
    pictures.dedup();
    assert_eq!(pictures.len(), 8);
    undo(&mut stage);
    assert_ne!(values(&stage, 1, 0), last);

    stage.turn(Knob::Algorithm, 1);
    let eq = values(&stage, 1, 0);
    stage.turn(Knob::Select, 3);
    assert_eq!(values(&stage, 1, 0), eq, "only a distortion has a type");
}

#[test]
fn a_detent_of_decibels_is_half_of_one() {
    let mut stage = chain(1);
    stage.turn(Knob::Algorithm, 4);
    stage.tap(button(Button::Edit));
    stage.turn(Knob::One, -24);
    let threshold = 32_768.0 * (1.0 - 12.0 / 60.0);
    let (number, steps) = values(&stage, 1, 0)[1];
    assert_eq!(number, 1);
    assert!((f32::from(steps) - threshold).abs() < 1.0, "{steps}");
}

#[test]
fn the_undo_brings_an_effect_back_with_its_values() {
    let mut stage = chain(2);
    stage.turn(Knob::Algorithm, 3);
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::OctaveUp));
    stage.turn(Knob::Four, -12);
    stage.tap(button(Button::OctaveUp));
    stage.turn(Knob::Two, 5);
    let eq = values(&stage, 2, 0);
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(slots(&stage, 2)[0].0, Some(EffectKind::Compressor));
    let compressor = values(&stage, 2, 0);

    undo(&mut stage);
    assert_eq!(values(&stage, 2, 0), eq);
    redo(&mut stage);
    assert_eq!(values(&stage, 2, 0), compressor);
    undo(&mut stage);
    undo(&mut stage);
    undo(&mut stage);
    let mut knob = values(&stage, 2, 0);
    let before = knob[9].1;
    stage.turn(Knob::Four, 1);
    knob[9].1 = values(&stage, 2, 0)[9].1;
    assert_ne!(knob[9].1, before);
    assert_eq!(
        values(&stage, 2, 0),
        knob,
        "the page with the frequencies shows"
    );
    undo(&mut stage);
    undo(&mut stage);
    assert_eq!(slots(&stage, 2)[0], (None, false));
    assert_eq!(stage.interface.screen(), Screen::Inserts);
}

#[test]
fn the_undo_of_the_switch_and_of_a_whole_step_with_a_held_key_works() {
    let mut stage = chain(2);
    stage.press(white(0));
    stage.turn(Knob::Algorithm, 1);
    stage.turn(Knob::Four, -1);
    stage.turn(Knob::Algorithm, 1);
    stage.turn(Knob::Four, -1);
    stage.release(white(0));
    let after = slots(&stage, 2);
    assert_eq!(after[0], (Some(EffectKind::Distortion), false));
    undo(&mut stage);
    assert_eq!(slots(&stage, 2), [(None, false); 3]);
    redo(&mut stage);
    assert_eq!(slots(&stage, 2), after);
}

#[test]
fn fx_and_home_lead_through_the_levels() {
    let mut stage = chain(3);
    let fx = button(Button::Fx);
    assert!(!stage.is_lit(fx), "its screen is open");
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage.chord(button(Button::Seq), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Steps);
    assert!(stage.is_lit(fx));
    stage.tap(fx);
    assert_eq!(stage.interface.screen(), Screen::Inserts);
    stage.turn(Knob::Algorithm, 1);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Insert);
    assert!(!stage.is_lit(fx));
    stage.turn(Knob::Algorithm, -9);
    let first = (Some(EffectKind::Filter), true);
    assert_eq!(slots(&stage, 3)[0], first, "a page keeps an effect");
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Inserts);
}

#[test]
fn the_keys_play_the_track_on_the_screens_of_its_effects() {
    let mut stage = chain(0);
    stage.press(white(5));
    assert_eq!(stage.starts_within(50), [(0, 5)]);
    assert_eq!(stage.lit_keys(), (vec![5], vec![]));
    stage.release(white(5));
}

#[test]
fn the_sends_open_from_the_mixer_and_take_every_value() {
    let mut stage = Stage::with_demo();
    stage.tap(crate::stage::black(1));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.tap(button(Button::Fx));
    assert_eq!(stage.interface.screen(), Screen::Sends);
    let sends = |stage: &Stage| {
        let sends = stage.session.effects().sends();
        sends.map(|(_, value)| value.steps()).collect::<Vec<_>>()
    };
    let start = sends(&stage);
    for (page, knobs) in [(0, 4), (4, 2)] {
        for (place, knob) in KNOBS.into_iter().take(knobs).enumerate() {
            let before = sends(&stage);
            stage.turn(knob, -3);
            let mut expected = before.clone();
            expected[page + place] = sends(&stage)[page + place];
            assert_ne!(expected, before);
            assert_eq!(sends(&stage), expected);
        }
        stage.tap(button(Button::OctaveUp));
    }
    for _ in 0..6 {
        undo(&mut stage);
    }
    assert_eq!(sends(&stage), start);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
}

fn assert_strips_fit(stage: &Stage) {
    let picture = stage.drawn_from(0);
    for first in -7..0 {
        assert!(
            stage.drawn_from(first) == picture,
            "strips from row {first}"
        );
    }
}

#[test]
fn every_kind_has_another_picture() {
    let mut stage = chain(2);
    let mut pictures = vec![stage.drawn_from(0)];
    assert_strips_fit(&stage);
    for _ in KINDS {
        stage.turn(Knob::Algorithm, 1);
        for _ in 0..2 {
            pictures.push(stage.drawn_from(0));
            assert_strips_fit(&stage);
            stage.turn(Knob::Four, -1);
        }
        stage.turn(Knob::Four, 1);
        stage.turn(Knob::One, -1);
        assert_strips_fit(&stage);
        stage.tap(button(Button::Edit));
        pictures.push(stage.drawn_from(0));
        assert_strips_fit(&stage);
        stage.tap(button(Button::Home));
    }
    let count = pictures.len();
    pictures.sort_unstable();
    pictures.dedup();
    assert_eq!(pictures.len(), count);
}
