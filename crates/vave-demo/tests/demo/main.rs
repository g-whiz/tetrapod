//! Tests of the sounds of the demo project through the public interface.

#![expect(
    clippy::unwrap_used,
    reason = "a failed step should stop the test at its line"
)]

use vave_demo::{Frame, Memory, Sound};
use vave_dsp::{decoder::Speed, three_bit::Decoder};
use vave_engine::Recording;
use vave_seq::{ClipIndex, Command, Launch, TrackIndex};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Send, Session, Time, fill_with_demo};

const SECOND: usize = 344 * 128;

fn play(volume: f32, tracks: impl IntoIterator<Item = u8>) -> Vec<Frame> {
    play_with_fewer_voices(0, volume, tracks)
}

fn play_with_fewer_voices(
    dropped: usize,
    volume: f32,
    tracks: impl IntoIterator<Item = u8>,
) -> Vec<Frame> {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    for _ in 0..dropped {
        sound.drop_voice();
    }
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
fn only_the_pads_lose_voices_and_they_keep_one() {
    let pads = |dropped| play_with_fewer_voices(dropped, 1.0, [3]);
    let (whole, one_voice) = (pads(0), pads(3));
    assert!(peak(&one_voice) > 1 << 16);
    let is_same = [
        one_voice == whole,
        one_voice == pads(2),
        one_voice == pads(9),
    ];
    assert_eq!(is_same, [false, false, true]);
    let is_same = play_with_fewer_voices(9, 1.0, 0..3) == play(1.0, 0..3);
    assert!(is_same);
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

/// Turns both sends of the last track down in the mixer.
fn turn_sends_down(session: &mut Session) {
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    let mixer = Control::Key(Key::black(1).unwrap());
    let next_row = Event::Turn(Knob::Select, 1);
    let down = Event::Turn(Knob::Four, i8::MIN);
    let events = [
        Event::Press(mixer),
        Event::Release(mixer),
        next_row,
        next_row,
        down,
        next_row,
        down,
    ];
    for event in events {
        interface.handle(event, session, time);
    }
}

/// The song sends its pads to both effects. Without the memory it has to sound as if it sent
/// nothing.
#[test]
fn the_song_plays_on_without_the_memory_of_its_effects() {
    let track = TrackIndex::new(3).unwrap();
    let play = |has_sends: bool, has_memory: bool| {
        let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
        let mut session = Box::new(Session::new());
        session.set_breaks(sound.breaks());
        fill_with_demo(&mut session).unwrap();
        if !has_sends {
            turn_sends_down(&mut session);
            let strip = session.mixer().strip(track);
            assert_eq!(
                [Send::Delay, Send::Reverb].map(|send| strip.send(send)),
                [0; 2]
            );
        }
        if !has_memory {
            assert!(sound.take_lines().is_some());
        }
        let launch = Launch::Start(ClipIndex::new(0).unwrap());
        session.command(Command::Launch(track, launch));
        session.command(Command::Start);
        let mut frames = vec![[0; 2]; SECOND];
        sound.render(&mut session, &mut frames);
        frames
    };
    let dry = play(false, true);
    assert!(peak(&dry) > 1 << 16);
    assert!(
        play(true, true) != dry,
        "the song sends nothing to the effects"
    );
    assert!(
        play(true, false) == dry,
        "the sends are heard without their effects"
    );
}
