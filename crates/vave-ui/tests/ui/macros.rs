//! The macros and the key tracking: their assignment while LFO is held, and the knobs of an armed
//! track.

use vave_mod::{CONNECTIONS, InsertIndex, MacroIndex, Norm, Place, SlotIndex, Source};
use vave_seq::{Note, RecordStatus};
use vave_ui::{Button, Knob, MixerRow, Screen};

use crate::stage::{Stage, button, track, white};

const LFO: Button = Button::Lfo;
const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
/// The row below the tracks.
const STRIP: usize = 219 * 240;

fn slot(number: u8) -> Source {
    Source::Slot(SlotIndex::new(number).unwrap())
}

fn of_macro(number: u8) -> Source {
    Source::Macro(MacroIndex::new(number).unwrap())
}

/// Turns knobs while LFO is held.
fn assign(stage: &mut Stage, turns: &[(Knob, i8)]) {
    stage.press(button(LFO));
    for (knob, detents) in turns {
        stage.turn(*knob, *detents);
    }
    stage.release(button(LFO));
}

fn assignments(stage: &Stage, on: u8) -> Vec<(Source, Place, u8, i16)> {
    let modulators = stage.session.modulation().track(track(on));
    let assignments = modulators.assignments().iter().flatten();
    assignments
        .map(|assignment| {
            let (place, number) = assignment.target();
            let amount = i32::from(assignment.amount().steps()) * 100;
            #[expect(clippy::cast_possible_truncation, reason = "a percentage is small")]
            let percent = (f64::from(amount) / 16_384.0).round() as i16;
            (assignment.source(), place, number, percent)
        })
        .collect()
}

fn macros(stage: &Stage, on: u8) -> [i32; 4] {
    let modulators = stage.session.modulation().track(track(on));
    let one = i32::from(Norm::ONE.steps());
    modulators
        .macros()
        .map(|value| (i32::from(value.steps()) * 100 + one / 2) / one)
}

fn levels(stage: &Stage) -> [i16; 4] {
    [0, 1, 2, 3].map(|on| {
        let strip = stage.session.mixer().strip(track(on));
        strip.value(MixerRow::Level)
    })
}

/// Returns a device with the first screen of a track.
fn first_screen(on: i8) -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Edit));
    stage
}

/// Lets macros 1 and 2 of a synthesizer move the cutoff, the first one up and the second one down,
/// and arms it.
fn armed_with_macros() -> Stage {
    let mut stage = first_screen(2);
    let macros = [
        (Knob::Algorithm, 4),
        (Knob::Three, 50),
        (Knob::Algorithm, 1),
        (Knob::Three, -30),
    ];
    assign(&mut stage, &macros);
    stage.tap(button(Button::Home));
    stage.tap(button(Button::Rec));
    stage.wait(2_000);
    stage
}

fn undo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
}

fn redo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveUp));
}

#[test]
fn algorithm_goes_through_the_modulators_the_macros_and_the_key_tracking() {
    for on in 0..4 {
        let mut stage = first_screen(on);
        if on == 1 {
            stage.tap(button(Button::OctaveUp));
        }
        let mut wanted: Vec<_> = (0..4).map(slot).chain((0..4).map(of_macro)).collect();
        if on > 1 {
            wanted.push(Source::KeyTracking);
        }
        let mut turns = vec![(Knob::Algorithm, -3)];
        turns.extend([(Knob::Two, 10), (Knob::Algorithm, 1)].repeat(wanted.len()));
        assign(&mut stage, &turns);
        let on = on.unsigned_abs();
        let sources: Vec<_> = assignments(&stage, on)
            .into_iter()
            .map(|(source, ..)| source)
            .collect();
        assert_eq!(sources, wanted, "track {on}");
        let before = assignments(&stage, on);
        assign(&mut stage, &[(Knob::Algorithm, 3), (Knob::Two, 1)]);
        let mut changed = before;
        changed.last_mut().unwrap().3 += 1;
        assert_eq!(assignments(&stage, on), changed, "the last one stays");
    }
}

