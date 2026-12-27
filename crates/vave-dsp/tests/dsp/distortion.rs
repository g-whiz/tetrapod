use core::f64::consts::TAU;

use vave_dsp::{
    StereoGain,
    distortion::{Distortion, Drive},
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = vave_dsp::TICK_FRAMES as usize;

#[test]
fn a_drive_keeps_its_range() {
    assert_range(Drive::new, Drive::decibels, 0.0, 36.0);
}

fn distortion(drive: f32) -> Distortion {
    Distortion::new(Drive::new(drive).unwrap())
}

/// Returns the left channel of a distortion that gets `input` on both.
fn distorted(drive: f32, input: &[f32]) -> Vec<f32> {
    let (mut left, mut right) = (input.to_vec(), input.to_vec());
    distortion(drive).process(&mut left, &mut right);
    assert_eq!(left, right);
    left
}

#[expect(clippy::cast_possible_truncation, reason = "the kernel takes f32")]
fn sine(hertz: f64, level: f64) -> Vec<f32> {
    (0..16_384_u32)
        .map(|frame| (level * (TAU * hertz / SAMPLE_RATE * f64::from(frame)).sin()) as f32)
        .collect()
}

fn curve(x: f64) -> f64 {
    let x = x.clamp(-1.5, 1.5);
    x - 4.0 * x.powi(3) / 27.0
}

/// Averages the curve at 2,000 points of the straight line between two inputs.
fn mean_of_curve(from: f64, to: f64) -> f64 {
    (0..2000_u16)
        .map(|place| curve(from + (to - from) * (f64::from(place) + 0.5) / 2000.0))
        .sum::<f64>()
        / 2000.0
}

#[test]
fn each_output_is_the_mean_of_the_curve_between_two_inputs() {
    let mut random = Random::new(11);
    for (drive, level) in [
        (0.0, 1.0),
        (0.0, 0.02),
        (12.0, 1.0),
        (24.0, 0.1),
        (36.0, 1.0),
        (36.0, 0.03),
        (36.0, 0.0003),
    ] {
        let input: Vec<f32> = (0..2000).map(|_| level * random.sample()).collect();
        let gain = 10.0_f64.powf(f64::from(drive) / 20.0);
        let mut before = 0.0;
        for (output, input) in distorted(drive, &input).into_iter().zip(input) {
            let driven = f64::from(input) * gain;
            let error = (f64::from(output) - mean_of_curve(before, driven)).abs();
            assert!(
                error < 1e-4,
                "{error} from {before} to {driven} at {drive} dB"
            );
            before = driven;
        }
    }
}

#[test]
fn a_small_signal_keeps_its_level_up_to_1000_hz_and_loses_a_known_part_above() {
    for (drive, level) in [(0.0, 0.05), (20.0, 0.005), (36.0, 0.0008)] {
        for (hertz, loss) in [
            (50.0, 0.0),
            (440.0, 0.0),
            (1000.0, 0.0),
            (5000.0, 0.6),
            (10_000.0, 2.4),
        ] {
            let output = distorted(drive, &sine(hertz, level));
            let gain = decibels(amplitude(&output, hertz) / level);
            assert!(
                (gain - f64::from(drive) + loss).abs() < 0.1,
                "the gain at {hertz} Hz is {gain} dB for {drive} dB less {loss} dB"
            );
        }
    }
}

#[test]
#[expect(clippy::cast_possible_truncation, reason = "the spectrum takes f32")]
fn aliases_are_at_least_10_db_below_those_of_the_plain_curve() {
    let input = sine(1245.0, 1.0);
    let plain: Vec<f32> = input
        .iter()
        .map(|sample| curve(10.0 * f64::from(*sample)) as f32)
        .collect();
    let harmonics: Vec<f64> = (0..9_u8).map(|n| f64::from(n) * 1245.0).collect();
    let aliases = |signal: &[f32]| Spectrum::new(signal).power(0.0..10_000.0, &harmonics);
    let gain = 10.0 * (aliases(&plain) / aliases(&distorted(20.0, &input))).log10();
    println!("the aliases have {gain:.2} dB less power");
    assert!(gain >= 10.0, "the aliases have only {gain} dB less power");
}

#[test]
fn a_new_drive_sets_in_without_a_jump() {
    let mut kernel = distortion(0.0);
    let (mut left, mut right) = ([0.1; 2 * TICK], [0.1; 2 * TICK]);
    kernel.process(&mut left, &mut right);
    let before = left[2 * TICK - 1];
    kernel.set(Drive::new(20.0).unwrap());
    let (mut left, mut right) = ([0.1; 2 * TICK], [0.1; 2 * TICK]);
    kernel.process(&mut left, &mut right);
    let mut last = before;
    for sample in left {
        assert!((0.0..0.05).contains(&(sample - last)), "{last} to {sample}");
        last = sample;
    }
    assert!((f64::from(last) - curve(1.0)).abs() < 1e-5);
}

#[test]
fn a_distortion_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut kernel = distortion(0.0);
        kernel.set(Drive::new(20.0).unwrap());
        move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
    });
}

