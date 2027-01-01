//! The screens of the modulators, and LFO held on the screens with parameters.

use vave_mod::{
    CONNECTIONS, InsertIndex, ModulatorKind, ModulatorPosition, Place, STEPS, SlotIndex, Source,
    VOICE_CONNECTIONS,
};
use vave_seq::HistoryError;
use vave_ui::{Assignment, Button, Knob, ModulatorSettings, Screen};

use crate::stage::{Stage, black, button, track, white};

const LFO: Button = Button::Lfo;
const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];

/// Returns a device with the first screen of a track.
fn first_screen(on: i8) -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Edit));
    stage
}

/// Turns knobs while LFO is held.
fn assign(stage: &mut Stage, turns: &[(Knob, i8)]) {
    stage.press(button(LFO));
    for (knob, detents) in turns {
        stage.turn(*knob, *detents);
    }
    stage.release(button(LFO));
}

fn assignments(stage: &Stage, on: u8) -> Vec<(u8, u8, i16)> {
    let modulators = stage.session.modulation().track(track(on));
    let assignments = modulators.assignments().iter().flatten();
    assignments
        .map(|assignment: &Assignment| {
            let (place, number) = assignment.target();
            assert_eq!(place, Place::Instrument);
            (slot_of(*assignment), number, percent(*assignment))
        })
        .collect()
}

fn slot_of(assignment: Assignment) -> u8 {
    match assignment.source() {
        Source::Slot(slot) => slot.number(),
        other => panic!("{other:?} is no modulator"),
    }
}

fn percent(assignment: Assignment) -> i16 {
    let percent = f32::from(assignment.amount().steps()) / 163.84;
    #[expect(clippy::cast_possible_truncation, reason = "a percentage is small")]
    let percent = percent.round() as i16;
    percent
}

fn settings(stage: &Stage, on: u8, slot: u8) -> ModulatorSettings {
    let modulators = stage.session.modulation().track(track(on));
    modulators.get(SlotIndex::new(slot).unwrap()).clone()
}

fn undo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
}

fn redo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveUp));
}

/// Opens the four modulators of the track on the screen.
fn open_modulators(stage: &mut Stage) {
    stage.chord(button(LFO), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Modulators);
}

#[test]
fn a_turn_with_lfo_assigns_and_a_turn_back_to_zero_takes_it_away() {
    let mut stage = first_screen(2);
    let sound = stage.session.sounds().clone();
    assign(&mut stage, &[(Knob::Three, 25)]);
    assert_eq!(assignments(&stage, 2), [(0, 8, 25)]);
    assign(
        &mut stage,
        &[(Knob::Algorithm, 1), (Knob::Three, -10), (Knob::One, 5)],
    );
    let all = [(0, 8, 25), (1, 8, -10), (1, 5, 5)];
    assert_eq!(assignments(&stage, 2), all);
    assign(&mut stage, &[(Knob::Three, 10)]);
    assert_eq!(assignments(&stage, 2), [(0, 8, 25), (1, 5, 5)]);
    assert_eq!(*stage.session.sounds(), sound, "the values stay");
    undo(&mut stage);
    assert_eq!(assignments(&stage, 2), all);
    redo(&mut stage);
    assert_eq!(assignments(&stage, 2), [(0, 8, 25), (1, 5, 5)]);
    for other in [0, 1, 3] {
        assert_eq!(assignments(&stage, other), []);
    }
}

#[test]
fn a_hit_of_the_kit_gets_its_own_assignment() {
    let mut stage = first_screen(0);
    stage.tap(white(3));
    stage.tap(button(Button::Edit));
    assign(&mut stage, &[(Knob::Two, 12)]);
    assert_eq!(assignments(&stage, 0), [(0, 3 * 16 + 9, 12)]);
}

#[test]
fn a_choice_cannot_be_assigned() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Edit));
    assign(&mut stage, &[(Knob::One, 20), (Knob::Two, 20)]);
    assert_eq!(assignments(&stage, 2), [(0, 1, 20)]);
    for _ in 0..6 {
        stage.tap(button(Button::OctaveUp));
    }
    assign(
        &mut stage,
        &[(Knob::Two, 20), (Knob::Three, 20), (Knob::Four, 20)],
    );
    assert_eq!(assignments(&stage, 2), [(0, 1, 20)]);
}

#[test]
fn lfo_pulses_where_it_can_be_held_and_then_shows_its_partner() {
    let is_pulse = |stage: &mut Stage| {
        let lights = [0, 1_000, 800, 200].map(|millis| {
            stage.now += millis;
            stage.is_lit(button(LFO))
        });
        lights == [true, true, false, true]
    };
    let mut stage = Stage::with_demo();
    stage.now = 4_000;
    assert!(is_pulse(&mut stage));
    stage.tap(button(Button::Edit));
    stage.now = 6_000;
    assert!(is_pulse(&mut stage));
    stage.press(button(LFO));
    let lit: Vec<_> = Button::all()
        .filter(|other| stage.is_lit(button(*other)))
        .collect();
    assert_eq!(lit, [LFO, Button::Edit]);
    stage.chord(button(Button::Seq), button(Button::Edit));
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage.release(button(LFO));
    open_modulators(&mut stage);
    assert!(!stage.is_lit(button(LFO)));
}

#[test]
fn lfo_that_is_only_held_changes_no_pixel() {
    let mut stage = first_screen(3);
    stage.draw();
    let before = stage.display.clone();
    stage.press(button(LFO));
    stage.draw();
    assert_eq!(stage.display, before);
    stage.turn(Knob::Three, 9);
    stage.draw();
    assert_ne!(stage.display, before);
    stage.release(button(LFO));
    stage.draw();
    assert!(stage.display != before, "the range shows at the value");
    assign(&mut stage, &[(Knob::Three, -9)]);
    stage.draw();
    assert_eq!(stage.display, before);
}

#[test]
fn lfo_with_edit_opens_the_modulators_of_the_selected_track() {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 1);
    open_modulators(&mut stage);
    stage.turn(Knob::Select, 2);
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(settings(&stage, 1, 2).kind(), ModulatorKind::Envelope);
    for open in [Button::Edit, Button::Sel] {
        stage.tap(button(open));
        assert_eq!(stage.interface.screen(), Screen::Modulator);
        stage.tap(button(Button::Home));
        assert_eq!(stage.interface.screen(), Screen::Modulators);
    }
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn a_modulator_keeps_what_it_moves_and_the_values_of_each_kind() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Three, 25)]);
    open_modulators(&mut stage);
    stage.tap(button(Button::Edit));
    stage.turn(Knob::Two, 12);
    let lfo = settings(&stage, 2, 0);
    stage.turn(Knob::Algorithm, 3);
    assert_eq!(settings(&stage, 2, 0).kind(), ModulatorKind::Random);
    stage.turn(Knob::Algorithm, -3);
    assert_eq!(settings(&stage, 2, 0), lfo);
    assert_eq!(assignments(&stage, 2), [(0, 8, 25)]);
}