#[test]
fn key_tracking_moves_nothing_on_the_channels_of_drums_and_chops() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Algorithm, 8)]);
    stage.tap(button(Button::Home));
    stage.tap(crate::stage::black(1));
    assign(&mut stage, &KNOBS.map(|knob| (knob, -20)));
    for on in 0..4 {
        let is_synthesizer = on > 1;
        let level = [(Source::KeyTracking, Place::Channel, 4, -20)];
        let wanted = &level[..usize::from(is_synthesizer)];
        assert_eq!(assignments(&stage, on), wanted, "track {on}");
    }
    let before = stage.drawn_from(0);
    stage.press(button(LFO));
    stage.turn(Knob::One, 1);
    stage.turn(Knob::Two, 1);
    stage.release(button(LFO));
    assert!(before == stage.drawn_from(0), "the same track is selected");
    stage.press(button(LFO));
    stage.turn(Knob::Algorithm, -1);
    stage.turn(Knob::One, 9);
    stage.release(button(LFO));
    let level = [(of_macro(3), Place::Channel, 4, 9)];
    assert_eq!(assignments(&stage, 0), level, "it is the last one there");
}

#[test]
fn the_mixer_dims_the_values_that_key_tracking_cannot_move() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Algorithm, 7)]);
    stage.tap(button(Button::Home));
    stage.tap(crate::stage::black(1));
    stage.press(button(LFO));
    stage.turn(Knob::Algorithm, 0);
    let of_macro = stage.drawn_from(0);
    stage.turn(Knob::Algorithm, 1);
    let of_keys = stage.drawn_from(0);
    let has_changed = |column: usize| {
        let cards = of_macro.chunks(240).zip(of_keys.chunks(240)).skip(180);
        let left = 4 + column * 59;
        cards
            .into_iter()
            .any(|(old, new)| old[left..left + 55] != new[left..left + 55])
    };
    assert_eq!([0, 1, 2, 3].map(has_changed), [true, true, false, false]);
}

#[test]
fn without_key_tracking_on_a_track_lfo_with_edit_opens_its_modulators() {
    for on in [0, 1] {
        let mut stage = first_screen(2);
        assign(&mut stage, &[(Knob::Algorithm, 8), (Knob::Three, 10)]);
        stage.tap(button(Button::Home));
        stage.turn(Knob::Select, on - 2);
        stage.tap(button(Button::Edit));
        stage.chord(button(LFO), button(Button::Edit));
        assert_eq!(stage.interface.screen(), Screen::Modulators, "track {on}");
        stage.tap(button(Button::Home));
        if on == 1 {
            stage.tap(button(Button::OctaveUp));
        }
        assign(&mut stage, &[(Knob::Two, 5)]);
        let assigned = assignments(&stage, on.unsigned_abs());
        let sources: Vec<_> = assigned.iter().map(|(source, ..)| *source).collect();
        assert_eq!(sources, [slot(0)], "track {on}");
    }
}

#[test]
fn the_knobs_turn_the_macros_of_the_armed_track_and_no_level() {
    let mut stage = armed_with_macros();
    let before = levels(&stage);
    stage.turn(Knob::One, 30);
    stage.turn(Knob::Two, 127);
    stage.turn(Knob::Select, -2);
    stage.turn(Knob::One, 12);
    assert_eq!(macros(&stage, 2), [42, 100, 0, 0], "one detent is 1%");
    assert_eq!(levels(&stage), before);
    for on in [0, 1, 3] {
        assert_eq!(macros(&stage, on), [0; 4]);
    }
    stage.turn(Knob::One, -50);
    assert_eq!(macros(&stage, 2), [0, 100, 0, 0]);
    stage.tap(button(Button::Home));
    stage.turn(Knob::One, -5);
    assert_eq!(macros(&stage, 2), [0, 100, 0, 0]);
    assert!(levels(&stage) != before, "the levels are back");
}

