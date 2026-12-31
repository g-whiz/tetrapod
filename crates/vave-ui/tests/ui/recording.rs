//! REC on the screens of an instrument, and the settings of a recording.

use vave_seq::{
    ClipId, ClipSettings, ClipStep, Command, Edit, HistoryError, Note, NoteLength, NoteNumber,
    Pitch, RecordQuantization, RecordSettings, RecordStatus, StepCount, StepLength, Tempo,
};
use vave_ui::{Button, Control, Knob, Screen};

use crate::stage::{Stage, black, button, clip, track, white};

const REC: Control = Control::Button(Button::Rec);
const PLAY: Control = Control::Button(Button::Play);
/// A bar at 120 BPM.
const BAR: u32 = 2_000;

fn recording(stage: &Stage) -> RecordStatus {
    stage.session.status(&stage.patches).recording()
}

/// Opens the first screen of a track of an empty song, without a count-in.
fn on_track(on: i8) -> Stage {
    let mut stage = Stage::new();
    stage.turn(Knob::Select, on);
    stage.open_track();
    stage.chord(button(Button::Glo), REC);
    stage.turn(Knob::Two, -1);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage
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

/// Returns how often REC goes on in two seconds, which are four beats at 120 BPM.
fn flashes(stage: &Stage) -> usize {
    let mut stage = stage.fork();
    let lights: Vec<bool> = (0..200)
        .map(|_| {
            stage.play(10);
            stage.is_lit(REC)
        })
        .collect();
    lights.windows(2).filter(|pair| !pair[0] && pair[1]).count()
}

#[test]
fn a_take_on_each_track_fills_its_clip_and_one_undo_empties_it() {
    for on in 0..4 {
        let mut stage = on_track(on.try_into().unwrap());
        stage.tap(REC);
        assert_eq!(recording(&stage), RecordStatus::Waiting(track(on)));
        stage.tap(PLAY);
        play(&mut stage, 200);
        assert_eq!(recording(&stage), RecordStatus::Recording(track(on)));
        for key in [0, 2, 1] {
            hit(&mut stage, white(key));
            play(&mut stage, 300);
        }
        stage.tap(REC);
        assert_eq!(recording(&stage), RecordStatus::Off);
        assert!(stage.session.is_running(), "the song goes on");
        play(&mut stage, BAR);
        assert_eq!(stage.notes(on, 0).len(), 3, "track {on}");
        hit(&mut stage, white(3));
        play(&mut stage, BAR);
        assert_eq!(stage.notes(on, 0).len(), 3, "after the take");
        stage.chord(button(Button::Glo), button(Button::OctaveDown));
        assert_eq!(stage.notes(on, 0), [], "track {on}");
        stage.chord(button(Button::Glo), button(Button::OctaveUp));
        assert_eq!(stage.notes(on, 0).len(), 3, "track {on}");
    }
}

#[test]
fn rec_flashes_fast_before_a_take_and_with_the_beat_during_it() {
    let mut stage = Stage::new();
    stage.open_track();
    assert_eq!(flashes(&stage), 0);
    assert!(stage.is_lit(REC));
    stage.tap(REC);
    assert!((7..=9).contains(&flashes(&stage)), "while it waits");
    stage.tap(PLAY);
    play(&mut stage, 100);
    assert_eq!(recording(&stage), RecordStatus::CountIn(track(0), 4));
    assert!(flashes(&stage) >= 7, "during the count-in");
    play(&mut stage, BAR);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
    assert!((3..=5).contains(&flashes(&stage)), "during the take");
}

#[test]
fn rec_and_play_cancel_the_count_in() {
    for control in [REC, PLAY] {
        let mut stage = Stage::new();
        stage.open_track();
        stage.tap(REC);
        stage.tap(PLAY);
        play(&mut stage, 500);
        stage.tap(control);
        play(&mut stage, 50);
        assert_eq!(recording(&stage), RecordStatus::Off);
        assert!(!stage.session.is_running());
    }
}

#[test]
fn rec_launches_the_clip_of_a_track_that_plays_none_in_a_running_song() {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 1);
    stage.open_track();
    stage.session.command(Command::Start);
    play(&mut stage, 100);
    assert_eq!(recording(&stage), RecordStatus::Off);
    stage.tap(REC);
    play(&mut stage, 3_000);
    assert_eq!(recording(&stage), RecordStatus::Recording(track(1)));
    let status = stage.session.status(&stage.patches);
    assert_eq!(status.track(track(1)).clip().unwrap().number(), 0);
}

