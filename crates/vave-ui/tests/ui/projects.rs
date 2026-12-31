//! The list of projects, the question before another one opens, and the memory that keeps
//! them.

use vave_mod::Norm;
use vave_ui::{
    Button, Control, Event, Knob, Miniature, Modulation, ProjectMemory, ProjectNumber,
    ProjectRequest, RequestOutcome, Screen, Session, StoredProject,
};

use crate::stage::{Seen, Stage, black, button, track, white};

fn place(number: u8) -> ProjectNumber {
    ProjectNumber::new(number).unwrap()
}

fn sel() -> Control {
    button(Button::Sel)
}

fn home() -> Control {
    button(Button::Home)
}

/// Selects a place of the list, which is open, and presses SEL.
fn choose(stage: &mut Stage, number: i8) {
    stage.turn(Knob::Select, -4);
    stage.turn(Knob::Select, number);
    stage.tap(sel());
}

fn has_notes(stage: &Stage) -> bool {
    Miniature::of(stage.session.song()) != Miniature::EMPTY
}

/// Enters a note on the first step of the first clip.
fn add_note(stage: &mut Stage) {
    stage.open(0, 0);
    stage.tap(white(0));
    stage.tap(home());
}

#[test]
fn without_a_store_neither_home_nor_save_does_anything_on_the_overview() {
    let mut stage = Stage::with_demo();
    stage.tap(home());
    assert_eq!(stage.interface.screen(), Screen::Overview);
    stage.tap(button(Button::Save));
    assert_eq!(stage.interface.project_request(), None);
}

#[test]
fn a_tap_on_home_shows_the_list_while_the_music_goes_on() {
    let mut stage = Stage::with_projects();
    stage.tap(white(0));
    stage.play(100);
    stage.tap(home());
    assert_eq!(stage.interface.screen(), Screen::Projects);
    assert!(stage.session.is_running());
    stage.tap(home());
    assert_eq!(stage.interface.screen(), Screen::Projects);
    stage.chord(button(Button::Glo), home());
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!(stage.session.is_running());
}

#[test]
fn the_open_project_is_selected_and_choosing_it_only_leads_back() {
    for control in [sel(), white(0)] {
        let mut stage = Stage::with_projects();
        add_note(&mut stage);
        stage.tap(white(0));
        stage.tap(home());
        stage.tap(control);
        assert_eq!(stage.interface.screen(), Screen::Overview);
        assert!(stage.session.is_running());
        assert!(has_notes(&stage));
    }
}

#[test]
fn a_white_key_selects_a_project_and_its_second_press_opens_it() {
    let mut stage = Stage::with_projects();
    stage.tap(home());
    let mut by_knob = stage.fork();
    by_knob.turn(Knob::Select, 2);
    stage.tap(white(2));
    assert_eq!(stage.interface.screen(), Screen::Projects);
    let is_same = stage.drawn_from(0) == by_knob.drawn_from(0);
    assert!(is_same, "the key selects as SELECT does");
    stage.tap(white(1));
    stage.tap(white(2));
    assert_eq!(stage.interface.screen(), Screen::Projects, "1 was between");
    assert!(has_notes(&stage));
    stage.tap(white(2));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!(!has_notes(&stage));
}

#[test]
fn a_white_key_asks_about_unsaved_changes_as_sel_does() {
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    add_note(&mut stage);
    stage.tap(home());
    stage.tap(white(3));
    stage.tap(white(3));
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
    stage.tap(white(3));
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
    assert!(!stage.is_lit(white(3)));
}

#[test]
fn the_key_of_the_selected_project_pulses_and_the_other_three_are_solid() {
    let mut stage = Stage::with_projects();
    stage.tap(home());
    for selected in [0, 3] {
        stage.tap(white(selected));
        if stage.interface.screen() == Screen::Overview {
            stage.tap(home());
        }
        let mut dark = [0; 16];
        for _ in 0..200 {
            for (key, dark) in (0..).zip(&mut dark) {
                *dark += u32::from(!stage.is_lit(white(key)));
            }
            stage.now += 20;
        }
        for (key, dark) in (0..).zip(dark) {
            let expected = match key {
                4.. => 200,
                _ if key == selected => 40,
                _ => 0,
            };
            assert_eq!(dark, expected, "key {key}");
        }
    }
}