#[test]
fn every_knob_of_the_pages_changes_one_value_and_undo_brings_it_back() {
    let pages = [
        [
            [Some(0), Some(1), Some(3), Some(4)],
            [Some(5), Some(6), Some(2), None],
        ],
        [
            [Some(0), Some(2), Some(3), Some(4)],
            [Some(1), Some(5), Some(6), None],
        ],
        [
            [Some(100), Some(0), Some(1), Some(3)],
            [Some(4), Some(5), Some(2), None],
        ],
        [
            [Some(0), Some(2), Some(3), Some(4)],
            [Some(5), Some(6), Some(1), Some(7)],
        ],
    ];
    let changed = |old: &ModulatorSettings, new: &ModulatorSettings| {
        let values = old.values().iter().zip(new.values()).enumerate();
        let mut numbers: Vec<_> = values
            .filter(|(_, (old, new))| old != new)
            .map(|(number, _)| number)
            .collect();
        numbers.extend((old.steps() != new.steps()).then_some(100));
        assert!(numbers.len() < 2, "{numbers:?}");
        numbers.first().copied()
    };
    let mut stage = first_screen(3);
    open_modulators(&mut stage);
    for (kind, pages) in pages.into_iter().enumerate() {
        if kind > 0 {
            stage.turn(Knob::Algorithm, 1);
        }
        stage.tap(button(Button::Edit));
        for page in pages {
            for (knob, expected) in KNOBS.into_iter().zip(page) {
                let before = settings(&stage, 3, 0);
                let detents = [1, -1].map(|detents| {
                    stage.turn(knob, detents);
                    let after = settings(&stage, 3, 0);
                    let number = changed(&before, &after);
                    if number.is_some() {
                        undo(&mut stage);
                    }
                    assert_eq!(settings(&stage, 3, 0), before);
                    number
                });
                assert_eq!(detents[0].or(detents[1]), expected, "{kind} {knob:?}");
            }
            stage.tap(button(Button::OctaveUp));
        }
        stage.tap(button(Button::Home));
    }
}

#[test]
fn the_white_keys_select_the_steps_and_play_on_every_other_page() {
    let mut stage = first_screen(2);
    open_modulators(&mut stage);
    stage.turn(Knob::Algorithm, 2);
    stage.tap(button(Button::Edit));
    for step in 0..16 {
        stage.tap(white(step));
        stage.turn(Knob::One, i8::try_from(step).unwrap() - 8);
    }
    let steps = settings(&stage, 2, 0);
    let values: [i16; STEPS] = steps.steps().map(|step| step.steps() / 819);
    assert_eq!(values.to_vec(), (-8..8).collect::<Vec<_>>());
    stage.play(20);
    assert_eq!(stage.starts, []);
    stage.tap(button(Button::OctaveUp));
    stage.press(white(0));
    stage.play(20);
    assert_eq!(stage.starts.len(), 1);
}

/// A detent moves the output by a twentieth, and a unipolar one goes only half as far.
#[test]
fn a_detent_moves_the_output_of_a_step_equally_far_with_both_polarities() {
    let mut stage = first_screen(2);
    open_modulators(&mut stage);
    stage.turn(Knob::Algorithm, 2);
    stage.tap(button(Button::Edit));
    let turned = |stage: &mut Stage, detents| {
        stage.turn(Knob::One, detents);
        settings(stage, 2, 0).steps()[0].steps()
    };
    assert_eq!(turned(&mut stage, 1), 819);
    assert_eq!(turned(&mut stage, -1), 0);
    stage.tap(button(Button::OctaveUp));
    stage.turn(Knob::Two, 1);
    stage.tap(button(Button::OctaveDown));
    assert_eq!(turned(&mut stage, 1), 1_638);
    assert_eq!(turned(&mut stage, -1), 0);
    assert_eq!(turned(&mut stage, -10), -16_380);
    assert_eq!(turned(&mut stage, -1), -16_384);
}

#[test]
fn a_connection_beyond_the_last_free_one_is_refused_with_a_sign_and_turns_the_modulators_red() {
    let mut stage = first_screen(0);
    open_modulators(&mut stage);
    stage.turn(Knob::Algorithm, 1);
    stage.tap(button(Button::Home));
    for hit in 0..8 {
        stage.tap(white(hit));
        assign(&mut stage, &KNOBS.map(|knob| (knob, 3)));
    }
    stage.turn(Knob::Algorithm, 0);
    stage.press(button(LFO));
    stage.turn(Knob::Algorithm, 1);
    for hit in 0..8 {
        stage.tap(white(hit));
        for knob in KNOBS {
            stage.turn(knob, 3);
        }
    }
    let full = assignments(&stage, 0);
    assert_eq!(full.len(), CONNECTIONS);
    assert!(full.iter().filter(|(slot, ..)| *slot == 0).count() > VOICE_CONNECTIONS);
    stage.turn(Knob::Algorithm, 1);
    let before = stage.drawn_from(0);
    stage.turn(Knob::One, 3);
    assert_eq!(assignments(&stage, 0), full);
    let refused = stage.drawn_from(0);
    let changed = |rows: core::ops::Range<usize>| {
        let rows = 240 * rows.start..240 * rows.end;
        before[rows.clone()] != refused[rows]
    };
    assert!(changed(12..30), "the numbers turn red");
    assert!(changed(67..103), "a sign says that all are in use");
    stage.turn(Knob::Algorithm, 0);
    assert!(before == stage.drawn_from(0), "the red is gone");
}

#[test]
fn every_kind_keeps_all_that_a_modulator_moves() {
    let mut stage = first_screen(0);
    for hit in 0..8 {
        stage.tap(white(hit));
        assign(&mut stage, &KNOBS.map(|knob| (knob, 3)));
    }
    let moved = assignments(&stage, 0);
    assert!(moved.len() > VOICE_CONNECTIONS, "{moved:?}");
    open_modulators(&mut stage);
    for kind in &ModulatorKind::ALL[1..] {
        stage.turn(Knob::Algorithm, 1);
        assert_eq!(settings(&stage, 0, 0).kind(), *kind);
        assert_eq!(assignments(&stage, 0), moved);
    }
    stage.turn(Knob::Algorithm, 5);
    assert_eq!(settings(&stage, 0, 0).kind(), ModulatorKind::Random);
    stage.turn(Knob::Algorithm, -5);
    assert_eq!(settings(&stage, 0, 0).kind(), ModulatorKind::Lfo);
}

