use core::f64::consts::TAU;

use vave_dsp::{
    StereoGain,
    distortion::{BentWave, Bias, Distortion, Drive, Kind, Mix, Options, Tone},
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
    assert!(size_of::<Distortion>() <= 172);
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

const CURVES: [Kind; 6] = [
    Kind::Soft,
    Kind::Tube,
    Kind::Hard,
    Kind::Fold,
    Kind::SineFold,
    Kind::Rectify,
];

fn options(kind: Kind, [bias, tone, mix]: [f32; 3]) -> Options {
    Options::new(
        kind,
        Bias::new(bias).unwrap(),
        Tone::new(tone).unwrap(),
        Mix::new(mix).unwrap(),
    )
}

/// Returns the left channel of a distortion with these settings that gets `input` on both.
fn shaped(drive: f32, options: Options, input: &[f32]) -> Vec<f32> {
    let (mut left, mut right) = (input.to_vec(), input.to_vec());
    Distortion::with_options(Drive::new(drive).unwrap(), options).process(&mut left, &mut right);
    assert_eq!(left, right);
    left
}

/// Returns the wave that rises from 0 to 1 at 1 and turns back there and at -1.
fn triangle(x: f64) -> f64 {
    let place = (x + 1.0).rem_euclid(4.0);
    if place < 2.0 {
        place - 1.0
    } else {
        3.0 - place
    }
}

fn curve_of(kind: Kind, x: f64) -> f64 {
    let parabola = |size: f64, end: f64| {
        let size = size.min(2.0 * end);
        size - size * size / (4.0 * end)
    };
    match kind {
        Kind::Soft => curve(x),
        Kind::Tube if x < 0.0 => -parabola(-x, 0.6),
        Kind::Tube => parabola(x, 1.0),
        Kind::Hard => x.clamp(-1.0, 1.0),
        Kind::Fold => triangle(x),
        Kind::SineFold => {
            let level = triangle(x / 1.5);
            1.5 * level - 0.5 * level.powi(3)
        }
        Kind::Rectify => x.abs().min(1.0),
        _ => f64::NAN,
    }
}

#[test]
fn the_settings_of_a_distortion_keep_their_ranges() {
    assert_range(Bias::new, Bias::value, -1.0, 1.0);
    assert_range(Tone::new, Tone::decibels, -12.0, 12.0);
    assert_range(Mix::new, Mix::share, 0.0, 1.0);
}

#[test]
fn each_kind_gives_the_mean_of_its_curve_with_the_bias() {
    let mut random = Random::new(12);
    for kind in CURVES {
        for (drive, bias, level) in [
            (0.0, 0.0, 1.0),
            (18.0, 0.0, 1.0),
            (18.0, 0.7, 1.0),
            (36.0, -1.0, 0.1),
            (0.0, 0.4, 0.004),
        ] {
            let input: Vec<f32> = (0..400).map(|_| level * random.sample()).collect();
            let gain = 10.0_f64.powf(f64::from(drive) / 20.0);
            let mut before = None;
            #[expect(clippy::cast_possible_truncation, reason = "the kernel takes f32")]
            let output = shaped(drive, options(kind, [bias as f32, 0.0, 1.0]), &input);
            for (output, input) in output.into_iter().zip(input) {
                let driven = f64::from(input) * gain + bias;
                if let Some(before) = before {
                    let step: f64 = driven - before;
                    let mean = (0..2000_u16)
                        .map(|place| before + step * (f64::from(place) + 0.5) / 2000.0)
                        .map(|x| curve_of(kind, x))
                        .sum::<f64>()
                        / 2000.0;
                    let error = (f64::from(output) - (mean - curve_of(kind, bias))).abs();
                    assert!(
                        error < 3e-4,
                        "{kind:?}: {error} from {before} to {driven} at {drive} dB"
                    );
                }
                before = Some(driven);
            }
        }
    }
}

#[test]
fn fewer_bits_round_the_level_to_even_steps() {
    let input = sine(441.0, 0.9);
    for (drive, steps) in [(0.0, 128.0), (6.020_6, 64.0), (36.0, 128.0 / 63.095_734)] {
        let output = shaped(drive, options(Kind::Bits, [0.0, 0.0, 1.0]), &input);
        for (output, input) in output.iter().zip(&input) {
            let level = output * steps;
            assert!((level - level.round()).abs() < 1e-3, "{output} is no step");
            assert!((output - input).abs() <= 0.501 / steps);
        }
        for bias in [-1.0, 0.5, 1.0_f32] {
            let output = shaped(drive, options(Kind::Bits, [bias, 0.0, 1.0]), &input);
            for (output, input) in output.iter().zip(&input) {
                let level = output * steps;
                assert!((level - level.round()).abs() < 1e-3, "{output} is no step");
                let wanted = input + 0.5 * bias / steps;
                assert!((output - wanted).abs() <= 0.501 / steps, "a bias of {bias}");
            }
        }
    }
}

/// A signal that stands still goes through the plain curve.
#[test]
fn a_bent_wave_has_the_levels_that_the_sound_settles_at() {
    let drive = Drive::new(14.0).unwrap();
    for (kind, bias) in Kind::ALL
        .into_iter()
        .flat_map(|kind| [(kind, 0.0), (kind, 0.4)])
    {
        let wave = BentWave::new(kind, drive, Bias::new(bias).unwrap());
        let rest = match kind {
            Kind::Bits => 0.0,
            _ => wave.output(0.0),
        };
        for sample in [-0.9, -0.31, -0.02, 0.17, 0.66] {
            let sound = shaped(14.0, options(kind, [bias, 0.0, 1.0]), &[sample; 256])[255];
            let drawn = wave.output(sample) - rest;
            assert!(
                (sound - drawn).abs() < 1e-5,
                "{kind:?}, {bias}: {sound} {drawn}"
            );
        }
    }
    let wave = BentWave::new(Kind::Rate, Drive::new(12.041_2).unwrap(), Bias::MIN);
    let frames = [0.0, 3.0, 5.0, 11.9].map(|frame| wave.sounding(frame).round());
    assert_eq!(frames, [0.0, 0.0, 4.0, 8.0]);
}

#[test]
fn a_lower_rate_repeats_its_samples() {
    #[expect(clippy::cast_precision_loss, reason = "the test needs few frames")]
    let input: Vec<f32> = (0..4000).map(|frame| frame as f32 / 4000.0).collect();
    let changes = |drive| {
        let output = shaped(drive, options(Kind::Rate, [0.0, 0.0, 1.0]), &input);
        assert!(
            output
                .iter()
                .zip(&input)
                .all(|(output, input)| output <= input)
        );
        output.windows(2).filter(|pair| pair[0] < pair[1]).count()
    };
    assert_eq!(changes(0.0), 3999);
    assert!(changes(6.020_6).abs_diff(2000) <= 1);
    assert!(changes(36.0).abs_diff(63) <= 1);
}

#[test]
fn the_tone_turns_the_level_around_1000_hz() {
    let level = 0.01;
    for tone in [-12.0, -5.0, 3.0, 12.0_f32] {
        for (hertz, share) in [(30.0, -1.0), (1000.0, 0.0), (18_000.0, 1.0)] {
            let input = sine(hertz, level);
            let gain = |tone| {
                let output = shaped(0.0, options(Kind::Soft, [0.0, tone, 1.0]), &input);
                decibels(amplitude(&output, hertz) / level)
            };
            let difference = gain(tone) - gain(0.0);
            let expected = share * f64::from(tone);
            assert!(
                (difference - expected).abs() < 0.35,
                "{difference} dB at {hertz} Hz for {tone} dB"
            );
        }
    }
}

/// Returns the left channel of a distortion that plays `before` with its defaults and then
/// `input` with `options`.
fn changed(options: Options, before: &[f32], input: &[f32]) -> Vec<f32> {
    let mut kernel = Distortion::new(Drive::new(0.0).unwrap());
    let (mut left, mut right) = (before.to_vec(), before.to_vec());
    kernel.process(&mut left, &mut right);
    kernel.set_options(options);
    let (mut left, mut right) = (input.to_vec(), input.to_vec());
    kernel.process(&mut left, &mut right);
    assert_eq!(left, right);
    left
}

#[test]
fn a_tone_that_leaves_0_db_starts_from_the_sound_and_not_from_silence() {
    let level = 0.01;
    for tone in [-12.0, 6.0, 12.0_f32] {
        let options = options(Kind::Soft, [0.0, tone, 1.0]);
        let output = changed(options, &[level; 256], &[level; 256]);
        let end = level * 10.0_f32.powf(-tone / 20.0);
        let (low, high) = (level.min(end) - 1e-4, level.max(end) + 1e-4);
        assert!(
            output.iter().all(|sample| (low..high).contains(sample)),
            "{tone} dB: {output:?}"
        );
        assert!((output[255] - end).abs() < 1e-4, "{tone} dB");
    }
}

#[test]
fn a_mix_that_leaves_1_starts_from_the_last_input() {
    let level = 0.01;
    for kind in [Kind::Soft, Kind::Tube] {
        for tone in [0.0, 0.001] {
            let options = options(kind, [0.0, tone, 0.0]);
            let output = changed(options, &[level; 256], &[level; 256]);
            assert!(
                output.iter().all(|sample| (sample - level).abs() < 2e-5),
                "{kind:?}: {output:?}"
            );
        }
    }
}

#[test]
fn a_mix_adds_the_input_without_a_loss_beside_a_small_distorted_signal() {
    for hertz in [100.0, 5000.0, 15_000.0] {
        let input = sine(hertz, 0.01);
        let whole = shaped(0.0, options(Kind::Hard, [0.0, 0.0, 1.0]), &input);
        for mix in [0.0, 0.3, 0.5] {
            let mixed = shaped(0.0, options(Kind::Hard, [0.0, 0.0, mix]), &input);
            for (mixed, whole) in mixed.iter().zip(&whole).skip(1) {
                assert!(
                    (mixed - whole).abs() < 1e-6,
                    "{mixed} for {whole} at {hertz} Hz"
                );
            }
        }
    }
}

/// The input that a mix adds is the mean of two samples, as at the output of the curve.
#[test]
fn a_mix_is_the_sum_of_both_signals_by_their_shares() {
    let input = sine(440.0, 0.8);
    for kind in [Kind::Soft, Kind::Hard, Kind::SineFold] {
        for bias in [0.0, 0.4] {
            let whole = shaped(20.0, options(kind, [bias, 0.0, 1.0]), &input);
            for mix in [0.0, 0.3, 0.7] {
                let mixed = shaped(20.0, options(kind, [bias, 0.0, mix]), &input);
                for frame in 1..input.len() {
                    let dry = f32::midpoint(input[frame], input[frame - 1]);
                    let expected = mix * whole[frame] + (1.0 - mix) * dry;
                    assert!(
                        (mixed[frame] - expected).abs() < 1e-5,
                        "{kind:?} {bias} {mix}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_level_after_each_kind_and_option_gives_the_sound_of_a_second_pass() {
    let input = sine(440.0, 0.8);
    for kind in Kind::ALL {
        for settings in [[0.0, 0.0, 1.0], [0.4, 0.0, 1.0], [0.4, 5.0, 0.6]] {
            let run = |is_common: bool| {
                let mut kernel = Distortion::with_options(
                    Drive::new(12.0).unwrap(),
                    options(kind, [0.0, 0.0, 1.0]),
                );
                let mut level = StereoGain::new(0.5, 0.25);
                let (mut left, mut right) = (input.clone(), input.clone());
                for (left, right) in left.chunks_mut(TICK).zip(right.chunks_mut(TICK)) {
                    kernel.set_options(options(kind, settings));
                    if is_common {
                        kernel.process_with_level(&mut level, left, right);
                    } else {
                        kernel.process(left, right);
                        level.process(left, right);
                    }
                }
                [left, right]
            };
            for (common, expected) in run(true).iter().zip(&run(false)) {
                for (common, expected) in common.iter().zip(expected) {
                    assert!((common - expected).abs() < 1e-5, "{kind:?} {settings:?}");
                }
            }
        }
    }
}

/// A fade ends with the sound of the new kind, whose state then depends on its input alone.
#[test]
fn a_rate_that_comes_back_holds_the_present_sample_first() {
    let kind = |kind| options(kind, [0.0, 0.0, 1.0]);
    let mut kernel = Distortion::with_options(Drive::new(36.0).unwrap(), kind(Kind::Rate));
    let mut play = |settings, level| {
        kernel.set_options(settings);
        let (mut left, mut right) = ([level; 1024], [level; 1024]);
        kernel.process(&mut left, &mut right);
        left
    };
    assert_eq!(play(kind(Kind::Rate), 0.1), [0.1; 1024]);
    play(kind(Kind::Hard), 0.1);
    let hard = play(kind(Kind::Hard), 0.005)[1023];
    let back = play(kind(Kind::Rate), 0.005);
    let (low, high) = (0.005_f32.min(hard) - 1e-6, 0.005_f32.max(hard) + 1e-6);
    assert!(back.iter().all(|sample| (low..high).contains(sample)));
    assert_eq!(back[1023], 0.005);
}

#[test]
fn silence_stays_silent_with_every_setting() {
    for kind in Kind::ALL {
        for bias in [-1.0, -0.3, 0.8, 1.0] {
            let options = options(kind, [bias, 6.0, 0.7]);
            let mut kernel = Distortion::with_options(Drive::new(30.0).unwrap(), options);
            let (mut left, mut right) = ([0.0; 3 * TICK], [0.0; 3 * TICK]);
            kernel.process(&mut left, &mut right);
            let peak = left
                .iter()
                .chain(&right)
                .fold(0.0_f32, |peak, x| peak.max(x.abs()));
            assert!(peak < 1e-6, "{kind:?} with a bias of {bias} plays {peak}");
        }
    }
}

#[test]
fn a_new_kind_fades_in_without_a_jump() {
    let input = sine(100.0, 0.5);
    let steps = |signal: &[f32]| {
        let steps = signal.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        steps.fold(0.0, f32::max)
    };
    for old in CURVES {
        for new in CURVES {
            let settings = [0.2, 3.0, 0.8];
            let mut kernel =
                Distortion::with_options(Drive::new(6.0).unwrap(), options(old, settings));
            let (mut left, mut right) = (input.clone(), input.clone());
            let largest =
                [old, new].map(|kind| steps(&shaped(6.0, options(kind, settings), &input)[64..]));
            for (block, (left, right)) in left
                .chunks_mut(TICK)
                .zip(right.chunks_mut(TICK))
                .enumerate()
            {
                if block == 40 {
                    kernel.set_options(options(new, settings));
                }
                kernel.process(left, right);
            }
            let after = shaped(6.0, options(new, settings), &input);
            for (left, after) in left[3000..].iter().zip(&after[3000..]) {
                assert!((left - after).abs() < 1e-5, "{old:?} to {new:?}");
            }
            let step = steps(&left[64..]);
            let limit = 1.5 * largest[0].max(largest[1]) + 0.01;
            assert!(step < limit, "{old:?} to {new:?} jumps by {step}");
        }
    }
}

#[test]
fn settings_that_come_back_give_the_bits_of_the_plain_curve() {
    let input = sine(300.0, 0.9);
    let run = |changes: bool| {
        let mut kernel = distortion(9.0);
        let (mut left, mut right) = (input.clone(), input.clone());
        for (block, (left, right)) in left
            .chunks_mut(TICK)
            .zip(right.chunks_mut(TICK))
            .enumerate()
        {
            match block {
                10 if changes => kernel.set_options(options(Kind::Fold, [0.5, -6.0, 0.2])),
                40 if changes => kernel.set_options(Options::PLAIN),
                _ => {}
            }
            kernel.process(left, right);
        }
        left.split_off(80 * TICK)
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn every_setting_gives_the_same_result_for_any_split() {
    for kind in Kind::ALL {
        assert_splits_change_nothing(|| {
            let mut kernel = distortion(3.0);
            kernel.set(Drive::new(20.0).unwrap());
            kernel.set_options(options(kind, [0.4, 5.0, 0.6]));
            move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
        });
    }
}

#[test]
fn a_distortion_stays_finite_with_random_settings() {
    let mut kernel = distortion(0.0);
    assert_stays_finite(|random, left, right| {
        kernel.set(Drive::new(random.between(0.0, 36.0)).unwrap());
        let kind = Kind::ALL[usize::from(random.word().to_le_bytes()[0] % 8)];
        let settings = [
            random.between(-1.0, 1.0),
            random.between(-12.0, 12.0),
            random.between(0.0, 1.0),
        ];
        kernel.set_options(options(kind, settings));
        kernel.process(left, right);
    });
}

/// Prints the aliases below 10 kHz of a sine of 1,245 Hz with 20 dB of drive, beside the whole
/// signal, and those of the curve without antialiasing.
#[test]
#[expect(clippy::cast_possible_truncation, reason = "the spectrum takes f32")]
fn the_aliases_of_each_curve_have_less_power_than_without_antialiasing() {
    let input = sine(1245.0, 1.0);
    let harmonics: Vec<f64> = (0..9_u8).map(|n| f64::from(n) * 1245.0).collect();
    let share = |signal: &[f32]| {
        let spectrum = Spectrum::new(signal);
        let all = spectrum.power(20.0..20_000.0, &[]);
        10.0 * (spectrum.power(20.0..10_000.0, &harmonics) / all).log10()
    };
    for (kind, least) in CURVES.into_iter().zip([10.0; 6]) {
        let plain: Vec<f32> = input
            .iter()
            .map(|sample| curve_of(kind, 10.0 * f64::from(*sample)) as f32)
            .collect();
        let options = options(kind, [0.0, 0.0, 1.0]);
        let (plain, output) = (share(&plain), share(&shaped(20.0, options, &input)));
        println!("{kind:?}: {output:.1} dB, and {plain:.1} dB without antialiasing");
        assert!(
            plain - output >= least,
            "{kind:?}: {output} dB and {plain} dB"
        );
    }
    for kind in [Kind::Bits, Kind::Rate] {
        let output = share(&shaped(20.0, options(kind, [0.0, 0.0, 1.0]), &input));
        println!("{kind:?}: {output:.1} dB");
    }
}