#[test]
fn edit_opens_no_project() {
    let mut stage = Stage::with_projects();
    stage.tap(home());
    stage.turn(Knob::Select, 1);
    assert!(!stage.is_lit(button(Button::Edit)));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Projects);
    assert!(has_notes(&stage));
}

#[test]
fn an_empty_place_opens_an_empty_project_and_the_first_one_comes_back() {
    let mut stage = Stage::with_projects();
    let demo = Miniature::of(stage.session.song());
    let (tempo, chops) = (
        stage.session.status(&stage.patches).tempo(),
        stage.session.chops().clone(),
    );
    stage.turn(Knob::One, -10);
    let level = |stage: &Stage| *stage.session.mixer().strip(track(0));
    let quiet = level(&stage);
    let fx = button(Button::Fx);
    stage.tap(fx);
    stage.turn(Knob::Algorithm, 2);
    stage.tap(home());
    stage.press(button(Button::Lfo));
    stage.turn(Knob::Two, 9);
    stage.tap(button(Button::Edit));
    stage.release(button(Button::Lfo));
    stage.turn(Knob::Algorithm, 2);
    stage.tap(home());
    stage.tap(home());
    stage.tap(black(1));
    stage.tap(fx);
    stage.turn(Knob::Three, 9);
    stage.tap(home());
    stage.tap(home());
    let effects = *stage.session.effects();
    let modulation = stage.session.modulation().clone();
    let changes = *stage.session.modulation_changes();
    let has_changed = |stage: &Stage, old: [u32; 4]| {
        let new = *stage.session.modulation_changes();
        new.iter().zip(old).all(|(new, old)| *new != old)
    };
    stage.tap(home());
    choose(&mut stage, 2);
    assert_eq!(
        *stage.session.effects(),
        Session::new().effects().to_owned()
    );
    assert_eq!(*stage.session.modulation(), Modulation::new());
    assert!(has_changed(&stage, changes));
    let changes = *stage.session.modulation_changes();
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!(!has_notes(&stage));
    assert_ne!(level(&stage), quiet);
    assert_ne!(stage.session.status(&stage.patches).tempo(), tempo);
    stage.tap(home());
    choose(&mut stage, 0);
    assert_eq!(Miniature::of(stage.session.song()), demo);
    assert_eq!(
        level(&stage),
        quiet,
        "the change was saved without a question"
    );
    assert_eq!(stage.session.status(&stage.patches).tempo(), tempo);
    assert_eq!(*stage.session.chops(), chops);
    assert_eq!(*stage.session.effects(), effects);
    assert_eq!(*stage.session.modulation(), modulation);
    assert!(has_changed(&stage, changes));
    assert!(effects != *Session::new().effects() && modulation != Modulation::new());
}

#[test]
fn a_macro_makes_the_project_unsaved_and_comes_back_with_it() {
    let mut stage = Stage::with_projects();
    let [save, lfo] = [Button::Save, Button::Lfo].map(button);
    stage.turn(Knob::Select, 3);
    stage.tap(button(Button::Edit));
    stage.press(lfo);
    stage.turn(Knob::Algorithm, 4);
    stage.turn(Knob::Three, 30);
    stage.turn(Knob::Algorithm, 4);
    stage.turn(Knob::Three, 20);
    stage.release(lfo);
    stage.tap(home());
    stage.tap(button(Button::Rec));
    stage.tap(save);
    assert!(!stage.is_lit(save));
    stage.turn(Knob::One, 55);
    assert!(stage.is_lit(save));
    let modulation = stage.session.modulation().clone();
    assert!(modulation.track(track(3)).macros()[0] > Norm::HALF);
    stage.tap(home());
    stage.tap(home());
    choose(&mut stage, 2);
    assert_eq!(*stage.session.modulation(), Modulation::new());
    stage.tap(home());
    choose(&mut stage, 0);
    assert_eq!(*stage.session.modulation(), modulation);
}

