use core::f32::consts::TAU;

use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SampleFormat,
    chops::{ChopSettings, ChopSpeed},
};
use vave_mod::Norm;
use vave_seq::{Balance, FineOffset, Key, Level, NoteStart, Tuning};

use super::{
    clicks::encode,
    stage::{PLAIN, Press, Stage, chop, down},
};

const SPEEDS: [ChopSpeed; 4] = [
    ChopSpeed::Fixed,
    ChopSpeed::Tempo,
    ChopSpeed::Stretch,
    ChopSpeed::Free,
];
const SAMPLES: u16 = 505 * 80;
const RATE: f32 = 22_050.0;
/// The frequency of the recording at its own speed.
const TONE: f32 = 500.0;
/// How much slower the tempo of the song is than that of the recording.
const PACE: f32 = 0.75;
/// The frame at which the second note starts.
const SECOND: u16 = 9000;

fn tone() -> Vec<u8> {
    let samples: Vec<i32> = (0..SAMPLES)
        .map(|place| {
            #[expect(clippy::cast_possible_truncation, reason = "the product has 16 bits")]
            let sample = (20_000.0 * (TAU * TONE / RATE * f32::from(place)).sin()) as i32;
            sample
        })
        .collect();
    samples.chunks(505).flat_map(encode).collect()
}

fn pitched(note: NoteStart, semitones: i8, cents: i8) -> NoteStart {
    let fine = FineOffset::new(cents).unwrap();
    let pitch = Tuning::EQUAL.pitch(note.number(), fine, Key::C);
    NoteStart::new(note.frame(), note.id(), note.number(), pitch, note.count())
        .with_level(note.level())
        .with_engine_value(Balance::new(semitones).unwrap())
}

/// Plays a chop with two notes, of which the second one is a little quieter.
fn play(
    data: &[u8],
    speed: ChopSpeed,
    pitch: Norm,
    change: fn(NoteStart) -> NoteStart,
) -> Vec<f32> {
    let samples = u32::from(SAMPLES);
    let recording = Recording::new(SampleFormat::ThreeBit, data, RATE, samples, 1).unwrap();
    let speed = ChopSettings::DEFAULT.with_speed(speed);
    let speed = (ChopSettings::SPEED, speed.value(ChopSettings::SPEED));
    let settings = [
        speed,
        (ChopSettings::PITCH, pitch),
        PLAIN[0],
        PLAIN[1],
        PLAIN[2],
    ];
    let mut stage = Stage::new(&[recording], &[chop(0, 0, samples)], &settings);
    stage.quarter_notes_per_frame = PACE * RATE / SAMPLE_RATE * 4.0 / f32::from(SAMPLES);
    stage.change = change;
    let second = Press {
        key: 1,
        note: Some((0, 120)),
        ..down(SECOND.into(), 0)
    };
    stage.press(&[down(0, 0), second]);
    stage.run(130_000);
    let [left, _] = stage.audio;
    left
}

fn is_first(note: NoteStart) -> bool {
    note.level() == Level::FULL
}

/// Returns the frequency of a part of 7000 frames.
fn frequency(audio: &[f32], start: u16) -> f32 {
    let part = &audio[usize::from(start)..][..7000];
    let turns = part
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0);
    f32::from(u16::try_from(turns.count()).unwrap()) * SAMPLE_RATE / 7000.0
}

/// Returns the frames from the second note to the end of the sound.
fn length(audio: &[f32]) -> f32 {
    let last = audio.iter().rposition(|sample| *sample != 0.0).unwrap();
    #[expect(clippy::cast_precision_loss, reason = "a test plays a few seconds")]
    let frames = last as f32;
    frames - f32::from(SECOND)
}

#[track_caller]
fn assert_near(value: f32, expected: f32, share: f32) {
    let error = (value / expected - 1.0).abs();
    assert!(error < share, "{value} is not {expected}");
}

/// The frames of the chop at the pitch and the speed that it has without a note value.
fn plain_length(speed: ChopSpeed) -> f32 {
    let own = f32::from(SAMPLES) / RATE * SAMPLE_RATE;
    if matches!(speed, ChopSpeed::Tempo | ChopSpeed::Stretch) {
        own / PACE
    } else {
        own
    }
}

#[test]
fn two_notes_of_a_chop_have_their_own_pitches_at_every_speed() {
    let data = tone();
    for speed in SPEEDS {
        let audio = play(&data, speed, Norm::HALF, |note| {
            pitched(note, if is_first(note) { -5 } else { 7 }, 0)
        });
        let tone = if speed == ChopSpeed::Tempo {
            TONE * PACE
        } else {
            TONE
        };
        let (low, high) = (f32::exp2(-5.0 / 12.0), f32::exp2(7.0 / 12.0));
        assert_near(frequency(&audio, 1000), tone * low, 0.03);
        assert_near(frequency(&audio, SECOND + 1000), tone * high, 0.03);
        let expected = if speed.is_stretched() {
            plain_length(speed)
        } else {
            plain_length(speed) / high
        };
        assert_near(length(&audio), expected, 0.002);
    }
}

#[test]
fn the_fine_offset_of_a_note_moves_the_pitch() {
    let data = tone();
    for speed in SPEEDS {
        let fine = play(&data, speed, Norm::HALF, |note| pitched(note, 0, 100));
        let whole = play(&data, speed, Norm::HALF, |note| pitched(note, 1, 0));
        let plain = play(&data, speed, Norm::HALF, |note| pitched(note, 0, 0));
        assert_eq!(fine, whole, "{speed:?}");
        assert_ne!(fine, plain, "{speed:?}");
    }
}

/// The pitches of the note and of the chop add up to 64 semitones, which no speed reaches.
#[test]
fn a_pitch_above_the_fastest_speed_stays_there_and_leaves_a_stretched_length_alone() {
    let data = tone();
    for speed in SPEEDS {
        let audio = play(&data, speed, Norm::ONE, |note| pitched(note, 32, 0));
        let fastest = if speed.is_stretched() { 2.0 } else { 4.0 };
        let highest = TONE * fastest * SAMPLE_RATE / RATE;
        assert_near(frequency(&audio, SECOND + 1000), highest, 0.03);
        let expected = if speed.is_stretched() {
            plain_length(speed)
        } else {
            f32::from(SAMPLES) / fastest
        };
        assert_near(length(&audio), expected, 0.03);
    }
}