#[test]
fn a_position_of_another_kind_draws_no_point() {
    let mut stage = first_screen(2);
    open_modulators(&mut stage);
    let without = stage.drawn_from(0);
    let at = |kind| Some(ModulatorPosition::new(kind, 0, 1, 0.3));
    let slots = |kind| [at(kind), None, None, None];
    stage
        .session
        .set_modulator_positions(track(2), slots(ModulatorKind::Envelope));
    assert!(without == stage.drawn_from(0), "a stage is no cycle");
    stage
        .session
        .set_modulator_positions(track(2), slots(ModulatorKind::Lfo));
    assert!(without != stage.drawn_from(0), "the LFO has a point");
}

#[test]
fn a_random_curve_is_drawn_again_when_its_first_position_arrives() {
    let mut stage = first_screen(2);
    open_modulators(&mut stage);
    stage.turn(Knob::Algorithm, 3);
    stage.draw();
    let position = ModulatorPosition::new(ModulatorKind::Random, 7, 0, 0.5);
    let positions = [Some(position), None, None, None];
    stage.session.set_modulator_positions(track(2), positions);
    stage.draw();
    let moved = stage.display.clone();
    stage.forget_picture();
    stage.draw();
    assert!(moved == stage.display, "rows are out of date");
}

#[test]
fn a_project_that_opens_selects_the_first_modulator() {
    let mut stage = Stage::with_projects();
    open_modulators(&mut stage);
    stage.turn(Knob::Select, 3);
    stage.tap(button(Button::Home));
    stage.tap(button(Button::Home));
    stage.tap(button(Button::Home));
    stage.turn(Knob::Select, 2);
    stage.tap(button(Button::Sel));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    stage.tap(button(Button::Edit));
    assign(&mut stage, &[(Knob::Two, 5), (Knob::Three, 5)]);
    let moved = assignments(&stage, 0);
    assert!(!moved.is_empty() && moved.iter().all(|(slot, ..)| *slot == 0));
}

#[test]
fn a_point_that_moves_leaves_the_same_picture_as_a_new_one() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Three, 25)]);
    open_modulators(&mut stage);
    for slot in 0..4 {
        stage.turn(Knob::Algorithm, slot);
        stage.turn(Knob::Select, 1);
    }
    let kinds = [0, 1, 2, 3].map(|slot| settings(&stage, 2, slot).kind());
    assert_eq!(kinds, ModulatorKind::ALL);
    let position = |stage: &mut Stage, number: u32| {
        let place = f32::from(u8::try_from(number * 37 % 100).unwrap()) / 100.0;
        let at = |kind, cycle| Some(ModulatorPosition::new(kind, number / 3, cycle, place));
        let [lfo, envelope, _, random] = kinds;
        let positions = [
            at(lfo, number),
            at(envelope, number % 6),
            None,
            at(random, number * 5),
        ];
        stage.session.set_modulator_positions(track(2), positions);
    };
    for screen in [Screen::Modulators, Screen::Modulator] {
        assert_eq!(stage.interface.screen(), screen);
        stage.draw();
        let mut has_moved = false;
        for number in 0..12 {
            let before = stage.display.clone();
            position(&mut stage, number);
            stage.draw();
            let moved = stage.display.clone();
            has_moved |= moved != before;
            stage.forget_picture();
            stage.draw();
            assert!(moved == stage.display, "{screen:?} at {number}");
        }
        assert!(has_moved, "no point has moved on {screen:?}");
        stage.tap(button(Button::Edit));
    }
}

/// A bipolar envelope rises from the bottom of the panel through its middle, and only its curve has
/// a line there.
#[test]
fn the_picture_of_an_envelope_shows_its_polarity() {
    const MIDDLE: usize = 40 + 90 / 2;
    let mut stage = first_screen(2);
    open_modulators(&mut stage);
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(settings(&stage, 2, 0).kind(), ModulatorKind::Envelope);
    stage.tap(button(Button::Edit));
    let row = |stage: &Stage, y: usize| stage.drawn_from(0)[240 * y + 16..][..208].to_vec();
    let left_and_right = |stage: &Stage| {
        let row = row(stage, MIDDLE);
        [row[0], row[207]]
    };
    stage.tap(button(Button::OctaveUp));
    let unipolar = stage.drawn_from(0);
    let [_, background] = left_and_right(&stage);
    stage.turn(Knob::Three, -1);
    assert!(stage.drawn_from(0) != unipolar, "the picture changes");
    let [_, line] = left_and_right(&stage);
    assert_ne!(line, background);
    let lowest = row(&stage, 40 + 90 - 2);
    assert!(lowest.iter().any(|colour| *colour != background));
    for number in 0..6_u8 {
        let place = f32::from(number) / 6.0;
        let position = ModulatorPosition::new(ModulatorKind::Envelope, 0, number.into(), place);
        stage
            .session
            .set_modulator_positions(track(2), [Some(position), None, None, None]);
        stage.draw();
        let moved = stage.display.clone();
        stage.forget_picture();
        stage.draw();
        assert!(moved == stage.display, "at stage {number}");
    }
}

/// Returns where the assignments of a track lead to, with the slot and the percentage.
fn targets(stage: &Stage, on: u8) -> Vec<(u8, Place, u8, i16)> {
    let modulators = stage.session.modulation().track(track(on));
    let assignments = modulators.assignments().iter().flatten();
    assignments
        .map(|assignment| {
            let (place, number) = assignment.target();
            (slot_of(*assignment), place, number, percent(*assignment))
        })
        .collect()
}

/// Puts an effect into the first slot of a track and opens its page.
fn open_effect(on: i8, kind: i8) -> Stage {
    let mut stage = first_screen(on);
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Algorithm, kind);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Insert);
    stage
}

#[test]
fn lfo_assigns_to_the_values_of_an_effect_but_not_to_its_choices() {
    let place = Place::Insert(InsertIndex::new(0).unwrap());
    for on in 0..4 {
        let mut stage = open_effect(on, 1);
        assert!(stage.is_lit(button(LFO)));
        let turns = KNOBS.map(|knob| (knob, 20));
        assign(&mut stage, &turns);
        let on = on.unsigned_abs();
        let filter = [(0, place, 2, 20), (0, place, 3, 20)];
        assert_eq!(targets(&stage, on), filter);
        for left in [&filter[..1], &[]] {
            undo(&mut stage);
            assert_eq!(targets(&stage, on), left);
        }
        redo(&mut stage);
        redo(&mut stage);
        assert_eq!(targets(&stage, on), filter);
    }
}

