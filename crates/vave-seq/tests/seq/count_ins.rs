use vave_seq::{
    BLOCK_FRAMES, ClipId, Command, Edit, History, Key, Launch, LaunchQuantization, Mode,
    NoteSource, Pitch, RecordSettings, RecordStatus, SceneIndex, Tempo,
};

use crate::{
    stage::{Stage, clip, note, tick_of, track},
    timing::frame,
};

/// The pulses of a bar.
const BAR: i64 = 3_840;

/// Returns the frame of a pulse at 120 BPM.
fn at(pulse: i64) -> u32 {
    u32::try_from(frame(pulse, Tempo::new(12_000).unwrap())).unwrap()
}

/// Returns a stage whose first track waits with a clip that has a note on step 1, and
/// waits for a take.
fn armed(settings: RecordSettings) -> Stage {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 240, 60)]);
    stage.launch(0, 0);
    stage.sequencer.command(Command::RecordSettings(settings));
    stage.sequencer.command(Command::Record(track(0)));
    stage
}

/// Plays until the block that contains a frame, and returns the frames and numbers of
/// the notes on the first track.
fn play_to(stage: &mut Stage, until: u32) -> Vec<(u32, i32)> {
    let mut notes = Vec::new();
    while stage.frame + u32::from(BLOCK_FRAMES) <= until {
        let [played, ..] = stage.block();
        notes.extend(played.notes());
    }
    notes
}

/// Presses a key for 300 frames.
fn tap(stage: &mut Stage, number: u8, start: u32) {
    play_to(stage, start);
    let source = NoteSource::Key(number);
    let first = start - stage.frame;
    stage.press(0, source, number, first).unwrap();
    play_to(stage, start + 300);
    let last = start + 300 - stage.frame;
    stage.release(source, last).unwrap();
}

/// Stores what the song can take, and returns the step and the number of each note.
fn stored(stage: &mut Stage, place: u8) -> Vec<(u8, u8)> {
    let mut history = History::new();
    while let Some(result) = history.store_recorded(&mut stage.song, &mut stage.sequencer) {
        result.unwrap();
    }
    let notes = stage.song.clip(ClipId::new(track(0), clip(place))).notes();
    notes
        .map(|note| match note.pitch() {
            Pitch::Note(number) => (note.step().number(), number.number()),
            Pitch::Degree(degree) => panic!("{degree:?} was not played"),
        })
        .collect()
}

#[test]
fn a_bar_of_clicks_comes_before_the_song() {
    let mut stage = armed(RecordSettings::DEFAULT);
    stage.sequencer.command(Command::Start);
    let [first, ..] = stage.block();
    let [jump] = first.jumps[..] else {
        panic!("{:?}", first.jumps);
    };
    assert_eq!(
        (jump.quarter_notes(), jump.fraction()),
        (4_u32.wrapping_neg(), 0)
    );
    let notes = play_to(&mut stage, at(2 * BAR - 1));
    assert_eq!(notes, [(at(BAR), 60)]);
    let beats = [0, 960, 1_920, 2_880].map(|pulse| (at(pulse), pulse == 0));
    assert_eq!(stage.clicks, beats);
}

#[test]
fn the_song_starts_once_with_the_first_pulse_of_the_clips() {
    for has_count_in in [false, true] {
        let mut stage = armed(RecordSettings::DEFAULT.with_count_in(has_count_in));
        let [stopped, ..] = stage.blocks(100);
        assert_eq!(stopped.song_starts, []);
        let start = if has_count_in { at(BAR) } else { 0 };
        stage.sequencer.command(Command::Start);
        let [before, ..] = stage.blocks(start / u32::from(BLOCK_FRAMES));
        assert_eq!(before.song_starts, []);
        let [first, ..] = stage.block();
        let [clip_start] = first.clip_starts[..] else {
            panic!("{:?}", first.clip_starts);
        };
        let [tick] = first.song_starts[..] else {
            panic!("{:?}", first.song_starts);
        };
        assert_eq!(tick.number(), tick_of(clip_start.frame()));
        let [after, ..] = stage.blocks(2_000);
        assert_eq!(after.song_starts, []);
    }
}

