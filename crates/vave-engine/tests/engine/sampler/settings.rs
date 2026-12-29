use vave_engine::chops::{Chop, ChopSettings};
use vave_mod::Norm;

use super::stage::{
    MIDDLE, PLAIN, Stage, TICK, assert_plays, chop, down, noise, recording, reference, up, with,
};

/// The frames in which the shortest attack rises.
const ATTACK: usize = 45;

const PITCH: u8 = ChopSettings::PITCH;
const LEVEL: u8 = ChopSettings::LEVEL;
const PAN: u8 = ChopSettings::PAN;
const FADE_OUT: u8 = ChopSettings::FADE_OUT;

/// An octave above the original pitch.
const OCTAVE: Norm = Norm::saturating(16_384 + 6144);

/// A level of -6 dB.
const QUIET: Norm = Norm::saturating(29_491);

#[test]
fn a_shot_plays_to_its_end_after_a_short_note() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let presses = [down(0, 0), up(200, 0)];
    let output = Stage::play(&recordings, &[chop(0, 0, 9000)], &[], &presses, 10_000);
    let expected = reference(&recordings[0], 0, 9000);
    assert_plays(&output[ATTACK..9000 - 288], &expected[ATTACK..9000 - 288]);
    assert!(output[9000..].iter().all(|sample| *sample == 0.0));

    let released = Stage::play(&recordings, &[chop(0, 0, 9000)], &PLAIN, &presses, 10_000);
    assert!(released[2000..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn the_attack_does_not_change_a_shot() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let play = |settings: &[(u8, Norm)]| {
        Stage::play(
            &recordings,
            &[chop(0, 0, 9000)],
            settings,
            &[down(0, 0)],
            9000,
        )
    };
    let slow = play(&[
        (ChopSettings::ATTACK, Norm::ONE),
        (ChopSettings::RELEASE, Norm::ONE),
    ]);
    assert_eq!(slow, play(&[]));
}

#[test]
fn a_fade_out_follows_the_curve_that_the_screen_draws() {
    const END: usize = 20_000;
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    for (share, starts_at) in [(Norm::ONE, 0), (Norm::HALF, END / 2 - TICK)] {
        let settings = ChopSettings::DEFAULT.with(FADE_OUT, share);
        let chops = [chop(0, 0, 20_000)];
        let play = |settings| Stage::play(&recordings, &chops, settings, &[down(0, 0)], 20_000);
        let (faded, whole) = (play(&[(FADE_OUT, share)]), play(&[]));
        assert_eq!(faded[..starts_at], whole[..starts_at]);
        let mut last = f32::INFINITY;
        for tick in (ATTACK.div_ceil(TICK)..(END - 512) / TICK).map(|tick| tick * TICK) {
            let place = |frame: usize| f32::from(u16::try_from(frame).unwrap()) / 20_000.0;
            let gain = settings.gain_before_end(1.0 - place(tick + TICK));
            let frame = tick + TICK - 1;
            assert!((faded[frame] - whole[frame] * gain).abs() < 3e-4, "{frame}");
            assert!(gain <= last);
            last = gain;
        }
    }
}

#[test]
fn each_chop_has_its_own_pitch_level_and_pan() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let chops = [
        chop(0, 0, 8000),
        with(chop(0, 0, 8000), &[(PITCH, OCTAVE)]),
        with(chop(0, 0, 8000), &[(LEVEL, QUIET), (PAN, Norm::ZERO)]),
    ];
    let play = |number: u8| {
        let mut stage = Stage::new(&recordings, &chops, &[]);
        stage.press(&[down(0, number)]);
        stage.run(9000);
        stage.audio
    };
    let [plain, _] = play(0);
    let last = |samples: &[f32]| samples.iter().rposition(|sample| *sample != 0.0).unwrap();
    assert!(last(&plain).abs_diff(8000) < 32);
    assert!(last(&play(1)[0]).abs_diff(4000) < 32);
    let [left, right] = play(2);
    let gain = 10.0_f32.powf(-6.0 / 20.0) / MIDDLE;
    for (sample, plain) in left[ATTACK..7000].iter().zip(&plain[ATTACK..]) {
        assert!((sample - gain * plain).abs() < 1e-5, "{sample} {plain}");
    }
    assert!(right.iter().all(|sample| sample.abs() < 1e-6));
}

