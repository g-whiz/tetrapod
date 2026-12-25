//! The screens that shape the sounds of the synthesizers and of the drum kit.

use vave_ui::{Button, Knob, Screen};

use crate::stage::{Stage, button, track, white};

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];

/// Returns a device with the first screen of a track.
fn first_screen(on: i8) -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Edit));
    stage
}

/// Returns the values of a synthesizer: its parameters from 0, those of the filter envelope
/// from 100, and how far this envelope opens the filter as 200.
fn values(stage: &Stage, on: u8) -> Vec<(u8, u16)> {
    let sound = stage.session.sounds().synthesizer(track(on)).unwrap();
    let parameters = sound.parameters();
    let envelope = sound
        .envelope()
        .map(|(number, value)| (100 + number, value));
    let opening = sound.opening().steps().cast_unsigned();
    parameters
        .chain(envelope)
        .map(|(number, value)| (number, value.steps()))
        .chain([(200, opening)])
        .collect()
}

/// Turns each knob in both directions and returns the number of the value that it changes.
fn turned_values(stage: &mut Stage) -> [Option<u8>; 4] {
    KNOBS.map(|knob| {
        let mut changed = Vec::new();
        for detents in [1, -2, 1] {
            let before = values(stage, 2);
            stage.turn(knob, detents);
            let after = values(stage, 2);
            let pairs = before.iter().zip(&after);
            changed.extend(pairs.filter(|(old, new)| old != new).map(|(old, _)| old.0));
        }
        changed.dedup();
        assert!(changed.len() < 2, "{knob:?} changes {changed:?}");
        changed.first().copied()
    })
}

#[test]
fn the_pages_of_a_synthesizer_give_each_knob_its_value() {
    let mut stage = first_screen(2);
    assert_eq!(stage.interface.screen(), Screen::Track);
    assert_eq!(
        turned_values(&mut stage),
        [Some(5), Some(8), Some(13), Some(22)],
        "the main values of the cards"
    );
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Sound);
    let pages = [
        [Some(0), Some(1), Some(2), Some(3)],
        [Some(6), Some(4), Some(5), None],
        [Some(7), Some(8), Some(9), Some(200)],
        [Some(100), Some(102), Some(103), Some(104)],
        [Some(10), Some(11), Some(12), Some(13)],
        [Some(19), Some(20), Some(15), None],
        [Some(14), Some(21), Some(22), Some(23)],
        [Some(16), Some(17), Some(18), None],
    ];
    for (number, page) in (1..).zip(pages) {
        assert_eq!(turned_values(&mut stage), page, "page {number}");
        assert_eq!(stage.is_lit(button(Button::OctaveDown)), number > 1);
        assert_eq!(stage.is_lit(button(Button::OctaveUp)), number < 8);
        stage.tap(button(Button::OctaveUp));
    }
    assert_eq!(
        turned_values(&mut stage),
        pages[7],
        "no page follows the last"
    );
}

#[test]
fn edit_opens_the_first_page_of_the_selected_card_and_home_leads_back_to_it() {
    let first_values = [Some(0), Some(7), Some(10), Some(14)];
    for (card, first) in (0..).zip(first_values) {
        let mut stage = first_screen(2);
        stage.turn(Knob::Select, card);
        stage.tap(button(Button::Edit));
        assert_eq!(turned_values(&mut stage)[0], first);
        stage.tap(button(Button::Home));
        assert_eq!(stage.interface.screen(), Screen::Track);
        stage.tap(button(Button::Edit));
        assert_eq!(turned_values(&mut stage)[0], first);
    }
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    for _ in 0..3 {
        stage.tap(button(Button::OctaveUp));
    }
    stage.tap(button(Button::Home));
    stage.tap(button(Button::Edit));
    assert_eq!(
        turned_values(&mut stage)[0],
        Some(7),
        "the card of the last page is selected"
    );
}