#[test]
fn the_metronome_goes_on_until_the_end_of_the_take() {
    for has_count_in in [false, true] {
        let settings = RecordSettings::DEFAULT
            .with_metronome(true)
            .with_count_in(has_count_in);
        let mut stage = armed(settings);
        stage.sequencer.command(Command::Start);
        play_to(&mut stage, at(2 * BAR + 900));
        stage.sequencer.command(Command::EndRecording);
        play_to(&mut stage, at(3 * BAR));
        let beats: Vec<_> = (0..9).map(|beat| (at(960 * beat), beat % 4 == 0)).collect();
        assert_eq!(stage.clicks, beats, "{has_count_in}");
    }
}

#[test]
fn only_a_take_from_the_stop_has_a_count_in() {
    let mut stage = armed(RecordSettings::DEFAULT.with_count_in(false));
    stage.sequencer.command(Command::Start);
    assert_eq!(play_to(&mut stage, at(960)), [(0, 60)]);

    let mut stage = armed(RecordSettings::DEFAULT);
    stage.sequencer.command(Command::EndRecording);
    stage.sequencer.command(Command::Start);
    assert_eq!(play_to(&mut stage, at(960)), [(0, 60)]);
    stage.sequencer.command(Command::Record(track(0)));
    stage.sequencer.command(Command::Start);
    let start = stage.frame;
    assert_eq!(play_to(&mut stage, at(1_920)), [(start, 60)]);
    assert_eq!(stage.clicks, []);
}

#[test]
fn a_key_counts_from_half_a_step_before_the_song() {
    for is_playing in [false, true] {
        let mut stage = armed(RecordSettings::DEFAULT);
        if is_playing {
            stage.sequencer.command(Command::EndRecording);
            stage.sequencer.command(Command::Start);
            stage.blocks(3);
            stage.sequencer.command(Command::Stop);
            stage.sequencer.command(Command::Record(track(0)));
        }
        let begin = stage.frame + at(BAR);
        stage.sequencer.command(Command::Start);
        tap(&mut stage, 61, begin - at(400));
        tap(&mut stage, 62, begin - at(125));
        tap(&mut stage, 63, begin - at(110));
        assert_eq!(stored(&mut stage, 0), [(0, 60)], "the song has not begun");
        play_to(&mut stage, begin + 1_000);
        assert_eq!(stored(&mut stage, 0), [(0, 60), (0, 63)]);
    }
}

#[test]
fn rec_and_stop_cancel_a_count_in() {
    for command in [Command::EndRecording, Command::Stop] {
        let mut stage = armed(RecordSettings::DEFAULT);
        stage.sequencer.command(Command::Start);
        tap(&mut stage, 61, at(BAR) - 700);
        stage.sequencer.command(command);
        assert!(!stage.sequencer.is_running());
        assert_eq!(stage.status().recording(), RecordStatus::Off);
        assert_eq!(stored(&mut stage, 0), [(0, 60)]);
        assert_eq!(play_to(&mut stage, at(2 * BAR)), []);
        assert_eq!(stage.clicks.len(), 4);
        assert_eq!(stage.sequencer.lost_notes(), 0);

        let start = stage.frame;
        stage.sequencer.command(Command::Start);
        assert_eq!(play_to(&mut stage, start + 1_000), [(start, 60)]);
    }
}

#[test]
fn a_cancelled_count_in_keeps_a_note_of_the_take_before() {
    for is_stored_before in [true, false] {
        let mut stage = armed(RecordSettings::DEFAULT.with_count_in(false));
        stage.sequencer.command(Command::Start);
        tap(&mut stage, 61, 100);
        stage.sequencer.command(Command::Stop);
        let settings = Command::RecordSettings(RecordSettings::DEFAULT);
        stage.sequencer.command(settings);
        stage.sequencer.command(Command::Record(track(0)));
        stage.sequencer.command(Command::Start);
        let start = stage.frame;
        play_to(&mut stage, start + at(BAR) - 700);
        assert!(matches!(
            stage.status().recording(),
            RecordStatus::CountIn(_, 1)
        ));
        if is_stored_before {
            assert_eq!(stored(&mut stage, 0), [(0, 60), (0, 61)]);
        }
        stage.sequencer.command(Command::EndRecording);
        assert_eq!(stored(&mut stage, 0), [(0, 60), (0, 61)]);
    }
}