#[test]
fn a_free_macro_keeps_its_value_and_does_not_turn() {
    let mut stage = armed_with_macros();
    let before = stage.drawn_from(0);
    stage.turn(Knob::Three, 20);
    stage.turn(Knob::Four, -20);
    assert_eq!(macros(&stage, 2), [0; 4]);
    assert!(before == stage.drawn_from(0), "a free one shows no turn");
    stage.turn(Knob::One, 60);
    stage.tap(button(Button::Edit));
    assign(&mut stage, &[(Knob::Algorithm, -1), (Knob::Three, -50)]);
    assert_eq!(assignments(&stage, 2).len(), 1, "macro 1 is free");
    stage.tap(button(Button::Home));
    stage.turn(Knob::One, -20);
    assert_eq!(macros(&stage, 2), [60, 0, 0, 0]);
    stage.tap(button(Button::Edit));
    assign(&mut stage, &[(Knob::Two, 10)]);
    stage.tap(button(Button::Home));
    stage.turn(Knob::One, -20);
    assert_eq!(macros(&stage, 2), [40, 0, 0, 0]);
}

#[test]
fn the_undo_takes_a_turn_of_a_macro_back() {
    let mut stage = armed_with_macros();
    stage.turn(Knob::One, 30);
    stage.turn(Knob::One, 10);
    stage.wait(2_000);
    stage.turn(Knob::Two, 25);
    assert_eq!(macros(&stage, 2), [40, 25, 0, 0]);
    undo(&mut stage);
    assert_eq!(macros(&stage, 2), [40, 0, 0, 0]);
    undo(&mut stage);
    assert_eq!(macros(&stage, 2), [0; 4], "turns in a row are one step");
    redo(&mut stage);
    redo(&mut stage);
    assert_eq!(macros(&stage, 2), [40, 25, 0, 0]);
}

#[test]
fn the_overview_names_a_macro_for_a_second_after_its_last_turn() {
    let mut stage = armed_with_macros();
    let below = |stage: &Stage| stage.drawn_from(0)[STRIP..].to_vec();
    let bars = below(&stage);
    stage.turn(Knob::One, 50);
    let named = below(&stage);
    assert!(named != bars, "a turn shows");
    stage.wait(900);
    stage.turn(Knob::One, -1);
    stage.wait(900);
    let still_named = below(&stage);
    assert!(still_named != bars && still_named != named, "the value");
    stage.draw();
    stage.wait(100);
    let turned = below(&stage);
    assert!(turned != bars && turned != still_named);
    stage.draw();
    assert!(stage.display == stage.drawn_from(0), "all of it is new");
    stage.turn(Knob::One, 1);
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Rec));
    let mut other = armed_with_macros();
    other.turn(Knob::Select, 1);
    other.tap(button(Button::Rec));
    assert!(
        below(&stage) == below(&other),
        "another armed track names none"
    );
}

/// Returns the columns of the four icons, of which some differ between two pictures of a macro.
fn changed_targets(old: &Stage, new: &Stage) -> [bool; 4] {
    let [old, new] = [old, new].map(|stage| stage.drawn_from(0));
    [0, 1, 2, 3].map(|target| {
        let left = 78 + target * 39;
        let rows = old.chunks(240).zip(new.chunks(240)).skip(219);
        rows.into_iter()
            .any(|(old, new)| old[left..left + 36] != new[left..left + 36])
    })
}

#[test]
fn a_turned_macro_shows_four_targets_or_three_and_the_number_of_the_others() {
    let with = |amounts: &[i8]| {
        let mut stage = first_screen(2);
        let (first, others) = amounts.split_at(amounts.len().min(4));
        let turns = |amounts: &[i8]| {
            let turns = KNOBS.into_iter().zip(amounts.iter().copied());
            turns.collect::<Vec<_>>()
        };
        assign(&mut stage, &[(Knob::Algorithm, 4)]);
        assign(&mut stage, &turns(first));
        stage.tap(button(Button::Edit));
        stage.tap(button(Button::OctaveUp));
        assign(&mut stage, &turns(others));
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Rec));
        stage.turn(Knob::One, 50);
        assert_eq!(assignments(&stage, 2).len(), amounts.len());
        stage
    };
    let four = with(&[20; 4]);
    let changed = |amounts: &[i8]| changed_targets(&four, &with(amounts));
    assert_eq!(changed(&[20; 4]), [false; 4]);
    assert_eq!(changed(&[20; 3]), [false, false, false, true]);
    assert_eq!(changed(&[20, -20, 20, 20]), [false, true, false, false]);
    assert_eq!(changed(&[20; 5]), [false, false, false, true]);
    let [five, six] = [&[20; 5][..], &[20; 6]].map(with);
    assert_eq!(changed_targets(&five, &six), [false, false, false, true]);
}

