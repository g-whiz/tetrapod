use core::f64::consts::TAU;

use super::{SAMPLE_RATE, decibels};

const BLOCK: usize = 128;

/// The answer of a linear stereo kernel to one impulse, from which its gain at
/// any frequency follows.
pub(crate) struct Response(Vec<f32>);

impl Response {
    /// Sends an impulse of 1 to the left and one of -0.5 to the right channel
    /// and records `blocks` blocks of 128 frames.
    ///
    /// Panics when the two channels do not answer in the same way, which a
    /// kernel that mixes or swaps them does, or one that is not linear. Panics
    /// too when the answer has not yet ended.
    pub(crate) fn of(blocks: usize, mut process: impl FnMut(&mut [f32], &mut [f32])) -> Self {
        let mut answer = Vec::with_capacity(blocks * BLOCK);
        for block in 0..blocks {
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            if block == 0 {
                (left[0], right[0]) = (1.0, -0.5);
            }
            process(&mut left, &mut right);
            for (left, right) in left.iter().zip(right) {
                assert!(
                    (left + 2.0 * right).abs() < 1e-6,
                    "the channels differ, {left} on the left and {right} on the right"
                );
            }
            answer.extend(left);
        }
        let end = answer[answer.len() - BLOCK..]
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(end < 1e-6, "the answer is still {end} at its end");
        let quiet = answer.iter().rev().take_while(|sample| sample.abs() < 1e-9);
        answer.truncate(answer.len() - quiet.count());
        Self(answer)
    }

    /// Returns the gain at `hertz` in decibels.
    pub(crate) fn decibels(&self, hertz: f64) -> f64 {
        let (sin, cos) = (TAU * hertz / SAMPLE_RATE).sin_cos();
        let (mut real, mut imaginary) = (0.0, 0.0);
        for sample in self.0.iter().rev() {
            (real, imaginary) = (
                real * cos + imaginary * sin + f64::from(*sample),
                imaginary * cos - real * sin,
            );
        }
        decibels(real.hypot(imaginary))
    }

    /// Checks the gain against `expected`, in decibels, at 60 frequencies from 20
    /// Hz to 18,000 Hz, wherever `expected` is above -60 dB.
    pub(crate) fn assert_matches(&self, expected: impl Fn(f64) -> f64, tolerance: f64) {
        for step in 0..60 {
            let hertz = 20.0 * 900.0_f64.powf(f64::from(step) / 59.0);
            let (actual, expected) = (self.decibels(hertz), expected(hertz));
            assert!(
                expected < -60.0 || (actual - expected).abs() <= tolerance,
                "the gain at {hertz:.1} Hz is {actual:.3} dB instead of {expected:.3} dB"
            );
        }
    }
}

fn smoother(mut coefficient: f32) -> impl FnMut(&mut [f32], &mut [f32]) {
    coefficient = 1.0 - coefficient;
    let mut state = [0.0; 2];
    move |left, right| {
        for (channel, state) in [left, right].into_iter().zip(&mut state) {
            for sample in channel {
                *state += coefficient * (*sample - *state);
                *sample = *state;
            }
        }
    }
}

fn smoother_gain(coefficient: f64) -> impl Fn(f64) -> f64 {
    move |hertz| {
        let cos = (TAU * hertz / SAMPLE_RATE).cos();
        let below = 1.0 - 2.0 * coefficient * cos + coefficient * coefficient;
        decibels((1.0 - coefficient) / below.sqrt())
    }
}

#[test]
fn a_smoother_has_its_analytic_response() {
    Response::of(20, smoother(0.95)).assert_matches(smoother_gain(0.95), 0.001);
}

#[test]
#[should_panic(expected = "the gain at 20.0 Hz is")]
fn a_wrong_gain_is_detected() {
    let mut smooth = smoother(0.95);
    let louder = |left: &mut [f32], right: &mut [f32]| {
        smooth(left, right);
        left.iter_mut()
            .chain(right)
            .for_each(|sample| *sample *= 1.02);
    };
    Response::of(20, louder).assert_matches(smoother_gain(0.95), 0.1);
}

#[test]
#[should_panic(expected = "Hz is")]
fn a_wrong_cutoff_is_detected() {
    Response::of(20, smoother(0.95)).assert_matches(smoother_gain(0.948), 0.1);
}

#[test]
#[should_panic(expected = "the channels differ")]
fn swapped_channels_are_detected() {
    Response::of(1, |left, right| left.swap_with_slice(right));
}

#[test]
#[should_panic(expected = "the channels differ")]
fn a_kernel_that_is_not_linear_is_detected() {
    Response::of(1, |left, right| {
        for sample in left.iter_mut().chain(right) {
            *sample -= 0.1 * *sample * *sample * *sample;
        }
    });
}

#[test]
#[should_panic(expected = "the answer is still")]
fn a_recording_that_is_too_short_is_detected() {
    Response::of(2, smoother(0.99));
}