#[test]
fn rec_in_a_step_editor_records_into_the_clip_in_view() {
    let mut stage = on_track(2);
    stage.open(2, 1);
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 100);
    stage.tap(button(Button::Home));
    stage.turn(Knob::Select, 0);
    stage.open_track();
    hit(&mut stage, white(4));
    play(&mut stage, BAR);
    assert_eq!(stage.notes(2, 0), []);
    assert_eq!(stage.notes(2, 1).len(), 1);
}

#[test]
fn a_take_goes_on_under_the_overview_and_rec_ends_it_there() {
    let mut stage = on_track(0);
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 100);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert!((3..=5).contains(&flashes(&stage)));
    stage.tap(REC);
    assert_eq!(recording(&stage), RecordStatus::Off);
    stage.tap(white(0));
    stage.tap(REC);
    assert_eq!(recording(&stage), RecordStatus::Off, "REC arms the track");
}

#[test]
fn an_undo_drops_a_note_that_the_clip_does_not_have_yet() {
    let mut stage = on_track(0);
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 200);
    stage.press(white(0));
    play(&mut stage, 50);
    assert_eq!(stage.notes(0, 0), []);
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    stage.release(white(0));
    play(&mut stage, 2 * BAR);
    assert_eq!(stage.notes(0, 0), []);
}

#[test]
fn the_settings_say_how_a_take_sounds_and_are_taken_back() {
    let mut stage = Stage::new();
    stage.open_track();
    stage.chord(button(Button::Glo), REC);
    assert_eq!(stage.interface.screen(), Screen::Recording);
    let settings = |stage: &Stage| {
        let settings = stage.session.status(&stage.patches).record_settings();
        let snaps = settings.quantization() == RecordQuantization::Step;
        (snaps, settings.has_count_in(), settings.has_metronome())
    };
    assert_eq!(settings(&stage), (false, true, false));
    for (knob, detents, expected) in [
        (Knob::One, 1, (true, true, false)),
        (Knob::Two, -1, (true, false, false)),
        (Knob::Three, 1, (true, false, true)),
    ] {
        stage.turn(knob, detents);
        stage.wait(1_500);
        assert_eq!(settings(&stage), expected);
        stage.turn(knob, detents);
        assert_eq!(settings(&stage), expected);
        stage.wait(1_500);
    }
    stage.turn(Knob::Four, 1);
    for expected in [
        (true, false, false),
        (true, true, false),
        (false, true, false),
    ] {
        stage.chord(button(Button::Glo), button(Button::OctaveDown));
        assert_eq!(settings(&stage), expected);
    }
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn a_note_snaps_to_its_step_only_with_the_setting() {
    for snaps in [false, true] {
        let mut stage = on_track(0);
        if snaps {
            stage.chord(button(Button::Glo), REC);
            stage.turn(Knob::One, 1);
            stage.tap(button(Button::Home));
        }
        stage.tap(REC);
        stage.tap(PLAY);
        play(&mut stage, 290);
        hit(&mut stage, white(0));
        play(&mut stage, 2 * BAR);
        let notes = stage.raw_notes(0, 0);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].micro_timing() == 0, snaps, "{notes:?}");
    }
}

/// Leads to a screen.
type Way = fn(&mut Stage);

