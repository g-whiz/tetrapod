//! Tests of the sounds of the demo project through the public interface.

#![expect(
    clippy::unwrap_used,
    reason = "a failed step should stop the test at its line"
)]

#[cfg(test)]
mod chops;
#[cfg(test)]
mod chords;
#[cfg(test)]
mod divisions;
#[cfg(test)]
mod effects;
#[cfg(test)]
mod hits;
#[cfg(test)]
mod macros;
#[cfg(test)]
mod moved_hits;
#[cfg(test)]
mod spectra;
#[cfg(test)]
mod stored;

use vave_demo::{
    Breaks, ComputedBreaks, Frame, Job, Keeper, KeeperMemory, Memory, RamFlash, Sound,
    SpectrumMemory,
};
use vave_dsp::{decoder::Speed, three_bit::Decoder};
use vave_engine::{Cores, OneCore, Recording, chops::ChopSpeed};
use vave_mod::{
    Connection, Modulator, ModulatorCurve, ModulatorKind, ModulatorPosition, Patch, Place,
    SlotIndex, Source,
};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Command, Edit, Launch, Note, NoteLength, NoteNumber, Pitch,
    RecordStatus, TrackIndex,
};
use vave_ui::{
    Assignment, Button, Control, Event, Interface, Key, Knob, Session, Time, fill_with_demo,
};

const SECOND: usize = 344 * 128;

fn sound() -> Sound {
    let breaks = Box::leak(Box::new(ComputedBreaks::new()));
    let mut sound = Sound::new(Box::leak(Box::new(Memory::new())), Breaks::Computed(breaks));
    sound.show_spectrum(Box::leak(Box::new(SpectrumMemory::new())));
    sound
}

fn play(volume: f32, tracks: impl IntoIterator<Item = u8>) -> Vec<Frame> {
    play_with_fewer_voices(0, volume, tracks)
}