#[test]
fn opening_another_project_stops_the_music_and_ends_every_note() {
    let mut stage = Stage::with_projects();
    stage.tap(black(6));
    stage.play(300);
    assert_ne!(stage.starts, []);
    stage.tap(home());
    choose(&mut stage, 1);
    assert!(!stage.session.is_running());
    stage.play(50);
    assert_eq!(stage.sounding(), []);
    stage.tap(button(Button::Play));
    stage.starts.clear();
    stage.play(500);
    assert_eq!(stage.starts, [], "the old clips play on");
}

#[test]
fn the_question_comes_only_with_the_setting_and_with_unsaved_changes() {
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    stage.press(white(0));
    stage.release(white(0));
    stage.tap(black(1));
    stage.press(white(2));
    stage.release(white(2));
    stage.tap(home());
    stage.tap(home());
    choose(&mut stage, 1);
    assert_eq!(
        stage.interface.screen(),
        Screen::Overview,
        "nothing has changed"
    );
    add_note(&mut stage);
    stage.tap(home());
    choose(&mut stage, 0);
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
}

/// Returns a device that asks whether to save the note in the second project before the
/// first one opens.
fn asked() -> Stage {
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    stage.tap(home());
    choose(&mut stage, 1);
    add_note(&mut stage);
    stage.tap(black(6));
    stage.tap(home());
    choose(&mut stage, 0);
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
    assert!(
        stage.session.is_running(),
        "the question does not stop the music"
    );
    stage
}

fn has_saved_note(stage: &mut Stage) -> bool {
    stage.tap(home());
    choose(stage, 1);
    has_notes(stage)
}

#[test]
fn the_green_button_and_save_save_and_open() {
    for control in [sel(), button(Button::Save)] {
        let mut stage = asked();
        stage.tap(control);
        assert_eq!(stage.interface.screen(), Screen::Overview);
        assert!(!stage.session.is_running());
        assert!(has_saved_note(&mut stage));
    }
}

#[test]
fn save_saves_also_while_the_red_button_is_selected() {
    let mut stage = asked();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Save));
    assert!(has_saved_note(&mut stage));
}

#[test]
fn the_red_button_opens_without_saving() {
    let mut stage = asked();
    stage.turn(Knob::Select, 1);
    stage.tap(sel());
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!(has_notes(&stage), "the demo is open");
    assert!(!has_saved_note(&mut stage));
}

#[test]
fn home_leaves_the_question_and_saves_nothing() {
    let mut stage = asked();
    stage.tap(home());
    assert_eq!(stage.interface.screen(), Screen::Projects);
    assert!(stage.session.is_running());
    choose(&mut stage, 0);
    assert_eq!(
        stage.interface.screen(),
        Screen::SaveQuestion,
        "it is still not saved"
    );
    stage.chord(button(Button::Glo), home());
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!(stage.session.is_running());
}

#[test]
fn no_other_button_leaves_the_question() {
    let mut stage = asked();
    for other in [
        Button::Seq,
        Button::Edit,
        Button::OctaveDown,
        Button::Fx,
        Button::Glo,
        Button::Rec,
    ] {
        stage.tap(button(other));
        assert_eq!(stage.interface.screen(), Screen::SaveQuestion, "{other:?}");
    }
    stage.tap(button(Button::Play));
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
    assert!(!stage.session.is_running());
}

#[test]
fn the_question_lights_sel_save_and_home_without_flashing() {
    let mut stage = asked();
    for _ in 0..40 {
        for control in [sel(), button(Button::Save), home()] {
            assert!(stage.is_lit(control), "{control:?}");
        }
        stage.play(45);
    }
}

