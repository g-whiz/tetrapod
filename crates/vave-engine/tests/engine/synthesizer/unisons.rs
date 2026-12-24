use vave_mod::{Norm, VOICES};

use super::{
    pitches::{cents_above, hertz},
    stage::{Stage, down, largest, number, plain, share, up},
};

fn unison(voices: u8, detune: f64, spread: f64) -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(voices - 1, 4)),
        (number::UNISON, Norm::ONE),
        (number::DETUNE, share(detune.sqrt())),
        (number::SPREAD, share(spread)),
    ]);
    settings
}

fn power(samples: &[f32]) -> f64 {
    let sum: f64 = samples
        .iter()
        .map(|sample| f64::from(sample * sample))
        .sum();
    sum / f64::from(u32::try_from(samples.len()).unwrap())
}

#[test]
fn the_outer_voices_lie_apart_by_the_detuning_and_the_spread() {
    let mut stage = Stage::new(&unison(2, 0.25, 1.0));
    stage.press(&[down(0, 0, 57, 128)]);
    stage.run(44_100);
    for (samples, semitones) in stage.audio.iter().zip([56.75, 57.25]) {
        let cents = cents_above(&samples[4000..], hertz(semitones));
        assert!(cents.abs() < 0.1, "{cents} cents at {semitones}");
    }
}

#[test]
fn one_voice_sounds_as_without_unison() {
    let mut settings = plain();
    settings.push((number::VOICES, Norm::for_choice(0, 4)));
    let notes = [down(3, 0, 50, 100), up(900, 0), down(1200, 1, 62, 70)];
    let plain = Stage::play(&settings, &notes, 4000);
    assert_eq!(Stage::play(&unison(1, 1.0, 1.0), &notes, 4000), plain);
}

#[test]
fn the_number_of_voices_hardly_changes_the_power() {
    let expected = power(&Stage::play(&plain(), &[down(0, 0, 57, 128)], 176_400));
    for voices in 2..=4 {
        let sound = Stage::play(&unison(voices, 0.2, 0.0), &[down(0, 0, 57, 128)], 176_400);
        let decibels = 10.0 * (power(&sound) / expected).log10();
        assert!(decibels.abs() < 1.0, "{decibels} dB with {voices} voices");
    }
}

#[test]
fn the_voices_do_not_start_in_phase() {
    let note = [down(0, 0, 45, 128)];
    let one = largest(&Stage::play(&plain(), &note, 800)[100..]);
    let four = largest(&Stage::play(&unison(4, 0.0, 0.0), &note, 800)[100..]);
    assert!(four < 1.5 * one, "{four} beside {one}");
}

#[test]
fn a_note_takes_all_voices_and_its_end_releases_them() {
    let settings = unison(4, 0.3, 1.0);
    let line = [
        down(0, 0, 45, 128),
        down(4000, 1, 52, 90),
        up(4500, 0),
        up(8000, 1),
    ];
    let mut stage = Stage::new(&settings);
    stage.press(&line);
    stage.run(12_000);
    assert_eq!(stage.dropped, 0);
    for samples in &stage.audio {
        assert!(samples[7000..8000].iter().any(|sample| *sample != 0.0));
        assert!(samples[8000 + 1900..].iter().all(|sample| *sample == 0.0));
    }
    let high = cents_above(&stage.audio[0][5000..8000], hertz(51.9));
    assert!(high.abs() < 60.0, "{high} cents");
}

#[test]
fn a_second_note_in_the_same_tick_is_one_lost_note() {
    let mut stage = Stage::new(&unison(4, 0.3, 1.0));
    stage.press(&[down(0, 0, 45, 128), down(9, 1, 52, 128)]);
    stage.run(4000);
    assert_eq!(stage.dropped, 1);
}

#[test]
fn a_note_sounds_the_same_from_every_frame() {
    let settings = unison(4, 0.3, 0.8);
    let expected = Stage::play(&settings, &[down(0, 0, 50, 100)], 2048);
    for shift in [1, 31, 32, 77, 127] {
        let sound = Stage::play(&settings, &[down(shift, 0, 50, 100)], 2048 + 128);
        let start = usize::try_from(shift).unwrap();
        assert_eq!(sound[start..start + 2048], expected, "{shift} frames later");
    }
}

#[test]
fn a_lower_limit_leaves_some_voices_of_the_note() {
    let mut stage = Stage::new(&unison(4, 0.3, 0.0));
    stage.press(&[down(0, 0, 45, 128)]);
    stage.run(4096);
    stage.synthesizer.limit_voices(1, &mut stage.modulation);
    stage.run(30_000);
    let rest = power(&stage.audio[0][8000..]);
    let one = power(&Stage::play(&plain(), &[down(0, 0, 45, 128)], 30_000)[8000..]);
    let voices = f64::from(u32::try_from(VOICES).unwrap());
    let share = rest * voices / one;
    assert!((share - 1.0).abs() < 0.05, "{share}");
}
