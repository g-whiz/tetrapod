//! What the ways to leave, stop, start, launch, undo, or change the track do to a take that waits
//! or runs. No recorded note may be missing without a sign.

use vave_seq::{
    ClipStep, Command, Edit, Launch, Note, NoteLength, NoteNumber, Pitch, RecordStatus,
};
use vave_ui::{Button, Control, Event, Knob, Screen};

use crate::stage::{Stage, black, button, clip, track, white};

const REC: Control = Control::Button(Button::Rec);
const PLAY: Control = Control::Button(Button::Play);
const HOME: Control = Control::Button(Button::Home);
const EDIT: Control = Control::Button(Button::Edit);
/// A bar at 120 BPM.
const BAR: u32 = 2_000;

fn recording(stage: &Stage) -> RecordStatus {
    stage.session.status(&stage.patches).recording()
}

/// Plays on in steps of 10 ms, as a device does.
fn play(stage: &mut Stage, millis: u32) {
    for _ in 0..millis / 10 {
        stage.play(10);
    }
}

fn hit(stage: &mut Stage, key: Control) {
    stage.press(key);
    play(stage, 100);
    stage.release(key);
}

/// Puts a note into a clip that no key of these tests plays.
fn put_note(stage: &mut Stage, on: u8, place: u8) {
    let pitch = Pitch::Note(NoteNumber::new(if on < 2 { 15 } else { 100 }).unwrap());
    let length = NoteLength::new(10).unwrap();
    let note = Note::new(ClipStep::new(12).unwrap(), length, pitch);
    stage
        .session
        .edit(&Edit::Note(clip(on, place), note))
        .unwrap();
}

/// Returns how many notes a clip has beside those of [`put_note`].
fn recorded(stage: &Stage, on: u8, place: u8) -> usize {
    let notes = stage.raw_notes(on, place);
    notes
        .iter()
        .filter(|note| note.step().number() != 12)
        .count()
}

/// Opens the first screen of a track.
fn go_to(stage: &mut Stage, on: i8) {
    to_overview(stage);
    stage.turn(Knob::Select, -4);
    stage.turn(Knob::Select, on);
    stage.tap(EDIT);
    assert_eq!(stage.interface.screen(), Screen::Track);
}

fn to_overview(stage: &mut Stage) {
    if stage.interface.screen() != Screen::Overview {
        stage.chord(button(Button::Glo), HOME);
    }
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

/// Returns a song whose clips named here have a note, with a take that waits on the drums.
fn waiting(clips: &[(u8, u8)], has_count_in: bool) -> Stage {
    let mut stage = Stage::new();
    for (on, place) in clips {
        put_note(&mut stage, *on, *place);
    }
    go_to(&mut stage, 0);
    if !has_count_in {
        stage.chord(button(Button::Glo), REC);
        stage.turn(Knob::Two, -1);
        stage.tap(HOME);
    }
    stage.tap(REC);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(0)));
    stage
}

/// Returns a stage whose drums record into their first clip.
fn running(clips: &[(u8, u8)]) -> Stage {
    let mut stage = waiting(clips, false);
    stage.tap(PLAY);
    play(&mut stage, 200);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    stage
}

fn playing(stage: &Stage, on: u8) -> Option<u8> {
    let status = stage.session.status(&stage.patches).track(track(on));
    status.clip().map(vave_seq::ClipIndex::number)
}

