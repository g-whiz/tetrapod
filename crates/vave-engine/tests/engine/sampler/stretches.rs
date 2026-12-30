use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SAMPLER_CYCLE, SAMPLER_LENGTH, SampleFormat,
    chops::{ChopSettings, ChopSpeed},
};
use vave_mod::Norm;

use super::{
    speeds::{assert_near, constant, length},
    stage::{MIDDLE, PLAIN, Stage, chop, down, noise, recording, reference, with},
};
use crate::random::Random;

/// Cycles of 3, 15, 35, and 96 ms, as numbers of the 240 steps of the setting.
const CYCLES: [u16; 4] = [0, 112, 170, 240];
/// The frames of a crossfade between two cycles.
const CROSSFADE: usize = 128;
/// The frames in which a chop fades out before its end, with a tick of room.
const FADE: usize = 256 + 32;

fn speed(speed: ChopSpeed) -> (u8, Norm) {
    let settings = ChopSettings::DEFAULT.with_speed(speed);
    (ChopSettings::SPEED, settings.value(ChopSettings::SPEED))
}

/// Returns the setting of a cycle for a step from 0 to 240.
fn cycle(step: u16) -> (u8, Norm) {
    let steps = (u32::from(step) * 32_768).div_ceil(240);
    let value = Norm::new(u16::try_from(steps).unwrap()).unwrap();
    (ChopSettings::CYCLE, value)
}