#[test]
fn lfo_assigns_to_the_mix_of_the_slots_that_are_on() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Algorithm, 1);
    stage.turn(Knob::Select, 2);
    stage.turn(Knob::Algorithm, 3);
    let turns = KNOBS.map(|knob| (knob, -20));
    assign(&mut stage, &turns);
    let place = |slot| Place::Insert(InsertIndex::new(slot).unwrap());
    let mixes = [(0, place(0), 5, -20), (0, place(2), 11, -20)];
    assert_eq!(targets(&stage, 2), mixes, "the slot between them is empty");
    undo(&mut stage);
    assert_eq!(targets(&stage, 2), mixes[..1]);
    redo(&mut stage);

    stage.turn(Knob::Four, -1);
    assign(&mut stage, &[(Knob::Three, -20)]);
    assert_eq!(
        targets(&stage, 2),
        mixes,
        "an effect that is off has no mix"
    );
}

/// All mixes and amounts are the same, so only the icons can differ.
#[test]
fn the_card_of_a_mix_shows_the_kind_while_lfo_is_held() {
    let mut icons = Vec::new();
    for kind in 1..=6 {
        let mut stage = first_screen(2);
        stage.tap(button(Button::Fx));
        stage.turn(Knob::Algorithm, kind);
        stage.press(button(LFO));
        stage.turn(Knob::One, -20);
        let picture = stage.drawn_from(0);
        let rows = picture.chunks(240).skip(153).take(24);
        let icon: Vec<_> = rows.flat_map(|row| row[20..44].to_vec()).collect();
        assert!(
            icon.iter().any(|pixel| *pixel != icon[0]),
            "kind {kind} has no icon"
        );
        icons.push(icon);
    }
    icons.sort_unstable();
    icons.dedup();
    assert_eq!(icons.len(), 6);
}

#[test]
fn a_knob_without_a_mix_changes_nothing_on_the_slots_while_lfo_is_held() {
    let mut stage = first_screen(2);
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Algorithm, 1);
    stage.press(button(LFO));
    let held = stage.drawn_from(0);
    for knob in [Knob::Two, Knob::Three, Knob::Four] {
        stage.turn(knob, 5);
        assert!(stage.drawn_from(0) == held, "{knob:?}");
    }
    assert_eq!(targets(&stage, 2), []);
}

#[test]
fn another_effect_in_a_slot_takes_the_connections_along_and_undo_brings_them_back() {
    let mut stage = open_effect(2, 1);
    assign(&mut stage, &[(Knob::Two, 20), (Knob::Three, 20)]);
    stage.tap(button(Button::Home));
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
    assign(&mut stage, &[(Knob::Three, 25)]);
    let all = targets(&stage, 2);
    assert_eq!(all.len(), 3);
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Four, -1);
    let first = stage.session.effects().slots(track(2)).next();
    assert!(first.is_some_and(|(_, effect)| !effect.is_on()));
    assert_eq!(targets(&stage, 2), all, "an effect that is off keeps them");
    stage.turn(Knob::Algorithm, 1);
    assert_eq!(targets(&stage, 2), [(0, Place::Instrument, 8, 25)]);
    undo(&mut stage);
    assert_eq!(targets(&stage, 2), all);
}

#[test]
fn lfo_assigns_to_the_row_of_the_mixer_and_to_the_levels_on_the_overview() {
    let mut stage = Stage::with_demo();
    let mixer = *stage.session.mixer();
    assign(&mut stage, &[(Knob::Three, -30)]);
    assert_eq!(targets(&stage, 2), [(0, Place::Channel, 4, -30)]);
    let mut other = stage.fork();
    open_modulators(&mut other);
    other.turn(Knob::Algorithm, 1);
    let kind = settings(&other, 2, 0).kind();
    assert_eq!(kind, ModulatorKind::Envelope, "the knob selects its track");
    stage.tap(black(1));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    for number in 5..8 {
        stage.turn(Knob::Select, 1);
        assign(&mut stage, &[(Knob::Four, 10)]);
        assert_eq!(
            targets(&stage, 3).last(),
            Some(&(0, Place::Channel, number, 10))
        );
    }
    assert_eq!(*stage.session.mixer(), mixer, "the values stay");
}

/// Reports the values that the screen shows of a track, and draws the next picture. The places
/// are those of a scale from 0.01 to 20,000, so each value moves whatever its unit is.
fn report(stage: &mut Stage, on: u8, place: impl Fn(u8) -> Option<f32>) {
    stage.wait(1);
    let shown: Vec<_> = stage.session.shown_parameters(track(on)).collect();
    let values = shown.iter().map(|(_, number)| {
        let place = place(*number)?;
        Some(0.01 * 2_000_000.0_f32.powf(place))
    });
    stage.session.set_shown_values(track(on), values);
    stage.wait(40);
    stage.draw();
}

#[test]
fn a_mark_that_moves_leaves_the_same_picture_as_a_new_one() {
    let on = |on: i8, taps: &[Button]| {
        let mut stage = first_screen(on);
        for tap in taps {
            stage.tap(button(*tap));
        }
        assign(&mut stage, &KNOBS.map(|knob| (knob, 40)));
        (stage, on.unsigned_abs())
    };
    for case in 0..11 {
        let (mut stage, on) = match case {
            0 => on(0, &[]),
            1 => on(0, &[Button::Edit]),
            2 => on(2, &[]),
            3 => on(2, &[Button::Edit]),
            4 => {
                let mut stage = open_effect(1, 1);
                assign(&mut stage, &[(Knob::Two, 40)]);
                (stage, 1)
            }
            7 => {
                let mut stage = open_effect(2, 3);
                assign(&mut stage, &KNOBS.map(|knob| (knob, 40)));
                (stage, 2)
            }
            8 => {
                let mut stage = Stage::with_demo();
                stage.tap(black(1));
                for _ in 0..4 {
                    assign(&mut stage, &[(Knob::Four, 40)]);
                    stage.turn(Knob::Select, 1);
                }
                (stage, 3)
            }
            5 => on(1, &[Button::OctaveUp]),
            6 => {
                let mut stage = Stage::with_demo();
                stage.tap(black(1));
                stage.press(button(LFO));
                stage.turn(Knob::Four, 40);
                (stage, 3)
            }
            9 => {
                let mut stage = first_screen(1);
                stage.tap(button(Button::Fx));
                stage.turn(Knob::Algorithm, 1);
                assign(&mut stage, &[(Knob::One, -40)]);
                assert_eq!(stage.interface.screen(), Screen::Inserts);
                (stage, 1)
            }
            _ => {
                let mut stage = first_screen(2);
                stage.press(button(LFO));
                stage.turn(Knob::Three, 40);
                (stage, 2)
            }
        };
        stage.draw();
        let still = stage.display.clone();
        let mut has_moved = false;
        for number in 0..12_u8 {
            let place = f32::from(number * 7 % 12) / 12.0;
            let position = ModulatorPosition::new(ModulatorKind::Lfo, 0, number.into(), place);
            let positions = [Some(position), None, None, None];
            stage.session.set_modulator_positions(track(on), positions);
            report(&mut stage, on, |_| Some(place));
            let moved = stage.display.clone();
            has_moved |= moved != still;
            stage.forget_picture();
            stage.draw();
            assert!(moved == stage.display, "case {case} at {number}");
        }
        assert!(has_moved, "no mark has moved in case {case}");
    }
}