#[test]
fn opening_a_clip_with_its_key_keeps_a_waiting_take() {
    for has_count_in in [false, true] {
        for (on, place) in [(0, 0), (0, 1), (1, 0), (2, 3)] {
            for millis in [0, 10, 300] {
                let name = format!("{on} {place} {millis} {has_count_in}");
                let mut stage = waiting(&[(0, 0), (0, 1), (1, 0), (2, 3)], has_count_in);
                to_overview(&mut stage);
                stage.press(white(4 * on + place));
                play(&mut stage, millis);
                stage.tap(EDIT);
                stage.release(white(4 * on + place));
                assert_eq!(stage.interface.screen(), Screen::Steps, "{name}");
                assert!(!stage.session.is_running(), "{name}");
                assert_eq!(recording(&stage), RecordStatus::Waiting(track(0)), "{name}");
                stage.tap(PLAY);
                play(&mut stage, 100);
                if has_count_in {
                    assert_eq!(
                        recording(&stage),
                        RecordStatus::CountIn(track(0), 4),
                        "{name}"
                    );
                    play(&mut stage, BAR);
                }
                assert_eq!(
                    recording(&stage),
                    RecordStatus::Recording(track(0)),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn nothing_but_edit_works_while_the_key_of_a_clip_is_down_so_the_take_stays() {
    let mut stage = waiting(&[(1, 0)], false);
    to_overview(&mut stage);
    stage.press(white(4));
    play(&mut stage, 100);
    for control in [REC, PLAY, HOME] {
        stage.tap(control);
        assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
        assert_eq!(stage.interface.screen(), Screen::Overview);
    }
    stage.release(white(4));
    stage.tap(REC);
    assert_eq!(recording(&stage), RecordStatus::Off);
}

/// Lets the drums play their first clip, stops, looks at their second one, and lets a take
/// wait on their first screen.
fn with_another_clip_in_view() -> Stage {
    let mut stage = Stage::new();
    put_note(&mut stage, 0, 0);
    put_note(&mut stage, 0, 1);
    put_note(&mut stage, 1, 0);
    go_to(&mut stage, 0);
    stage.chord(button(Button::Glo), REC);
    stage.turn(Knob::Two, -1);
    stage.tap(HOME);
    stage.tap(PLAY);
    play(&mut stage, 100);
    stage.tap(PLAY);
    assert_eq!(playing(&stage, 0), Some(0));
    to_overview(&mut stage);
    stage.open(0, 1);
    stage
}

#[test]
fn opening_a_clip_with_its_key_leaves_the_clip_that_a_take_records() {
    for millis in [0, 10, 300] {
        let mut stage = with_another_clip_in_view();
        go_to(&mut stage, 0);
        stage.tap(REC);
        to_overview(&mut stage);
        stage.press(white(1));
        play(&mut stage, millis);
        stage.tap(EDIT);
        stage.release(white(1));
        go_to(&mut stage, 0);
        stage.tap(PLAY);
        play(&mut stage, 200);
        assert_eq!(playing(&stage, 0), Some(0), "{millis}");
    }
}

#[test]
fn a_take_goes_into_the_chosen_clip_from_every_screen() {
    type Way = (Screen, fn(&mut Stage));
    let ways: [Way; 5] = [
        (Screen::Track, |stage| go_to(stage, 1)),
        (Screen::Overview, |_| {}),
        (Screen::Mixer, |stage| stage.tap(black(1))),
        (Screen::Steps, |stage| {
            stage.turn(Knob::Select, 1);
            stage.chord(button(Button::Seq), EDIT);
        }),
        (Screen::Inserts, |stage| {
            go_to(stage, 1);
            stage.tap(button(Button::Fx));
        }),
    ];
    for (screen, way) in ways {
        let mut stage = with_another_clip_in_view();
        go_to(&mut stage, 0);
        stage.tap(REC);
        to_overview(&mut stage);
        way(&mut stage);
        assert_eq!(stage.interface.screen(), screen);
        stage.tap(PLAY);
        play(&mut stage, 200);
        assert_eq!(playing(&stage, 0), Some(0), "{screen:?}");
        assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
        go_to(&mut stage, 0);
        hit(&mut stage, white(0));
        play(&mut stage, BAR);
        assert_eq!((recorded(&stage, 0, 0), recorded(&stage, 0, 1)), (1, 0));
    }
}

#[test]
fn rec_in_a_step_editor_changes_to_the_clip_in_view_and_elsewhere_keeps_the_one_that_plays() {
    for (is_editor, expected) in [(true, 1), (false, 0)] {
        let mut stage = with_another_clip_in_view();
        go_to(&mut stage, 0);
        stage.tap(PLAY);
        if is_editor {
            stage.chord(button(Button::Seq), EDIT);
        }
        stage.tap(REC);
        play(&mut stage, BAR + 200);
        assert_eq!(playing(&stage, 0), Some(expected));
        assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    }
}

#[test]
fn a_track_that_has_played_nothing_records_into_the_clip_that_was_last_in_view() {
    let mut stage = Stage::new();
    put_note(&mut stage, 0, 0);
    put_note(&mut stage, 1, 0);
    stage.open(0, 2);
    go_to(&mut stage, 0);
    stage.chord(button(Button::Glo), REC);
    stage.turn(Knob::Two, -1);
    stage.tap(HOME);
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 200);
    assert_eq!((playing(&stage, 0), playing(&stage, 1)), (Some(2), Some(0)));
}

#[test]
fn a_key_that_starts_the_song_also_starts_a_waiting_take() {
    let keys = [("a clip of another track", white(4)), ("a scene", black(6))];
    for (name, key) in keys {
        for has_count_in in [false, true] {
            let mut stage = waiting(&[(1, 0)], has_count_in);
            to_overview(&mut stage);
            stage.tap(key);
            play(&mut stage, if has_count_in { BAR + 100 } else { 100 });
            assert_eq!(playing(&stage, 1), Some(0), "{name}");
            assert_eq!(
                recording(&stage),
                RecordStatus::Recording(track(0)),
                "{name}"
            );
            go_to(&mut stage, 0);
            hit(&mut stage, white(0));
            play(&mut stage, BAR);
            assert_eq!(recorded(&stage, 0, 0), 1, "{name}");
        }
    }
}

#[test]
fn a_scene_that_starts_the_song_chooses_the_clip_of_a_waiting_take() {
    let mut stage = waiting(&[(0, 1), (1, 1)], false);
    to_overview(&mut stage);
    stage.tap(black(7));
    play(&mut stage, 100);
    assert_eq!(playing(&stage, 0), Some(1));
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
}

#[test]
fn a_launch_during_a_take_moves_it_into_the_new_clip() {
    for (name, key) in [("clip", white(1)), ("scene", black(7))] {
        let mut stage = running(&[(0, 0), (0, 1)]);
        hit(&mut stage, white(0));
        to_overview(&mut stage);
        stage.tap(key);
        play(&mut stage, BAR);
        assert_eq!(playing(&stage, 0), Some(1), "{name}");
        assert_eq!(
            recording(&stage),
            RecordStatus::Recording(track(0)),
            "{name}"
        );
        go_to(&mut stage, 0);
        hit(&mut stage, white(0));
        play(&mut stage, BAR);
        let notes = (recorded(&stage, 0, 0), recorded(&stage, 0, 1));
        assert_eq!(notes, (1, 1), "{name}");
        stage.chord(button(Button::Glo), button(Button::OctaveDown));
        let notes = (recorded(&stage, 0, 0), recorded(&stage, 0, 1));
        assert_eq!(notes, (0, 0), "{name}: one undo for the take");
    }
}

#[test]
fn a_scene_without_notes_for_the_track_leaves_a_take_where_it_is() {
    let mut stage = running(&[(0, 0), (1, 1)]);
    to_overview(&mut stage);
    stage.tap(black(7));
    play(&mut stage, BAR);
    assert_eq!((playing(&stage, 0), playing(&stage, 1)), (Some(0), Some(1)));
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
}

#[test]
fn a_take_waits_again_after_its_clip_has_ended() {
    let mut stage = running(&[(0, 0)]);
    hit(&mut stage, white(0));
    to_overview(&mut stage);
    stage.tap(white(0));
    play(&mut stage, BAR);
    assert_eq!(playing(&stage, 0), None);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(0)));
    assert_eq!(recorded(&stage, 0, 0), 1);
    stage.tap(white(0));
    play(&mut stage, BAR);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
}

#[test]
fn a_launch_that_is_taken_back_during_the_count_in_leaves_the_take_waiting() {
    let mut stage = waiting(&[(0, 0)], true);
    stage.tap(PLAY);
    play(&mut stage, 500);
    to_overview(&mut stage);
    stage.tap(white(0));
    play(&mut stage, BAR);
    assert_eq!(playing(&stage, 0), None);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(0)));
    stage.tap(white(0));
    play(&mut stage, BAR);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
}

