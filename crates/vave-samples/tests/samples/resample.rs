use core::f64::consts::PI;

use vave_samples::{Treble, resample};

use crate::signal::{level, power, sine};

fn decibels(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

#[test]
fn sines_keep_their_level_and_pitch() {
    for (old, new) in [(22_050, 10_100), (22_050, 20_200), (22_050, 40_400)] {
        let ratio = f64::from(old) / f64::from(new);
        for part in [0.01, 0.2, 0.42] {
            let old_frequency = part / ratio.max(1.0);
            let input = sine(old_frequency, 0.5, old);
            let output = resample(&input, usize::try_from(new).unwrap(), Treble::Plain);
            let middle = &output[1000..output.len() - 1000];
            let change = decibels(level(middle, old_frequency * ratio) / 0.5);
            assert!(change.abs() < 0.1, "{part} at {ratio}: {change} dB");
        }
    }
}

#[test]
fn frequencies_above_the_new_band_disappear() {
    for frequency in [0.27, 0.35, 0.49] {
        let output = resample(&sine(frequency, 0.5, 20_000), 10_000, Treble::Plain);
        let middle = output[500..9500].iter().copied();
        let remains = 10.0 * (power(middle) / 9000.0 / 0.125).log10();
        assert!(remains < -70.0, "{frequency} of the rate: {remains} dB");
    }
}

#[test]
fn a_boost_undoes_the_loss_by_straight_lines() {
    for (part, counted) in [(0.05, 0.05), (0.25, 0.25), (0.38, 0.38), (0.43, 0.4)] {
        let input = sine(part / 2.0, 0.1, 20_200);
        let output = resample(&input, 10_100, Treble::Boosted);
        let gain = level(&output[1000..9000], part) / 0.1;
        let turn = PI * counted;
        let expected = (turn / turn.sin()).powi(2);
        let error = decibels(gain / expected).abs();
        assert!(error < 0.2, "{part}: {gain} and {expected}");
    }
}

#[test]
fn a_sound_does_not_move_in_time() {
    let mut input = vec![0.0; 4000];
    input[2000] = 1.0;
    let output = resample(&input, 1000, Treble::Plain);
    let loudest = output.iter().copied().fold(0.0, f64::max);
    assert!((output[500] - loudest).abs() < 1e-12);
}