#[test]
fn a_start_during_a_count_in_begins_it_again() {
    let mut stage = armed(RecordSettings::DEFAULT);
    stage.sequencer.command(Command::Start);
    tap(&mut stage, 61, at(BAR) - 700);
    let start = stage.frame;
    stage.sequencer.command(Command::Start);
    assert_eq!(play_to(&mut stage, start + at(BAR) + 1_000).len(), 1);
    assert_eq!(stage.clicks.len(), 8);
    assert_eq!(stored(&mut stage, 0), [(0, 60)]);
}

#[test]
fn a_launch_during_a_count_in_waits_for_the_song() {
    let mut stage = armed(RecordSettings::DEFAULT);
    stage.add_notes(0, 1, [note(0, 240, 71)]);
    stage.edit(Edit::Note(ClipId::new(track(1), clip(2)), note(0, 240, 50)));
    let quantization = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(quantization);
    stage.sequencer.command(Command::Start);
    stage.blocks(100);
    let scene = SceneIndex::new(0).unwrap();
    stage.edit(Edit::Launch(scene, track(1), Launch::Start(clip(2))));
    stage.edit(Edit::SceneMode(scene, Some((Key::C, Mode::Major))));
    let command = Command::Scene(scene, *stage.song.scene(scene));
    stage.sequencer.command(command);
    stage.launch(0, 1);
    let until = |stage: &Stage| stage.status().track(track(0)).pulses_until_launch();
    assert!(until(&stage).is_some_and(|pulses| (3_200..3_840).contains(&pulses)));

    let mut starts = Vec::new();
    while stage.frame < at(BAR) + 1_000 {
        let mode = stage.status().track(track(0)).mode();
        assert_eq!(
            mode == Mode::Major,
            stage.frame > at(BAR),
            "{}",
            stage.frame
        );
        let [first, second, ..] = stage.block();
        starts.extend(first.notes());
        starts.extend(second.notes());
    }
    assert_eq!(starts, [(at(BAR), 71), (at(BAR), 50)]);
}

#[test]
fn a_clip_that_played_before_the_stop_waits_for_the_song() {
    let mut stage = armed(RecordSettings::DEFAULT);
    stage.sequencer.command(Command::EndRecording);
    stage.sequencer.command(Command::Start);
    stage.blocks(20);
    stage.sequencer.command(Command::Stop);
    stage.blocks(2);
    stage.sequencer.command(Command::Record(track(0)));
    let start = stage.frame;
    stage.sequencer.command(Command::Start);
    stage.launch(0, 3);
    stage.blocks(5);
    stage.sequencer.command(Command::CancelLaunch(track(0)));
    assert_eq!(stage.sequencer.clip(track(0)), Some(clip(0)));
    let notes = play_to(&mut stage, start + at(BAR) + 1_000);
    let [(begin, 60)] = notes[..] else {
        panic!("{notes:?}");
    };
    let [.., (last, false)] = stage.clicks[..] else {
        panic!("{:?}", stage.clicks);
    };
    assert_eq!(begin - last, at(960), "the clock runs through");
}

#[test]
fn the_status_counts_the_beats_down() {
    let mut stage = armed(RecordSettings::DEFAULT);
    stage.sequencer.command(Command::Start);
    let mut last = (0, 0);
    while stage.frame < at(BAR) {
        let status = stage.status();
        let RecordStatus::CountIn(on, beats) = status.recording() else {
            panic!("{:?}", status.recording());
        };
        assert!(status.is_running() && on == track(0));
        assert_eq!(status.track(on).position(), None);
        let passed = (0..4).filter(|beat| at(960 * beat) <= stage.frame).count();
        assert_eq!(usize::from(beats) + passed, 5, "{}", stage.frame);
        last = (stage.frame, beats);
        stage.block();
    }
    assert_eq!(last.1, 1);
    let recording = RecordStatus::Recording(track(0));
    assert_eq!(stage.status().recording(), recording);
    assert_eq!(stage.status().record_settings(), RecordSettings::DEFAULT);
}

#[test]
fn a_reset_keeps_the_settings_and_ends_the_count_in() {
    let settings = RecordSettings::DEFAULT.with_metronome(true);
    let mut stage = armed(settings);
    stage.sequencer.command(Command::Start);
    stage.blocks(5);
    stage.sequencer.reset();
    assert_eq!(stage.status().record_settings(), settings);
    assert!(!stage.sequencer.is_running());
    stage.blocks(1_000);
    assert_eq!(stage.clicks.len(), 1);
}