#[test]
fn a_launch_during_the_count_in_records_into_the_new_clip() {
    for key in [white(1), black(7)] {
        let mut stage = waiting(&[(0, 0), (0, 1)], true);
        stage.tap(PLAY);
        play(&mut stage, 500);
        to_overview(&mut stage);
        stage.tap(key);
        assert_eq!(recording(&stage), RecordStatus::CountIn(track(0), 3));
        play(&mut stage, BAR);
        assert_eq!(playing(&stage, 0), Some(1));
        assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    }
}

#[test]
fn opening_a_clip_during_a_take_leaves_the_take_in_its_clip() {
    for has_count_in in [false, true] {
        for key in [white(1), white(4)] {
            let mut stage = waiting(&[(0, 0), (0, 1), (1, 0)], has_count_in);
            stage.tap(PLAY);
            play(&mut stage, 500);
            let before = recording(&stage);
            assert_ne!(before, RecordStatus::Waiting(track(0)));
            to_overview(&mut stage);
            stage.chord(key, EDIT);
            assert_eq!(stage.interface.screen(), Screen::Steps);
            assert_eq!(recording(&stage), before);
            play(&mut stage, BAR);
            assert_eq!(playing(&stage, 0), Some(0));
            assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
        }
    }
}

#[test]
fn play_in_the_step_editor_of_the_track_records_into_the_clip_in_view() {
    let mut stage = with_another_clip_in_view();
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 200);
    assert_eq!(playing(&stage, 0), Some(1));
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
}

