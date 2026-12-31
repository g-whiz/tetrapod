//! The tempo, the key, the mode, and the seed on the page that GLO with EDIT opens.

use vave_seq::{Command, LaunchQuantization, Mode, RecordSettings, Status, Tempo};
use vave_ui::{Button, Control, Knob, Screen, Session};

use crate::stage::{Stage, button, track, white};

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
/// Longer than the pause that ends a step of the undo.
const PAUSE: u32 = 1_500;

fn with_glo(stage: &mut Stage, other: Button) {
    stage.chord(button(Button::Glo), button(other));
}

fn open_settings(stage: &mut Stage) {
    with_glo(stage, Button::Edit);
    assert_eq!(stage.interface.screen(), Screen::Settings);
}

/// Returns what the page shows.
fn page(stage: &mut Stage) -> Vec<[u8; 2]> {
    stage.draw();
    stage.display.clone()
}

fn tempo(stage: &Stage) -> u16 {
    stage.session.tempo().hundredths()
}

#[test]
fn each_knob_changes_its_own_column_and_is_taken_back_and_done_again() {
    for (column, knob) in KNOBS.into_iter().enumerate() {
        let mut stage = Stage::with_demo();
        open_settings(&mut stage);
        let before = page(&mut stage);
        stage.turn(knob, 3);
        let after = page(&mut stage);
        let rows = 146..220;
        for other in 0..4 {
            let columns = 4 + other * 59..4 + other * 59 + 55;
            let differs = rows.clone().any(|row| {
                let row = row * 240;
                let place = row + columns.start..row + columns.end;
                before[place.clone()] != after[place]
            });
            assert_eq!(differs, other == column, "{knob:?} in column {other}");
        }
        stage.wait(PAUSE);
        with_glo(&mut stage, Button::OctaveDown);
        assert_eq!(stage.interface.screen(), Screen::Settings);
        assert!(page(&mut stage) == before, "undo of {knob:?}");
        with_glo(&mut stage, Button::OctaveUp);
        assert!(page(&mut stage) == after, "redo of {knob:?}");
    }
}

#[test]
fn the_tempo_turns_by_whole_beats_and_stops_at_both_ends() {
    let mut stage = Stage::new();
    open_settings(&mut stage);
    assert_eq!(tempo(&stage), 12_000);
    for (detents, expected) in [
        (1, 12_100),
        (-3, 11_800),
        (127, 24_500),
        (127, 30_000),
        (-128, 17_200),
        (-128, 4_400),
        (-128, 2_000),
        (1, 2_100),
    ] {
        stage.turn(Knob::One, detents);
        assert_eq!(tempo(&stage), expected, "{detents}");
    }
}

#[test]
fn a_knob_at_its_end_records_no_step() {
    for knob in KNOBS {
        let mut stage = Stage::new();
        open_settings(&mut stage);
        stage.turn(knob, -128);
        stage.wait(PAUSE);
        let lowest = page(&mut stage);
        stage.turn(knob, -1);
        stage.wait(PAUSE);
        stage.turn(knob, 1);
        stage.wait(PAUSE);
        with_glo(&mut stage, Button::OctaveDown);
        assert!(page(&mut stage) == lowest, "{knob:?}");
        with_glo(&mut stage, Button::OctaveDown);
        stage.press(button(Button::Glo));
        assert!(!stage.is_lit(button(Button::OctaveDown)), "{knob:?}");
    }
}

#[test]
fn an_undo_on_another_screen_takes_the_tempo_back() {
    let mut stage = Stage::with_demo();
    let old = tempo(&stage);
    open_settings(&mut stage);
    stage.turn(Knob::One, 9);
    stage.tap(button(Button::Home));
    with_glo(&mut stage, Button::OctaveDown);
    assert_eq!(tempo(&stage), old);
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

#[test]
fn a_running_song_goes_on_with_the_new_tempo() {
    let play = button(Button::Play);
    let beats = |stage: &mut Stage| {
        let lights: Vec<bool> = (0..200)
            .map(|_| {
                stage.play(10);
                stage.is_lit(play)
            })
            .collect();
        lights.windows(2).filter(|pair| !pair[0] && pair[1]).count()
    };
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    open_settings(&mut stage);
    stage.turn(Knob::One, -128);
    stage.turn(Knob::One, -128);
    stage.turn(Knob::One, 100);
    assert_eq!(tempo(&stage), 12_000);
    assert!((3..=5).contains(&beats(&mut stage)));
    stage.turn(Knob::One, 120);
    assert_eq!(tempo(&stage), 24_000);
    assert!((7..=9).contains(&beats(&mut stage)));
    assert!(stage.session.is_running());
}

/// An empty place of the list opens with the settings of a new device.
#[test]
fn a_new_project_has_the_settings_of_a_new_session() {
    let mut stage = Stage::with_projects();
    for command in [
        Command::Tempo(Tempo::new(9_000).unwrap()),
        Command::Mode(vave_seq::Key::new(5).unwrap(), Mode::Bayati),
        Command::Quantization(LaunchQuantization::Off),
        Command::RecordSettings(RecordSettings::DEFAULT.with_metronome(true)),
    ] {
        stage.session.command(command);
    }
    stage.tap(button(Button::Home));
    stage.tap(white(1));
    stage.tap(button(Button::Sel));
    let opened = stage.session.status(&stage.patches);
    let new = Session::new();
    let new = new.status(&stage.patches);
    assert_eq!(opened.tempo(), new.tempo());
    let mode = |status: &Status| (status.track(track(1)).key(), status.track(track(1)).mode());
    assert_eq!(mode(&opened), mode(&new));
    assert_eq!(opened.quantization(), new.quantization());
    assert_eq!(opened.record_settings(), new.record_settings());
}

#[test]
fn a_project_keeps_its_settings() {
    let mut stage = Stage::with_projects();
    let start = {
        open_settings(&mut stage);
        page(&mut stage)
    };
    for (knob, detents) in KNOBS.into_iter().zip([7, 2, 3, 9]) {
        stage.turn(knob, detents);
    }
    let changed = page(&mut stage);
    stage.tap(button(Button::Home));
    assert!(stage.is_lit(button(Button::Save)));
    stage.tap(button(Button::Save));
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Projects);
    for (key, expected) in [(1, &start), (0, &changed)] {
        stage.tap(white(key));
        stage.tap(button(Button::Sel));
        assert_eq!(stage.interface.screen(), Screen::Overview, "project {key}");
        open_settings(&mut stage);
        assert_eq!(page(&mut stage) == *expected, key == 0, "project {key}");
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Home));
    }
}

/// Returns how often the light of a control goes on in four seconds.
fn flashes(stage: &mut Stage, control: Control) -> usize {
    let lights: Vec<bool> = (0..400)
        .map(|_| {
            stage.wait(10);
            stage.is_lit(control)
        })
        .collect();
    lights.windows(2).filter(|pair| !pair[0] && pair[1]).count()
}

#[test]
fn rec_flashes_with_a_new_tempo_while_the_song_is_stopped() {
    let mut stage = Stage::new();
    let rec = button(Button::Rec);
    stage.tap(rec);
    assert!((7..=9).contains(&flashes(&mut stage, rec)), "120 BPM");
    open_settings(&mut stage);
    stage.turn(Knob::One, 60);
    stage.wait(100);
    assert!(!stage.is_lit(rec), "REC does nothing here");
    stage.tap(button(Button::Home));
    assert!((11..=13).contains(&flashes(&mut stage, rec)), "180 BPM");
}
