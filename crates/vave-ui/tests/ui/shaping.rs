//! The screens that shape the sounds of the synthesizers and of the drum kit.

use vave_ui::{Button, HitIndex, Knob, Screen};

use crate::stage::{Stage, black, button, track, white};

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];

/// Returns a device with the first screen of a track.
fn first_screen(on: i8) -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Edit));
    stage
}

/// Returns the numbers and the values of the parameters of a synthesizer.
fn values(stage: &Stage, on: u8) -> Vec<(u8, u16)> {
    let sound = stage.session.sounds().synthesizer(track(on)).unwrap();
    let parameters = sound.parameters();
    parameters
        .map(|(number, value)| (number, value.steps()))
        .collect()
}

/// Returns the numbers of the pitch of the kit, as 1000, and of 100 for each hit and the
/// number of its value, with all values in their units.
fn kit_values(stage: &Stage) -> Vec<(u16, f32)> {
    let kit = stage.session.sounds().kit();
    let mut values = vec![(1_000, kit.pitch())];
    for hit in HitIndex::all() {
        values.extend((0..15).map(|value| {
            let number = 100 * u16::from(hit.number()) + u16::from(value);
            (number, kit.value(hit, value))
        }));
    }
    values
}

/// Turns each knob in both directions and returns the number of the value of the kit that
/// it changes.
fn turned_kit_values(stage: &mut Stage) -> [Option<u16>; 4] {
    KNOBS.map(|knob| {
        let mut changed = Vec::new();
        for detents in [1, -2, 1] {
            let before = kit_values(stage);
            stage.turn(knob, detents);
            let after = kit_values(stage);
            let pairs = before.iter().zip(&after);
            changed.extend(pairs.filter(|(old, new)| old != new).map(|(old, _)| old.0));
        }
        changed.dedup();
        assert!(changed.len() < 2, "{knob:?} changes {changed:?}");
        changed.first().copied()
    })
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
        [Some(5), Some(13), Some(8), Some(22)],
        "the main values of the cards"
    );
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Sound);
    let pages = [
        [Some(0), Some(1), Some(2), Some(3)],
        [Some(6), Some(4), Some(5), None],
        [Some(10), Some(11), Some(12), Some(13)],
        [Some(7), Some(8), Some(9), Some(24)],
        [Some(19), Some(20), None, None],
        [Some(14), Some(21), Some(22), Some(23)],
        [Some(16), Some(17), Some(18), Some(15)],
    ];
    for (number, page) in (1..).zip(pages) {
        assert_eq!(turned_values(&mut stage), page, "page {number}");
        assert_eq!(stage.is_lit(button(Button::OctaveDown)), number > 1);
        assert_eq!(stage.is_lit(button(Button::OctaveUp)), number < 7);
        stage.tap(button(Button::OctaveUp));
    }
    assert_eq!(
        turned_values(&mut stage),
        pages[6],
        "no page follows the last"
    );
}

#[test]
fn edit_opens_the_first_page_of_the_selected_card_and_home_leads_back_to_it() {
    let first_values = [Some(0), Some(10), Some(7), Some(14)];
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
    let first_after_page = [0, 0, 10, 7, 10, 14, 14];
    for (pages_on, first) in (0..).zip(first_after_page) {
        let mut stage = first_screen(2);
        stage.tap(button(Button::Edit));
        for _ in 0..pages_on {
            stage.tap(button(Button::OctaveUp));
        }
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Edit));
        assert_eq!(
            turned_values(&mut stage)[0],
            Some(first),
            "the card of the page that is {pages_on} after the first is selected"
        );
    }
}

#[test]
fn a_turn_to_the_right_switches_legato_on() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    for _ in 0..6 {
        stage.tap(button(Button::OctaveUp));
    }
    let retrigger = |stage: &Stage| values(stage, 2)[15].1;
    let first = stage.drawn_from(0);
    let start = retrigger(&stage);
    stage.turn(Knob::Four, -1);
    assert_eq!(retrigger(&stage), start, "legato is off at first");
    stage.turn(Knob::Four, 1);
    assert_ne!(retrigger(&stage), start);
    assert!(stage.drawn_from(0) != first, "the picture shows it");
    stage.turn(Knob::Four, -1);
    assert!(stage.drawn_from(0) == first, "legato is off again");
}

