use core::f64::consts::TAU;

use vave_dsp::limiter::Limiter;

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing,
    stability::assert_falls_to,
};

const CEILING: f32 = Limiter::CEILING;

fn assert_within_ceiling(left: &[f32], right: &[f32]) {
    for sample in left.iter().chain(right) {
        assert!((-CEILING..=CEILING).contains(sample), "{sample}");
    }
}

/// Returns the gain of each of the next frames for a quiet constant input.
fn gains(limiter: &mut Limiter, frames: usize) -> Vec<f32> {
    let (mut left, mut right) = (vec![0.25; frames], vec![0.0; frames]);
    limiter.process(&mut left, &mut right);
    left.iter().map(|sample| 4.0 * sample).collect()
}

#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn sine(hertz: f64, level: f64, frames: u32) -> Vec<f32> {
    (0..frames)
        .map(|frame| (level * (TAU * hertz / SAMPLE_RATE * f64::from(frame)).sin()) as f32)
        .collect()
}

#[test]
fn a_signal_up_to_the_ceiling_passes_unchanged() {
    let mut random = Random::new(11);
    let mut limiter = Limiter::new();
    for _ in 0..100 {
        let mut left = [0.0; 128];
        random.fill(&mut left);
        left = left.map(|sample| sample * CEILING);
        left[5] = -CEILING;
        let mut right = left.map(|sample| -sample);
        let (before_left, before_right) = (left, right);
        limiter.process(&mut left, &mut right);
        assert_eq!(left.map(f32::to_bits), before_left.map(f32::to_bits));
        assert_eq!(right.map(f32::to_bits), before_right.map(f32::to_bits));
    }
}

#[test]
fn the_first_loud_frame_lands_on_the_ceiling() {
    for level in [0.9, 1.0, 2.0, 100.0] {
        let (mut left, mut right) = ([0.1, -level, 0.1], [0.1, 0.5 * level, 0.1]);
        Limiter::new().process(&mut left, &mut right);
        assert_eq!(left[0].to_bits(), 0.1_f32.to_bits());
        assert!((left[1] + CEILING).abs() < 1e-5, "{}", left[1]);
        assert!((right[1] - 0.5 * CEILING).abs() < 1e-5, "{}", right[1]);
        let gain = CEILING / level;
        assert!((left[2] / 0.1 - gain).abs() < 0.001, "{}", left[2]);
        assert_eq!(left[2].to_bits(), right[2].to_bits());
    }
}

#[test]
fn the_gain_recovers_with_its_time_constant_and_then_completely() {
    let mut limiter = Limiter::new();
    limiter.process(&mut [2.0 * CEILING], &mut [0.0]);
    let gains = gains(&mut limiter, 200_000);
    let after_100_ms = 1.0 - 0.5 * (-1.0_f32).exp();
    assert!(
        (gains[4411] - after_100_ms).abs() < 0.000_1,
        "{}",
        gains[4411]
    );
    assert!(gains.is_sorted());
    assert_eq!(gains[199_999].to_bits(), 1.0_f32.to_bits());
}

#[test]
fn the_gain_recovers_during_silence() {
    let mut limiter = Limiter::new();
    limiter.process(&mut [2.0 * CEILING], &mut [0.0]);
    let mut silence = vec![0.0; 8824];
    let (left, right) = silence.split_at_mut(4412);
    limiter.process(left, right);
    let gain = gains(&mut limiter, 1)[0];
    let expected = 1.0 - 0.5 * (-1.0_f32).exp();
    assert!((gain - expected).abs() < 0.000_2, "{gain}");
}

#[test]
fn the_gain_falls_as_far_as_the_peak_demands() {
    for peak in [1e4, 1e5, 1e6] {
        let mut limiter = Limiter::new();
        limiter.process(&mut [peak], &mut [0.0]);
        let gain = gains(&mut limiter, 1)[0];
        let recovered = 1.0 / 4411.0;
        assert!(
            (gain - CEILING / peak - recovered).abs() < 0.000_002,
            "{gain} after {peak}"
        );
    }
}

#[test]
fn no_input_exceeds_the_ceiling() {
    let extremes = [
        f32::MAX,
        f32::MIN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        -f32::NAN,
        f32::MIN_POSITIVE,
        f32::from_bits(1),
        -0.0,
        CEILING.next_up(),
        -CEILING.next_up(),
        1e7,
    ];
    let mut random = Random::new(12);
    let mut limiter = Limiter::new();
    for round in 0..100_000_u32 {
        let length = 1 + usize::try_from(random.word() >> 27).unwrap();
        let mut slices = [vec![0.0; length], vec![0.0; length]];
        for sample in slices.iter_mut().flatten() {
            let word = random.word();
            *sample = match round % 4 {
                0 => f32::from_bits(word),
                1 => 1000.0 * random.sample(),
                2 => extremes[usize::try_from(word >> 8).unwrap() % extremes.len()],
                _ if word >> 27 == 0 => f32::from_bits(random.word()),
                _ => 2.0 * random.sample(),
            };
        }
        let [left, right] = &mut slices;
        limiter.process(left, right);
        assert_within_ceiling(left, right);
    }
}

