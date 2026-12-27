//! Tests of the sounds of the demo project through the public interface.

#![expect(
    clippy::unwrap_used,
    reason = "a failed step should stop the test at its line"
)]

use vave_demo::{Frame, Memory, Sound};
use vave_dsp::{decoder::Speed, three_bit::Decoder};
use vave_engine::Recording;
use vave_seq::{ClipIndex, Command, Launch, TrackIndex};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Session, Time, fill_with_demo};

const SECOND: usize = 344 * 128;

fn play(volume: f32, tracks: impl IntoIterator<Item = u8>) -> Vec<Frame> {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    sound.set_volume(volume);
    for track in tracks {
        let launch = Launch::Start(ClipIndex::new(0).unwrap());
        session.command(Command::Launch(TrackIndex::new(track).unwrap(), launch));
    }
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; 4 * SECOND];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

fn peak(frames: &[Frame]) -> i32 {
    let samples = frames.as_flattened().iter();
    samples.map(|sample| sample.abs()).max().unwrap()
}

#[test]
fn each_track_of_the_demo_project_sounds() {
    for track in 0..4 {
        let peak = peak(&play(1.0, [track]));
        assert!(peak > 1 << 16, "track {track} has a peak of {peak}");
    }
}

#[test]
fn all_tracks_together_stay_inside_24_bits() {
    let peak = peak(&play(1.0, 0..4));
    assert!((1 << 20..1 << 23).contains(&peak), "the peak is {peak}");
}

#[test]
fn a_volume_of_zero_is_silent() {
    let frames = play(0.0, 0..4);
    assert_eq!(peak(&frames[SECOND..]), 0);
}

#[test]
fn a_rest_that_is_smaller_than_a_block_stays_as_it_was() {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut frames = [[7; 2]; 130];
    sound.render(&mut Session::new(), &mut frames);
    assert_eq!(frames[127..], [[0; 2], [7; 2], [7; 2]]);
}

#[test]
fn the_computed_breaks_are_two_bars_that_differ_and_start_with_a_hit() {
    let sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let peaks = |recording: &Recording<'_>, samples: usize| {
        let mut output = vec![0.0; samples];
        let mut decoder = Decoder::new(Speed::new(1.0).unwrap());
        recording
            .render_three_bit(&mut decoder, &mut output)
            .unwrap();
        output.chunks(500).map(loudest).collect::<Vec<_>>()
    };
    let breaks = sound.breaks();
    assert_eq!(breaks.len(), 2);
    for recording in breaks {
        assert_eq!((recording.bars(), recording.samples()), (2, 64_145));
        let peaks = peaks(recording, 64_145);
        assert!(peaks[0] > 0.3, "the first hit has a peak of {}", peaks[0]);
        assert!(peaks.iter().all(|peak| *peak < 0.99));
    }
    assert_ne!(peaks(&breaks[0], 64_145), peaks(&breaks[1], 64_145));
}

fn loudest(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| peak.max(sample.abs()))
}

#[test]
fn a_changed_chop_sounds_at_its_next_note() {
    let play = |start: u32| {
        let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
        let mut session = Box::new(Session::new());
        session.set_breaks(sound.breaks());
        let mut interface = Interface::new();
        let time = Time::from_millis(0);
        let mut send = |event| interface.handle(event, &mut session, time);
        let edit = Control::Button(Button::Edit);
        let key = Control::Key(Key::white(0).unwrap());
        send(Event::Turn(Knob::Select, 1));
        send(Event::Press(edit));
        send(Event::Release(edit));
        send(Event::Press(key));
        send(Event::Press(edit));
        send(Event::Release(edit));
        send(Event::Release(key));
        send(Event::Press(key));
        let mut before = vec![[0; 2]; SECOND / 8];
        sound.render(&mut session, &mut before);
        let mut send = |event| interface.handle(event, &mut session, time);
        send(Event::Release(key));
        send(Event::Turn(Knob::One, i8::try_from(start).unwrap()));
        send(Event::Press(key));
        let mut frames = vec![[0; 2]; SECOND / 8];
        sound.render(&mut session, &mut frames);
        (before, frames)
    };
    let ((before, unchanged), (same, changed)) = (play(0), play(3));
    assert!(before == same && before.iter().any(|frame| *frame != [0; 2]));
    assert!(unchanged != changed, "the sampler keeps the old chop");
}

#[test]
fn the_song_plays_on_without_the_memory_of_its_effects() {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut frames = vec![[0; 2]; SECOND];
    let launch = Launch::Start(ClipIndex::new(0).unwrap());
    session.command(Command::Launch(TrackIndex::new(3).unwrap(), launch));
    session.command(Command::Start);
    sound.render(&mut session, &mut frames);
    let lines = sound.take_lines().unwrap();
    lines.delay.fill(i16::MAX);
    lines.reverb.fill(i16::MAX);
    sound.render(&mut session, &mut frames);
    assert!((1..1 << 23).contains(&peak(&frames)));
    let mut samples = lines.delay.iter().chain(&lines.reverb);
    assert!(samples.all(|sample| *sample == i16::MAX));
}