/// Returns the part of the display on which a sign shows.
fn middle(stage: &mut Stage) -> Vec<[u8; 2]> {
    stage.draw();
    let rows = stage.display.chunks(240).skip(70).take(100);
    rows.flat_map(|row| row[70..170].to_vec()).collect()
}

#[test]
fn each_beat_of_the_count_in_has_a_sign_on_every_screen() {
    let screens: [(&str, Way); 3] = [
        ("track", |_| {}),
        ("overview", |stage| stage.tap(button(Button::Home))),
        ("effects", |stage| stage.tap(button(Button::Fx))),
    ];
    let mut signs = Vec::new();
    for (name, way) in screens {
        let mut stage = Stage::new();
        stage.open_track();
        stage.tap(REC);
        way(&mut stage);
        let without = middle(&mut stage);
        stage.tap(PLAY);
        play(&mut stage, 100);
        let mut seen = Vec::new();
        for beats in [4, 3, 2, 1] {
            assert_eq!(
                recording(&stage),
                RecordStatus::CountIn(track(0), beats),
                "{name}"
            );
            seen.push(middle(&mut stage));
            play(&mut stage, BAR / 4);
        }
        assert_eq!(recording(&stage), RecordStatus::Recording(track(0)));
        assert!(!seen.contains(&middle(&mut stage)) && !seen.contains(&without));
        assert!(seen.windows(2).all(|pair| pair[0] != pair[1]), "{name}");
        signs.push(seen);
    }
    assert!(signs.iter().all(|seen| *seen == signs[0]));
}

/// Fills a clip with notes that no key of the test plays, until there is no room.
fn try_fill(
    stage: &mut Stage,
    clip: ClipId,
    (steps, on_step): (u8, u8),
) -> Result<(), HistoryError> {
    let steps = StepCount::new(steps).unwrap();
    let settings = ClipSettings::new(steps, StepLength::Sixteenth);
    stage.session.edit(&Edit::Settings(clip, settings))?;
    for step in 0..steps.number() {
        for number in 0..on_step {
            let pitch = Pitch::Note(NoteNumber::new(100 + number).unwrap());
            let step = ClipStep::new(step).unwrap();
            let note = Note::new(step, NoteLength::new(10).unwrap(), pitch);
            stage.session.edit(&Edit::Note(clip, note))?;
        }
    }
    Ok(())
}

fn fill_clip(stage: &mut Stage, clip: ClipId, notes: (u8, u8)) {
    try_fill(stage, clip, notes).unwrap();
}

/// Returns a track whose first clip has these notes.
fn with_notes(notes: (u8, u8)) -> Stage {
    let mut stage = on_track(2);
    fill_clip(&mut stage, clip(2, 0), notes);
    stage
}

/// Returns a track with an empty clip, in a song that holds no more notes.
fn in_a_full_song() -> Stage {
    let mut stage = on_track(2);
    for place in 0..4 {
        fill_clip(&mut stage, clip(3, place), (32, 4));
    }
    stage
}

/// Returns a track with an empty clip whose steps last 3 s and hold every note, so that notes wait
/// long for theirs.
fn with_slow_steps() -> Stage {
    let mut stage = on_track(2);
    let settings = ClipSettings::new(StepCount::new(4).unwrap(), StepLength::Quarter);
    let edit = Edit::Settings(clip(2, 0), settings);
    stage.session.edit(&edit).unwrap();
    let slowest = Tempo::new(2_000).unwrap();
    stage.session.command(Command::Tempo(slowest));
    let settings = RecordSettings::DEFAULT
        .with_count_in(false)
        .with_quantization(RecordQuantization::Step);
    stage.session.command(Command::RecordSettings(settings));
    stage
}