#[test]
fn another_project_ends_a_waiting_take_and_a_count_in() {
    for has_started in [false, true] {
        let mut stage = Stage::with_projects();
        go_to(&mut stage, 0);
        stage.tap(REC);
        if has_started {
            stage.tap(PLAY);
            play(&mut stage, 500);
        }
        to_overview(&mut stage);
        choose(&mut stage, 1);
        assert_eq!(notes_of_drums(&stage), 0);
        assert_eq!(recording(&stage), RecordStatus::Off);
        assert!(!stage.session.is_running());
    }
}

#[test]
fn the_end_of_a_take_keeps_all_its_notes_and_those_of_keys_that_are_down() {
    for control in [REC, PLAY] {
        let mut stage = running(&[]);
        hit(&mut stage, white(0));
        play(&mut stage, 200);
        stage.press(white(1));
        stage.press(white(2));
        play(&mut stage, 50);
        stage.tap(control);
        assert_eq!(recording(&stage), RecordStatus::Off);
        assert_eq!(stage.session.is_running(), control == REC);
        play(&mut stage, 300);
        stage.release(white(1));
        stage.release(white(2));
        play(&mut stage, BAR);
        assert_eq!(recorded(&stage, 0, 0), 3, "{control:?}");
    }
}

#[test]
fn a_take_stays_on_its_track_when_another_one_is_selected() {
    let mut stage = running(&[]);
    stage.press(white(0));
    go_to(&mut stage, 2);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    hit(&mut stage, white(3));
    stage.release(white(0));
    stage.tap(REC);
    assert_eq!(recording(&stage), RecordStatus::Off, "REC ends the take");
    play(&mut stage, BAR);
    assert_eq!(recorded(&stage, 0, 0), 1);
    assert_eq!(recorded(&stage, 2, 0), 0);
}