/// Returns the setting of a free length in octaves from the own one.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a length from -2 to 3 octaves gives a step of a norm"
)]
fn free(octaves: f32) -> [(u8, Norm); 2] {
    let steps = ((octaves + 2.0) / 5.0 * 32_768.0 + 0.5) as u16;
    [
        speed(ChopSpeed::Free),
        (ChopSettings::LENGTH, Norm::new(steps).unwrap()),
    ]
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
    for step in CYCLES {
        for semitones in [-12.0, 0.0, 7.0] {
            for tempo in [60.0, 120.0, 180.0] {
                let settings = [speed(ChopSpeed::Stretch), cycle(step), pitch(semitones)];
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
    let settings = [
        speed(ChopSpeed::Stretch),
        cycle(112),
        PLAIN[0],
        PLAIN[1],
        PLAIN[2],
    ];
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
    for step in CYCLES {
        let mut fixed = stage(recording, (100, 25_100), &PLAIN, 1.0);
        let settings = [
            speed(ChopSpeed::Stretch),
            cycle(step),
            PLAIN[0],
            PLAIN[1],
            PLAIN[2],
        ];
        let mut stretched = stage(recording, (100, 25_100), &settings, 1.0);
        fixed.run(26_000);
        stretched.run(26_000);
        assert_eq!(fixed.audio, stretched.audio, "{step}");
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
            speed(ChopSpeed::Stretch),
            cycle(random.byte_below(241).into()),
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
            speed(ChopSpeed::Stretch),
            cycle(random.byte_below(241).into()),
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
    let settings = [speed(ChopSpeed::Stretch), cycle(112)];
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

#[test]
fn a_free_length_is_a_multiple_of_the_own_one_at_any_tempo_and_pitch() {
    let data = constant(90);
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 45_000, 1).unwrap();
    let own = 45_000.0 / 22_050.0 * SAMPLE_RATE;
    for octaves in [-1.0, 0.0, 1.0] {
        for semitones in [-12.0, 0.0, 7.0] {
            for tempo in [0.0, 170.0] {
                let [speed, free] = free(octaves);
                let settings = [speed, free, pitch(semitones)];
                let expected = own * f32::exp2(octaves);
                assert_near(length(recording, &settings, tempo), expected);
            }
        }
    }
}

/// The repeats of a cycle of 4 ticks make a tone of their own.
#[test]
fn the_shortest_cycles_repeat_after_four_ticks() {
    let data = noise(60);
    let recording = recording(&data, 30_000, 1);
    let [free_speed, length] = free(3.0);
    let settings = [free_speed, length, cycle(0), PLAIN[0], PLAIN[1], PLAIN[2]];
    let mut stage = stage(recording, (100, 25_100), &settings, 0.0);
    stage.run(2048);
    for number in 1..12_u32 {
        let first = usize::try_from(number * 128).unwrap();
        let expected = reference(&recording, 100 + number * 16, 128);
        for frame in 64..128 {
            let output = stage.audio[0][first + frame];
            assert!((output - MIDDLE * expected[frame]).abs() < 1e-5);
        }
    }
}

/// The track moves all chops by octaves.
#[test]
fn the_track_shifts_the_cycle_and_the_free_length() {
    let data = noise(60);
    let recording = recording(&data, 30_000, 1);
    let up = Norm::new(16_384 + 3277).unwrap();
    let render = |step: u16, octaves: f32, shifts: [Norm; 2]| {
        let [speed, length] = free(octaves);
        let settings = [speed, length, cycle(step), PLAIN[0], PLAIN[1], PLAIN[2]];
        let mut stage = Stage::new(&[recording], &[chop(0, 100, 25_100)], &settings);
        stage.set(SAMPLER_CYCLE, shifts[0]);
        stage.set(SAMPLER_LENGTH, shifts[1]);
        stage.press(&[down(0, 0)]);
        stage.run(8000);
        stage.audio
    };
    let plain = render(112, 1.0, [Norm::HALF; 2]);
    assert_eq!(render(112, 0.0, [Norm::HALF, up]), plain);
    assert_eq!(render(64, 1.0, [up, Norm::HALF]), plain);
    assert_ne!(render(64, 0.0, [Norm::HALF; 2]), plain);
}

/// Returns the first frames of a chop, from the start of its note at `frame` on.
fn attack(
    recording: Recording<'_>,
    samples: u32,
    settings: &[(u8, Norm)],
    (pace, frame): (f32, u32),
) -> Vec<f32> {
    let settings = [settings, &PLAIN].concat();
    let mut stage = Stage::new(&[recording], &[chop(0, 100, 100 + samples)], &settings);
    set_pace(&mut stage, pace);
    stage.press(&[down(frame, 0)]);
    stage.run(320);
    let first = usize::try_from(frame).unwrap();
    stage.audio[0][first..first + 128].to_vec()
}

/// A crossfade at the start of a note would smear its attack, and a step in it would click.
/// The chops last long enough for the attack to end before their fade begins.
#[test]
fn chops_of_every_length_start_in_the_same_way_at_each_speed() {
    let data = noise(60);
    let recording = recording(&data, 30_000, 1);
    let mut length = 420;
    while length < 6000 {
        let frame = length % 32;
        let expected = attack(recording, length, &[], (1.0, frame));
        assert_eq!(
            attack(recording, length, &[speed(ChopSpeed::Tempo)], (1.0, frame)),
            expected
        );
        for step in CYCLES {
            for pace in [0.3, 0.5, 0.9] {
                let settings = [speed(ChopSpeed::Stretch), cycle(step)];
                let start = attack(recording, length, &settings, (pace, frame));
                assert_eq!(start, expected, "{length} {step} {pace}");
            }
            for octaves in [0.0, 1.0, 3.0] {
                let [speed, free] = free(octaves);
                let start = attack(recording, length, &[speed, free, cycle(step)], (1.0, frame));
                assert_eq!(start, expected, "{length} {step} {octaves}");
            }
        }
        length += 37;
    }
}

/// The track can shift a cycle to more than 65,536 frames.
#[test]
fn a_cycle_of_seconds_plays_the_chop_as_it_is() {
    let data = noise(400);
    let recording = recording(&data, 505 * 400, 1);
    let render = |settings: &[(u8, Norm)]| {
        let mut stage = Stage::new(&[recording], &[chop(0, 100, 200_000)], settings);
        stage.set(SAMPLER_CYCLE, Norm::ONE);
        set_pace(&mut stage, 0.5);
        stage.press(&[down(0, 0)]);
        stage.run(60_000);
        stage.audio
    };
    let settings = [speed(ChopSpeed::Stretch), cycle(240)];
    assert_eq!(render(&[&settings[..], &PLAIN].concat()), render(&PLAIN));
}

/// Plays a chop whose speed changes to another one at a frame.
fn changed(
    recording: Recording<'_>,
    (first, second): (ChopSpeed, ChopSpeed),
    (pace, frame): (f32, u32),
) -> Stage<'_> {
    let settings = |of: ChopSpeed| [&[speed(of), cycle(112)][..], &PLAIN].concat();
    let mut stage = stage(recording, (100, 15_100), &settings(first), pace);
    stage.run(frame);
    let next = with(chop(0, 100, 15_100), &settings(second));
    stage.sampler.chops_mut().set(0, Some(next)).unwrap();
    stage
}

#[test]
fn a_change_of_the_speed_keeps_the_place_in_a_sounding_chop() {
    let data = noise(60);
    let recording = recording(&data, 30_000, 1);
    let mut fixed = stage(recording, (100, 15_100), &PLAIN, 1.0);
    fixed.run(16_000);
    for speeds in [
        (ChopSpeed::Fixed, ChopSpeed::Stretch),
        (ChopSpeed::Stretch, ChopSpeed::Fixed),
        (ChopSpeed::Fixed, ChopSpeed::Free),
        (ChopSpeed::Tempo, ChopSpeed::Stretch),
    ] {
        let mut stage = changed(recording, speeds, (1.0, 2048));
        stage.run(16_000);
        assert_eq!(stage.audio, fixed.audio, "{speeds:?}");
    }
    let mut slower = changed(
        recording,
        (ChopSpeed::Fixed, ChopSpeed::Stretch),
        (0.5, 2048),
    );
    slower.run(2048 + 640);
    assert_eq!(slower.audio[0][..2688], fixed.audio[0][..2688]);
}

/// The first speed is in the middle of a crossfade at some of the changes.
#[test]
fn a_change_of_the_speed_makes_no_step() {
    let data = constant(60);
    let recording = recording(&data, 30_000, 1);
    let speeds = [
        ChopSpeed::Fixed,
        ChopSpeed::Tempo,
        ChopSpeed::Stretch,
        ChopSpeed::Free,
    ];
    for first in speeds {
        for second in speeds {
            for frame in (1024..1024 + 704).step_by(64) {
                let mut stage = changed(recording, (first, second), (0.6, frame));
                stage.run(4096);
                for pair in stage.audio[0][64..].windows(2) {
                    assert!(
                        (pair[1] - pair[0]).abs() < 1e-3,
                        "{first:?} {second:?} {frame}"
                    );
                }
            }
        }
    }
}
