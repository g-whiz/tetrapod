//! Tests of the sounds of the demo project through the public interface.

#![expect(
    clippy::unwrap_used,
    reason = "a failed step should stop the test at its line"
)]

use vave_demo::{Frame, Memory, Sound};
use vave_dsp::{decoder::Speed, three_bit::Decoder};
use vave_engine::Recording;
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Command, Edit, Launch, Note, NoteLength, NoteNumber, Pitch,
    TrackIndex,
};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, ProjectMemory, Send, Session, Time,
    fill_with_demo,
};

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
fn a_note_without_a_hit_in_the_kit_is_silent() {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut session = Box::new(Session::new());
    let clip = ClipId::new(TrackIndex::new(0).unwrap(), ClipIndex::new(0).unwrap());
    for (step, number) in [(0, 8), (1, 16), (2, 127)] {
        let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
        let length = NoteLength::new(240).unwrap();
        let note = Note::new(ClipStep::new(step).unwrap(), length, pitch);
        session.edit(&Edit::Note(clip, note)).unwrap();
    }
    session.command(Command::Launch(clip.track(), Launch::Start(clip.clip())));
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; SECOND];
    sound.render(&mut session, &mut frames);
    assert_eq!(peak(&frames), 0);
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
fn each_project_has_its_own_chops() {
    let data = include_bytes!("../../../../assets/breaks/breaks.bin");
    let sound = Sound::with_breaks(Box::leak(Box::new(Memory::new())), data).unwrap();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let mut projects = Box::new(ProjectMemory::new());
    let set_up = sound.set_up(&mut session, &mut interface, &mut projects);
    assert_eq!(set_up, Ok(()));
    let first = session.chops().clone();

    let key = Control::Key(Key::white(4).unwrap());
    let [home, edit, sel] = [Button::Home, Button::Edit, Button::Sel].map(Control::Button);
    let mut send = |events: &[Event]| {
        for event in events {
            interface.handle(*event, &mut session, Time::from_millis(0));
            projects.serve(&mut interface, &mut session);
        }
        session.chops().clone()
    };
    let tap = |control| [Event::Press(control), Event::Release(control)];
    send(&[Event::Turn(Knob::Select, 1)]);
    send(&tap(edit));
    send(&[Event::Press(key)]);
    send(&tap(edit));
    let changed = send(&[Event::Release(key), Event::Turn(Knob::One, 3)]);
    assert_ne!(changed, first);
    let mut open = |place: i8| {
        send(&[tap(home), tap(home), tap(home)].concat());
        send(&[Event::Turn(Knob::Select, place)]);
        send(&tap(sel));
        send(&tap(sel))
    };
    assert_eq!(
        open(1),
        first,
        "an empty project has the chops of the breaks"
    );
    assert_eq!(open(-1), changed, "the first project is as it was saved");
}

/// Plays keys of a track for a sixteenth of a second each after `change`, which starts on the
/// first screen of the track. `gap` is the number of frames between two keys.
fn play_keys(
    on: i8,
    keys: &[u8],
    gap: usize,
    change: impl FnOnce(&mut dyn FnMut(Event)),
) -> Vec<Frame> {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    let mut send = |event| interface.handle(event, &mut session, time);
    send(Event::Turn(Knob::Select, on));
    tap(&mut send, Button::Edit);
    change(&mut send);
    let mut frames = Vec::new();
    for key in keys {
        let key = Control::Key(Key::white(*key).unwrap());
        interface.handle(Event::Press(key), &mut session, time);
        let mut part = vec![[0; 2]; SECOND / 16];
        sound.render(&mut session, &mut part);
        frames.extend(part);
        interface.handle(Event::Release(key), &mut session, time);
        let mut rest = vec![[0; 2]; gap];
        sound.render(&mut session, &mut rest);
        frames.extend(rest);
    }
    assert!(!sound.take_refusal());
    frames
}

fn tap(send: &mut dyn FnMut(Event), button: Button) {
    send(Event::Press(Control::Button(button)));
    send(Event::Release(Control::Button(button)));
}

const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];

