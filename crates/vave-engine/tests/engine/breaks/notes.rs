use vave_dsp::{FadeOut, SAMPLE_RATE, StereoGain, TICK_FRAMES};
use vave_engine::{Recording, SampleFormat};
use vave_mod::Norm;

use super::stage::{
    MIDDLE, Press, Stage, TICK, assert_plays, down, noise, number, plain, recording, reference,
    sample, up,
};

const FADE: u32 = 256;

#[test]
fn a_note_sounds_the_same_from_any_frame_on() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let settings = plain(16);
    let first = Stage::play(&recordings, &settings, &[down(0, 5), up(1000, 5)], 4000);
    for shift in 1..256 {
        let presses = [down(shift, 5), up(1000 + shift, 5)];
        let output = Stage::play(&recordings, &settings, &presses, 4000);
        let shift = usize::try_from(shift).unwrap();
        assert!(output[..shift].iter().all(|sample| *sample == 0.0));
        assert_eq!(output[shift..4000], first[..4000 - shift], "{shift}");
    }
}

#[test]
fn a_replaced_slice_fades_out_beside_the_new_one() {
    assert_eq!(usize::try_from(FADE), Ok(FadeOut::FRAMES));
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let settings = plain(16);
    let old = Stage::play(&recordings, &settings, &[down(0, 2)], 4000);
    for start in [1000, 1007, 1023, 1024] {
        let new = Stage::play(&recordings, &settings, &[down(start, 9)], 4000);
        let output = Stage::play(&recordings, &settings, &[down(0, 2), down(start, 9)], 4000);
        let tick = usize::try_from(start).unwrap() / TICK * TICK;
        assert_eq!(output[..tick], old[..tick]);

        let samples = reference(&recordings[0], 12_001 * 2 / 16, 4000);
        let mut fade = StereoGain::new(MIDDLE, MIDDLE).fade_out();
        for first in (tick..tick + 2 * FadeOut::FRAMES).step_by(TICK) {
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            let input = samples[first..first + TICK].try_into().unwrap();
            fade.add(input, &mut left, &mut right);
            for (place, tail) in left.into_iter().enumerate() {
                let sample = output[first + place];
                let expected = new[first + place] + tail;
                assert!((sample - expected).abs() < 1e-6, "{start} {first} {place}");
            }
        }
        assert_eq!(
            output[tick + FadeOut::FRAMES..],
            new[tick + FadeOut::FRAMES..]
        );
    }
}

#[test]
fn a_slice_is_kept_until_it_is_one_fade_old() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let settings = plain(16);
    let alone = Stage::play(&recordings, &settings, &[down(7, 2)], 2000);
    for (second, dropped) in [(7, 1), (8, 1), (7 + FADE - 1, 1), (7 + FADE, 0)] {
        let mut stage = Stage::new(&recordings, &settings);
        stage.press(&[down(7, 2), down(second, 9)]);
        stage.run(2000);
        assert_eq!(stage.dropped, dropped, "{second}");
        assert_eq!(stage.audio[0] == alone, dropped == 1, "{second}");
    }
}

#[test]
fn a_note_without_a_recording_leaves_the_sounding_slice_alone() {
    let data = noise(24);
    let four_bit = Recording::new(SampleFormat::FourBit, &[0; 256], SAMPLE_RATE, 505, 1).unwrap();
    let recordings = [recording(&data, 12_001, 1), four_bit];
    let settings = plain(16);
    let alone = Stage::play(&recordings, &settings, &[down(0, 2)], 4000);
    for choice in [0, 2, 3, 64] {
        let mut stage = Stage::new(&recordings, &settings);
        stage.press(&[down(0, 2)]);
        stage.run(1000);
        let (number, value) = sample(choice);
        stage.set(number, value);
        stage.press(&[down(1100, 9)]);
        stage.run(4000);
        assert_eq!(stage.dropped, usize::from(choice != 0), "{choice}");
        assert_eq!(stage.audio[0], alone);
        assert_eq!(stage.silent_recordings(), 0);
    }
}

#[test]
fn a_released_slice_falls_to_silence_and_frees_its_voice() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &plain(16));
    stage.press(&[down(0, 1), up(1003, 1)]);
    stage.run(1004);
    assert!(!stage.is_idle());
    stage.run(6000);
    assert!(stage.is_idle());
    let expected = reference(&recordings[0], 1500, 6000);
    let output = &stage.audio[0];
    assert_plays(&output[45..1003], &expected[45..1003]);
    let released = output.iter().zip(&expected).skip(1003);
    let shares = released
        .filter(|(_, expected)| expected.abs() > 0.05)
        .map(|(output, expected)| output / (MIDDLE * expected));
    let shares: Vec<f32> = shares.collect();
    assert!(shares[0] > 0.99 && shares[0] < 1.0);
    assert!(shares.windows(2).all(|pair| pair[1] < pair[0] + 1e-4));
    assert!(output[1003 + 3000..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_note_that_ends_in_the_tick_of_its_start_is_released() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &plain(16));
    stage.press(&[down(3, 1), up(9, 1)]);
    stage.run(4000);
    assert!(stage.is_idle());
    assert!(stage.audio[0][3..32].iter().any(|sample| *sample != 0.0));
}

#[test]
fn the_level_and_the_pan_of_a_slice_set_its_gains() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let press = |level| Press {
        frame: 0,
        key: 1,
        note: Some((1, level)),
    };
    let loud = Stage::play(&recordings, &plain(16), &[press(128)], 500);
    let quiet = Stage::play(&recordings, &plain(16), &[press(64)], 500);
    for (loud, quiet) in loud.iter().zip(quiet) {
        assert!((loud * 0.25 - quiet).abs() < 1e-6);
    }
    let silent = Stage::play(&recordings, &plain(16), &[press(0)], 500);
    assert!(silent.iter().all(|sample| *sample == 0.0));

    let mut settings = plain(16);
    settings.push((number::PAN, Norm::ZERO));
    let mut stage = Stage::new(&recordings, &settings);
    stage.press(&[press(128)]);
    stage.run(500);
    let [left, right] = &stage.audio;
    for ((left, right), middle) in left.iter().zip(right).zip(loud) {
        assert!((MIDDLE * left - middle).abs() < 1e-5 && right.abs() < 1e-6);
    }
}

#[test]
fn a_recording_that_is_gone_before_its_tick_is_silent_and_counted() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &plain(16));
    stage.press(&[down(0, 1)]);
    stage.run(1000);
    stage.recordings.clear();
    stage.run(2000);
    assert!(stage.is_idle());
    assert_eq!(stage.silent_recordings(), 0);
    assert!(stage.audio[0][1024..].iter().all(|sample| *sample == 0.0));
    assert_eq!(usize::from(TICK_FRAMES), TICK);
}
