//! Tests of the sounds of the demo project through the public interface.

#![expect(
    clippy::unwrap_used,
    reason = "a failed step should stop the test at its line"
)]

use vave_demo::{Frame, Memory, Sound};
use vave_dsp::{decoder::Speed, three_bit::Decoder};
use vave_engine::Recording;
use vave_seq::{ClipId, ClipIndex, Command, Launch, TrackIndex};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, ProjectMemory, Session, Time, fill_with_demo,
};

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
        send(Event::Turn(Knob::One, i8::try_from(start).unwrap()));
        send(Event::Press(key));
        let mut frames = vec![[0; 2]; SECOND / 8];
        sound.render(&mut session, &mut frames);
        frames
    };
    assert_eq!(play(0), play(0));
    assert_ne!(play(0), play(3));
}

#[test]
fn the_breaks_of_the_firmware_fill_the_chops_and_follow_the_tempo() {
    let data = include_bytes!("../../../../assets/breaks/breaks.bin");
    let mut sound = Sound::with_breaks(Box::leak(Box::new(Memory::new())), data).unwrap();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let chop = |number| session.chops().get(number).unwrap();
    let places = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 14, 15].map(|number| {
        let chop = chop(number);
        (chop.recording(), chop.start(), chop.end())
    });
    let bar = 113_625 / 3;
    assert_eq!(
        places[..3],
        [(0, 0, bar), (0, bar, 2 * bar), (0, 2 * bar, 3 * bar)]
    );
    let recordings = places[3..11].iter().map(|(recording, ..)| *recording);
    assert!(recordings.eq([1, 2, 3, 3, 4, 5, 5, 6]));
    let quarter = 113_625 / 12;
    assert_eq!(places[11], (0, 0, quarter));
    assert_eq!(places[12], (0, 3 * quarter, 4 * quarter));
    assert_eq!(places[13], (0, 0, 2 * quarter));

    let launch = Launch::Start(ClipIndex::new(0).unwrap());
    session.command(Command::Launch(TrackIndex::new(1).unwrap(), launch));
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; 6 * SECOND];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    let gap = frames[SECOND / 10..].chunks(SECOND / 5).map(peak).min();
    assert!(
        gap.unwrap() > 1 << 14,
        "a bar ends before its next one: {gap:?}"
    );
}

#[test]
fn an_empty_project_has_the_breaks_of_the_firmware_too() {
    let data = include_bytes!("../../../../assets/breaks/breaks.bin");
    let sound = Sound::with_breaks(Box::leak(Box::new(Memory::new())), data).unwrap();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let chops = session.chops().clone();
    let mut interface = Interface::new();
    let mut projects = Box::new(ProjectMemory::new());
    projects.offer(&mut interface, &mut session);
    let time = Time::from_millis(0);
    let [home, sel] = [Button::Home, Button::Sel].map(Control::Button);
    for event in [
        Event::Press(home),
        Event::Release(home),
        Event::Turn(Knob::Select, 1),
        Event::Press(sel),
        Event::Release(sel),
    ] {
        interface.handle(event, &mut session, time);
    }
    projects.serve(&mut interface, &mut session);
    let clip = ClipId::new(TrackIndex::new(0).unwrap(), ClipIndex::new(0).unwrap());
    assert_eq!(session.song().clip(clip).notes().count(), 0);
    assert_eq!(*session.chops(), chops);
}
