use vave_seq::{
    Command, Frames, Level, LiveNote, MidiChannel, NOTE_MESSAGES, NOTE_STARTS, NoteNumber,
    NoteSource, Pitch, SOUNDING_NOTES,
};

use crate::stage::{Played, Stage, note, track};

const KEY: NoteSource = NoteSource::Key(3);

fn midi(number: u8) -> NoteSource {
    NoteSource::Midi(
        MidiChannel::new(0).unwrap(),
        NoteNumber::new(number).unwrap(),
    )
}

#[test]
fn a_note_plays_one_block_after_its_arrival_at_the_same_frame() {
    let mut stage = Stage::new();
    stage.press(1, KEY, 60, 77).unwrap();
    let [other, played, ..] = stage.blocks(2);
    assert_eq!(played.notes(), [(77, 60)]);
    assert_eq!(other.starts, []);
    stage.release(KEY, 21).unwrap();
    assert_eq!(stage.block()[1].end_frames(), [277]);
}

#[test]
fn a_message_that_arrived_too_early_plays_at_the_start_of_the_block() {
    let mut stage = Stage::new();
    stage.blocks(3);
    let pitch = Pitch::Note(NoteNumber::new(60).unwrap());
    let live = LiveNote::new(KEY, pitch, Level::new(9).unwrap());
    let arrival = Frames::new(stage.arrival(0).number() - 1);
    stage.sequencer.note_on(track(0), live, arrival).unwrap();
    let [played, ..] = stage.block();
    assert_eq!(played.notes(), [(384, 60)]);
    assert_eq!(played.starts[0].1.level().number(), 9);
}

#[test]
fn a_message_from_after_the_block_plays_at_its_end_and_delays_no_other() {
    let latest = i32::MAX.unsigned_abs();
    for late in [128, 129, 44_100 * 600, latest, latest + 128] {
        let mut stage = Stage::new();
        stage.press(0, KEY, 60, late).unwrap();
        stage.press(1, midi(9), 9, 0).unwrap();
        let [first, second, ..] = stage.block();
        assert_eq!(first.notes(), [(127, 60)]);
        assert_eq!(second.notes(), [(127, 9)]);
        stage.release(KEY, 5).unwrap();
        assert_eq!(stage.block()[0].end_frames(), [128 + 5]);
    }
}

#[test]
fn a_key_pressed_and_released_between_two_blocks_sounds_for_a_frame() {
    for frame in [0, 31, 126, 127] {
        let mut stage = Stage::new();
        stage.press(0, KEY, 60, frame).unwrap();
        stage.release(KEY, frame).unwrap();
        let [played, ..] = stage.blocks(2);
        assert_eq!(played.notes(), [(frame, 60)]);
        assert_eq!(played.end_frames(), [frame + 1]);
    }
}

#[test]
fn a_source_that_starts_twice_ends_its_first_note_on_whichever_track() {
    for (first, second) in [(0, 0), (0, 2), (2, 0)] {
        let mut stage = Stage::new();
        stage.press(first, KEY, 60, 10).unwrap();
        stage.press(second, KEY, 64, 50).unwrap();
        stage.release(KEY, 90).unwrap();
        let played = stage.block();
        let ends: Vec<u32> = played.iter().flat_map(Played::end_frames).collect();
        let [first, second] = [first, second].map(usize::from);
        assert_eq!(played[first].notes()[0], (10, 60));
        assert_eq!(played[first].end_frames()[0], 50);
        assert_eq!(played[second].notes().last(), Some(&(50, 64)));
        assert_eq!(played[second].end_frames().last(), Some(&90));
        assert_eq!(ends.len(), 2);
    }
}

#[test]
fn a_source_that_starts_twice_in_a_frame_starts_only_its_last_note() {
    let mut stage = Stage::new();
    stage.press(0, KEY, 60, 10).unwrap();
    stage.press(1, KEY, 64, 10).unwrap();
    let [first, second, ..] = stage.block();
    assert_eq!((first.starts.len(), first.ends.len()), (0, 0));
    assert_eq!(second.notes(), [(10, 64)]);
}

#[test]
fn a_message_never_plays_before_the_one_that_came_first() {
    let mut stage = Stage::new();
    stage.press(0, KEY, 60, 90).unwrap();
    stage.press(0, midi(64), 64, 20).unwrap();
    stage.release(KEY, 30).unwrap();
    let [played, ..] = stage.block();
    assert_eq!(played.notes(), [(90, 60), (90, 64)]);
    assert_eq!(played.end_frames(), [91]);
}

#[test]
fn an_end_for_a_source_that_plays_nothing_is_ignored() {
    let mut stage = Stage::new();
    stage.release(KEY, 0).unwrap();
    stage.press(0, midi(60), 60, 5).unwrap();
    stage.release(KEY, 9).unwrap();
    let [played, ..] = stage.blocks(3);
    assert_eq!((played.starts.len(), played.ends.len()), (1, 0));
}

#[test]
fn the_same_note_from_another_source_ends_the_older_one() {
    let mut stage = Stage::new();
    stage.press(0, KEY, 60, 10).unwrap();
    stage.press(0, midi(60), 60, 20).unwrap();
    stage.release(KEY, 30).unwrap();
    let [played, ..] = stage.block();
    assert_eq!(played.notes(), [(10, 60), (20, 60)]);
    assert_eq!(played.end_frames(), [20]);
    assert_eq!(stage.sounding_count(), 1);
}