#[test]
fn save_saves_the_open_project_only_while_the_song_is_stopped() {
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    add_note(&mut stage);
    stage.tap(white(0));
    stage.tap(button(Button::Save));
    stage.tap(home());
    choose(&mut stage, 1);
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
    stage.tap(home());
    stage.tap(button(Button::Play));
    stage.tap(button(Button::Save));
    choose(&mut stage, 1);
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

#[test]
fn a_note_that_is_held_while_a_project_opens_does_not_change_the_new_one() {
    let mut stage = Stage::with_projects();
    stage.open(0, 0);
    stage.press(white(1));
    stage.turn(Knob::One, 1);
    stage.tap(home());
    stage.tap(home());
    choose(&mut stage, 1);
    stage.release(white(1));
    stage.wait(1_000);
    assert!(!has_notes(&stage));
    stage.play(50);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn the_undo_does_not_reach_the_project_before() {
    let mut stage = Stage::with_projects();
    add_note(&mut stage);
    stage.tap(home());
    choose(&mut stage, 1);
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert!(!has_notes(&stage));
}

#[test]
fn a_slow_store_gets_one_request_after_the_other_and_nothing_changes_meanwhile() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    add_note(&mut stage);
    stage.tap(home());
    choose(&mut stage, 3);
    let save = Some(ProjectRequest::Save(place(0)));
    assert_eq!(stage.interface.project_request(), save);
    stage.event(Event::Turn(Knob::Select, -1));
    stage.chord(button(Button::Seq), button(Button::Edit));
    stage.tap(button(Button::Play));
    assert_eq!(stage.interface.project_request(), save);
    assert_eq!(stage.interface.screen(), Screen::Projects);
    assert!(!stage.session.is_running());
    stage.finish_request(RequestOutcome::Done);
    let open = Some(ProjectRequest::Open(place(3)));
    assert_eq!(stage.interface.project_request(), open);
    stage.finish_request(RequestOutcome::Done);
    assert_eq!(stage.interface.project_request(), None);
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

#[test]
fn a_save_that_fails_opens_nothing() {
    let mut stage = asked();
    stage.memory = None;
    stage.tap(sel());
    stage.finish_request(RequestOutcome::Failed);
    assert_eq!(stage.interface.project_request(), None);
    assert_eq!(stage.interface.screen(), Screen::Projects);
    choose(&mut stage, 0);
    assert_eq!(
        stage.interface.screen(),
        Screen::SaveQuestion,
        "it is still not saved"
    );
}

/// Returns how many pixels differ from an earlier picture of the same screen. The breakwater
/// of the overview does not count, because its water always moves.
fn difference(stage: &Stage, other: &[[u8; 2]]) -> usize {
    let present = stage.drawn_from(0);
    let is_overview = stage.interface.screen() == Screen::Overview;
    let rows = if is_overview { 219 } else { 240 };
    let pairs = present.iter().zip(other).take(240 * rows);
    pairs.filter(|(new, old)| new != old).count()
}

#[test]
fn a_failed_request_shows_a_sign_for_a_second_on_every_screen() {
    type Do = fn(&mut Stage);
    let save: Do = |stage| stage.tap(button(Button::Save));
    let ways: [(&str, Do, Do); 4] = [
        ("overview", |_| {}, save),
        ("mixer", |stage| stage.tap(black(1)), save),
        ("steps", |stage| stage.open(0, 0), save),
        ("list", |stage| stage.tap(home()), |stage| choose(stage, 1)),
    ];
    for (name, open, ask) in ways {
        let mut stage = Stage::with_projects();
        stage.memory = None;
        stage.turn(Knob::One, -1);
        open(&mut stage);
        ask(&mut stage);
        assert!(stage.interface.project_request().is_some(), "{name}");
        let before = stage.drawn_from(0);
        stage.draw();
        stage.finish_request(RequestOutcome::Failed);
        for millis in [0, 900] {
            stage.wait(millis);
            stage.draw();
            assert!(stage.drawn_from(0) == stage.display, "{name}");
            let changed = difference(&stage, &before);
            assert!(changed > 6_000, "{name}, {millis} ms: {changed} pixels");
        }
        stage.wait(100);
        stage.draw();
        assert!(stage.drawn_from(0) == stage.display, "{name}");
        assert_eq!(difference(&stage, &before), 0, "{name}");
    }
}

#[test]
fn the_sign_goes_while_the_next_request_waits() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.tap(home());
    choose(&mut stage, 1);
    let list = stage.drawn_from(0);
    for _ in 0..2 {
        stage.finish_request(RequestOutcome::Failed);
        stage.press(sel());
        stage.release(sel());
    }
    stage.wait(0);
    assert!(difference(&stage, &list) > 6_000);
    stage.wait(1_000);
    assert!(stage.interface.project_request().is_some());
    assert_eq!(difference(&stage, &list), 0);
}

/// The sign waits a moment, so that a write in RAM does not make it flash.
#[test]
fn a_disk_shows_while_a_write_takes_long() {
    let mut stage = Stage::with_projects();
    stage.turn(Knob::One, -1);
    stage.memory = None;
    let before = stage.drawn_from(0);
    stage.tap(button(Button::Save));
    stage.wait(0);
    stage.wait(199);
    assert_eq!(difference(&stage, &before), 0);
    stage.wait(1);
    let shown = stage.drawn_from(0);
    assert!(difference(&stage, &before) > 6_000);
    stage.tap(button(Button::Play));
    stage.wait(5_000);
    assert_eq!(difference(&stage, &shown), 0, "nothing else happens");
    stage.finish_request(RequestOutcome::Failed);
    let failed = difference(&stage, &shown);
    assert!(failed > 1_000, "{failed} pixels tell the failure apart");
    stage.tap(button(Button::Save));
    stage.finish_request(RequestOutcome::Done);
    assert_eq!(difference(&stage, &before), 0);
}

#[test]
fn a_request_that_only_reads_shows_no_disk() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.tap(home());
    choose(&mut stage, 1);
    let open = ProjectRequest::Open(place(1));
    assert_eq!(stage.interface.project_request(), Some(open));
    let before = stage.drawn_from(0);
    stage.wait(0);
    stage.wait(1_000);
    assert_eq!(difference(&stage, &before), 0);
}