#[test]
fn a_distortion_stays_finite_and_falls_silent() {
    let mut kernel = distortion(0.0);
    assert_stays_finite(|random, left, right| {
        kernel.set(Drive::new(random.between(0.0, 36.0)).unwrap());
        kernel.process(left, right);
        let peak = left
            .iter()
            .chain(&*right)
            .fold(0.0, |peak: f32, sample| peak.max(sample.abs()));
        assert!(peak < 1.0005, "the output reaches {peak}");
    });
    assert_falls_to(0.0, 1, |left, right| kernel.process(left, right));
}

#[test]
fn the_state_of_a_distortion_is_small() {
    assert!(size_of::<Distortion>() <= 48);
}

#[test]
fn a_drive_that_comes_back_sets_in_again() {
    let mut distortion = distortion(0.0);
    let mut settle = |drive, frames| {
        distortion.set(Drive::new(drive).unwrap());
        let (mut left, mut right) = (vec![0.5; frames], vec![0.5; frames]);
        distortion.process(&mut left, &mut right);
        f64::from(left[frames - 1])
    };
    assert!((settle(0.0, TICK + 8) - curve(0.5)).abs() < 1e-6);
    assert!((settle(20.0, TICK + 8) - 1.0).abs() < 1e-6);
    assert!((settle(0.0, TICK + 8) - curve(0.5)).abs() < 1e-6);
}

#[test]
fn the_same_drive_again_does_not_disturb_a_change() {
    let run = |repeats: bool| {
        let mut distortion = distortion(0.0);
        distortion.set(Drive::new(12.0).unwrap());
        let (mut left, mut right) = ([0.3; TICK + 8], [-0.2; TICK + 8]);
        for (left, right) in left.chunks_mut(8).zip(right.chunks_mut(8)) {
            distortion.process(left, right);
            if repeats {
                distortion.set(Drive::new(12.0).unwrap());
            }
        }
        [left, right].map(|channel| channel.map(f32::to_bits))
    };
    assert_eq!(run(true), run(false));
}

/// Compares the common pass with two passes, over parts whose ends lie inside the change of the
/// drive and past it.
fn assert_level_changes_nothing(new_level: Option<[f32; 2]>) {
    let mut random = Random::new(23);
    let left: Vec<f32> = (0..101).map(|_| random.sample()).collect();
    let right: Vec<f32> = (0..101).map(|_| random.sample()).collect();
    let run = |is_common: bool| {
        let (mut left, mut right) = (left.clone(), right.clone());
        let mut distortion = distortion(3.0);
        distortion.set(Drive::new(21.0).unwrap());
        let mut level = StereoGain::new(0.5, 0.25);
        if let Some([left, right]) = new_level {
            level.set(left, right);
        }
        let mut start = 0;
        for end in [7, 20, 61, 101] {
            let (left, right) = (&mut left[start..end], &mut right[start..end]);
            if is_common {
                distortion.process_with_level(&mut level, left, right);
            } else {
                distortion.process(left, right);
                level.process(left, right);
            }
            start = end;
        }
        let bits =
            |samples: Vec<f32>| -> Vec<u32> { samples.into_iter().map(f32::to_bits).collect() };
        [bits(left), bits(right)]
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn a_resting_level_gives_the_same_bits_in_one_pass() {
    assert_level_changes_nothing(None);
}

#[test]
fn a_moving_level_gives_the_same_bits_as_a_second_pass() {
    assert_level_changes_nothing(Some([1.0, 0.0]));
}
