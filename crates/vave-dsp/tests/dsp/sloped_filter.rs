use core::f64::consts::PI;

use vave_dsp::filter::{Cutoff, Filter, Output, Resonance, Response, SlopedFilter};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    response,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = vave_dsp::TICK_FRAMES as usize;

fn set(filter: &mut SlopedFilter, response: Response, cutoff: f32, resonance: f32) {
    let cutoff = Cutoff::new(cutoff).unwrap();
    filter.set(response, cutoff, Resonance::new(resonance).unwrap());
}

fn filter(response: Response, cutoff: f32, resonance: f32) -> SlopedFilter {
    let (cutoff, resonance) = (Cutoff::new(cutoff), Resonance::new(resonance));
    SlopedFilter::new(response, cutoff.unwrap(), resonance.unwrap())
}

/// Returns the gain in decibels of the analogue filter whose frequencies the trapezoidal
/// rule maps onto those below half the sample rate.
fn analytic_gain(response: Response, cutoff: f32, resonance: f32, hertz: f64) -> f64 {
    let ratio = (PI * hertz / SAMPLE_RATE).tan() / (PI * f64::from(cutoff) / SAMPLE_RATE).tan();
    let square = ratio * ratio;
    let one_pole = 1.0 / ratio.hypot(1.0);
    let stage = |resonance: f64| 1.0 / (1.0 - square).hypot(ratio / resonance);
    let first = stage(f64::from(resonance));
    decibels(match response {
        Response::Low6 => one_pole,
        Response::High6 => ratio * one_pole,
        Response::Low12 => first,
        Response::Band => ratio / f64::from(resonance) * first,
        Response::High12 => square * first,
        Response::Low24 => first * stage(1.0),
        Response::High24 => square * square * first * stage(1.0),
        _ => f64::NAN,
    })
}

#[test]
fn every_response_is_the_analytic_one() {
    for cutoff in [100.0, 1000.0, 8000.0] {
        for resonance in [0.5, 2.0, 20.0] {
            for response in Response::ALL {
                let mut filter = filter(response, cutoff, resonance);
                response::Response::of(400, |left, right| filter.process(left, right))
                    .assert_matches(
                        |hertz| analytic_gain(response, cutoff, resonance, hertz),
                        0.1,
                    );
            }
        }
    }
}

#[test]
fn the_state_is_small() {
    assert!(
        size_of::<SlopedFilter>() <= 112,
        "{}",
        size_of::<SlopedFilter>()
    );
}

#[test]
fn the_responses_of_one_stage_have_the_bits_of_the_plain_filter() {
    let mut random = Random::new(7);
    for (response, output) in [
        (Response::Low12, Output::Low),
        (Response::Band, Output::Band),
        (Response::High12, Output::High),
    ] {
        let mut sloped = filter(response, 300.0, 4.0);
        let mut plain = Filter::new(
            output,
            Cutoff::new(300.0).unwrap(),
            Resonance::new(4.0).unwrap(),
        );
        for cutoff in [300.0, 5000.0, 5000.0, 80.0] {
            set(&mut sloped, response, cutoff, 0.7);
            plain.set(
                output,
                Cutoff::new(cutoff).unwrap(),
                Resonance::new(0.7).unwrap(),
            );
            let (mut left, mut right) = ([0.0; 77], [0.0; 77]);
            random.fill(&mut left);
            random.fill(&mut right);
            let mut others = (left, right);
            sloped.process(&mut left, &mut right);
            plain.process(&mut others.0, &mut others.1);
            assert_eq!((left, right), others, "{response:?}");
        }
    }
}

#[test]
fn a_split_during_a_change_changes_nothing() {
    for from in Response::ALL {
        for to in Response::ALL {
            assert_splits_change_nothing(|| {
                let mut filter = filter(from, 100.0, 5.0);
                set(&mut filter, to, 9000.0, 0.5);
                move |left: &mut [f32], right: &mut [f32]| filter.process(left, right)
            });
        }
    }
}

#[test]
fn one_channel_sounds_like_the_left_one_of_two() {
    let mut random = Random::new(3);
    for from in Response::ALL {
        for to in Response::ALL {
            let mut stereo = filter(from, 300.0, 4.0);
            set(&mut stereo, to, 5000.0, 0.7);
            let mut mono = stereo.clone();
            for length in [5, 128, 1, 277] {
                let mut left = vec![0.0; length];
                random.fill(&mut left);
                let mut samples = left.clone();
                stereo.process(&mut left, &mut vec![0.0; length]);
                mono.process_mono(&mut samples);
                assert_eq!(samples, left, "{from:?} to {to:?}, {length} frames");
            }
        }
    }
}

/// A tone in the passband or the stopband goes over into the new response without a step
/// that is much larger than those of both sounds, and the new response then sounds as if it
/// had been there all along.
#[test]
fn a_new_response_fades_in_without_a_jump() {
    for hertz in [110.0, 3000.0] {
        let input: Vec<f32> = (0..200 * TICK)
            .map(|frame| {
                let frame = u16::try_from(frame).unwrap();
                #[expect(clippy::cast_possible_truncation, reason = "the filter takes f32")]
                let sample = (2.0 * PI * hertz * f64::from(frame) / SAMPLE_RATE).sin() as f32;
                sample
            })
            .collect();
        let play = |from: Response, to: Response| {
            let mut filter = filter(from, 500.0, 2.0);
            let (mut left, mut right) = (input.clone(), input.clone());
            for (tick, (left, right)) in left
                .chunks_mut(TICK)
                .zip(right.chunks_mut(TICK))
                .enumerate()
            {
                if tick == 100 {
                    set(&mut filter, to, 500.0, 2.0);
                }
                filter.process(left, right);
            }
            left
        };
        let largest = |signal: &[f32]| {
            signal[90 * TICK..]
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0, f32::max)
        };
        for from in Response::ALL {
            for to in Response::ALL {
                let (steady, target) = (play(from, from), play(to, to));
                let changed = play(from, to);
                let limit = 1.3 * largest(&steady).max(largest(&target));
                let step = largest(&changed);
                assert!(
                    step < limit,
                    "{from:?} to {to:?} at {hertz} Hz: {step}, {limit}"
                );
                for (changed, target) in changed[190 * TICK..].iter().zip(&target[190 * TICK..]) {
                    assert!((changed - target).abs() < 1e-3, "{from:?} to {to:?}");
                }
            }
        }
    }
}

#[test]
fn jumping_parameters_keep_it_finite_and_it_then_falls_silent() {
    for response in Response::ALL {
        let mut filter = filter(response, 1000.0, 2.0);
        assert_stays_finite(|random, left, right| {
            let response = Response::ALL[usize::try_from(random.word() >> 16).unwrap() % 7];
            let cutoff = random.between(20.0, 20_000.0);
            set(&mut filter, response, cutoff, random.between(0.5, 40.0));
            filter.process(left, right);
        });
        set(&mut filter, response, 20.0, 40.0);
        assert_falls_to(1e-6, 25, |left, right| filter.process(left, right));
    }
}