#[test]
fn a_seventeenth_held_note_ends_the_oldest() {
    let mut stage = Stage::new();
    for number in 0..16 {
        stage.press(0, midi(number), number, number.into()).unwrap();
    }
    stage.block();
    assert_eq!(stage.sounding_count(), SOUNDING_NOTES);
    stage.press(0, midi(100), 100, 7).unwrap();
    let [played, ..] = stage.block();
    assert_eq!(played.end_frames(), [128 + 7]);
    assert_eq!(played.ends[0].1.id().number(), 0);
    assert_eq!(stage.sequencer.stolen_notes(track(0)), 1);
    assert_eq!(stage.sequencer.stolen_notes(track(1)), 0);
    stage.release(midi(0), 0).unwrap();
    assert_eq!(stage.blocks(2)[0].ends, []);
}

#[test]
fn a_refused_note_ends_no_other() {
    let mut stage = Stage::new();
    for number in 0..20 {
        let frame = if number < 16 { 5 } else { 6 };
        stage.press(0, midi(number), number, frame).unwrap();
    }
    let [played, ..] = stage.block();
    assert_eq!(played.starts.len(), NOTE_STARTS);
    assert_eq!(played.ends, []);
    assert_eq!(stage.sequencer.refused_starts(track(0)), 4);
    assert_eq!(stage.sequencer.refused_starts(track(1)), 0);
}

#[test]
fn a_refused_note_ends_the_older_one_of_its_source() {
    let mut stage = Stage::new();
    stage.press(0, KEY, 100, 0).unwrap();
    stage.block();
    for number in 0..16 {
        stage.press(1, midi(number), number, 5).unwrap();
    }
    stage.press(1, KEY, 60, 6).unwrap();
    let [first, second, ..] = stage.block();
    assert_eq!(first.end_frames(), [128 + 6]);
    assert_eq!((second.starts.len(), second.ends.len()), (16, 0));
}

#[test]
fn the_count_of_live_notes_begins_again_at_a_start() {
    let mut stage = Stage::new();
    let mut counts = || {
        stage.play(0);
        stage.press(0, KEY, 60, 0).unwrap();
        stage.press(1, midi(3), 60, 9).unwrap();
        let [first, second, ..] = stage.block();
        [first, second].map(|played| played.starts[0].1.count())
    };
    let first = counts();
    assert_ne!(first[0], first[1]);
    assert_eq!(counts(), first);
}

#[test]
fn the_inbox_refuses_a_message_and_takes_it_after_the_next_block() {
    let mut stage = Stage::new();
    for number in 0..NOTE_MESSAGES {
        let number = u8::try_from(number).unwrap();
        stage.press(number % 4, midi(number), number, 0).unwrap();
    }
    assert!(stage.press(0, KEY, 60, 0).is_err());
    assert!(stage.release(midi(0), 0).is_err());
    stage.block();
    assert_eq!(stage.sounding_count(), NOTE_MESSAGES);
    stage.release(midi(0), 0).unwrap();
    stage.block();
    assert_eq!(stage.sounding_count(), NOTE_MESSAGES - 1);
}

#[test]
fn release_all_drops_earlier_starts_and_keeps_later_ones() {
    let mut stage = Stage::new();
    stage.press(0, KEY, 60, 3).unwrap();
    stage.press(1, midi(9), 9, 3).unwrap();
    stage.block();
    stage.press(0, midi(1), 61, 0).unwrap();
    stage.press(1, midi(2), 62, 0).unwrap();
    stage.sequencer.release_all(track(0));
    stage.press(0, midi(3), 63, 0).unwrap();
    let [first, second, ..] = stage.block();
    assert_eq!(first.end_frames(), [128]);
    assert_eq!(first.numbers(), [63]);
    assert_eq!(second.numbers(), [62]);
    assert_eq!(second.ends, []);
}

#[test]
fn a_second_stop_silences_every_track_for_good() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, (0..16).map(|step| note(step, 960, 40 + step)));
    stage.play(1);
    for on in 0..4 {
        stage.press(on, NoteSource::Key(on), 60, 20).unwrap();
    }
    stage.blocks(50);
    stage.sequencer.command(Command::Stop);
    let [first, ..] = stage.block();
    assert_eq!(first.ends.len(), 2);
    assert_eq!(stage.sounding_count(), 4);
    stage.press(3, midi(80), 80, 0).unwrap();
    stage.sequencer.command(Command::Stop);
    stage.block();
    assert_eq!(stage.sounding_count(), 0);
    for played in stage.blocks(100) {
        assert_eq!(played.starts, []);
    }
}

#[test]
fn identifiers_that_wrap_around_skip_the_held_notes() {
    let mut stage = Stage::new();
    for index in 0..3 {
        let source = NoteSource::Key(index);
        stage.press(0, source, 125 + index, 0).unwrap();
    }
    stage.block();
    for index in 0..70_000_u32 / 8 {
        for number in 0..8 {
            stage.press(0, midi(number), number, 0).unwrap();
        }
        for number in 0..8 {
            stage.release(midi(number), 1 + index % 100).unwrap();
        }
        stage.block();
    }
    assert_eq!(stage.sounding_count(), 3);
}