#[test]
fn both_synthesizers_have_their_own_values() {
    let mut stage = first_screen(3);
    let (bass, pads) = (values(&stage, 2), values(&stage, 3));
    assert_ne!(bass, pads);
    stage.turn(Knob::Two, 5);
    assert_eq!(values(&stage, 2), bass);
    assert_ne!(values(&stage, 3), pads);
}

#[test]
fn the_keys_play_on_the_pages_of_a_synthesizer() {
    let mut stage = first_screen(2);
    let low = {
        stage.press(white(0));
        let starts = stage.starts_within(10);
        stage.tap(button(Button::Edit));
        assert_eq!(
            stage.interface.screen(),
            Screen::Sound,
            "also while a note sounds"
        );
        stage.release(white(0));
        starts
    };
    stage.tap(button(Button::OctaveUp));
    stage.press(white(0));
    assert_eq!(
        stage.starts_within(10),
        low,
        "a page does not move the octave"
    );
    stage.release(white(0));
    stage.play(10);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn a_detent_leads_to_a_round_number_and_the_ends_hold() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    let value = |stage: &Stage, number: u8| {
        let mut values = values(stage, 2).into_iter();
        values.find(|(other, _)| *other == number).unwrap().1
    };
    let width = |percent: u32| u16::try_from(((percent - 5) * 32_768 + 45) / 90).unwrap();
    stage.turn(Knob::Four, 1);
    assert_eq!(value(&stage, 3), width(52));
    stage.turn(Knob::Four, 100);
    assert_eq!(value(&stage, 3), 32_768);
    stage.turn(Knob::Four, i8::MIN);
    assert_eq!(value(&stage, 3), 0);

    stage.tap(button(Button::OctaveUp));
    let interval = value(&stage, 4);
    stage.turn(Knob::Two, 12);
    stage.turn(Knob::Two, -12);
    assert_eq!(value(&stage, 4), interval, "a semitone for each detent");
    stage.turn(Knob::Two, 12);
    assert_eq!(value(&stage, 4), 16_384, "an octave up is the unison");
}

#[test]
fn an_undo_brings_a_value_back_and_shows_its_page() {
    let mut stage = first_screen(2);
    let start = values(&stage, 2);
    stage.tap(button(Button::Edit));
    let first_page = stage.drawn_from(0);
    stage.turn(Knob::Four, 3);
    stage.turn(Knob::Four, 4);
    let changed = values(&stage, 2);
    for _ in 0..5 {
        stage.tap(button(Button::OctaveUp));
    }
    stage.chord(button(Button::Edit), button(Button::OctaveDown));
    assert_eq!(values(&stage, 2), start, "both turns are one step");
    assert!(stage.drawn_from(0) == first_page, "another page shows");
    stage.chord(button(Button::Edit), button(Button::OctaveUp));
    assert_eq!(values(&stage, 2), changed);
}

#[test]
fn a_project_keeps_its_sounds() {
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    stage.turn(Knob::Select, 2);
    stage.tap(button(Button::Edit));
    let start = values(&stage, 2);
    stage.turn(Knob::Two, 9);
    let changed = values(&stage, 2);
    let open = |stage: &mut Stage, detents| {
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Home));
        stage.turn(Knob::Select, detents);
        stage.tap(button(Button::Sel));
        stage.interface.screen()
    };
    assert_eq!(open(&mut stage, 1), Screen::SaveQuestion, "it is unsaved");
    stage.tap(button(Button::Sel));
    assert_eq!(values(&stage, 2), start, "a new project");
    assert_ne!(open(&mut stage, -1), Screen::SaveQuestion);
    assert_eq!(values(&stage, 2), changed);
}

#[test]
fn a_turned_knob_redraws_only_the_picture_and_its_value() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    for page in 1..=8 {
        stage.draw();
        for knob in KNOBS {
            stage.turn(knob, 1);
            let sent = stage.draw();
            assert!(sent <= 240 * 240 * 3 / 4, "page {page}, {knob:?}: {sent}");
            assert!(
                stage.drawn_from(0) == stage.display,
                "page {page}, {knob:?}"
            );
        }
        stage.tap(button(Button::OctaveUp));
    }
}