#[test]
fn every_scale_from_the_smallest_to_the_largest_stays_within_the_ceiling() {
    for exponent in 0..255_u32 {
        for fraction in [0, 1, 0x2a_aaaa, 0x40_0000, 0x7f_ffff] {
            let level = f32::from_bits(exponent << 23 | fraction);
            let mut limiter = Limiter::new();
            let (mut left, mut right) = ([level, 0.5, -level], [-0.3 * level, level, 0.5]);
            limiter.process(&mut left, &mut right);
            assert_within_ceiling(&left, &right);
        }
    }
}

#[test]
fn a_sample_that_is_not_finite_becomes_silent_and_leaves_no_trace() {
    for fault in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (mut left, mut right) = ([0.5, fault, 0.5, fault], [0.25, 0.25, fault, fault]);
        Limiter::new().process(&mut left, &mut right);
        assert_eq!(left, [0.5, 0.0, 0.5, 0.0]);
        assert_eq!(right, [0.25, 0.25, 0.0, 0.0]);
    }
    let mut limiter = Limiter::new();
    let (mut left, mut right) = ([f32::NAN, 0.5], [2.0 * CEILING, 0.5]);
    limiter.process(&mut left, &mut right);
    assert_eq!((left[0], right[0]), (0.0, CEILING));
    assert!((left[1] - 0.25).abs() < 0.000_1, "{}", left[1]);
}

#[test]
fn the_gain_recovers_from_the_largest_number() {
    let mut limiter = Limiter::new();
    limiter.process(&mut [f32::MAX], &mut [f32::MIN]);
    let gains = gains(&mut limiter, 200_000);
    assert_eq!(gains[199_999].to_bits(), 1.0_f32.to_bits());
}

#[test]
fn frames_that_only_one_slice_has_become_silent() {
    let (mut left, mut right) = ([0.5; 7], [0.5; 5]);
    Limiter::new().process(&mut left, &mut right);
    assert_eq!(left, [0.5, 0.5, 0.5, 0.5, 0.5, 0.0, 0.0]);
    assert_eq!(right, [0.5; 5]);
    let (mut left, mut right) = ([0.5; 1], [9.0; 3]);
    Limiter::new().process(&mut left, &mut right);
    assert!((right[0] - CEILING).abs() < 1e-5, "{}", right[0]);
    assert_eq!(right[1..], [0.0, 0.0]);
}

#[test]
fn a_limiter_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut limiter = Limiter::new();
        let mut frame = 0_u32;
        move |left: &mut [f32], right: &mut [f32]| {
            for sample in left.iter_mut() {
                frame += 1;
                *sample *= if frame.is_multiple_of(97) {
                    f32::INFINITY
                } else {
                    3.0
                };
            }
            limiter.process(left, right);
        }
    });
}

#[test]
fn a_limiter_falls_silent_with_its_input() {
    let mut limiter = Limiter::new();
    limiter.process(&mut [1000.0; 64], &mut [1000.0; 64]);
    assert_falls_to(0.0, 0, |left, right| limiter.process(left, right));
}

/// Returns the level of everything beside the sine of `hertz`, relative to it.
fn distortion(signal: &[f32], hertz: f64) -> f64 {
    let rest = Spectrum::new(signal).power(20.0..20_000.0, &[hertz]);
    decibels((2.0 * rest).sqrt() / amplitude(signal, hertz))
}

#[test]
fn a_loud_bass_is_distorted_far_less_than_by_a_plain_clip() {
    const FRAMES: u32 = 60_000;
    const SETTLED: usize = FRAMES as usize - 32_768;
    for (over, limit) in [(3.0, -36.0), (6.0, -30.0), (12.0, -22.0)] {
        for hertz in [40.0, 55.0, 110.0, 220.0] {
            let level = f64::from(CEILING) * 10.0_f64.powf(over / 20.0);
            let mut limited = sine(hertz, level, FRAMES);
            let clipped: Vec<f32> = limited
                .iter()
                .map(|sample| sample.clamp(-CEILING, CEILING))
                .collect();
            let mut silence = vec![0.0; limited.len()];
            Limiter::new().process(&mut limited, &mut silence);
            let limited = distortion(&limited[SETTLED..], hertz);
            let clipped = distortion(&clipped[SETTLED..], hertz);
            println!(
                "{hertz} Hz at {over} dB above the ceiling: {limited:.1} dB, clipped {clipped:.1} dB"
            );
            assert!(limited < limit, "{limited} dB");
            assert!(
                limited < clipped - 13.0,
                "{limited} dB, clipped {clipped} dB"
            );
        }
    }
}

#[test]
fn the_state_of_a_limiter_is_small() {
    assert!(size_of::<Limiter>() <= 8);
}