fn play_with_fewer_voices(
    dropped: usize,
    volume: f32,
    tracks: impl IntoIterator<Item = u8>,
) -> Vec<Frame> {
    let mut sound = sound();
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

/// Holds two chops of different choke groups, takes voices away, and lets the pads play after the
/// chops are over. Returns the sound of the chops and that of the pads.
fn play_chops_then_pads(dropped: usize) -> [Vec<Frame>; 2] {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    let mut send = |event| interface.handle(event, &mut session, time);
    let keys = [0, 1].map(|key| Control::Key(Key::white(key).unwrap()));
    send(Event::Turn(Knob::Select, 1));
    tap(&mut send, Button::Edit);
    send(Event::Press(keys[1]));
    send(Event::Release(keys[1]));
    for _ in 0..3 {
        tap(&mut send, Button::OctaveUp);
    }
    send(Event::Turn(Knob::Three, -1));
    for _ in 0..3 {
        tap(&mut send, Button::OctaveDown);
    }
    let groups = [0, 1].map(|number| {
        let chop = session.chops().get(number).unwrap();
        chop.settings().choke_group().is_some()
    });
    assert_eq!(groups, [true, false]);
    let mut start = vec![[0; 2]; SECOND / 8];
    sound.render(&mut session, &mut start);
    for key in keys {
        interface.handle(Event::Press(key), &mut session, time);
        sound.render(&mut session, &mut start[..SECOND / 32]);
    }
    for _ in 0..dropped {
        sound.drop_voice();
    }
    let mut chops = vec![[0; 2]; SECOND / 8];
    sound.render(&mut session, &mut chops);
    for key in keys {
        interface.handle(Event::Release(key), &mut session, time);
    }
    sound.render(&mut session, &mut vec![[0; 2]; 12 * SECOND]);
    let launch = Launch::Start(ClipIndex::new(0).unwrap());
    session.command(Command::Launch(TrackIndex::new(3).unwrap(), launch));
    session.command(Command::Start);
    let mut pads = vec![[0; 2]; 2 * SECOND];
    sound.render(&mut session, &mut pads);
    [chops, pads]
}

#[test]
fn a_second_chop_ends_before_the_pads_lose_a_voice() {
    let [none, one, four] = [0, 1, 4].map(play_chops_then_pads);
    assert!(one[0] != none[0], "the second chop goes on");
    assert!(one[0] == four[0], "one chop stays");
    assert!(peak(&none[1]) > 1 << 16);
    assert!(one[1] == none[1], "the pads keep their voices");
    assert!(four[1] != none[1], "the pads lose voices after that");
}

#[test]
fn a_note_without_a_hit_in_the_kit_is_silent() {
    let mut sound = sound();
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
    let mut sound = sound();
    let mut frames = [[7; 2]; 130];
    sound.render(&mut Session::new(), &mut frames);
    assert_eq!(frames[127..], [[0; 2], [7; 2], [7; 2]]);
}

#[test]
fn the_computed_breaks_are_two_bars_that_differ_and_start_with_a_hit() {
    let sound = sound();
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
        let mut sound = sound();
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
    let (mut flash, mut memory) = (Box::new(RamFlash::new()), Box::new(KeeperMemory::new()));
    let mut projects = Keeper::new(&mut *flash, &mut memory);
    let set_up = sound.set_up(&mut session, &mut interface, &mut projects);
    assert_eq!(set_up, Ok(()));
    let first = session.chops().clone();

    let key = Control::Key(Key::white(4).unwrap());
    let [home, edit, sel] = [Button::Home, Button::Edit, Button::Sel].map(Control::Button);
    let mut send = |events: &[Event]| {
        for event in events {
            interface.handle(*event, &mut session, Time::from_millis(0));
            projects.serve(&mut interface, &mut session, |_, _| ());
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
    let mut at_the_tempo = first.clone();
    for (number, chop) in (0..16).map(|number| (number, first.get(number).unwrap())) {
        let settings = chop.settings().with_speed(ChopSpeed::Tempo);
        let chop = chop.with_settings(settings);
        at_the_tempo.set(number, Some(chop)).unwrap();
    }
    assert_eq!(
        open(1),
        at_the_tempo,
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
    let mut sound = sound();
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
        (5, Knob::One, 1),
        (5, Knob::Two, 1),
        (6, Knob::One, 90),
    ];
    let with_all = play(SECOND / 32, &all);
    for (page, knob) in (0..7).flat_map(|page| KNOBS.map(|knob| (page, knob))) {
        let is_free = matches!((page, knob), (1 | 4, Knob::Four) | (4, Knob::Three));
        let (detents, is_restart) = match (page, knob) {
            (0, Knob::One | Knob::Two | Knob::Three) | (5, Knob::One | Knob::Two) => (-1, false),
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

/// The ratio of the two tones of a snare is heard only with both of them, so its case turns the
/// balance first.
#[test]
fn every_value_on_the_pages_of_a_hit_is_heard() {
    let play = |hit: u8, page: u8, knob: Knob, detents: i8| {
        play_keys(0, &[hit], SECOND / 16, |send| {
            send(Event::Turn(Knob::Select, hit.cast_signed()));
            tap(send, Button::Edit);
            for shown in 1..=page {
                if (hit, shown) == (1, 2) && knob == Knob::Three {
                    send(Event::Turn(Knob::Four, 40));
                }
                if shown < page {
                    tap(send, Button::OctaveUp);
                }
            }
            send(Event::Turn(knob, detents));
        })
    };
    let count = |hit: u8| match hit {
        0 | 1 => 4,
        3 => 2,
        _ => 3,
    };
    let mut wrong = Vec::new();
    for hit in [0, 1, 2, 3, 5, 7] {
        for (page, knob) in (1..=count(hit)).flat_map(|page| KNOBS.map(|knob| (page, knob))) {
            let is_free = match (hit, page, knob) {
                (0, 2, Knob::Four) | (1, 3, Knob::Three) | (2 | 5 | 7, 2, Knob::One) => true,
                (_, page, Knob::One | Knob::Three) => page == count(hit),
                _ => false,
            };
            let unchanged = play(hit, page, knob, 0);
            let is_same = [-9, 9].map(|detents| play(hit, page, knob, detents) == unchanged);
            if (is_same == [true; 2]) != is_free {
                wrong.push((hit, page, knob));
            }
        }
    }
    assert_eq!(wrong, []);
}

#[test]
fn a_choke_group_ends_its_other_hits() {
    let play = |detents: i8| {
        play_keys(0, &[5, 4], 0, |send| {
            send(Event::Turn(Knob::Select, 5));
            send(Event::Turn(Knob::Three, detents));
        })
    };
    let [apart, together] = [0, 1].map(play);
    assert_eq!(apart[..SECOND / 16], together[..SECOND / 16]);
    assert_ne!(apart, together, "the open hi-hat ends the cymbal");
}

#[test]
fn the_preview_of_a_chop_falls_silent_without_a_key() {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    let mut interface = Interface::new();
    let last = Control::Key(Key::white(15).unwrap());
    let place = Control::Key(Key::white(6).unwrap());
    let [edit, home] = [Button::Edit, Button::Home].map(Control::Button);
    let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
    for (control, is_down) in [
        (place, true),
        (edit, true),
        (edit, false),
        (place, false),
        (last, true),
        (last, false),
        (home, true),
        (home, false),
        (edit, true),
        (edit, false),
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

/// Runs the second job ahead of the first one, or loses it from a call on.
struct Swapped {
    calls_before_loss: usize,
    calls: usize,
}

impl Swapped {
    fn new(calls_before_loss: usize) -> Self {
        Self {
            calls_before_loss,
            calls: 0,
        }
    }
}

impl Cores<Job<'_>> for Swapped {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_>) -> bool {
        let is_lost = self.calls >= self.calls_before_loss;
        self.calls += 1;
        if !is_lost {
            there.run();
        }
        here();
        !is_lost
    }
}

/// Loses the second processor after its work, before it reports the end.
struct Unreported(Swapped);

impl Cores<Job<'_>> for Unreported {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_>) -> bool {
        if !self.0.join(here, there) {
            there.run();
            return false;
        }
        true
    }
}

/// Plays tracks of the demo song, and returns its frames and whether the second processor was
/// lost.
fn play_on(
    cores: &mut impl for<'a> Cores<Job<'a>>,
    tracks: impl IntoIterator<Item = u8>,
    seconds: usize,
) -> (Vec<Frame>, bool) {
    play_changed_on(cores, tracks, seconds, |_| {})
}

/// Does what [`play_on`] does after `change`, which starts on the first screen.
fn play_changed_on(
    cores: &mut impl for<'a> Cores<Job<'a>>,
    tracks: impl IntoIterator<Item = u8>,
    seconds: usize,
    change: impl FnOnce(&mut dyn FnMut(Event)),
) -> (Vec<Frame>, bool) {
    let mut session = Box::new(Session::new());
    let memory = Box::leak(Box::new(Memory::new()));
    let breaks = Breaks::Computed(Box::leak(Box::new(ComputedBreaks::new())));
    let (mut sound, filled) = Sound::with_demo(memory, breaks, &mut session);
    filled.unwrap();
    let mut interface = Interface::new();
    change(&mut |event| interface.handle(event, &mut session, Time::from_millis(0)));
    for track in tracks {
        let launch = Launch::Start(ClipIndex::new(0).unwrap());
        session.command(Command::Launch(TrackIndex::new(track).unwrap(), launch));
    }
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; seconds * SECOND];
    sound.render_on(cores, &mut session, &mut frames);
    assert!(!sound.take_refusal());
    let is_alone = sound.is_alone();
    for track in TrackIndex::all() {
        let runs = !is_alone || track.number() < 2;
        for slot in SlotIndex::all() {
            let position = session.modulator_position(track, slot);
            assert_eq!(position.is_some(), runs, "{track:?} {slot:?}");
        }
    }
    (frames, is_alone)
}

#[test]
fn the_order_of_the_two_jobs_does_not_change_a_bit() {
    let (one, _) = play_on(&mut OneCore, 0..4, 2);
    let (two, is_alone) = play_on(&mut Swapped::new(usize::MAX), 0..4, 2);
    assert!(!is_alone);
    assert!(one == two, "the output depends on the order");
}

#[test]
fn a_lost_processor_leaves_the_drums_and_the_sampler() {
    let calls_before_loss = 344;
    let (whole, _) = play_on(&mut OneCore, 0..4, 2);
    let mut cores = Swapped::new(calls_before_loss);
    let (frames, is_alone) = play_on(&mut cores, 0..4, 2);
    assert!(is_alone);
    assert_eq!(cores.calls, calls_before_loss + 1, "nobody asks it again");
    let before = calls_before_loss * 128;
    assert_eq!(whole[..before], frames[..before]);
    let rest = &frames[before..];
    assert!(peak(rest) > 1 << 16, "the first processor plays on");
    assert!(whole[before..] != *rest, "the synthesizers are silent");
}

/// Opens the first screen of a track, with the controls of the device.
fn open_track(interface: &mut Interface, session: &mut Session, track: i8) {
    let edit = Control::Button(Button::Edit);
    for event in [
        Event::Turn(Knob::Select, track),
        Event::Press(edit),
        Event::Release(edit),
    ] {
        interface.handle(event, session, Time::from_millis(0));
    }
}

/// Returns how bright each sixteenth of a second of a held bass note is, after LFO was held and
/// the knob of the cutoff turned by some detents.
fn brightness_of_bass(detents: &[i8]) -> (Vec<f32>, Vec<Frame>) {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    open_track(&mut interface, &mut session, 2);
    let lfo = Control::Button(Button::Lfo);
    let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
    send(Event::Press(lfo));
    for detents in detents {
        send(Event::Turn(Knob::Three, *detents));
    }
    send(Event::Release(lfo));
    let mut start = vec![[0; 2]; 1_024];
    sound.render(&mut session, &mut start);
    let key = Control::Key(Key::white(0).unwrap());
    interface.handle(Event::Press(key), &mut session, Time::from_millis(0));
    let mut frames = vec![[0; 2]; 2 * SECOND];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    let brightness = frames.chunks(SECOND / 16).map(|frames| {
        let square = |number: f32| number * number;
        #[expect(clippy::cast_precision_loss, reason = "the samples have 24 bits")]
        let samples = frames.iter().map(|[left, _]| *left as f32);
        let whole: f32 = samples.clone().map(square).sum();
        let steps = samples.clone().skip(1).zip(samples);
        steps.map(|(new, old)| square(new - old)).sum::<f32>() / whole
    });
    (brightness.collect(), frames)
}

/// The LFO starts with the note, so it is highest after a quarter of each second.
#[test]
fn an_lfo_on_the_cutoff_makes_the_bass_brighter_and_darker_once_a_second() {
    let (still, unmoved) = brightness_of_bass(&[]);
    let (moved, _) = brightness_of_bass(&[25]);
    let [bright, dark, bright_again, dark_again] = [4, 12, 20, 28].map(|part| moved[part]);
    assert!(bright > 3.0 * dark, "{bright} is not far above {dark}");
    assert!(bright_again > 3.0 * dark_again);
    let ratio = still[4] / still[12];
    assert!((0.8..1.25).contains(&ratio), "the bass changes by {ratio}");
    let (_, taken_back) = brightness_of_bass(&[25, -25]);
    assert!(unmoved == taken_back, "an amount of 0 leaves a movement");
}

#[test]
fn the_screens_draw_the_random_values_that_each_track_plays() {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let [lfo, edit] = [Button::Lfo, Button::Edit].map(Control::Button);
    let slot = SlotIndex::new(0).unwrap();
    let mut all = Vec::new();
    for track in 0..4 {
        let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
        send(Event::Turn(Knob::Select, i8::from(track > 0)));
        for event in [
            Event::Press(lfo),
            Event::Press(edit),
            Event::Release(edit),
            Event::Release(lfo),
            Event::Turn(Knob::Algorithm, 3),
        ] {
            send(event);
        }
        tap(&mut send, Button::Home);
        tap(&mut send, Button::Home);
    }
    sound.render(&mut session, &mut vec![[0; 2]; 1_024]);
    for (track, patch) in TrackIndex::all().zip(sound.patches()) {
        let settings = session.modulation().track(track).get(slot);
        let kind = ModulatorKind::Random;
        assert_eq!(settings.kind(), kind);
        let values = settings.values();
        let mut played = ModulatorCurve::new(kind, values, settings.steps(), slot, patch.seed());
        let mut drawn = session.modulator_curve(track, slot);
        let outputs = |curve: &mut ModulatorCurve| {
            [0, 1, 2, 3].map(|cycle| curve.output(ModulatorPosition::new(kind, 1, cycle, 0.5)))
        };
        let drawn = outputs(&mut drawn);
        assert_eq!(drawn, outputs(&mut played), "{track:?}");
        assert!(!all.contains(&drawn), "two tracks play the same");
        all.push(drawn);
    }
}

/// Turns the first modulator of a track into a random one that jumps several times in a second,
/// and opens its second page.
fn open_random(send: &mut dyn FnMut(Event), track: i8) {
    let [lfo, edit] = [Button::Lfo, Button::Edit].map(Control::Button);
    send(Event::Turn(Knob::Select, track));
    for event in [
        Event::Press(lfo),
        Event::Press(edit),
        Event::Release(edit),
        Event::Release(lfo),
        Event::Turn(Knob::Algorithm, 3),
    ] {
        send(event);
    }
    tap(send, Button::Edit);
    send(Event::Turn(Knob::One, 30));
    tap(send, Button::OctaveUp);
}

/// A take begins with a count-in, after which the values have to be those of its playback. A start
/// lies between two blocks, so a value can come one block earlier or later than before.
#[test]
fn a_random_modulator_repeats_its_values_after_each_start() {
    let slot = SlotIndex::new(0).unwrap();
    let track = TrackIndex::new(2).unwrap();
    for (restart, division) in [(0, 0), (1, 0), (2, 0), (0, 3), (1, 3), (2, 3)] {
        let mut sound = sound();
        let mut session = Box::new(Session::new());
        fill_with_demo(&mut session).unwrap();
        let mut interface = Interface::new();
        let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
        open_random(&mut send, 2);
        send(Event::Turn(Knob::One, restart));
        send(Event::Turn(Knob::Three, division));
        session.command(Command::Launch(
            track,
            Launch::Start(ClipIndex::new(0).unwrap()),
        ));
        let mut runs = Vec::new();
        for (pause, is_take) in [(0, false), (101, true), (257, false)] {
            sound.render(&mut session, &mut vec![[0; 2]; pause * 128]);
            if is_take {
                session.command(Command::Record(track));
            }
            session.command(Command::Start);
            if is_take {
                let mut blocks = 0;
                while blocks == 0
                    || matches!(session.status([]).recording(), RecordStatus::CountIn(..))
                {
                    sound.render(&mut session, &mut [[0; 2]; 128]);
                    blocks += 1;
                }
                assert!(blocks > 100, "a take begins with a count-in");
            }
            let positions = (0..2 * SECOND / 128).map(|_| {
                sound.render(&mut session, &mut [[0; 2]; 128]);
                session.modulator_position(track, slot).unwrap()
            });
            let mut values: Vec<_> = positions
                .map(|position| (position.note(), position.cycle()))
                .collect();
            values.dedup();
            runs.push(values);
            session.command(Command::Stop);
        }
        let shortest = runs.iter().map(Vec::len).min().unwrap();
        assert!(shortest > 3);
        for run in &runs {
            assert!(run.len() - shortest <= 1);
            let values = &run[..shortest];
            assert_eq!(values, &runs[0][..shortest], "{restart} {division}");
        }
    }
}

/// Returns the connection in a patch that an assignment stands for.
fn connection_of(patch: &Patch, assignment: Option<Assignment>) -> Option<Connection> {
    let assignment = assignment?;
    let (place, number) = assignment.target();
    let target = patch.parameter(place, number).unwrap();
    Some(Connection::new(
        assignment.source(),
        target,
        assignment.amount(),
    ))
}

#[test]
fn the_patch_follows_the_kind_the_values_and_the_steps_of_a_modulator() {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let [lfo, edit] = [Button::Lfo, Button::Edit].map(Control::Button);
    let drums = TrackIndex::new(0).unwrap();
    let mut follow = |session: &mut Session, events: &[Event]| {
        for event in events {
            interface.handle(*event, session, Time::from_millis(0));
        }
        sound.render(session, &mut vec![[0; 2]; 1_024]);
        assert!(!sound.take_refusal(), "{events:?}");
        let patch = &sound.patches()[0];
        let modulators = session.modulation().track(drums);
        for slot in SlotIndex::all() {
            let settings = modulators.get(slot);
            let modulator = Modulator::new(settings.kind());
            assert_eq!(patch.slot(slot), Some(modulator), "{events:?}");
            for parameter in settings.kind().descriptor().parameters() {
                let number = parameter.number();
                let index = patch.parameter(Place::Slot(slot), number).unwrap();
                let wanted = settings.values()[usize::from(number)];
                assert_eq!(patch.base(index), wanted, "{events:?}");
            }
            if settings.kind() == ModulatorKind::Steps {
                assert_eq!(patch.steps(slot), settings.steps());
            }
        }
        for (place, wanted) in vave_mod::ConnectionIndex::all().zip(modulators.assignments()) {
            assert_eq!(patch.connection(place), connection_of(patch, *wanted));
        }
    };
    let press = |control| [Event::Press(control), Event::Release(control)];
    let assign =
        |detents| [Knob::Two, Knob::Three, Knob::Four].map(|knob| Event::Turn(knob, detents));
    follow(&mut session, &press(edit));
    for hit in 0..8 {
        follow(&mut session, &press(Control::Key(Key::white(hit).unwrap())));
        follow(&mut session, &[Event::Press(lfo)]);
        follow(&mut session, &assign(4));
        follow(&mut session, &[Event::Turn(Knob::Algorithm, 1)]);
        follow(&mut session, &assign(-6));
        let back = Event::Turn(Knob::Algorithm, -1);
        follow(&mut session, &[back, Event::Release(lfo)]);
    }
    let count = |session: &Session, slot| {
        let assignments = session.modulation().track(drums).assignments();
        let slot = SlotIndex::new(slot).unwrap();
        let assignments = assignments.iter().flatten();
        assignments
            .filter(|other| other.source() == Source::Slot(slot))
            .count()
    };
    assert_eq!([count(&session, 0), count(&session, 1)], [16, 16]);
    follow(&mut session, &[Event::Press(lfo)]);
    follow(&mut session, &press(edit));
    let kind = |detents| Event::Turn(Knob::Algorithm, detents);
    let select = |detents| Event::Turn(Knob::Select, detents);
    follow(&mut session, &[Event::Release(lfo), kind(1)]);
    follow(&mut session, &[kind(-1), select(1), kind(1)]);
    follow(&mut session, &[kind(-1), select(-1), kind(1)]);
    follow(&mut session, &press(edit));
    for detents in [0, 1, 1] {
        let knobs = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
        let turns = knobs.map(|knob| Event::Turn(knob, -3));
        follow(&mut session, &[kind(detents)]);
        follow(&mut session, &turns);
    }
    follow(&mut session, &[kind(-3)]);
}

#[test]
fn the_patches_accept_every_connection_that_the_screens_offer() {
    let mut count = 0;
    for track in [0, 2] {
        for hit in 0..8 {
            let mut sound = sound();
            let mut session = Box::new(Session::new());
            let mut interface = Interface::new();
            open_track(&mut interface, &mut session, track);
            let [edit, lfo, next] =
                [Button::Edit, Button::Lfo, Button::OctaveUp].map(Control::Button);
            let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
            send(Event::Turn(Knob::Select, hit));
            for control in [edit, next, next, next, next, next, next] {
                send(Event::Press(control));
                send(Event::Release(control));
                send(Event::Press(lfo));
                for (knob, detents) in [
                    (Knob::One, 3),
                    (Knob::Two, -5),
                    (Knob::Three, 7),
                    (Knob::Four, -9),
                ] {
                    send(Event::Turn(knob, detents));
                }
                send(Event::Release(lfo));
            }
            let mut frames = vec![[0; 2]; 128 * 8];
            sound.render(&mut session, &mut frames);
            assert!(!sound.take_refusal());
            let index = TrackIndex::new(track.unsigned_abs()).unwrap();
            let wanted = session.modulation().track(index).assignments();
            let patch = &sound.patches()[usize::from(track.unsigned_abs())];
            for (place, wanted) in vave_mod::ConnectionIndex::all().zip(wanted) {
                assert_eq!(patch.connection(place), connection_of(patch, *wanted));
                count += usize::from(wanted.is_some());
            }
        }
    }
    assert!(count > 100, "only {count} connections");
}

#[test]
fn a_lost_processor_leaves_only_the_repeats_of_the_synthesizers() {
    let (frames, is_alone) = play_on(&mut Swapped::new(344), 2..4, 12);
    assert!(is_alone);
    assert!(peak(&frames[..SECOND]) > 1 << 14);
    assert_eq!(peak(&frames[11 * SECOND..]), 0);
}

#[test]
fn a_lost_processor_takes_the_reverb_and_nothing_else_from_the_drums_and_the_sampler() {
    const LOSS: usize = 344;
    let throw = |send: &mut dyn FnMut(Event)| {
        press(send, Key::black(1).unwrap());
        for track in 0..2 {
            send(Event::Press(Control::Key(mixer_key(track, 3))));
        }
    };
    let (whole, _) = play_changed_on(&mut OneCore, 0..2, 6, throw);
    let (lost, is_alone) = play_changed_on(&mut Swapped::new(LOSS), 0..2, 6, throw);
    let (without, _) = play_changed_on(&mut Swapped::new(0), 0..2, 6, throw);
    assert!(is_alone);
    let before = LOSS * 128;
    assert!(
        first_difference(&lost[..before], &whole[..before]).is_none(),
        "the loss changes what came before"
    );
    assert!(
        difference(&lost[..before], &without[..before]) > 1 << 12,
        "the reverb was never heard"
    );
    let settled = before + SECOND;
    assert!(peak(&lost[settled..]) > 1 << 16);
    let rest = difference(&lost[settled..], &without[settled..]);
    assert!(rest <= 8, "the outputs differ by {rest}");
    let mut unreported = Unreported(Swapped::new(LOSS));
    let (written, _) = play_changed_on(&mut unreported, 0..2, 6, throw);
    assert!(
        first_difference(&written, &lost).is_none(),
        "echoes of a lost processor are heard"
    );
}

fn difference(one: &[Frame], other: &[Frame]) -> u32 {
    let pairs = one.iter().flatten().zip(other.iter().flatten());
    pairs
        .map(|(one, other)| one.abs_diff(*other))
        .max()
        .unwrap_or(0)
}

/// Plays one track of the demo song for a second and a half after `change`, which starts on the
/// mixer.
fn play_mixed(track: u8, change: impl FnOnce(&mut dyn FnMut(Event))) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut interface = Interface::new();
    let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
    press(&mut send, Key::black(1).unwrap());
    change(&mut send);
    let launch = Launch::Start(ClipIndex::new(0).unwrap());
    session.command(Command::Launch(TrackIndex::new(track).unwrap(), launch));
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; SECOND * 3 / 2];
    sound.render(&mut session, &mut frames);
    frames
}

fn press(send: &mut dyn FnMut(Event), key: Key) {
    send(Event::Press(Control::Key(key)));
    send(Event::Release(Control::Key(key)));
}

fn mixer_key(track: u8, number: u8) -> Key {
    Key::white(4 * track + number).unwrap()
}

fn first_difference(one: &[Frame], two: &[Frame]) -> Option<usize> {
    one.iter().zip(two).position(|(one, two)| one != two)
}

#[test]
fn a_mute_silences_its_track_and_a_solo_the_others() {
    for track in 0..4 {
        let plain = play_mixed(track, |_| {});
        for changed in 0..4 {
            let muted = play_mixed(track, |send| press(send, mixer_key(changed, 0)));
            let solo = play_mixed(track, |send| press(send, mixer_key(changed, 1)));
            let (silent, heard) = if changed == track {
                (muted, solo)
            } else {
                (solo, muted)
            };
            assert_eq!(peak(&silent[SECOND / 2..]), 0, "{track}, {changed}");
            assert!(heard == plain, "{track}, {changed}");
        }
    }
}

#[test]
fn throws_and_sends_reach_the_delay_and_the_reverb_of_their_track() {
    for track in 0..4 {
        let plain = play_mixed(track, |_| {});
        let throw = |changed: u8, number: u8| {
            let key = Control::Key(mixer_key(changed, number));
            first_difference(&play_mixed(track, |send| send(Event::Press(key))), &plain)
        };
        let send = |changed: u8, row: i8| {
            let frames = play_mixed(track, |send| {
                send(Event::Turn(Knob::Select, row));
                send(Event::Turn(KNOBS[usize::from(changed)], 60));
            });
            first_difference(&frames, &plain)
        };
        for changed in 0..4 {
            let [delay, reverb] = [throw(changed, 2), throw(changed, 3)];
            let [sent_to_delay, sent_to_reverb] = [send(changed, 2), send(changed, 3)];
            if changed == track {
                assert!(delay.unwrap() > reverb.unwrap(), "echoes come later");
                assert!(sent_to_delay.unwrap() > sent_to_reverb.unwrap(), "{track}");
            } else {
                let differences = [delay, reverb, sent_to_delay, sent_to_reverb];
                assert_eq!(differences, [None; 4], "{track}, {changed}");
            }
        }
    }
}

#[test]
fn the_position_moves_its_track_to_the_side_of_the_turn() {
    let side = |detents: i8| {
        let frames = play_mixed(0, |send| {
            send(Event::Turn(Knob::Select, 1));
            send(Event::Turn(Knob::One, detents));
        });
        [0, 1].map(|side| frames.iter().map(|frame| frame[side].abs()).max().unwrap())
    };
    let [left, right] = side(-120);
    assert!(left > 4 * right, "{left}, {right}");
    let [left, right] = side(120);
    assert!(right > 4 * left, "{left}, {right}");
}

/// Turns knobs while LFO is held.
fn assign(send: &mut dyn FnMut(Event), turns: &[(Knob, i8)]) {
    send(Event::Press(Control::Button(Button::Lfo)));
    for (knob, detents) in turns {
        send(Event::Turn(*knob, *detents));
    }
    send(Event::Release(Control::Button(Button::Lfo)));
}

#[test]
fn a_modulator_moves_each_value_of_its_own_channel() {
    for track in 0..4 {
        let plain = play_mixed(track, |_| {});
        for row in 0..4 {
            for changed in 0..4 {
                let moved = play_mixed(track, |send| {
                    send(Event::Turn(Knob::Select, row));
                    assign(send, &[(KNOBS[usize::from(changed)], 50)]);
                });
                assert_eq!(moved != plain, changed == track, "{track} {row} {changed}");
            }
        }
    }
}

/// The LFO starts with a chord of the pads, so it is on the right after a quarter of a second.
#[test]
fn an_lfo_on_the_pan_moves_a_track_from_side_to_side() {
    let frames = play_mixed(3, |send| {
        send(Event::Turn(Knob::Select, 1));
        assign(send, &[(Knob::Four, 100)]);
    });
    let is_left = |frames: &[Frame]| {
        let [left, right] =
            [0, 1].map(|side| frames.iter().map(|frame| frame[side].abs()).max().unwrap());
        assert!(left.max(right) > 2 * left.min(right), "{left}, {right}");
        left > right
    };
    let part = |number: usize| &frames[number * SECOND / 8..(number + 1) * SECOND / 8];
    assert_eq!([2, 6].map(|number| is_left(part(number))), [false, true]);
}

/// The first modulator is an envelope in half of the cases, which follows the last note there.
#[test]
fn a_modulator_moves_each_value_of_an_effect_that_is_no_choice() {
    let mut count = 0;
    for (track, kind) in (1..=6).flat_map(|kind| [(0, kind), (1, kind), (2, kind)]) {
        for is_envelope in [false, true] {
            let mut sound = sound();
            let mut session = Box::new(Session::new());
            session.set_breaks(sound.breaks());
            fill_with_demo(&mut session).unwrap();
            let mut interface = Interface::new();
            open_track(&mut interface, &mut session, track);
            let mut send = |event| interface.handle(event, &mut session, Time::from_millis(0));
            if is_envelope {
                send(Event::Press(Control::Button(Button::Lfo)));
                tap(&mut send, Button::Edit);
                send(Event::Release(Control::Button(Button::Lfo)));
                send(Event::Turn(Knob::Algorithm, 1));
                tap(&mut send, Button::Home);
            }
            tap(&mut send, Button::Fx);
            send(Event::Turn(Knob::Algorithm, kind));
            tap(&mut send, Button::Edit);
            for _ in 0..3 {
                assign(&mut send, &KNOBS.map(|knob| (knob, 20)));
                tap(&mut send, Button::OctaveUp);
            }
            let index = TrackIndex::new(track.unsigned_abs()).unwrap();
            session.command(Command::Launch(
                index,
                Launch::Start(ClipIndex::new(0).unwrap()),
            ));
            session.command(Command::Start);
            let mut frames = vec![[0; 2]; SECOND];
            sound.render(&mut session, &mut frames);
            assert!(!sound.take_refusal(), "{track} {kind}");
            let wanted = session.modulation().track(index).assignments();
            let patch = &sound.patches()[usize::from(track.unsigned_abs())];
            for (place, wanted) in vave_mod::ConnectionIndex::all().zip(wanted) {
                assert_eq!(patch.connection(place), connection_of(patch, *wanted));
                count += usize::from(wanted.is_some());
            }
        }
    }
    assert!(count > 100, "only {count} connections");
}

/// A block takes at most 16 changes of a track, so these need two.
#[test]
fn many_changes_at_once_arrive_like_changes_one_by_one() {
    let turns: Vec<(u8, Knob)> = (0..6)
        .flat_map(|page| KNOBS.map(|knob| (page, knob)))
        .filter(|turn| !matches!(turn, (1 | 4, Knob::Four) | (4, Knob::Three)))
        .collect();
    assert!(turns.len() > 16);
    let play = |blocks_between: usize| {
        let mut sound = sound();
        let mut session = Box::new(Session::new());
        let mut interface = Interface::new();
        let time = Time::from_millis(0);
        let mut handle = |event, session: &mut Session| interface.handle(event, session, time);
        handle(Event::Turn(Knob::Select, 2), &mut session);
        for _ in 0..2 {
            tap(&mut |event| handle(event, &mut session), Button::Edit);
        }
        let mut render = |session: &mut Session, blocks: usize| {
            let mut frames = vec![[0; 2]; blocks * 128];
            sound.render(session, &mut frames);
            frames
        };
        render(&mut session, 1);
        let mut shown = 0;
        for (page, knob) in &turns {
            while shown < *page {
                tap(&mut |event| handle(event, &mut session), Button::OctaveUp);
                shown += 1;
            }
            let detents = if matches!(page, 0 | 5) { -1 } else { 1 };
            handle(Event::Turn(*knob, detents), &mut session);
            render(&mut session, blocks_between);
        }
        render(&mut session, 100 - blocks_between * turns.len());
        let key = Control::Key(Key::white(0).unwrap());
        handle(Event::Press(key), &mut session);
        render(&mut session, 100)
    };
    let one_by_one = play(1);
    assert!(peak(&one_by_one) > 1 << 14);
    assert_eq!(play(0), one_by_one);
}

/// The mode is not the chromatic one while the key turns, because all keys have the same notes in
/// that one.
#[test]
fn the_key_and_the_mode_of_the_project_change_the_notes_of_a_synthesizer_only() {
    let play = |track: i8, turns: &[(Knob, i8)]| {
        play_keys(track, &[0, 1, 2, 3], 0, |send| {
            send(Event::Press(Control::Button(Button::Glo)));
            tap(send, Button::Edit);
            send(Event::Release(Control::Button(Button::Glo)));
            for (knob, detents) in turns {
                send(Event::Turn(*knob, *detents));
            }
            tap(send, Button::Home);
        })
    };
    let minor = (Knob::Three, 2);
    for track in [2, 3] {
        let plain = play(track, &[]);
        let in_minor = play(track, &[minor]);
        assert!(in_minor != plain, "mode on track {track}");
        assert!(
            play(track, &[minor, (Knob::Two, 1)]) != in_minor,
            "key on track {track}"
        );
    }
    for track in [0, 1] {
        let is_same = play(track, &[minor, (Knob::Two, 1)]) == play(track, &[]);
        assert!(is_same, "track {track}");
    }
}

/// Each click is louder than the silence between two of them, and the song has none of its own.
#[test]
fn a_count_in_clicks_on_four_beats_and_follows_the_volume() {
    const BEAT: usize = SECOND / 2;
    let play = |volume: f32| {
        let mut sound = sound();
        sound.set_volume(volume);
        let mut session = Box::new(Session::new());
        sound.render(&mut session, &mut vec![[0; 2]; SECOND]);
        session.command(Command::Record(TrackIndex::new(0).unwrap()));
        session.command(Command::Start);
        let mut frames = vec![[0; 2]; 6 * BEAT];
        sound.render(&mut session, &mut frames);
        frames
    };
    let frames = play(1.0);
    let of_beats: Vec<(bool, bool)> = frames
        .chunks(BEAT)
        .map(|beat| {
            (
                peak(&beat[..BEAT / 4]) > 1 << 19,
                peak(&beat[BEAT / 2..]) > 1 << 12,
            )
        })
        .collect();
    let click = (true, false);
    let silence = (false, false);
    assert_eq!(of_beats, [click, click, click, click, silence, silence]);
    assert_eq!(peak(&play(0.0)), 0);
}