/// Returns the left channel of a chop whose settings change after 2048 frames. Its note ends
/// before that.
fn play_with_change(before: &[(u8, Norm)], after: &[(u8, Norm)]) -> Vec<f32> {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let original = chop(0, 0, 12_000);
    let mut stage = Stage::new(&recordings, &[original], before);
    stage.press(&[down(0, 0), up(1000, 0)]);
    stage.run(2048);
    let moved = Chop::new(0, 5000, 24_000).unwrap();
    let changed = Some(with(with(moved, before), after));
    stage.sampler.chops_mut().set(0, changed).unwrap();
    stage.run(14_000);
    let [left, _] = stage.audio;
    left
}

#[test]
fn a_sounding_chop_follows_its_settings_and_keeps_its_part() {
    let whole = play_with_change(&[], &[]);
    let quiet = play_with_change(&[], &[(LEVEL, QUIET)]);
    let gain = 10.0_f32.powf(-6.0 / 20.0);
    assert_eq!(quiet[..2048], whole[..2048]);
    for (quiet, whole) in quiet[2080..].iter().zip(&whole[2080..]) {
        assert!((quiet - gain * whole).abs() < 1e-5, "{quiet} {whole}");
    }
    let released = play_with_change(&[], &PLAIN);
    assert_eq!(released[..2048], whole[..2048]);
    assert!(whole[4000..11_000].iter().any(|sample| *sample != 0.0));
    assert!(released[4000..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_released_chop_keeps_fading_when_it_becomes_a_shot() {
    let slow = [
        (ChopSettings::MODE, Norm::ONE),
        (ChopSettings::RELEASE, Norm::ONE),
    ];
    let released = play_with_change(&slow, &[]);
    assert!(released[3000..11_000].iter().any(|sample| *sample != 0.0));
    let changed = play_with_change(&slow, &[(ChopSettings::MODE, Norm::ZERO)]);
    assert_eq!(changed, released);
}

#[test]
fn the_mode_at_the_end_of_the_note_decides_whether_the_chop_ends() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let sounds_later = |before: &[(u8, Norm)], after: &[(u8, Norm)]| {
        let original = chop(0, 0, 12_000);
        let mut stage = Stage::new(&recordings, &[original], before);
        stage.press(&[down(0, 0), up(3000, 0)]);
        stage.run(2048);
        let changed = Some(with(with(original, before), after));
        stage.sampler.chops_mut().set(0, changed).unwrap();
        stage.run(8192);
        stage.audio[0][5000..].iter().any(|sample| *sample != 0.0)
    };
    assert!(!sounds_later(&[], &PLAIN));
    assert!(sounds_later(&PLAIN, &[(ChopSettings::MODE, Norm::ZERO)]));
}

#[test]
fn a_chop_without_a_fade_out_has_its_whole_gain_behind_its_end() {
    for rest in [-4.0, -0.1, 0.0, 0.5, 1.0] {
        assert_eq!(ChopSettings::DEFAULT.gain_before_end(rest), 1.0, "{rest}");
    }
    let faded = ChopSettings::DEFAULT.with(FADE_OUT, Norm::saturating(1));
    assert_eq!(faded.gain_before_end(-0.1), 1.0, "it rounds to no fade-out");
}

/// The recording can end before a chop that was cut from a longer one.
#[test]
fn a_chop_that_starts_at_the_end_of_its_recording_stays_finite_and_short() {
    const SAMPLES: u32 = 24_000;
    let data = noise(48);
    let recordings = [recording(&data, SAMPLES, 1)];
    for left in [1, 2, 20, 31, 32, 33, 100, 128, 200] {
        for (pitch, speed) in [Norm::ZERO, Norm::HALF, Norm::ONE]
            .into_iter()
            .flat_map(|pitch| (0..5).map(move |speed| (pitch, Norm::for_choice(speed, 5))))
        {
            let start = SAMPLES - left;
            let settings = [(PITCH, pitch), (ChopSettings::SPEED, speed)];
            let chop = with(chop(0, start, start + 9000), &settings);
            let mut stage = Stage::new(&recordings, &[chop], &[]);
            stage.press(&[down(0, 0)]);
            stage.run(16_384);
            let mut samples = stage.audio.iter().flatten();
            assert!(
                samples.all(|sample| sample.is_finite() && sample.abs() <= 1.5),
                "{left} samples left, {pitch:?}, {speed:?}"
            );
            assert!(stage.audio[0][16_000..].iter().all(|sample| *sample == 0.0));
        }
    }
}