/// Goes to each page of the screen, and assigns a modulator to every value there that takes one,
/// as long as connections are left.
fn assign_page(stage: &mut Stage) {
    assign(stage, &KNOBS.map(|knob| (knob, 30)));
}

/// Returns a name, a device on a page with moving values, and the number of its track, for each
/// page that has a picture.
fn moving_pages() -> Vec<(String, Stage, u8)> {
    let mut pages = Vec::new();
    for kind in 1..=6 {
        pages.push((format!("effect {kind}"), open_effect(2, kind), 2));
    }
    for page in 0..7 {
        let mut stage = first_screen(2);
        stage.tap(button(Button::Edit));
        for _ in 0..page {
            stage.tap(button(Button::OctaveUp));
        }
        if page == 5 {
            stage.turn(Knob::One, 3);
            stage.turn(Knob::Two, 1);
        }
        pages.push((format!("synthesizer page {page}"), stage, 2));
    }
    for hit in 0..8 {
        for page in 0..5 {
            let mut stage = first_screen(0);
            stage.tap(white(hit));
            stage.tap(button(Button::Edit));
            for _ in 0..page {
                stage.tap(button(Button::OctaveUp));
            }
            pages.push((format!("hit {hit} page {page}"), stage, 0));
        }
    }
    pages.push(("synthesizer".to_owned(), first_screen(2), 2));
    let mut slots = first_screen(2);
    slots.tap(button(Button::Fx));
    slots.turn(Knob::Algorithm, 1);
    slots.turn(Knob::Select, 1);
    slots.turn(Knob::Algorithm, 2);
    slots.turn(Knob::Select, 1);
    slots.turn(Knob::Algorithm, 3);
    pages.push(("slots".to_owned(), slots, 2));
    let mut chop = first_screen(1);
    chop.tap(button(Button::OctaveUp));
    chop.read_waveforms();
    pages.push(("chop".to_owned(), chop, 1));
    let mut stretch = first_screen(1);
    stretch.tap(button(Button::OctaveUp));
    stretch.tap(button(Button::OctaveUp));
    stretch.turn(Knob::One, 1);
    stretch.read_waveforms();
    pages.push(("stretch of a chop".to_owned(), stretch, 1));
    for (_, stage, _) in &mut pages {
        assign_page(stage);
        stage.read_waveforms();
        stage.draw();
    }
    pages
}

const PICTURE: core::ops::Range<usize> = 240 * 4..240 * 142;

#[test]
fn every_picture_follows_the_values_and_returns_when_the_engine_reports_none() {
    let mut still_pictures = Vec::new();
    for (name, mut stage, on) in moving_pages() {
        let still = stage.display.clone();
        let mut has_moved = false;
        for place in [0.2, 0.55, 0.9] {
            report(&mut stage, on, |_| Some(place));
            has_moved |= stage.display[PICTURE] != still[PICTURE];
            let moved = stage.display.clone();
            stage.forget_picture();
            stage.draw();
            assert!(moved == stage.display, "{name} at {place}");
        }
        report(&mut stage, on, |_| None);
        assert!(stage.display == still, "{name}");
        if !has_moved {
            still_pictures.push(name);
        }
    }
    assert_eq!(
        still_pictures,
        ["stretch of a chop"],
        "its waveform shows neither the cycle nor the length"
    );
}

#[test]
fn a_value_that_is_faster_than_the_pictures_shows_its_whole_way_and_stands_still() {
    let mut unchanged = Vec::new();
    for (name, mut stage, on) in moving_pages() {
        let still = stage.display.clone();
        let mut pictures = Vec::new();
        for block in 0..280_u16 {
            stage.play_without_advance(1);
            let shown = stage.session.shown_parameters(track(on)).count();
            let place = f32::from(block % 20) / 20.0;
            let value = 0.01 * 2_000_000.0_f32.powf(place);
            let values = vec![Some(value); shown];
            stage.session.set_shown_values(track(on), values);
            if block % 14 == 0 {
                stage.wait(40);
                stage.draw();
                pictures.push(stage.display.clone());
            }
        }
        let last = pictures.pop().unwrap();
        assert!(last != still, "{name}");
        if last[PICTURE] == still[PICTURE] {
            unchanged.push(name.clone());
        }
        let settled = &pictures[12..];
        assert!(settled.iter().all(|picture| *picture == last), "{name}");
        stage.forget_picture();
        stage.draw();
        assert!(last == stage.display, "{name}");
        assert!(last == stage.drawn_from(0), "{name} in one step");
    }
    assert_eq!(
        unchanged,
        ["stretch of a chop"],
        "its waveform shows neither the cycle nor the length"
    );
}

/// Returns the first row of each column in the picture of an effect that differs from the panel.
/// The rows from 124 on hold the line of a response without any level.
fn upper_edge(display: &[[u8; 2]]) -> Vec<usize> {
    const FIRST: usize = 40;
    const END: usize = 124;
    let panel = display[FIRST * 240 + 230];
    let edge = |x: usize| (FIRST..END).find(|y| display[y * 240 + x] != panel);
    (20..220).map(|x| edge(x).unwrap_or(END)).collect()
}