#[test]
fn a_turned_macro_draws_only_the_lower_edge() {
    let mut stage = armed_with_macros();
    let steps = |stage: &mut Stage| {
        let steps = 1 + core::iter::from_fn(|| (!stage.draw_step().0).then_some(())).count();
        assert!(stage.display == stage.drawn_from(0), "all of it is new");
        steps
    };
    let opened = steps(&mut stage);
    let turned = [(Knob::One, 9), (Knob::One, 1), (Knob::Two, 5)].map(|(knob, detents)| {
        stage.turn(knob, detents);
        steps(&mut stage)
    });
    stage.wait(1_100);
    let over = steps(&mut stage);
    assert!(turned.iter().all(|steps| *steps <= 12), "{turned:?}");
    assert!(over <= 12 && opened > 24, "{over} and {opened}");
    stage.turn(Knob::One, 3);
    stage.turn(Knob::Select, 1);
    assert!(steps(&mut stage) > 24, "the frame moves");
}

#[test]
fn the_knobs_assign_nothing_on_the_overview_of_an_armed_track() {
    let mut stage = armed_with_macros();
    let before = assignments(&stage, 2);
    assign(&mut stage, &KNOBS.map(|knob| (knob, 20)));
    for on in [0, 1, 3] {
        assert_eq!(assignments(&stage, on), []);
    }
    assert_eq!(assignments(&stage, 2), before);
    assert_eq!(macros(&stage, 2), [0; 4]);
    stage.press(button(LFO));
    stage.turn(Knob::Algorithm, -5);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Modulators);
}

#[test]
fn lfo_with_edit_opens_the_list_of_a_macro_and_home_leads_to_the_modulators() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Three, 20), (Knob::Algorithm, 5)]);
    assign(&mut stage, &[(Knob::Two, 30), (Knob::Three, 40)]);
    stage.chord(button(LFO), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Connections);
    assert!(!stage.is_lit(button(Button::Edit)));
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::One, -5);
    let place = Place::Instrument;
    let all = [
        (slot(0), place, 8, 20),
        (of_macro(1), place, 13, 30),
        (of_macro(1), place, 8, 35),
    ];
    assert_eq!(assignments(&stage, 2), all);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Modulators);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
    assign(&mut stage, &[(Knob::Three, 1)]);
    assert_eq!(
        assignments(&stage, 2)[0],
        (slot(0), place, 8, 21),
        "the modulator in the frame is selected again"
    );
}

#[test]
fn an_undo_in_the_list_shows_the_source_that_it_brings_back() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Algorithm, 6), (Knob::Three, 40)]);
    stage.wait(2_000);
    assign(&mut stage, &[(Knob::Algorithm, 2), (Knob::Three, 10)]);
    stage.wait(2_000);
    stage.chord(button(LFO), button(Button::Edit));
    let of_keys = stage.drawn_from(0);
    stage.turn(Knob::One, -10);
    stage.wait(2_000);
    assert!(stage.drawn_from(0) != of_keys, "the row is dim");
    undo(&mut stage);
    assert!(stage.drawn_from(0) == of_keys, "the row is back");
}

#[test]
fn an_undo_in_the_list_selects_the_source_of_the_connection() {
    let place = Place::Instrument;
    for (first, opened) in [(4, 4), (8, -8), (-8, 6), (-8, 8), (5, -8)] {
        let mut stage = first_screen(2);
        assign(&mut stage, &[(Knob::Algorithm, first), (Knob::Three, 40)]);
        stage.wait(2_000);
        assign(&mut stage, &[(Knob::Three, 10)]);
        stage.wait(2_000);
        let assigned = assignments(&stage, 2)[0].0;
        assign(&mut stage, &[(Knob::Algorithm, opened)]);
        stage.chord(button(LFO), button(Button::Edit));
        if stage.interface.screen() == Screen::Modulators {
            stage.turn(Knob::Select, -4);
            stage.tap(button(Button::Edit));
            stage.tap(button(Button::Edit));
        }
        assert_eq!(stage.interface.screen(), Screen::Connections);
        undo(&mut stage);
        stage.wait(2_000);
        stage.turn(Knob::One, 5);
        let changed = [(assigned, place, 8, 45)];
        assert_eq!(assignments(&stage, 2), changed, "{first} and {opened}");
    }
}