#[test]
fn a_save_that_succeeds_takes_the_sign_away() {
    let mut stage = Stage::with_projects();
    stage.turn(Knob::One, -1);
    let before = stage.drawn_from(0);
    stage.memory = None;
    for outcome in [RequestOutcome::Failed, RequestOutcome::Done] {
        stage.tap(button(Button::Save));
        stage.finish_request(outcome);
    }
    assert_eq!(difference(&stage, &before), 0);
}

#[test]
fn a_device_can_ask_before_its_projects_are_offered() {
    let mut stage = Stage::with_demo();
    stage.interface.set_asks_to_save(true);
    let mut memory = Box::new(ProjectMemory::new());
    memory.offer(&mut stage.interface, &mut stage.session);
    stage.memory = Some(memory);
    add_note(&mut stage);
    stage.tap(home());
    choose(&mut stage, 1);
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
}

#[test]
fn the_list_has_four_places() {
    assert_eq!(ProjectNumber::all().count(), 4);
    assert_eq!(ProjectNumber::new(4), None);
}

/// Returns the notes of the highest white key in the last clip of the bass, which the demo
/// leaves out.
fn high_notes(stage: &Stage) -> Vec<Seen> {
    let mut notes = stage.notes(2, 3);
    notes.retain(|(_, _, number, _)| *number == 55);
    notes
}

/// Returns a device in the editor of a melody, whose new note of a held key lasts
/// into another note with the same number.
fn with_a_held_note_over_another() -> Stage {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.open(2, 3);
    stage.turn(Knob::Select, 2);
    stage.tap(white(15));
    stage.wait(1_000);
    stage.turn(Knob::Select, -2);
    stage.press(white(15));
    stage.turn(Knob::Select, 2);
    stage.wait(1_000);
    stage
}

#[test]
fn a_release_changes_nothing_while_the_song_is_being_saved() {
    let mut stage = with_a_held_note_over_another();
    stage.press(button(Button::Save));
    assert_eq!(
        stage.interface.project_request(),
        Some(ProjectRequest::Save(place(0)))
    );
    let saved = high_notes(&stage);
    stage.release(white(15));
    stage.wait(1_000);
    assert_eq!(high_notes(&stage), saved);
    assert_eq!(saved.len(), 1, "the note that lasts has replaced the other");
}

#[test]
fn a_tap_that_waits_for_a_second_one_ends_before_the_song_is_saved() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.open(2, 3);
    stage.tap(white(15));
    stage.wait(1_000);
    stage.tap(white(15));
    stage.press(button(Button::Save));
    let saved = high_notes(&stage);
    stage.wait(1_000);
    assert_eq!((saved, high_notes(&stage)), (vec![], vec![]));
}