#[test]
fn a_take_goes_on_while_another_track_is_armed_and_disarmed() {
    let mut stage = Stage::new();
    stage.turn(Knob::Select, 2);
    stage.tap(REC);
    go_to(&mut stage, 0);
    stage.chord(button(Button::Glo), REC);
    stage.turn(Knob::Two, -1);
    stage.tap(HOME);
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 200);
    to_overview(&mut stage);
    stage.starts.clear();
    hit(&mut stage, white(2));
    assert_eq!(stage.starts[0].0, 2, "the armed track plays");
    stage.tap(HOME);
    stage.tap(white(1));
    assert_eq!(stage.starts.len(), 1, "no track is armed");
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    play(&mut stage, BAR);
    assert_eq!((recorded(&stage, 0, 0), recorded(&stage, 2, 0)), (0, 0));
}

#[test]
fn the_keys_of_the_armed_track_record_on_the_overview() {
    let mut stage = Stage::new();
    stage.tap(REC);
    go_to(&mut stage, 0);
    stage.chord(button(Button::Glo), REC);
    stage.turn(Knob::Two, -1);
    stage.tap(HOME);
    stage.tap(REC);
    stage.tap(PLAY);
    to_overview(&mut stage);
    play(&mut stage, 200);
    stage.press(white(0));
    play(&mut stage, 100);
    stage.tap(HOME);
    stage.release(white(0));
    play(&mut stage, BAR);
    assert_eq!(recorded(&stage, 0, 0), 1);
}

#[test]
fn an_undo_leaves_a_take_waiting_or_running() {
    let undo = |stage: &mut Stage| stage.chord(button(Button::Glo), button(Button::OctaveDown));
    let mut stage = waiting(&[], true);
    stage.chord(button(Button::Glo), REC);
    stage.turn(Knob::Three, 1);
    undo(&mut stage);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(0)));
    stage.tap(PLAY);
    play(&mut stage, 500);
    stage.turn(Knob::Three, 1);
    undo(&mut stage);
    assert_eq!(recording(&stage), RecordStatus::CountIn(track(0), 3));
    play(&mut stage, BAR);
    stage.tap(HOME);
    hit(&mut stage, white(0));
    play(&mut stage, BAR);
    assert_eq!(recorded(&stage, 0, 0), 1);
    undo(&mut stage);
    assert_eq!(recorded(&stage, 0, 0), 0);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    stage.chord(button(Button::Glo), button(Button::OctaveUp));
    assert_eq!(recorded(&stage, 0, 0), 1);
    hit(&mut stage, white(1));
    play(&mut stage, BAR);
    assert_eq!(recorded(&stage, 0, 0), 2);
}

/// Returns a saved project whose drums record, with notes that the song does not have yet.
fn with_pending_notes() -> Stage {
    let mut stage = Stage::with_projects();
    stage.session.set_breaks(&[]);
    go_to(&mut stage, 0);
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, BAR + 100);
    to_overview(&mut stage);
    assert!(!is_unsaved(&stage), "nothing has changed");
    go_to(&mut stage, 0);
    for key in [0, 1, 2, 3] {
        stage.press(white(key));
    }
    stage.play_without_advance(20);
    stage
}

fn is_unsaved(stage: &Stage) -> bool {
    let mut stage = stage.fork();
    if stage.session.is_running() {
        stage.session.command(Command::Stop);
    }
    stage.is_lit(button(Button::Save))
}

fn notes_of_drums(stage: &Stage) -> usize {
    (0..4).map(|place| stage.raw_notes(0, place).len()).sum()
}