#[test]
fn the_area_of_a_fast_filter_reaches_from_its_lowest_to_its_highest_response() {
    /// The most rows that the line of a slow curve covers above its middle.
    const LINE: usize = 3;
    /// The columns on each side that the line of a steep curve covers too.
    const BESIDE: usize = 2;
    let drawn = |cutoffs: [f32; 2]| {
        let mut stage = open_effect(2, 1);
        stage.turn(Knob::Two, -127);
        assign(&mut stage, &[(Knob::Two, 60)]);
        for block in 0..280_usize {
            stage.play_without_advance(1);
            let value = 20.0 * 1_000.0_f32.powf(cutoffs[block / 5 % 2]);
            stage.session.set_shown_values(track(2), [Some(value)]);
        }
        stage.wait(40);
        stage.draw();
        upper_edge(&stage.display)
    };
    let highest = 60.0 * 327.0 / 32_768.0;
    let [low, high, fast] = [[0.0; 2], [highest; 2], [0.0, highest]].map(drawn);
    assert!(low != high && fast != low);
    let ends: Vec<_> = low
        .iter()
        .zip(&high)
        .map(|(low, high)| *low.min(high))
        .collect();
    for (x, around) in ends.windows(1 + 2 * BESIDE).enumerate() {
        let (first, last) = (around.iter().min().unwrap(), around.iter().max().unwrap());
        let edge = fast[x + BESIDE];
        assert!(edge <= last + LINE, "column {x}: {edge} is below {last}");
        let is_behind_the_peaks = *first > 80;
        assert!(
            !is_behind_the_peaks || edge + LINE >= *first,
            "column {x}: {edge} is above {first}"
        );
    }
}

/// The notch keeps its frequency, which lies at another distance from the computed places in each
/// case, while a modulator moves the gain of the highest band.
#[test]
fn a_still_notch_reaches_the_lower_edge_beside_a_fast_value() {
    const END: usize = 124;
    for detents in 0..8 {
        let mut stage = open_effect(2, 3);
        stage.tap(button(Button::OctaveUp));
        stage.turn(Knob::Two, detents);
        stage.tap(button(Button::OctaveUp));
        stage.turn(Knob::Two, 127);
        stage.tap(button(Button::OctaveUp));
        stage.turn(Knob::Two, 2);
        for _ in 0..3 {
            stage.tap(button(Button::OctaveDown));
        }
        assign(&mut stage, &[(Knob::Four, 60)]);
        for block in 0..280_usize {
            stage.play_without_advance(1);
            let value = [-6.0, 12.0][block / 5 % 2];
            stage.session.set_shown_values(track(2), [Some(value)]);
        }
        stage.wait(40);
        stage.draw();
        let panel = stage.display[END * 240 + 230];
        let mut columns = 20..220;
        let is_drawn = |x: usize| stage.display[END * 240 + x] != panel;
        assert!(columns.any(is_drawn), "{detents} detents");
    }
}

#[test]
fn a_modulator_moves_the_pitch_the_level_and_the_pan_of_all_chops() {
    let mut stage = first_screen(1);
    stage.tap(button(Button::OctaveUp));
    assign(&mut stage, &KNOBS.map(|knob| (knob, 20)));
    let place = Place::Instrument;
    let all = [1, 0, 2].map(|number| (0, place, number, 20));
    assert_eq!(targets(&stage, 1), all);
    stage.tap(white(4));
    assign(&mut stage, &[(Knob::Two, -20)]);
    assert_eq!(targets(&stage, 1), all[1..], "it is the one of all chops");
}

/// Opens the connections of the modulator with this number, on the first screen of a track.
fn open_connections(stage: &mut Stage, slot: i8) {
    open_modulators(stage);
    stage.turn(Knob::Select, slot);
    stage.tap(button(Button::Edit));
    assert!(stage.is_lit(button(Button::Edit)));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Connections);
}

#[test]
fn the_list_of_connections_changes_the_selected_amount_of_its_modulator_only() {
    let mut stage = first_screen(2);
    assign(&mut stage, &KNOBS.map(|knob| (knob, 20)));
    assign(&mut stage, &[(Knob::Algorithm, 1), (Knob::Three, 7)]);
    let numbers = [5, 13, 8, 22];
    let with = |amounts: [i16; 4]| {
        let of_first = numbers.into_iter().zip(amounts);
        let of_first = of_first.map(|(number, amount)| (0, number, amount));
        of_first.chain([(1, 8, 7)]).collect::<Vec<_>>()
    };
    assert_eq!(assignments(&stage, 2), with([20; 4]));
    open_connections(&mut stage, -1);
    stage.turn(Knob::One, 5);
    stage.turn(Knob::Select, 2);
    stage.turn(Knob::One, -30);
    stage.turn(Knob::One, -10);
    stage.turn(Knob::Select, 9);
    stage.turn(Knob::One, 1);
    let changed = with([25, 20, -10, 21]);
    assert_eq!(assignments(&stage, 2), changed, "a turn stops at 0 once");
    for knob in [Knob::Two, Knob::Three, Knob::Four, Knob::Algorithm] {
        stage.turn(knob, 3);
    }
    assert_eq!(assignments(&stage, 2), changed);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Modulator);
}

#[test]
fn a_removed_connection_stays_in_the_list_until_another_one_is_selected() {
    let mut stage = first_screen(2);
    assign(
        &mut stage,
        &[(Knob::One, 20), (Knob::Two, 30), (Knob::Three, 40)],
    );
    open_connections(&mut stage, 0);
    stage.turn(Knob::Select, 1);
    let before = stage.drawn_from(0);
    stage.turn(Knob::One, -90);
    let others = [(0, 5, 20), (0, 8, 40)];
    assert_eq!(assignments(&stage, 2), others);
    let removed = stage.drawn_from(0);
    assert!(removed != before, "the removed row looks as before");
    stage.now += 2_000;
    stage.turn(Knob::One, -4);
    let back = [(0, 5, 20), (0, 13, -4), (0, 8, 40)];
    assert_eq!(assignments(&stage, 2), back, "it has its old place");
    undo(&mut stage);
    assert_eq!(assignments(&stage, 2), others);
    let without = stage.drawn_from(0);
    assert!(without != removed, "the undo leaves no removed row");
    undo(&mut stage);
    assert!(
        before == stage.drawn_from(0),
        "the undo selects what it brings back"
    );
    redo(&mut stage);
    assert!(without == stage.drawn_from(0), "the redo removes it");
    stage.turn(Knob::One, 1);
    assert_eq!(assignments(&stage, 2), [(0, 5, 20), (0, 8, 41)]);
}

/// Opens the list of three connections with a selected one, and removes it.
fn without_connection(row: i8) -> Stage {
    let mut stage = first_screen(2);
    assign(
        &mut stage,
        &[(Knob::One, 20), (Knob::Two, 30), (Knob::Three, 40)],
    );
    open_connections(&mut stage, 0);
    stage.turn(Knob::Select, row);
    stage.now += 2_000;
    stage.turn(Knob::One, -90);
    assert_eq!(assignments(&stage, 2).len(), 2);
    stage
}