#[test]
fn a_button_that_goes_up_during_a_request_opens_nothing() {
    for held in [Button::Home, Button::Edit] {
        let mut stage = Stage::with_projects();
        stage.memory = None;
        stage.tap(home());
        stage.turn(Knob::Select, 1);
        stage.press(button(held));
        stage.press(sel());
        let request = stage.interface.project_request();
        assert_eq!(request, Some(ProjectRequest::Open(place(1))));
        stage.wait(1_000);
        stage.release(button(held));
        assert_eq!(stage.interface.project_request(), request);
        assert_eq!(stage.interface.screen(), Screen::Projects, "{held:?}");
    }
}

#[test]
fn an_undo_a_redo_and_the_editor_of_a_chop_leave_the_project_unsaved() {
    let changes: [fn(&mut Stage); 4] = [
        |stage| stage.chord(button(Button::Glo), button(Button::OctaveDown)),
        |stage| stage.chord(button(Button::Glo), button(Button::OctaveUp)),
        |stage| {
            stage.tap(home());
            stage.turn(Knob::Select, 1);
            stage.tap(button(Button::Edit));
            stage.chord(white(2), button(Button::Edit));
            stage.tap(button(Button::Save));
            stage.turn(Knob::One, 1);
        },
        |stage| {
            stage.tap(home());
            stage.turn(Knob::Select, 2);
            stage.tap(button(Button::Edit));
            stage.turn(Knob::Two, 3);
            stage.tap(button(Button::Save));
            stage.chord(button(Button::Glo), button(Button::OctaveDown));
        },
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let mut stage = Stage::with_projects();
        stage.interface.set_asks_to_save(true);
        stage.open(0, 0);
        stage.tap(white(1));
        if number == 1 {
            stage.chord(button(Button::Glo), button(Button::OctaveDown));
        }
        stage.tap(button(Button::Save));
        change(&mut stage);
        while stage.interface.screen() != Screen::Projects {
            stage.tap(home());
        }
        choose(&mut stage, 1);
        assert_eq!(stage.interface.screen(), Screen::SaveQuestion, "{number}");
    }
}

#[test]
fn a_project_that_cannot_be_opened_leaves_the_present_one() {
    for saves_first in [false, true] {
        let mut stage = asked();
        stage.memory = None;
        let notes = stage.notes(0, 0);
        let mut requests = vec![ProjectRequest::Open(place(0))];
        if saves_first {
            requests.insert(0, ProjectRequest::Save(place(1)));
        } else {
            stage.turn(Knob::Select, 1);
        }
        stage.tap(sel());
        for request in requests {
            assert_eq!(stage.interface.project_request(), Some(request));
            let outcome = match request {
                ProjectRequest::Save(_) => RequestOutcome::Done,
                _ => RequestOutcome::Failed,
            };
            stage.finish_request(outcome);
        }
        assert_eq!(stage.interface.project_request(), None);
        assert_eq!(stage.interface.screen(), Screen::Projects);
        assert_eq!(stage.notes(0, 0), notes);
        stage.chord(button(Button::Glo), home());
        stage.turn(Knob::One, -1);
        stage.tap(button(Button::Save));
        let save = ProjectRequest::Save(place(1));
        assert_eq!(stage.interface.project_request(), Some(save));
    }
}

/// Opens the actions of a place of the list, which is not open yet.
fn open_actions(stage: &mut Stage, number: i8) {
    stage.tap(home());
    stage.turn(Knob::Select, -4);
    stage.turn(Knob::Select, number);
    stage.tap(button(Button::Edit));
}

#[test]
fn edit_opens_the_actions_of_a_saved_project_and_home_leads_back() {
    let mut stage = Stage::with_projects();
    open_actions(&mut stage, 0);
    assert_eq!(stage.interface.screen(), Screen::ProjectActions);
    stage.turn(Knob::Select, 1);
    stage.tap(sel());
    assert_eq!(stage.interface.screen(), Screen::DeleteQuestion);
    for screen in [Screen::ProjectActions, Screen::Projects] {
        assert!(stage.is_lit(home()));
        stage.tap(home());
        assert_eq!(stage.interface.screen(), screen);
    }
    assert!(has_notes(&stage));
}