/// The picture lies above the cards of the values, which start at row 146.
#[test]
fn the_picture_of_a_wave_follows_its_shape_and_its_width() {
    const PICTURE: usize = 240 * 146;
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    stage.turn(Knob::One, -10);
    let mut seen = Vec::new();
    for shape in 0..4 {
        for detents in [-60, 30, 60] {
            stage.turn(Knob::Two, detents);
            let mut picture = stage.drawn_from(0);
            picture.truncate(PICTURE);
            assert!(!seen.contains(&picture), "shape {shape} after {detents}");
            seen.push(picture);
        }
        stage.turn(Knob::One, 1);
    }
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
    let width = |percent: u32| u16::try_from((percent * 32_768 + 50) / 100).unwrap();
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
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert_eq!(values(&stage, 2), start, "both turns are one step");
    assert!(stage.drawn_from(0) == first_page, "another page shows");
    stage.chord(button(Button::Glo), button(Button::OctaveUp));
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
    for page in 1..=7 {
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

#[test]
fn the_first_screen_of_the_kit_changes_the_selected_hit_and_the_pitch_of_all() {
    let mut stage = first_screen(0);
    for hit in 0..8 {
        let first = 100 * hit;
        assert_eq!(
            turned_kit_values(&mut stage),
            [
                Some(1_000),
                Some(first + 11),
                Some(first + 14),
                Some(first + 10)
            ]
        );
        stage.turn(Knob::Select, 1);
    }
    stage.press(white(2));
    assert_eq!(
        turned_kit_values(&mut stage)[3],
        Some(210),
        "a key selects too"
    );
    stage.tap(button(Button::Edit));
    assert_eq!(
        stage.interface.screen(),
        Screen::Sound,
        "also while it is held"
    );
    assert_eq!(turned_kit_values(&mut stage)[0], Some(205));
}

#[test]
fn the_pages_of_each_kind_of_hit_give_each_knob_its_value() {
    let last = [None, Some(11), Some(14), Some(10)];
    let tone = [Some(4), Some(9), Some(13), Some(3)];
    let metal = [Some(7), Some(9), Some(2), Some(4)];
    let tail = [None, Some(12), Some(3), Some(1)];
    let kick = vec![
        tone,
        [Some(5), Some(6), Some(7), None],
        [Some(2), Some(12), Some(8), Some(1)],
        last,
    ];
    let snare = vec![
        tone,
        [Some(5), Some(6), Some(7), Some(8)],
        [Some(2), Some(12), None, Some(1)],
        last,
    ];
    let clap = vec![[Some(5), Some(9), Some(2), Some(4)], tail, last];
    let kinds = [
        kick.clone(),
        snare,
        clap,
        vec![metal, last],
        vec![metal, last],
        vec![metal, tail, last],
        kick,
        vec![metal, tail, last],
    ];
    for (hit, pages) in (0_u8..).zip(kinds) {
        let mut stage = first_screen(0);
        stage.turn(Knob::Select, hit.cast_signed());
        stage.tap(button(Button::Edit));
        let count = pages.len();
        for (number, page) in (1..).zip(pages) {
            let page = page.map(|value| Some(100 * u16::from(hit) + value?));
            assert_eq!(
                turned_kit_values(&mut stage),
                page,
                "hit {hit}, page {number}"
            );
            assert_eq!(stage.is_lit(button(Button::OctaveDown)), number > 1);
            assert_eq!(stage.is_lit(button(Button::OctaveUp)), number < count);
            stage.tap(button(Button::OctaveUp));
        }
    }
}

#[test]
fn the_key_of_another_hit_shows_its_page() {
    let mut stage = first_screen(0);
    stage.tap(button(Button::Edit));
    let pages = [
        (0, 1, 4),
        (1, 1, 104),
        (3, 1, 307),
        (3, 2, 311),
        (0, 0, 5),
        (5, 0, 512),
    ];
    for (hit, pages_on, first) in pages {
        stage.tap(white(hit));
        for _ in 1..pages_on {
            stage.tap(button(Button::OctaveUp));
        }
        let changed = turned_kit_values(&mut stage);
        assert_eq!(
            changed.into_iter().flatten().next(),
            Some(first),
            "hit {hit}"
        );
    }
    let mut stage = first_screen(0);
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::OctaveUp));
    stage.tap(button(Button::OctaveUp));
    stage.tap(white(3));
    assert_eq!(
        turned_kit_values(&mut stage)[1],
        Some(311),
        "a hi-hat has two pages"
    );
}

/// The clap has three pages, and the kick and the tom have four.
#[test]
fn a_hit_with_fewer_pages_does_not_change_the_page_of_the_next_one() {
    for (page, first) in [(3, [2, 211, 602]), (4, [11, 211, 611])] {
        let mut stage = first_screen(0);
        stage.tap(button(Button::Edit));
        for _ in 1..page {
            stage.tap(button(Button::OctaveUp));
        }
        for (hit, first) in [0, 2, 6].into_iter().zip(first) {
            stage.tap(white(hit));
            let changed = turned_kit_values(&mut stage);
            assert_eq!(
                changed.into_iter().flatten().next(),
                Some(first),
                "hit {hit} after page {page}"
            );
        }
    }
}

#[test]
fn a_page_turns_from_the_one_in_view() {
    let mut stage = first_screen(0);
    stage.tap(button(Button::Edit));
    for _ in 1..4 {
        stage.tap(button(Button::OctaveUp));
    }
    stage.tap(white(2));
    stage.tap(button(Button::OctaveDown));
    assert_eq!(turned_kit_values(&mut stage)[1], Some(212));
}

