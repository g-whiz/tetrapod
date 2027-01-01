use vave_seq::{
    BLOCK_FRAMES, ClipId, ClipSettings, Command, Condition, Edit, History, Launch, NoteNumber,
    NoteSource, PassSet, Pitch, RecordSettings, SceneIndex, StepCount, StepLength,
};

use crate::stage::{Stage, clip, note, track};

/// The frames of a pass of 5 sixteenths at 120 BPM.
const PASS: u32 = 27_563;
/// The frames of a bar at 120 BPM.
const BAR: u32 = 88_200;

fn set(bits: u8) -> Condition {
    Condition::Passes(PassSet::new(bits).unwrap())
}

/// Fills a clip of 5 steps, so that no bar ends with a pass. Its note `first` plays in the
/// first pass of 4, and the next 3 numbers in the passes after it.
fn fill(stage: &mut Stage, place: u8, first: u8) {
    let settings = ClipSettings::new(StepCount::new(5).unwrap(), StepLength::Sixteenth);
    stage.edit(Edit::Settings(ClipId::new(track(0), clip(place)), settings));
    let notes = (0..4).map(|pass| note(0, 100, first + pass).with_condition(set(1 << pass)));
    stage.add_notes(0, place, notes);
}

/// Returns a stage that plays such a clip with the notes 60 to 63.
fn playing() -> Stage {
    let mut stage = Stage::new();
    fill(&mut stage, 0, 60);
    stage.play(1);
    stage
}

/// Plays until a frame, which counts from the first block, rounded up to a whole block.
fn play_to(stage: &mut Stage, frame: u32) -> Vec<i32> {
    let blocks = (frame - stage.frame).div_ceil(BLOCK_FRAMES.into());
    let [played, ..] = stage.blocks(blocks);
    played.numbers()
}

fn play(stage: &mut Stage, frames: u32) -> Vec<i32> {
    let end = stage.frame + frames;
    play_to(stage, end)
}

fn pass(stage: &Stage) -> Option<u8> {
    stage.sequencer.pass(track(0)).map(|pass| pass + 1)
}

#[test]
fn the_clip_repeats_after_4_passes_and_the_sequencer_names_them() {
    let mut stage = playing();
    for (end, number) in (1..).zip([60, 61, 62, 63, 60, 61]) {
        assert_eq!(play_to(&mut stage, end * PASS - 1_000), [number]);
        assert_eq!(pass(&stage), u8::try_from(number - 59).ok());
    }
}

#[test]
fn the_old_clip_counts_on_until_a_scene_begins_the_next_one_with_the_first_pass() {
    let mut stage = playing();
    fill(&mut stage, 1, 70);
    let scenes = [
        (clip(1), [63, 70]),
        (clip(0), [73, 60]),
        (clip(0), [63, 60]),
    ];
    for (bar, (next, expected)) in (1..).zip(scenes) {
        play_to(&mut stage, bar * BAR - 11_000);
        assert_eq!(pass(&stage), Some(3));
        let scene = SceneIndex::new(0).unwrap();
        stage.edit(Edit::Launch(scene, track(0), Launch::Start(next)));
        let scene = Command::Scene(scene, *stage.song.scene(scene));
        stage.sequencer.command(scene);
        let numbers = play_to(&mut stage, bar * BAR + 256);
        assert_eq!(numbers, expected, "{next:?}");
        assert_eq!(pass(&stage), Some(1));
    }
}

#[test]
fn a_scene_that_leaves_a_track_alone_lets_its_passes_go_on() {
    let mut stage = playing();
    play(&mut stage, BAR - 1_000);
    let scene = SceneIndex::new(0).unwrap();
    let scene = Command::Scene(scene, *stage.song.scene(scene));
    stage.sequencer.command(scene);
    let numbers = play(&mut stage, 2 * PASS);
    assert_eq!(numbers, [60, 61]);
}

#[test]
fn a_start_after_a_stop_begins_with_the_first_pass() {
    let mut stage = playing();
    for _ in 0..2 {
        let numbers = play(&mut stage, 2 * PASS + 1_000);
        assert_eq!(numbers, [60, 61, 62]);
        stage.sequencer.command(Command::Stop);
        assert_eq!(play(&mut stage, PASS), []);
        assert_eq!(pass(&stage), None);
        stage.sequencer.command(Command::Start);
    }
}

#[test]
fn a_take_after_a_count_in_begins_with_the_first_pass() {
    let mut stage = Stage::new();
    fill(&mut stage, 0, 60);
    stage.launch(0, 0);
    let settings = Command::RecordSettings(RecordSettings::DEFAULT);
    stage.sequencer.command(settings);
    stage.sequencer.command(Command::Record(track(0)));
    stage.sequencer.command(Command::Start);
    assert_eq!(play(&mut stage, BAR - 1_000), []);
    assert_eq!(pass(&stage), None);
    let numbers = play(&mut stage, 5 * PASS);
    assert_eq!(numbers, [60, 61, 62, 63, 60]);
}

/// Plays a key while a step begins, and stores it.
fn overdub(stage: &mut Stage, history: &mut History, number: u8) {
    let key = NoteSource::Key(number);
    stage.press(0, key, number, 0).unwrap();
    play(stage, 2_000);
    stage.release(key, 0).unwrap();
    play(stage, 2_000);
    while let Some(result) = history.store_recorded(&mut stage.song, &mut stage.sequencer) {
        result.unwrap();
    }
}

#[test]
fn an_overdub_goes_on_with_the_passes_and_records_notes_for_all_of_them() {
    let mut stage = playing();
    let mut history = History::new();
    play(&mut stage, PASS + 12_000);
    stage.sequencer.command(Command::Record(track(0)));
    overdub(&mut stage, &mut history, 50);
    stage.sequencer.command(Command::EndRecording);
    let numbers = play(&mut stage, 3 * PASS);
    assert_eq!(numbers, [62, 50, 63, 50, 60, 50]);
    let id = ClipId::new(track(0), clip(0));
    let mut notes = stage.song.clip(id).notes();
    let recorded = notes.find(|note| note.pitch() == Pitch::Note(NoteNumber::new(50).unwrap()));
    assert_eq!(recorded.unwrap().condition(), Condition::Always);
}

#[test]
fn a_recorded_note_on_the_place_of_another_plays_in_every_pass() {
    let mut stage = playing();
    let mut history = History::new();
    play(&mut stage, PASS);
    stage.sequencer.command(Command::Record(track(0)));
    overdub(&mut stage, &mut history, 63);
    stage.sequencer.command(Command::EndRecording);
    let numbers = play(&mut stage, 3 * PASS);
    assert_eq!(numbers, [62, 63, 63, 60, 63]);
}