#[test]
fn an_undo_in_the_list_keeps_the_page_of_the_modulator() {
    let mut stage = first_screen(2);
    assign(&mut stage, &[(Knob::Three, 40)]);
    stage.chord(button(LFO), button(Button::Edit));
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::OctaveUp));
    let second = stage.drawn_from(0);
    stage.tap(button(Button::Edit));
    stage.wait(2_000);
    stage.turn(Knob::One, 5);
    undo(&mut stage);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Modulator);
    assert!(second == stage.drawn_from(0), "it is the second page");
}

#[test]
fn a_full_table_refuses_a_macro_and_marks_the_sources_that_fill_it() {
    let mut stage = first_screen(0);
    assign(&mut stage, &[(Knob::Algorithm, 3)]);
    for _ in 0..4 {
        assign(&mut stage, &[(Knob::Algorithm, 1)]);
        for hit in 0..8 {
            stage.tap(white(hit));
            assign(&mut stage, &KNOBS.map(|knob| (knob, 3)));
        }
    }
    let full = assignments(&stage, 0);
    assert_eq!(full.len(), CONNECTIONS);
    let of_macros = full
        .iter()
        .filter(|(source, ..)| matches!(source, Source::Macro(_)));
    assert_eq!(of_macros.count(), CONNECTIONS);
    stage.press(button(LFO));
    stage.turn(Knob::Algorithm, -7);
    stage.turn(Knob::Algorithm, 6);
    let before = stage.drawn_from(0);
    stage.turn(Knob::One, 3);
    assert_eq!(assignments(&stage, 0), full);
    let refused = stage.drawn_from(0);
    let changed = |column: usize| {
        let row = 12 + 3;
        let left = row * 240 + 14 + column * 23 + usize::from(column > 3) * 4;
        before[left..left + 20] != refused[left..left + 20]
    };
    assert_eq!([0, 1, 2, 3].map(changed), [false; 4], "the modulators");
    assert_eq!([4, 5, 6, 7].map(changed), [true, true, false, false]);
    let sign = 240 * 67..240 * 103;
    assert!(
        before[sign.clone()] != refused[sign],
        "a sign says that all are in use"
    );
}

#[test]
fn another_effect_takes_the_connections_and_leaves_the_macro() {
    let mut stage = armed_with_macros();
    stage.turn(Knob::One, 70);
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Algorithm, 1);
    stage.tap(button(Button::Edit));
    assign(&mut stage, &[(Knob::Algorithm, 1), (Knob::Two, 20)]);
    let insert = Place::Insert(InsertIndex::new(0).unwrap());
    let has_effect = |stage: &Stage| {
        let all = assignments(stage, 2);
        all.iter().any(|(_, place, ..)| *place == insert)
    };
    assert!(has_effect(&stage));
    stage.turn(Knob::Algorithm, 1);
    assert!(!has_effect(&stage));
    assert_eq!(macros(&stage, 2), [70, 0, 0, 0]);
    undo(&mut stage);
    assert!(has_effect(&stage));
}

fn recording(stage: &Stage) -> RecordStatus {
    stage.session.status(&stage.patches).recording()
}

/// Returns the notes of all clips.
fn all_notes(stage: &Stage) -> Vec<Vec<Note>> {
    let clips = (0..4).flat_map(|on| (0..4).map(move |place| (on, place)));
    clips
        .map(|(on, place)| stage.raw_notes(on, place))
        .collect()
}

/// Returns the overview with macros on the armed track, on which a take waits.
fn waiting() -> Stage {
    let mut stage = armed_with_macros();
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::Rec));
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(2)));
    stage
}

