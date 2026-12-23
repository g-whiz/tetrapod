use super::random::Random;

const TICK: usize = vave_dsp::TICK_FRAMES as usize;
const TICKS_PER_SECOND: u32 = 1379;

/// Checks that the output of a kernel stays finite while its parameters jump.
///
/// `process` sets every parameter to a random value and then processes one slice
/// of 32 frames. The input is one second each of silence, of numbers near zero
/// that an `f32` holds with fewer digits, and of a square wave at full scale, and
/// then 60 seconds of noise at full scale.
pub(crate) fn assert_stays_finite(mut process: impl FnMut(&mut Random, &mut [f32], &mut [f32])) {
    let mut random = Random::new(0xf1a7);
    for tick in 0..63 * TICKS_PER_SECOND {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        match tick / TICKS_PER_SECOND {
            0 => {}
            1 => {
                random.fill(&mut left);
                random.fill(&mut right);
                let samples = left.iter_mut().chain(&mut right);
                samples.for_each(|sample| *sample *= f32::MIN_POSITIVE);
            }
            2 => {
                left = [if tick % 2 == 0 { 1.0 } else { -1.0 }; TICK];
                right = left;
            }
            _ => {
                random.fill(&mut left);
                random.fill(&mut right);
            }
        }
        process(&mut random, &mut left, &mut right);
        assert!(
            left.iter().chain(&right).all(|sample| sample.is_finite()),
            "the output is not finite after {tick} ticks"
        );
    }
}

/// Checks that the output of a kernel is at most `limit` from `seconds` seconds
/// after its input has stopped. With a limit of 0, it has to be exactly 0.
pub(crate) fn assert_falls_to(
    limit: f32,
    seconds: u32,
    mut process: impl FnMut(&mut [f32], &mut [f32]),
) {
    for tick in 0..(seconds + 1) * TICKS_PER_SECOND {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        process(&mut left, &mut right);
        if tick >= seconds * TICKS_PER_SECOND {
            for sample in left.iter().chain(&right) {
                assert!(sample.abs() <= limit, "the output is still {sample}");
            }
        }
    }
}

fn leaky_sum(sum: &mut [f32; 2], gain: f32, left: &mut [f32], right: &mut [f32]) {
    for (channel, sum) in [left, right].into_iter().zip(sum) {
        for sample in channel {
            *sum = *sum * gain + *sample;
            *sample = *sum;
        }
    }
}

#[test]
fn a_stable_kernel_passes_and_falls_silent() {
    let mut sum = [0.0; 2];
    assert_stays_finite(|random, left, right| {
        leaky_sum(&mut sum, random.between(0.0, 0.99), left, right);
    });
    assert!(sum[0] != 0.0);
    assert_falls_to(1e-6, 1, |left, right| {
        leaky_sum(&mut sum, 0.99, left, right);
    });
}

#[test]
#[should_panic(expected = "the output is not finite")]
fn a_kernel_that_is_unstable_at_one_end_of_its_range_is_detected() {
    let mut sum = [0.0; 2];
    assert_stays_finite(|random, left, right| {
        leaky_sum(&mut sum, random.between(0.8, 1.3), left, right);
    });
}

#[test]
#[should_panic(expected = "the output is not finite after 0 ticks")]
fn a_division_by_a_silent_input_is_detected() {
    assert_stays_finite(|_, left, _| {
        let peak = left
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        for sample in left {
            *sample /= peak;
        }
    });
}

#[test]
#[should_panic(expected = "the output is still 0.25")]
fn an_output_that_does_not_reach_zero_is_detected() {
    assert_falls_to(0.0, 1, |_, right| right.fill(0.25));
}
