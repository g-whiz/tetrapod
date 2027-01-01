//! The spectrum behind the curve of an equalizer, and the marks of its bands.

use core::array;

use vave_dsp::spectrum::LEVELS;
use vave_mod::InsertIndex;
use vave_ui::{Button, Knob, Screen};

use crate::{
    random::Random,
    stage::{Stage, button, track},
};

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
const EQ: i8 = 3;

/// Opens the page of an effect in the first slot of a track.
fn open(on: i8, kind: i8) -> Stage {
    let mut stage = Stage::with_projects();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Algorithm, kind);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Insert);
    stage.wait(200);
    stage
}

fn show(stage: &mut Stage, levels: [f32; LEVELS]) {
    stage.session.set_spectrum(levels);
    stage.session.sample_values();
}

#[test]
fn only_the_page_of_an_equalizer_asks_for_a_spectrum() {
    for kind in 1..=6 {
        let stage = open(1, kind);
        let slot = (track(1), InsertIndex::new(0).unwrap());
        let expected = (kind == EQ).then_some(slot);
        assert_eq!(stage.session.tapped_slot(), expected, "kind {kind}");
        assert_eq!(stage.session.needs_spectrum(), kind == EQ, "kind {kind}");
    }
}

#[test]
fn nothing_of_a_spectrum_stays_once_its_page_is_closed() {
    let leave: [fn(&mut Stage); 4] = [
        |stage| stage.tap(button(Button::Home)),
        |stage| stage.turn(Knob::Algorithm, 1),
        |stage| {
            stage.press(button(Button::Lfo));
            stage.turn(Knob::One, 1);
        },
        |stage| stage.session.start_anew(),
    ];
    for (number, leave) in leave.into_iter().enumerate() {
        let mut stage = open(1, EQ);
        let empty = stage.drawn_from(0);
        show(&mut stage, [-20.0; LEVELS]);
        let full = stage.drawn_from(0);
        assert!(full != empty, "the bars show");
        leave(&mut stage);
        stage.wait(1);
        assert_eq!(stage.session.tapped_slot(), None, "way {number}");
        assert!(!stage.session.needs_spectrum(), "way {number}");
        show(&mut stage, [-20.0; LEVELS]);
        match number {
            0 => stage.tap(button(Button::Edit)),
            1 => stage.turn(Knob::Algorithm, -1),
            _ => continue,
        }
        stage.wait(1);
        assert!(stage.session.tapped_slot().is_some(), "way {number}");
        assert!(stage.drawn_from(0) == empty, "way {number}");
    }
}

#[test]
fn the_spectrum_waits_until_no_knob_has_turned_for_150_ms() {
    let mut stage = open(2, EQ);
    show(&mut stage, [-30.0; LEVELS]);
    for knob in [Knob::One, Knob::Select] {
        stage.turn(knob, 1);
        let before = stage.drawn_from(0);
        for millis in 1..150 {
            stage.wait(1);
            assert_eq!(stage.session.needs_sound(), millis >= 80);
            assert!(!stage.session.needs_spectrum());
            show(&mut stage, [-10.0; LEVELS]);
        }
        assert!(stage.drawn_from(0) == before, "the bars stand still");
        stage.wait(1);
        assert!(stage.session.needs_spectrum());
    }
}

#[test]
fn the_band_that_has_turned_last_has_another_mark() {
    let mut stage = open(0, EQ);
    let mut pictures = vec![stage.drawn_from(0)];
    for knob in KNOBS {
        stage.turn(knob, 1);
        stage.turn(knob, -1);
        pictures.push(stage.drawn_from(0));
    }
    let count = pictures.len();
    pictures.sort_unstable();
    pictures.dedup();
    assert_eq!(pictures.len(), count);
}

/// A picture sends only the columns with the bars where nothing else has moved. The first of two
/// draws finishes what was begun.
#[test]
fn a_moving_spectrum_leaves_no_trace_under_random_turns_and_pauses() {
    let mut random = Random(58);
    let mut below = move |end: u32| random.below(end);
    let mut stage = open(3, EQ);
    stage.press(button(Button::Lfo));
    for knob in KNOBS {
        stage.turn(knob, 30);
    }
    stage.release(button(Button::Lfo));
    stage.wait(200);
    stage.draw();
    for step in 0..600 {
        match below(12) {
            0 => stage.turn(KNOBS[below(4) as usize], [-3, -1, 1, 3][below(4) as usize]),
            1 => {
                stage.play_without_advance(1);
                let value = [20.0, 21.0, 22.0, 23.0][below(4) as usize];
                stage.session.set_shown_values(track(3), [Some(value); 4]);
            }
            2 => stage.tap(button(Button::OctaveUp)),
            3 => stage.tap(button(Button::OctaveDown)),
            _ => {}
        }
        stage.wait(40 * below(6));
        let loudest = below(60);
        let mut level = || -f32::from(u8::try_from(loudest + below(12)).unwrap());
        show(&mut stage, array::from_fn(|_| level()));
        for _ in 0..below(20) {
            stage.draw_step();
        }
        if below(3) > 0 {
            continue;
        }
        stage.draw();
        stage.draw();
        assert!(stage.display == stage.drawn_from(0), "step {step}");
    }
}