/// Plays on in steps of 10 ms, as a device does, until the take has another state.
fn play_until(stage: &mut Stage, is_over: impl Fn(RecordStatus) -> bool) {
    for _ in 0..500 {
        if is_over(recording(stage)) {
            return;
        }
        stage.play(10);
    }
    panic!("the take stays {:?}", recording(stage));
}

#[test]
fn a_turned_macro_leaves_a_take_and_its_clips_alone() {
    let mut stage = waiting();
    let notes = all_notes(&stage);
    let turn = |stage: &mut Stage, value: i32| {
        let before = recording(stage);
        stage.turn(Knob::One, 10);
        assert_eq!(macros(stage, 2), [value, 0, 0, 0]);
        assert_eq!(recording(stage), before);
    };
    turn(&mut stage, 10);
    stage.tap(button(Button::Play));
    play_until(&mut stage, |take| matches!(take, RecordStatus::CountIn(..)));
    turn(&mut stage, 20);
    play_until(&mut stage, |take| {
        matches!(take, RecordStatus::Recording(_))
    });
    turn(&mut stage, 30);
    for _ in 0..20 {
        stage.play(100);
        stage.turn(Knob::One, 1);
    }
    stage.tap(button(Button::Rec));
    stage.play(100);
    assert_eq!(recording(&stage), RecordStatus::Off);
    assert_eq!(macros(&stage, 2), [50, 0, 0, 0]);
    assert_eq!(all_notes(&stage), notes, "only keys record");
}

#[test]
fn an_undo_during_a_take_takes_a_macro_back_before_the_notes() {
    let mut stage = waiting();
    let empty = all_notes(&stage);
    stage.turn(Knob::One, 10);
    undo(&mut stage);
    assert_eq!(macros(&stage, 2), [0; 4]);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(2)));
    stage.tap(button(Button::Play));
    play_until(&mut stage, |take| matches!(take, RecordStatus::CountIn(..)));
    stage.turn(Knob::One, 20);
    undo(&mut stage);
    assert_eq!(macros(&stage, 2), [0; 4]);
    assert!(matches!(recording(&stage), RecordStatus::CountIn(..)));
    play_until(&mut stage, |take| {
        matches!(take, RecordStatus::Recording(_))
    });
    stage.press(white(3));
    for _ in 0..20 {
        stage.play(10);
    }
    stage.release(white(3));
    for _ in 0..20 {
        stage.play(10);
    }
    let played = all_notes(&stage);
    assert_ne!(played, empty, "the note is in its clip");
    stage.turn(Knob::One, 30);
    undo(&mut stage);
    assert_eq!(macros(&stage, 2), [0; 4]);
    assert_eq!(all_notes(&stage), played, "the note stays");
    undo(&mut stage);
    assert_eq!(all_notes(&stage), empty);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(2)));
    redo(&mut stage);
    redo(&mut stage);
    assert_eq!(all_notes(&stage), played);
    assert_eq!(macros(&stage, 2), [30, 0, 0, 0]);
}

#[test]
fn the_sign_of_a_count_in_and_a_turned_macro_show_together() {
    let middle = |stage: &Stage| stage.drawn_from(0)[70 * 240..170 * 240].to_vec();
    let below = |stage: &Stage| stage.drawn_from(0)[STRIP..].to_vec();
    let mut stage = waiting();
    stage.tap(button(Button::Play));
    play_until(&mut stage, |take| {
        matches!(take, RecordStatus::CountIn(_, 4))
    });
    stage.draw();
    let sign = middle(&stage);
    stage.turn(Knob::One, 50);
    let mut without = armed_with_macros();
    without.turn(Knob::One, 50);
    assert!(middle(&stage) == sign, "the sign stays");
    assert!(below(&stage) == below(&without), "the macro shows");
    stage.draw();
    assert!(stage.display == stage.drawn_from(0), "all of it is new");
    for beats in [3, 2, 1] {
        let old = middle(&stage);
        play_until(
            &mut stage,
            |take| matches!(take, RecordStatus::CountIn(_, now) if now == beats),
        );
        stage.turn(Knob::One, 1);
        assert!(middle(&stage) != old, "beat {beats}");
        stage.draw();
        assert!(stage.display == stage.drawn_from(0), "beat {beats}");
    }
}