#[test]
fn a_removed_connection_leaves_the_list_when_another_one_is_selected() {
    for (turn, changed, back) in [
        (1, [(0, 5, 20), (0, 8, 41)], -1),
        (-1, [(0, 5, 21), (0, 8, 40)], 1),
    ] {
        let mut stage = without_connection(1);
        let with_removed = stage.drawn_from(0);
        stage.turn(Knob::Select, turn);
        stage.turn(Knob::One, 1);
        assert_eq!(assignments(&stage, 2), changed, "a turn by {turn}");
        let without = stage.drawn_from(0);
        assert!(without != with_removed, "the removed row stays");
        stage.turn(Knob::Select, back);
        stage.turn(Knob::One, 1);
        let both = [(0, 5, 21), (0, 8, 41)];
        assert_eq!(assignments(&stage, 2), both, "one step back from {turn}");
    }
}

#[test]
fn a_removed_connection_at_the_end_stays_when_nothing_else_can_be_selected() {
    let mut stage = without_connection(2);
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::One, 7);
    let back = [(0, 5, 20), (0, 13, 30), (0, 8, 7)];
    assert_eq!(assignments(&stage, 2), back);
}

#[test]
fn the_last_connection_is_selected_after_the_one_behind_it_is_gone() {
    for (turn, changed) in [
        (None, [(0, 5, 20), (0, 13, 31)]),
        (Some(-1), [(0, 5, 21), (0, 13, 30)]),
    ] {
        let mut stage = without_connection(2);
        stage.now += 2_000;
        undo(&mut stage);
        assert_eq!(assignments(&stage, 2).len(), 3);
        redo(&mut stage);
        if let Some(detents) = turn {
            stage.turn(Knob::Select, detents);
        }
        stage.turn(Knob::One, 1);
        assert_eq!(assignments(&stage, 2), changed, "a turn by {turn:?}");
    }
}

#[test]
fn an_undo_that_shortens_the_list_leaves_its_last_connection_selected() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::One, 20)]);
    stage.now += 2_000;
    assign(&mut stage, &[(Knob::Two, 30)]);
    open_connections(&mut stage, 0);
    stage.turn(Knob::Select, 1);
    undo(&mut stage);
    assert_eq!(assignments(&stage, 2), [(0, 5, 20)]);
    stage.turn(Knob::One, 1);
    assert_eq!(assignments(&stage, 2), [(0, 5, 21)]);
    stage.turn(Knob::Select, -1);
    stage.turn(Knob::One, 1);
    assert_eq!(assignments(&stage, 2), [(0, 5, 22)]);
}

#[test]
fn an_undo_in_the_list_shows_the_modulator_of_the_connection() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::One, 20)]);
    assign(&mut stage, &[(Knob::Algorithm, 1), (Knob::One, 30)]);
    stage.now += 2_000;
    assign(&mut stage, &[(Knob::One, 5)]);
    open_connections(&mut stage, -1);
    undo(&mut stage);
    assert_eq!(assignments(&stage, 2), [(0, 5, 20), (1, 5, 30)]);
    stage.turn(Knob::One, 1);
    assert_eq!(assignments(&stage, 2), [(0, 5, 20), (1, 5, 31)]);
}

#[test]
fn a_modulator_without_connections_has_an_empty_list_that_does_nothing() {
    let mut stage = first_screen(2);
    let session = stage.session.modulation().clone();
    open_connections(&mut stage, 3);
    let empty = stage.drawn_from(0);
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::Select, -1);
    stage.turn(Knob::One, 9);
    assert_eq!(*stage.session.modulation(), session);
    assert!(empty == stage.drawn_from(0), "a control changes the list");
    assert!(!stage.is_lit(button(Button::Edit)));
    stage.press(white(0));
    stage.play(20);
    assert_eq!(stage.starts.len(), 1, "the keys play the instrument");
}

#[test]
fn the_list_shows_every_connection_of_a_full_track_when_it_is_selected() {
    let mut stage = first_screen(0);
    for hit in 0..8 {
        stage.tap(white(hit));
        assign(&mut stage, &KNOBS.map(|knob| (knob, 3)));
        stage.tap(button(Button::Edit));
        assign(&mut stage, &KNOBS.map(|knob| (knob, 3)));
        stage.tap(button(Button::Home));
    }
    let count = assignments(&stage, 0).len();
    assert!(count > 16, "{count}");
    open_connections(&mut stage, 0);
    for row in 0..count {
        let before = assignments(&stage, 0);
        let shown = stage.drawn_from(0);
        stage.turn(Knob::One, 30);
        let after = assignments(&stage, 0);
        let changed: Vec<_> = (0..count)
            .filter(|row| before[*row] != after[*row])
            .collect();
        assert_eq!(changed, [row]);
        assert!(shown != stage.drawn_from(0), "row {row} is out of view");
        stage.turn(Knob::Select, 1);
    }
}

#[test]
fn the_list_tells_the_bands_of_an_equalizer_apart() {
    let mut pictures = Vec::new();
    for page in 0..3 {
        for knob in KNOBS {
            let mut stage = open_effect(2, 3);
            for _ in 0..page {
                stage.tap(button(Button::OctaveUp));
            }
            assign(&mut stage, &[(knob, 20)]);
            if targets(&stage, 2).is_empty() {
                continue;
            }
            open_connections(&mut stage, 0);
            pictures.push(stage.drawn_from(0));
        }
    }
    assert_eq!(pictures.len(), 11);
    for (number, picture) in pictures.iter().enumerate() {
        assert!(pictures[..number].iter().all(|other| other != picture));
    }
}

#[test]
fn the_list_gives_the_mix_of_an_equalizer_no_number_of_a_band() {
    for (page, has_number) in [(0, true), (2, false)] {
        let mut stage = open_effect(2, 3);
        for _ in 0..page {
            stage.tap(button(Button::OctaveUp));
        }
        assign(&mut stage, &[(Knob::Four, 20)]);
        assert_eq!(targets(&stage, 2).len(), 1);
        open_connections(&mut stage, 0);
        let picture = stage.drawn_from(0);
        let number = (40..56).flat_map(|row| &picture[row * 240 + 80..row * 240 + 92]);
        let mut others = number.filter(|pixel| **pixel != picture[40 * 240 + 80]);
        assert_eq!(others.next().is_some(), has_number, "page {page}");
    }
}