#[test]
fn a_copy_goes_to_the_first_empty_place_and_is_selected() {
    let mut stage = Stage::with_projects();
    for to in 1..4 {
        open_actions(&mut stage, 0);
        assert!(stage.is_lit(sel()));
        stage.tap(sel());
        assert_eq!(stage.interface.screen(), Screen::Projects);
        let memory = stage.memory.take();
        stage.tap(sel());
        let open = ProjectRequest::Open(place(to));
        assert_eq!(stage.interface.project_request(), Some(open));
        stage.memory = memory;
        stage.turn(Knob::Select, 0);
        assert_eq!(stage.interface.screen(), Screen::Overview);
        assert!(has_notes(&stage), "place {to}");
    }
    open_actions(&mut stage, 0);
    assert!(!stage.is_lit(sel()), "no place is empty");
    stage.tap(sel());
    assert_eq!(stage.interface.screen(), Screen::ProjectActions);
}

#[test]
fn a_copy_that_is_not_possible_stays_dim_beside_the_deletion() {
    let copy_card = |stage: &Stage| stage.drawn_from(0)[160 * 240 + 100];
    let mut colours = Vec::new();
    for free in [StoredProject::Empty, StoredProject::Ready(Miniature::EMPTY)] {
        let mut stage = Stage::with_projects();
        let stored = [StoredProject::Ready(Miniature::EMPTY), free, free, free];
        stage.interface.offer_projects(&stored, Some(place(0)));
        open_actions(&mut stage, 0);
        let colour = copy_card(&stage);
        stage.turn(Knob::Select, 1);
        assert_eq!(
            copy_card(&stage),
            colour,
            "with {free:?} in the other places"
        );
        colours.push(colour);
    }
    assert_ne!(colours[0], colours[1], "a possible copy looks different");
}

/// The undo also works on the screen with the actions, and the list shows the open project.
#[test]
fn the_list_shows_the_song_of_an_undo_beside_a_copy() {
    for (outcome, selected) in [(RequestOutcome::Done, 1), (RequestOutcome::Failed, 0)] {
        let mut stage = Stage::with_projects();
        stage.open(0, 0);
        for step in 0..8 {
            stage.tap(white(step));
        }
        stage.tap(home());
        open_actions(&mut stage, 0);
        stage.memory = None;
        for _ in 0..8 {
            stage.chord(button(Button::Glo), button(Button::OctaveDown));
        }
        stage.tap(sel());
        stage.finish_request(outcome);
        stage.wait(1_100);
        let shown = stage.drawn_from(0);
        stage.chord(button(Button::Glo), home());
        stage.tap(home());
        stage.turn(Knob::Select, -4);
        stage.turn(Knob::Select, selected);
        assert!(shown == stage.drawn_from(0), "{outcome:?}");
    }
}

#[test]
fn a_copy_leaves_the_place_of_a_new_project_alone() {
    let mut stage = Stage::with_projects();
    stage.tap(home());
    choose(&mut stage, 1);
    stage.memory = None;
    open_actions(&mut stage, 0);
    stage.tap(sel());
    let copy = ProjectRequest::Copy(place(0), place(2));
    assert_eq!(stage.interface.project_request(), Some(copy));
}

#[test]
fn deleting_the_open_project_leaves_an_empty_one() {
    let mut stage = Stage::with_projects();
    stage.tap(button(Button::Play));
    open_actions(&mut stage, 0);
    stage.turn(Knob::Select, 1);
    stage.tap(sel());
    stage.tap(sel());
    assert_eq!(stage.interface.screen(), Screen::Projects);
    assert!(!has_notes(&stage));
    assert!(!stage.session.is_running());
    assert!(!stage.is_lit(button(Button::Edit)), "nothing is saved");
}

#[test]
fn a_request_that_fails_leads_from_the_actions_to_the_list() {
    for is_deletion in [false, true] {
        let mut stage = Stage::with_projects();
        stage.memory = None;
        open_actions(&mut stage, 0);
        if is_deletion {
            stage.turn(Knob::Select, 1);
            stage.tap(sel());
        }
        stage.tap(sel());
        stage.finish_request(RequestOutcome::Failed);
        assert_eq!(stage.interface.screen(), Screen::Projects);
        assert!(has_notes(&stage));
        assert!(stage.is_lit(button(Button::Edit)), "it is still there");
    }
}