#[test]
fn every_value_on_the_pages_of_a_synthesizer_is_heard() {
    let play = |gap: usize, turns: &[(u8, Knob, i8)]| {
        play_keys(2, &[0, 4], gap, |send| {
            tap(send, Button::Edit);
            for page in 0..7 {
                for (_, knob, detents) in turns.iter().filter(|turn| turn.0 == page) {
                    send(Event::Turn(*knob, *detents));
                }
                tap(send, Button::OctaveUp);
            }
        })
    };
    let all = [
        (0, Knob::One, 1),
        (5, Knob::One, 3),
        (5, Knob::Two, 1),
        (6, Knob::One, 90),
    ];
    let with_all = play(SECOND / 32, &all);
    for (page, knob) in (0..7).flat_map(|page| KNOBS.map(|knob| (page, knob))) {
        let is_free = matches!((page, knob), (1 | 3 | 4, Knob::Four) | (4, Knob::Three));
        let (detents, is_restart) = match (page, knob) {
            (0, Knob::One | Knob::Three) | (5, Knob::One | Knob::Two) => (-1, false),
            (6, Knob::Four) => (1, true),
            _ => (1, false),
        };
        let turn = (page, knob, detents);
        let is_same = if is_restart {
            play(0, &[turn]) == play(0, &[])
        } else {
            play(SECOND / 32, &[&all[..], &[turn]].concat()) == with_all
        };
        assert_eq!(is_same, is_free, "page {page}, {knob:?}");
    }
}

/// Every value on the pages of a hit, by its knob, that the simple drums of the demo have no
/// part for.
const MISSING: [(u8, u8, Knob); 18] = [
    (0, 1, Knob::Three),
    (0, 2, Knob::Three),
    (0, 3, Knob::Three),
    (1, 1, Knob::Three),
    (1, 2, Knob::Three),
    (1, 2, Knob::Four),
    (2, 1, Knob::One),
    (2, 1, Knob::Two),
    (2, 1, Knob::Four),
    (2, 2, Knob::Three),
    (3, 1, Knob::One),
    (3, 1, Knob::Four),
    (5, 1, Knob::One),
    (5, 1, Knob::Four),
    (5, 2, Knob::Two),
    (5, 2, Knob::Four),
    (7, 1, Knob::One),
    (7, 1, Knob::Four),
];

#[test]
fn the_values_of_a_hit_are_heard_as_far_as_the_demo_has_them() {
    let play = |hit: u8, page: u8, knob: Knob, detents: i8| {
        play_keys(0, &[hit], SECOND / 16, |send| {
            send(Event::Turn(Knob::Select, hit.cast_signed()));
            tap(send, Button::Edit);
            for _ in 1..page {
                tap(send, Button::OctaveUp);
            }
            send(Event::Turn(knob, detents));
        })
    };
    let count = |hit: u8| match hit {
        0 | 1 => 4,
        3 => 2,
        _ => 3,
    };
    for hit in [0, 1, 2, 3, 5, 7] {
        for (page, knob) in (1..=count(hit)).flat_map(|page| KNOBS.map(|knob| (page, knob))) {
            let is_free = match (hit, page, knob) {
                (0, 2, Knob::Four) | (1, 3, Knob::Three) | (2 | 5 | 7, 2, Knob::One) => true,
                (_, page, Knob::One | Knob::Three) => page == count(hit),
                _ => false,
            };
            let is_same = play(hit, page, knob, -9) == play(hit, page, knob, 0);
            let is_missing = MISSING.contains(&(hit, page, knob));
            assert_eq!(
                is_same,
                is_free || is_missing,
                "hit {hit}, page {page}, {knob:?}"
            );
        }
    }
}

#[test]
fn a_choke_group_ends_its_other_hits() {
    let play = |detents: i8| {
        play_keys(0, &[4, 0], 0, |send| {
            send(Event::Turn(Knob::Three, detents));
        })
    };
    let [apart, together] = [0, 1].map(play);
    assert_eq!(apart[..SECOND / 16], together[..SECOND / 16]);
    assert_ne!(apart, together, "the kick ends the open hi-hat");
}

#[test]
fn the_preview_of_a_chop_falls_silent_without_a_key() {
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    let mut interface = Interface::new();
    let last = Control::Key(Key::white(15).unwrap());
    let place = Control::Key(Key::white(6).unwrap());
    let [edit, seq] = [Button::Edit, Button::Seq].map(Control::Button);
    let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
    for (control, is_down) in [
        (place, true),
        (edit, true),
        (edit, false),
        (place, false),
        (last, true),
        (last, false),
        (seq, true),
        (seq, false),
        (last, true),
        (edit, true),
        (edit, false),
        (last, false),
    ] {
        send(if is_down {
            Event::Press(control)
        } else {
            Event::Release(control)
        });
    }
    let mut frames = vec![[0; 2]; SECOND];
    sound.render(&mut session, &mut frames);
    let now = Time::from_millis(1_000);
    interface.handle(Event::Turn(Knob::One, -9), &mut session, now);
    let mut frames = vec![[0; 2]; 6 * SECOND];
    sound.render(&mut session, &mut frames);
    assert!(peak(&frames[..SECOND / 2]) > 1 << 16);
    assert_eq!(peak(&frames[5 * SECOND..]), 0);
}
