use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SampleFormat,
    chops::{ChopSettings, ChopSpeed},
};
use vave_mod::Norm;

use super::{
    speeds::{assert_near, constant, length},
    stage::{MIDDLE, PLAIN, Stage, chop, down, noise, recording, reference, with},
};
use crate::random::Random;

const STRETCHES: [ChopSpeed; 3] = [
    ChopSpeed::ShortStretch,
    ChopSpeed::Stretch,
    ChopSpeed::LongStretch,
];
/// The frames of a crossfade between two cycles.
const CROSSFADE: usize = 128;
/// The frames in which a chop fades out before its end, with a tick of room.
const FADE: usize = 256 + 32;

fn speed(speed: ChopSpeed) -> (u8, Norm) {
    let settings = ChopSettings::DEFAULT.with_speed(speed);
    (ChopSettings::SPEED, settings.value(ChopSettings::SPEED))
}

fn pitch(semitones: f32) -> (u8, Norm) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a pitch from -32 to 32 semitones gives a step of a norm"
    )]
    let steps = ((semitones + 32.0) * 512.0) as u16;
    (ChopSettings::PITCH, Norm::new(steps).unwrap())
}

/// Returns a stage whose tempo passes `pace` samples of its first recording in each frame.
fn stage<'a>(
    recording: Recording<'a>,
    (start, end): (u32, u32),
    settings: &[(u8, Norm)],
    pace: f32,
) -> Stage<'a> {
    let mut stage = Stage::new(&[recording], &[chop(0, start, end)], settings);
    set_pace(&mut stage, pace);
    stage.press(&[down(0, 0)]);
    stage
}

#[expect(clippy::cast_precision_loss, reason = "a test has short recordings")]
fn set_pace(stage: &mut Stage<'_>, pace: f32) {
    stage.quarter_notes_per_frame = pace * 4.0 / stage.recordings[0].samples() as f32;
}

#[test]
fn a_stretched_recording_lasts_its_bars_at_any_pitch() {
    let data = constant(90);
    let samples = 505 * 90 - 17;
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, samples, 1).unwrap();
    for stretch in STRETCHES {
        for semitones in [-12.0, 0.0, 7.0] {
            for tempo in [60.0, 120.0, 180.0] {
                let settings = [speed(stretch), pitch(semitones)];
                let expected = 4.0 * 60.0 / tempo * SAMPLE_RATE;
                assert_near(length(recording, &settings, tempo), expected);
            }
        }
    }
}

/// A cycle holds the recording as it is, from the place on that the tempo has reached.
#[test]
fn each_cycle_starts_where_the_tempo_is_and_keeps_the_pitch() {
    let data = noise(60);
    let recording = recording(&data, 30_000, 1);
    let settings = [speed(ChopSpeed::ShortStretch), PLAIN[0], PLAIN[1], PLAIN[2]];
    for (pace, places) in [
        (0.5, [0, 336, 672, 1008, 1344]),
        (1.5, [0, 1008, 2016, 3024, 4032]),
    ] {
        let mut stage = stage(recording, (100, 25_100), &settings, pace);
        stage.run(5 * 672);
        for (cycle, place) in places.into_iter().enumerate() {
            let expected = reference(&recording, 100 + place, 672);
            for frame in CROSSFADE..672 {
                let output = stage.audio[0][cycle * 672 + frame];
                let expected = MIDDLE * expected[frame];
                assert!(
                    (output - expected).abs() < 1e-5,
                    "{pace}, {cycle}, {frame}: {output} is not {expected}"
                );
            }
        }
    }
}

#[test]
fn a_stretched_chop_at_its_own_tempo_plays_as_it_is() {
    let data = noise(60);
    let recording = recording(&data, 30_000, 1);
    for stretch in STRETCHES {
        let mut fixed = stage(recording, (100, 25_100), &PLAIN, 1.0);
        let settings = [speed(stretch), PLAIN[0], PLAIN[1], PLAIN[2]];
        let mut stretched = stage(recording, (100, 25_100), &settings, 1.0);
        fixed.run(26_000);
        stretched.run(26_000);
        assert_eq!(fixed.audio, stretched.audio, "{stretch:?}");
    }
}