#[test]
fn an_undo_of_the_pitch_or_of_another_track_keeps_the_selected_hit() {
    let mut stage = first_screen(0);
    stage.turn(Knob::Select, 4);
    stage.turn(Knob::One, 3);
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert_eq!(turned_kit_values(&mut stage)[3], Some(410));

    let mut stage = first_screen(2);
    let start = values(&stage, 2);
    stage.turn(Knob::Two, 3);
    stage.tap(button(Button::Home));
    stage.turn(Knob::Select, -2);
    stage.tap(button(Button::Edit));
    stage.turn(Knob::Select, 4);
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert_eq!(values(&stage, 2), start);
    assert_eq!(turned_kit_values(&mut stage)[3], Some(410));
}

#[test]
fn a_kit_has_eight_hits() {
    assert_eq!(HitIndex::all().count(), 8);
    assert_eq!(HitIndex::new(7).map(HitIndex::number), Some(7));
    assert_eq!(HitIndex::new(8), None);
}

#[test]
fn an_undo_selects_the_hit_whose_value_it_brings_back() {
    let mut stage = first_screen(0);
    let start = kit_values(&stage);
    stage.turn(Knob::Four, -4);
    stage.turn(Knob::Select, 4);
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert_eq!(kit_values(&stage), start);
    assert_eq!(
        turned_kit_values(&mut stage)[3],
        Some(10),
        "on the first screen"
    );

    stage.tap(button(Button::Edit));
    stage.tap(button(Button::OctaveUp));
    stage.turn(Knob::One, 3);
    stage.tap(white(3));
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert_eq!(turned_kit_values(&mut stage)[0], Some(5), "on a page");
}

#[test]
fn a_turned_knob_of_a_hit_redraws_only_the_picture_and_its_value() {
    for hit in 0..8 {
        let mut stage = first_screen(0);
        stage.turn(Knob::Select, hit);
        stage.draw();
        stage.turn(Knob::Four, 1);
        let sent = stage.draw();
        assert!(
            sent <= 240 * 240 / 8,
            "hit {hit}: {sent} on the first screen"
        );
        stage.tap(button(Button::Edit));
        for page in 1..=4 {
            stage.draw();
            for knob in KNOBS {
                stage.turn(knob, 1);
                let sent = stage.draw();
                let name = format!("hit {hit}, page {page}, {knob:?}");
                assert!(sent <= 240 * 240 * 3 / 4, "{name}: {sent}");
                assert!(stage.drawn_from(0) == stage.display, "{name}");
            }
            stage.tap(button(Button::OctaveUp));
        }
    }
}

#[test]
fn algorithm_opens_the_engines_and_moves_the_frame() {
    let mut stage = first_screen(2);
    stage.turn(Knob::Algorithm, 3);
    assert_eq!(stage.interface.screen(), Screen::Engines);
    let first = stage.drawn_from(0);
    assert!(stage.is_lit(button(Button::Sel)), "the first engine exists");
    let mut seen = vec![first.clone()];
    for _ in 0..3 {
        stage.turn(Knob::Algorithm, 1);
        let picture = stage.drawn_from(0);
        assert!(!seen.contains(&picture));
        seen.push(picture);
        assert!(!stage.is_lit(button(Button::Sel)));
        stage.tap(button(Button::Sel));
        assert_eq!(
            stage.interface.screen(),
            Screen::Engines,
            "it does not exist"
        );
    }
    stage.turn(Knob::Algorithm, 1);
    assert!(
        stage.drawn_from(0) == seen[3],
        "the frame stops at the last one"
    );
    stage.turn(Knob::Algorithm, -3);
    assert!(stage.drawn_from(0) == first, "the frame is back");
}

#[test]
fn the_choice_of_an_engine_ends_without_a_change() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Save));
    let start = values(&stage, 2);
    for (detents, end) in [(0, Button::Sel), (0, Button::Home), (2, Button::Home)] {
        stage.turn(Knob::Algorithm, 1);
        stage.turn(Knob::Algorithm, detents);
        for control in [
            white(0),
            black(0),
            button(Button::Edit),
            button(Button::OctaveUp),
        ] {
            stage.tap(control);
        }
        for knob in KNOBS {
            stage.turn(knob, 4);
        }
        assert_eq!(stage.starts_within(50), [], "no key plays");
        assert_eq!(stage.interface.screen(), Screen::Engines);
        stage.tap(button(end));
        assert_eq!(stage.interface.screen(), Screen::Track);
        assert_eq!(values(&stage, 2), start);
    }
}

#[test]
fn only_a_synthesizer_has_engines_to_choose_from() {
    for on in [0, 1] {
        let mut stage = first_screen(on);
        stage.turn(Knob::Algorithm, 1);
        assert_eq!(stage.interface.screen(), Screen::Track);
    }
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(stage.interface.screen(), Screen::Sound);
}

#[test]
fn the_fonts_have_every_character_of_the_labels() {
    for (on, choices) in [(0, 8), (2, 1), (3, 1)] {
        for choice in 0..choices {
            let mut stage = first_screen(on);
            stage.turn(Knob::Select, choice);
            stage.tap(button(Button::Edit));
            for _ in 0..7 {
                for knob in KNOBS {
                    for detents in [-127, -127].into_iter().chain([1; 40]).chain([127, 127]) {
                        stage.turn(knob, detents);
                        stage.draw();
                    }
                }
                stage.tap(button(Button::OctaveUp));
            }
        }
    }
}