/// Chooses a project of the list as fast as events can follow each other.
fn choose(stage: &mut Stage, number: i8) {
    let press = |stage: &mut Stage, control| {
        stage.event(Event::Press(control));
        stage.event(Event::Release(control));
    };
    stage.event(Event::Press(button(Button::Glo)));
    press(stage, HOME);
    stage.event(Event::Release(button(Button::Glo)));
    press(stage, HOME);
    assert_eq!(stage.interface.screen(), Screen::Projects);
    stage.turn(Knob::Select, -4);
    stage.turn(Knob::Select, number);
    press(stage, button(Button::Sel));
}

#[test]
fn another_project_does_not_open_before_the_notes_of_a_take_are_saved() {
    for asks in [false, true] {
        let mut stage = with_pending_notes();
        let before = notes_of_drums(&stage);
        stage.interface.set_asks_to_save(asks);
        choose(&mut stage, 1);
        if asks {
            assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
            stage.tap(button(Button::Save));
        }
        assert_eq!(notes_of_drums(&stage), 0, "the other project is open");
        assert_eq!(recording(&stage), RecordStatus::Off);
        stage.held.clear();
        choose(&mut stage, 0);
        assert!(notes_of_drums(&stage) > before, "asks: {asks}");
    }
}

#[test]
fn a_project_saved_right_after_the_stop_has_all_notes_of_the_take() {
    let mut stage = with_pending_notes();
    let before = notes_of_drums(&stage);
    stage.event(Event::Press(PLAY));
    stage.event(Event::Release(PLAY));
    stage.event(Event::Press(button(Button::Save)));
    stage.event(Event::Release(button(Button::Save)));
    let saved = notes_of_drums(&stage);
    assert_eq!(saved, before + 4);
    play(&mut stage, 200);
    assert!(!is_unsaved(&stage));
    choose(&mut stage, 1);
    choose(&mut stage, 0);
    assert_eq!(notes_of_drums(&stage), saved);
}

#[test]
fn a_stored_note_makes_the_project_unsaved() {
    let mut stage = with_pending_notes();
    for key in [0, 1, 2, 3] {
        stage.release(white(key));
    }
    play(&mut stage, 500);
    assert!(is_unsaved(&stage));
}

#[test]
fn a_count_in_does_not_hide_that_a_note_was_lost() {
    let mut stage = running(&[]);
    for number in 100..108 {
        let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
        for step in 0..16 {
            let step = ClipStep::new(step).unwrap();
            let note = Note::new(step, NoteLength::new(10).unwrap(), pitch);
            stage.session.edit(&Edit::Note(clip(0, 0), note)).unwrap();
        }
    }
    let middle = |stage: &mut Stage| {
        stage.draw();
        let rows = stage.display.chunks(240).skip(70).take(100);
        rows.flat_map(|row| row[70..170].to_vec())
            .collect::<Vec<_>>()
    };
    let without = middle(&mut stage);
    stage.press(white(0));
    play(&mut stage, 50);
    stage.session.command(Command::RecordSettings(
        vave_seq::RecordSettings::DEFAULT.with_count_in(true),
    ));
    stage.event(Event::Press(PLAY));
    stage.event(Event::Release(PLAY));
    stage.release(white(0));
    stage.event(Event::Press(REC));
    stage.event(Event::Release(REC));
    stage.event(Event::Press(PLAY));
    stage.event(Event::Release(PLAY));
    play(&mut stage, BAR + 200);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    assert_ne!(middle(&mut stage), without);
    play(&mut stage, 1_000);
    assert_eq!(middle(&mut stage), without);
}

#[test]
fn a_launch_by_command_that_ends_the_clip_loses_no_note() {
    let mut stage = running(&[]);
    stage.press(white(0));
    play(&mut stage, 50);
    stage
        .session
        .command(Command::Launch(track(0), Launch::Stop));
    play(&mut stage, BAR);
    stage.release(white(0));
    play(&mut stage, 100);
    assert_eq!(recorded(&stage, 0, 0), 1);
}