/// The recording is silent up to the end of the chop and loud behind it.
#[test]
fn nothing_after_the_end_of_a_stretched_chop_sounds() {
    let mut data = vec![0; 192 * 20];
    data[192 * 10..].copy_from_slice(&constant(10));
    let mut random = Random::new(5);
    for _ in 0..200 {
        let rate = [0.5, 1.0, 2.0][usize::from(random.byte_below(3))];
        let recording = Recording::new(
            SampleFormat::ThreeBit,
            &data,
            SAMPLE_RATE * rate,
            505 * 20,
            1,
        )
        .unwrap();
        let start = 5046 - 256 - 18 * u32::from(random.byte_below(255));
        let settings = [
            speed(STRETCHES[usize::from(random.byte_below(3))]),
            pitch(f32::from(random.byte_below(48)) - 24.0),
        ];
        let pace = f32::from(random.byte_below(40) + 2) / 20.0;
        let mut stage = stage(recording, (start, 5046), &settings, pace);
        stage.run(12_000);
        let loudest = stage.audio[0]
            .iter()
            .fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));
        assert!(loudest < 0.05, "{start} {settings:?} {pace}: {loudest}");
    }
}

/// A constant signal shows each gap and each step.
#[test]
fn cycles_leave_no_gap_and_no_step() {
    let data = constant(40);
    let samples = 505 * 40;
    let mut random = Random::new(9);
    for _ in 0..300 {
        let recording =
            Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, samples, 1).unwrap();
        let start = 40 * u32::from(random.byte_below(255));
        let length = 256 + u32::from(random.byte_below(255)) * u32::from(random.byte_below(30) + 1);
        let end = (start + length).min(samples);
        let settings = [
            speed(STRETCHES[usize::from(random.byte_below(3))]),
            PLAIN[0],
            PLAIN[1],
            PLAIN[2],
        ];
        let mut stage = stage(recording, (start, end), &settings, 0.5);
        let (depth, center) = (
            f32::from(random.byte_below(24)),
            f32::from(random.byte_below(30)) - 15.0,
        );
        stage.pitch = Some(Box::new(move |frame| {
            center
                + if frame / 700 % 2 == 0 {
                    depth / 2.0
                } else {
                    -depth / 2.0
                }
        }));
        while stage.audio[0].is_empty() || !stage.is_idle() {
            let pace = f32::from(random.byte_below(60) + 3) / 40.0;
            set_pace(&mut stage, pace);
            let frames = u32::try_from(stage.audio[0].len()).unwrap();
            stage.run(frames + 1);
            assert!(frames < 400_000, "the chop never ends");
        }
        let audio = &stage.audio[0];
        let last = audio.iter().rposition(|sample| *sample != 0.0).unwrap();
        for (frame, sample) in audio.iter().enumerate().take(last.saturating_sub(FADE)) {
            if frame > 64 {
                assert!(
                    (sample - MIDDLE * 0.5).abs() < 1e-3,
                    "{start} {end} {settings:?} {depth} {center}, {frame} of {last}: {sample}"
                );
            }
        }
        for pair in audio.windows(2) {
            assert!((pair[1] - pair[0]).abs() < 0.03, "{start} {end}: {pair:?}");
        }
    }
}

/// Another chop can come in the middle of a crossfade.
#[test]
fn a_replaced_chop_fades_out_without_a_step() {
    let data = constant(40);
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 505 * 40, 1).unwrap();
    let settings = [speed(ChopSpeed::ShortStretch)];
    let silent = vec![0; 192 * 40];
    let silent = Recording::new(SampleFormat::ThreeBit, &silent, 22_050.0, 505 * 40, 1).unwrap();
    for frame in (600..1500).step_by(37) {
        let mut stage = stage(recording, (0, 15_000), &settings, 0.3);
        stage.recordings.push(silent);
        let next = with(chop(1, 0, 15_000), &settings);
        stage.sampler.chops_mut().set(1, Some(next)).unwrap();
        stage.press(&[down(frame, 1)]);
        stage.run(3000);
        for pair in stage.audio[0].windows(2) {
            assert!((pair[1] - pair[0]).abs() < 0.03, "{frame}: {pair:?}");
        }
    }
}