/// Enters notes while the key of a sound is held, so that all of them are one step of the undo.
fn enter_notes(stage: &mut Stage, count: u8) {
    stage.open(0, 0);
    stage.press(black(4));
    for (clip, count) in [(0, count.min(128)), (1, count.saturating_sub(128))] {
        stage.open(0, clip);
        stage.turn(Knob::Select, -7);
        for note in 0..count {
            if note > 0 && note % 16 == 0 {
                stage.turn(Knob::Select, 1);
            }
            stage.tap(white(note % 16));
        }
        assert_eq!(stage.notes(0, clip).len(), usize::from(count));
    }
}

#[test]
fn a_change_of_an_effect_that_the_undo_refuses_changes_nothing() {
    let mut fits = Vec::new();
    for count in 248..=255 {
        let mut stage = Stage::new();
        stage.tap(button(Button::Edit));
        stage.tap(button(Button::Fx));
        stage.turn(Knob::Algorithm, 1);
        stage.tap(button(Button::Edit));
        assign(&mut stage, &[(Knob::Two, 20), (Knob::Three, 20)]);
        let connections = targets(&stage, 0);
        assert_eq!(connections.len(), 2);
        stage.wait(2_000);
        enter_notes(&mut stage, count);
        stage.tap(button(Button::Fx));
        assert_eq!(stage.interface.screen(), Screen::Inserts);
        assert_eq!(stage.interface.take_refusal(), None);
        let effects = *stage.session.effects();
        let changes = *stage.session.modulation_changes();
        stage.turn(Knob::Algorithm, 1);
        let refusal = stage.interface.take_refusal();
        if refusal.is_none() {
            assert_ne!(*stage.session.effects(), effects);
            assert_eq!(targets(&stage, 0), []);
        } else {
            assert_eq!(refusal, Some(HistoryError::StepTooLarge));
            assert_eq!(*stage.session.effects(), effects);
            assert_eq!(targets(&stage, 0), connections);
            assert_eq!(*stage.session.modulation_changes(), changes);
        }
        fits.push(refusal.is_none());
    }
    assert!(
        fits.is_sorted_by(|before, after| before >= after),
        "{fits:?}"
    );
    assert!(fits[0] && !fits[5], "{fits:?}");
}

#[test]
fn the_card_of_a_modulator_shows_how_many_values_it_moves() {
    let cards = [8, 9, 10].map(|count| {
        let mut stage = first_screen(0);
        for place in 0..count {
            stage.tap(white(place / 2));
            let knob = [Knob::Two, Knob::Four][usize::from(place % 2)];
            assign(&mut stage, &[(knob, 3)]);
        }
        assert_eq!(assignments(&stage, 0).len(), usize::from(count));
        open_modulators(&mut stage);
        stage.drawn_from(0)
    });
    assert!(cards[0] != cards[1] && cards[1] != cards[2] && cards[0] != cards[2]);
}

#[test]
fn the_card_of_a_chop_shows_the_range_around_the_value_of_the_selected_one() {
    let range = |picture: &[[u8; 2]]| -> Vec<_> {
        let rows = picture.chunks(240).skip(147).take(7);
        rows.flat_map(|row| row[128..172].to_vec()).collect()
    };
    let mut stage = first_screen(1);
    stage.tap(button(Button::OctaveUp));
    stage.tap(white(2));
    stage.turn(Knob::Three, -30);
    let mut ranges = Vec::new();
    assign(&mut stage, &[(Knob::Three, 10)]);
    for chop in [2, 3] {
        stage.tap(white(chop));
        let on_page = stage.drawn_from(0);
        let mut held = stage.fork();
        held.press(button(LFO));
        held.turn(Knob::Three, 1);
        held.turn(Knob::Three, -1);
        let assigned = held.drawn_from(0);
        assert!(assigned != on_page, "chop {chop}: LFO changes nothing");
        assert!(range(&assigned) == range(&on_page), "chop {chop}");
        ranges.push(range(&assigned));
    }
    assert!(ranges[0] != ranges[1], "both chops show the same value");
}

#[test]
fn the_mixer_shows_the_range_beside_the_slider_of_the_value() {
    let rows = [
        (97..99, 38..137),
        (92..110, 162..164),
        (88..114, 180..182),
        (88..114, 198..200),
    ];
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    for (number, (columns, lines)) in rows.into_iter().enumerate() {
        assign(&mut stage, &[(Knob::Two, 1), (Knob::Two, -1)]);
        let before = stage.drawn_from(0);
        for amount in [30, 100] {
            assign(&mut stage, &[(Knob::Two, amount)]);
            let shown = stage.drawn_from(0);
            let changed = (0..240 * 240).filter(|place| shown[*place] != before[*place]);
            let changed: Vec<_> = changed.collect();
            assert!(!changed.is_empty(), "row {number} shows no range");
            for place in changed {
                let (x, y) = (place % 240, place / 240);
                assert!(
                    columns.contains(&x) && lines.contains(&y),
                    "{number}: {x}, {y}"
                );
            }
            assign(&mut stage, &[(Knob::Two, -amount)]);
            assert!(stage.drawn_from(0) == before, "row {number}");
        }
        stage.turn(Knob::Select, 1);
    }
}

/// The parameters that shift the cycle and the length of all chops have twice the range of these
/// values, so a modulator moves the values twice as far as a pitch with the same amount.
#[test]
fn the_cards_of_a_stretched_chop_show_the_whole_reach_of_a_modulator() {
    let mut stage = first_screen(1);
    stage.tap(button(Button::OctaveUp));
    stage.tap(button(Button::OctaveUp));
    stage.turn(Knob::One, 3);
    stage.turn(Knob::Three, -12);
    stage.turn(Knob::Four, 6);
    let strip = |knob: Knob, amount: i8| {
        let mut stage = stage.fork();
        assign(&mut stage, &[(knob, amount)]);
        let first = match knob {
            Knob::Two => 68,
            Knob::Three => 128,
            _ => 186,
        };
        let picture = stage.drawn_from(0);
        let rows = picture.chunks(240).skip(147).take(7);
        rows.map(|row| row[first..first + 44].to_vec())
            .collect::<Vec<_>>()
    };
    let expected = strip(Knob::Two, 40);
    assert!(strip(Knob::Four, 20) == expected, "the length");
    assert_ne!(strip(Knob::Four, 40), expected);
    let reach = |strip: &[Vec<[u8; 2]>]| {
        let line = expected[3][12];
        strip[3].iter().filter(|pixel| **pixel == line).count()
    };
    let cycle = reach(&strip(Knob::Three, 20));
    assert!(reach(&expected) > 20);
    assert!(cycle.abs_diff(reach(&expected)) <= 1, "the cycle: {cycle}");
}