#[test]
fn without_an_open_project_the_list_shows_and_nothing_leaves_it() {
    let mut stage = Stage::new();
    let ready = StoredProject::Ready(Miniature::EMPTY);
    let empty = StoredProject::Empty;
    let stored = [empty, StoredProject::Unreadable, ready, empty];
    stage.interface.offer_projects(&stored, None);
    assert_eq!(stage.interface.screen(), Screen::Projects);
    for number in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] {
        stage.tap(black(number));
        assert_eq!(stage.interface.screen(), Screen::Projects);
    }
    stage.press(home());
    stage.wait(400);
    stage.release(home());
    assert_eq!(stage.interface.screen(), Screen::Projects);
    stage.tap(sel());
    let open = ProjectRequest::Open(place(1));
    assert_eq!(stage.interface.project_request(), Some(open), "the first");
}

/// Gives the battery a count, and lets the interface read it often enough.
fn read_battery(stage: &mut Stage, count: Option<u16>) {
    stage.interface.set_battery(count, false);
    for _ in 0..3 {
        stage.wait(100);
    }
}

#[test]
fn a_battery_below_the_limit_of_the_device_starts_no_save_and_no_deletion() {
    for count in [None, Some(0), Some(564)] {
        let mut stage = Stage::with_projects();
        stage.interface.set_write_limit(565);
        read_battery(&mut stage, Some(565));
        add_note(&mut stage);
        assert!(stage.is_lit(button(Button::Save)), "565 is enough");
        stage.interface.set_battery(count, false);
        assert!(!stage.is_lit(button(Button::Save)), "{count:?}");
        open_actions(&mut stage, 0);
        for turns in [0, 1] {
            stage.turn(Knob::Select, turns);
            assert!(!stage.is_lit(sel()), "{count:?}, action {turns}");
            stage.tap(sel());
            assert_eq!(stage.interface.screen(), Screen::ProjectActions);
        }
        read_battery(&mut stage, Some(565));
        assert!(stage.is_lit(sel()), "the battery is charged");
    }
}

#[test]
fn a_battery_at_the_limit_does_not_make_save_flash() {
    let mut stage = Stage::with_projects();
    stage.interface.set_write_limit(565);
    add_note(&mut stage);
    assert!(!stage.is_lit(button(Button::Save)), "no count has come yet");
    for _ in 0..10 {
        for count in [565, 566, 564] {
            stage.interface.set_battery(Some(count), false);
            stage.wait(100);
            assert!(!stage.is_lit(button(Button::Save)), "{count}");
        }
    }
}

#[test]
fn a_device_without_a_limit_saves_with_any_battery() {
    let mut stage = Stage::with_projects();
    add_note(&mut stage);
    read_battery(&mut stage, Some(0));
    assert!(stage.is_lit(button(Button::Save)));
}

/// The question comes also where the device usually saves without one, because it is the only
/// way to another project while nothing can be saved.
#[test]
fn a_low_battery_lets_the_user_discard_changes_to_open_another_project() {
    for asks in [false, true] {
        let mut stage = Stage::with_projects();
        stage.interface.set_asks_to_save(asks);
        stage.interface.set_write_limit(565);
        read_battery(&mut stage, Some(564));
        add_note(&mut stage);
        stage.tap(home());
        choose(&mut stage, 1);
        assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
        assert!(!stage.is_lit(button(Button::Save)));
        assert!(stage.is_lit(sel()), "the red card is selected");
        stage.turn(Knob::Select, -1);
        assert!(!stage.is_lit(sel()), "nothing can be saved");
        stage.tap(sel());
        stage.tap(button(Button::Save));
        assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
        stage.turn(Knob::Select, 1);
        stage.tap(sel());
        assert_eq!(stage.interface.screen(), Screen::Overview);
        assert!(!has_notes(&stage), "the empty project is open");
    }
}

#[test]
fn a_session_that_starts_anew_is_like_a_new_one() {
    let mut stage = Stage::with_projects();
    stage.tap(white(6));
    stage.tap(button(Button::Edit));
    stage.tap(white(3));
    stage.turn(Knob::One, 2);
    stage.tap(button(Button::Play));
    stage.play(2_000);
    let before = format!("{:?}", stage.session);
    let new = format!("{:?}", Session::new());
    assert_ne!(before, new);
    stage.session.start_anew();
    assert_eq!(format!("{:?}", stage.session), new);
}