#[test]
fn a_note_that_finds_no_place_shows_the_reason_for_a_second() {
    type Case = (&'static str, fn() -> Stage, u8);
    let mut signs = Vec::new();
    let cases: [Case; 4] = [
        ("step", || with_notes((16, 8)), 1),
        ("clip", || with_notes((32, 4)), 1),
        ("song", in_a_full_song, 1),
        ("take", with_slow_steps, 40),
    ];
    for (name, create, keys) in cases {
        let mut stage = create();
        let before = stage.raw_notes(2, 0);
        stage.tap(REC);
        stage.tap(PLAY);
        play(&mut stage, 200);
        let without = middle(&mut stage);
        if keys > 1 {
            play(&mut stage, 1_600);
        }
        for _ in 0..keys {
            stage.press(white(0));
            stage.play_without_advance(10);
            stage.release(white(0));
        }
        let mut waited = 0;
        while middle(&mut stage) == without {
            play(&mut stage, 20);
            waited += 1;
            assert!(waited < 100, "{name}");
        }
        signs.push(middle(&mut stage));
        play(&mut stage, 900);
        assert_eq!(middle(&mut stage), signs[signs.len() - 1], "{name}");
        play(&mut stage, 200);
        assert_eq!(middle(&mut stage), without, "{name}");
        if keys == 1 {
            assert_eq!(stage.raw_notes(2, 0), before, "{name}");
        }
    }
    for (number, sign) in signs.iter().enumerate() {
        assert!(!signs[..number].contains(sign), "sign {number}");
    }
}

#[test]
fn an_undo_is_there_as_soon_as_a_note_is_recorded() {
    let mut stage = Stage::new();
    let settings = RecordSettings::DEFAULT.with_count_in(false);
    stage.session.command(Command::RecordSettings(settings));
    stage.open_track();
    stage.tap(REC);
    stage.tap(PLAY);
    play(&mut stage, 200);
    let has_undo = |stage: &mut Stage| {
        stage.press(button(Button::Glo));
        let is_lit = stage.is_lit(button(Button::OctaveDown));
        stage.release(button(Button::Glo));
        is_lit
    };
    assert!(!has_undo(&mut stage));
    stage.press(white(0));
    play(&mut stage, 50);
    assert!(has_undo(&mut stage));
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
    assert!(!has_undo(&mut stage));
    stage.release(white(0));
    play(&mut stage, 2 * BAR);
    assert_eq!(stage.notes(0, 0), []);
}

#[test]
fn the_settings_of_a_recording_lead_to_the_global_values_and_back_to_the_track() {
    let mut stage = Stage::new();
    stage.open_track();
    stage.chord(button(Button::Glo), REC);
    stage.chord(button(Button::Glo), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Settings);
    stage.chord(button(Button::Glo), REC);
    assert_eq!(stage.interface.screen(), Screen::Settings);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn rec_ends_a_take_on_screens_that_cannot_begin_one() {
    let screens: [(Screen, Way); 4] = [
        (Screen::Mixer, |stage| {
            stage.tap(button(Button::Home));
            stage.tap(black(1));
        }),
        (Screen::Modulators, |stage| {
            stage.chord(button(Button::Lfo), button(Button::Edit));
        }),
        (Screen::Modulator, |stage| {
            stage.chord(button(Button::Lfo), button(Button::Edit));
            stage.tap(button(Button::Edit));
        }),
        (Screen::Recording, |stage| {
            stage.chord(button(Button::Glo), REC);
        }),
    ];
    for (screen, way) in screens {
        let mut stage = on_track(0);
        stage.tap(REC);
        stage.tap(PLAY);
        play(&mut stage, 200);
        way(&mut stage);
        assert_eq!(stage.interface.screen(), screen);
        assert!((3..=5).contains(&flashes(&stage)), "{screen:?}");
        stage.tap(REC);
        assert_eq!(recording(&stage), RecordStatus::Off, "{screen:?}");
        assert!(!stage.is_lit(REC), "{screen:?}");
        stage.tap(REC);
        assert_eq!(recording(&stage), RecordStatus::Off, "{screen:?}");
        assert!(stage.session.is_running());
    }
}
