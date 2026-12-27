use core::f64::consts::TAU;

use vave_dsp::delay::{Delay, Feedback, Time};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = vave_dsp::TICK_FRAMES as usize;
const BLOCK: usize = 128;
const LINE_SAMPLES: usize = 44_108;

fn time(frames: f32) -> Time {
    Time::new(frames).unwrap()
}

fn feedback(value: f32) -> Feedback {
    Feedback::new(value).unwrap()
}

fn line() -> Vec<i16> {
    vec![0; LINE_SAMPLES]
}

#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn sine(hertz: f64, level: f64, frames: u32) -> Vec<f32> {
    (0..frames)
        .map(|frame| (level * (TAU * hertz / SAMPLE_RATE * f64::from(frame)).sin()) as f32)
        .collect()
}

fn loudest(samples: &[f32]) -> usize {
    (0..samples.len())
        .max_by(|one, other| samples[*one].abs().total_cmp(&samples[*other].abs()))
        .unwrap()
}

#[test]
fn a_feedback_keeps_its_range() {
    assert_range(Feedback::new, Feedback::value, 0.0, 0.95);
}

#[test]
fn a_time_keeps_its_range() {
    assert_range(Time::new, Time::frames, 64.0, 44_100.0);
}

#[test]
fn the_state_is_small() {
    assert!(size_of::<Delay>() <= 128, "{} bytes", size_of::<Delay>());
}

#[test]
fn an_impulse_returns_at_the_set_frame_and_again_after_the_same_time() {
    for frames in [64_u16, 100, 101, 1001, 44_100] {
        for (start, is_right) in [(0, false), (1, false), (0, true), (1, true)] {
            let period = usize::from(frames);
            let mut delay = Delay::new(time(f32::from(frames)), feedback(0.5));
            let (mut driven, mut silent) = (vec![0.0; 3 * period], vec![0.0; 3 * period]);
            driven[start] = 1.0;
            if is_right {
                delay.process(&mut silent, &mut driven, &mut line());
            } else {
                delay.process(&mut driven, &mut silent, &mut line());
            }
            let half = period / 2;
            let first = loudest(&driven[..period + half]);
            assert_eq!(first - start, period, "the first repeat");
            let second = period + half + loudest(&driven[period + half..2 * period + half]);
            assert_eq!(second - start, 2 * period, "the second repeat");
            assert!(driven[first] > 0.0, "the first repeat is negative");
            let ratio = driven[second] / driven[first];
            assert!((0.4..=0.52).contains(&ratio), "the feedback is {ratio}");
            assert!(
                silent.iter().all(|sample| *sample == 0.0),
                "a crossed input"
            );
        }
    }
}

#[test]
fn a_sine_keeps_its_level_up_to_9500_hz_and_its_images_are_60_db_below() {
    for hertz in [100.0, 1000.0, 5000.0, 9500.0, 13_000.0, 15_000.0, 20_000.0] {
        let mut delay = Delay::new(time(1000.0), Feedback::MIN);
        let mut left = sine(hertz, 1.0, 32_768);
        let mut right = left.clone();
        delay.process(&mut left, &mut right, &mut line());
        assert_eq!(left, right);
        let output = &left[16_384..];
        let level = decibels(amplitude(output, hertz));
        if hertz < 9500.1 {
            assert!(level.abs() < 0.01, "{hertz} Hz has {level} dB");
        } else {
            assert!(level < -60.0, "{hertz} Hz has {level} dB");
        }
        let rest = decibels(Spectrum::new(output).peak(0.0..22_000.0, &[0.0, hertz]));
        assert!(rest < -60.0, "{hertz} Hz makes another sine at {rest} dB");
    }
}

#[test]
fn a_repeat_at_any_time_loses_at_most_1_db_at_8000_hz() {
    let mut worst = [0.0_f64; 3];
    for (place, hertz) in [1000.0, 5000.0, 8000.0].into_iter().enumerate() {
        for step in 0..=16_u8 {
            let frames = 1000.0 + f32::from(step) / 8.0;
            let mut delay = Delay::new(time(frames), Feedback::MIN);
            let mut left = sine(hertz, 0.01, 32_768);
            let mut right = left.clone();
            delay.process(&mut left, &mut right, &mut line());
            assert_eq!(left, right);
            let level = decibels(amplitude(&left[16_384..], hertz) / 0.01);
            assert!(level < 0.015, "{hertz} Hz grows by {level} dB at {frames}");
            worst[place] = worst[place].min(level);
        }
    }
    println!("the largest losses are {worst:.3?} dB");
    assert!(worst[0] > -0.1 && worst[1] > -0.1, "{worst:?}");
    assert!(worst[2] > -1.0, "{worst:?}");
}

#[test]
fn quiet_repeats_keep_the_set_feedback() {
    for level in [0.5, 0.05, 0.01] {
        for frames in [2000.0_f32, 2001.0] {
            let mut delay = Delay::new(time(frames), feedback(0.9));
            let mut left = sine(1000.0, level, 1500);
            left.resize(66_000, 0.0);
            let mut right = left.clone();
            delay.process(&mut left, &mut right, &mut line());
            assert_eq!(left, right);
            let repeat = |number: u16| {
                let start = usize::from(number) * if frames > 2000.5 { 2001 } else { 2000 };
                amplitude(&left[start + 200..start + 1300], 1000.0)
            };
            let fall = decibels(repeat(31) / repeat(1));
            let ratio = fall / (30.0 * decibels(0.9));
            println!("level {level}, {frames} frames: {ratio:.4} of the set fall");
            assert!(
                (ratio - 1.0).abs() < 0.05,
                "the fall is {ratio} of the set one"
            );
        }
    }
}

#[test]
fn a_new_or_modulated_time_does_not_click() {
    let changes: [fn(u16) -> f32; 5] = [
        |_| 2000.0,
        |tick| if tick < 600 { 2000.0 } else { 40_000.0 },
        |tick| if tick < 600 { 4000.0 } else { 64.0 },
        |tick| if tick % 40 < 20 { 2000.0 } else { 2200.0 },
        |tick| 2000.0 + 200.0 * (f32::from(tick) * 0.02).sin(),
    ];
    for (change, frames) in changes.into_iter().enumerate() {
        for slice in [TICK, BLOCK] {
            let mut delay = Delay::new(time(frames(0)), Feedback::MIN);
            let mut line = line();
            let mut left = sine(440.0, 0.5, 32_768);
            let mut right = left.clone();
            let slices = left.chunks_mut(slice).zip(right.chunks_mut(slice));
            for (tick, (left, right)) in (0..).step_by(slice / TICK).zip(slices) {
                delay.set(time(frames(tick)), Feedback::MIN);
                delay.process(left, right, &mut line);
            }
            assert_eq!(left, right);
            let output = &left[16_384..];
            let power = Spectrum::new(output).power(2000.0..22_000.0, &[]) / 0.125;
            let above = 10.0 * power.log10();
            println!("change {change}, slices of {slice}: {above:.1} dB");
            assert!(
                above < -60.0,
                "change {change} makes {above} dB in slices of {slice}"
            );
        }
    }
}

/// Delays up to 4,000 frames of `input` while the time glides from `from` to `to`,
/// which starts before the first repeat.
fn gliding_repeats(input: &[f32], from: f32, to: f32, slice: usize) -> Vec<f32> {
    let mut delay = Delay::new(time(from), feedback(0.9));
    let mut line = line();
    let mut left = input.to_vec();
    left.resize(32_000, 0.0);
    let mut right = left.clone();
    let slices = left.chunks_mut(slice).zip(right.chunks_mut(slice));
    for (number, (left, right)) in slices.enumerate() {
        let frames = if number * slice < 7936 { from } else { to };
        delay.set(time(frames), feedback(0.9));
        delay.process(left, right, &mut line);
    }
    assert_eq!(left, right);
    left
}

#[test]
fn a_glide_bends_the_repeats_and_keeps_the_level_that_the_feedback_sets() {
    let input = sine(1000.0, 0.5, 4000);
    for slice in [TICK, BLOCK] {
        for (from, to, hertz, repeats) in [
            (8000.0, 12_000.0, 500.0, [10_240, 22_528]),
            (12_000.0, 8000.0, 1500.0, [11_776, 19_968]),
        ] {
            let output = gliding_repeats(&input, from, to, slice);
            for (start, level) in repeats.into_iter().zip([0.5, 0.45]) {
                let repeat = &output[start..start + 1024];
                let actual = amplitude(repeat, hertz);
                assert!(
                    decibels(actual / level).abs() < 0.1,
                    "{from} to {to} in slices of {slice}: {actual} instead of {level}"
                );
                let rest = Spectrum::new(repeat).peak(0.0..22_000.0, &[hertz]) / actual;
                println!(
                    "{from} to {to}, slices of {slice}: {:.1} dB",
                    decibels(rest)
                );
                assert!(decibels(rest) < -50.0, "another sine at {rest}");
            }
        }
    }
}

#[test]
#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn repeats_keep_their_sign_during_a_glide() {
    let mut input = vec![0.0; 2000];
    input.extend((0..100_u8).map(|n| (0.25 - 0.25 * (TAU * f64::from(n) / 100.0).cos()) as f32));
    for slice in [TICK, BLOCK] {
        for (from, to) in [(8000.0, 12_000.0), (12_000.0, 8000.0)] {
            let output = gliding_repeats(&input, from, to, slice);
            for (range, level) in [(11_000..13_000, 0.5), (19_000..25_000, 0.45)] {
                let repeat = &output[range];
                let peak = repeat[loudest(repeat)];
                assert!(
                    (peak - level).abs() < 0.02,
                    "{from} to {to} in slices of {slice}: {peak} instead of {level}"
                );
            }
        }
    }
}

#[test]
fn a_changed_time_is_reached_exactly() {
    let mut delay = Delay::new(time(3000.0), Feedback::MIN);
    let mut line = line();
    let settle = |delay: &mut Delay, line: &mut [i16]| {
        delay.process(&mut vec![0.0; 20_000], &mut vec![0.0; 20_000], line);
    };
    settle(&mut delay, &mut line);
    delay.set(time(500.0), Feedback::MIN);
    settle(&mut delay, &mut line);
    let (mut left, mut right) = ([0.0; 1000], [0.0; 1000]);
    left[0] = 1.0;
    delay.process(&mut left, &mut right, &mut line);
    assert_eq!(loudest(&left), 500);
}

#[test]
fn a_line_of_any_length_is_accepted() {
    let mut delay = Delay::new(Time::MAX, Feedback::MAX);
    let mut random = Random::new(3);
    for length in [
        0, 1, 2, 64, 71, 72, 73, 74, 101, 16_384, 150_000, 40, 44_102, 0, 1000,
    ] {
        let mut line = vec![0; length];
        for _ in 0..20 {
            let (mut left, mut right) = ([0.0; 127], [0.0; 127]);
            random.fill(&mut left);
            random.fill(&mut right);
            delay.process(&mut left, &mut right, &mut line);
            assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
            if length < 72 {
                assert_eq!((left, right), ([0.0; 127], [0.0; 127]));
            }
        }
    }
}

#[test]
fn a_short_line_limits_the_time() {
    let mut delay = Delay::new(Time::MAX, Feedback::MIN);
    let (mut left, mut right) = ([0.0; 3000], [0.0; 3000]);
    left[0] = 1.0;
    delay.process(&mut left, &mut right, &mut [0; 1008]);
    assert_eq!(loudest(&left), 1000);
}

#[test]
fn the_shortest_line_holds_the_shortest_time() {
    let mut delay = Delay::new(Time::MAX, Feedback::MIN);
    let (mut left, mut right) = ([0.0; 200], [0.0; 200]);
    left[0] = 1.0;
    delay.process(&mut left, &mut right, &mut [0; 72]);
    assert_eq!(loudest(&left), 64);
}

/// Returns the level at which the repeats of a constant `input` settle.
fn settled_level(input: f32, feedback: Feedback) -> f32 {
    let mut delay = Delay::new(Time::MIN, feedback);
    let (mut left, mut right) = (vec![input; 30_000], vec![input; 30_000]);
    delay.process(&mut left, &mut right, &mut line());
    assert_eq!(left, right);
    left[29_999]
}

#[test]
fn a_sample_in_the_line_keeps_its_level_up_to_four_times_the_full_scale() {
    for sign in [1.0, -1.0] {
        for input in [0.000_1, 0.1, 1.0, 3.9] {
            let ratio = settled_level(sign * input, Feedback::MIN) / (sign * input);
            assert!((ratio - 1.0).abs() < 0.001, "{input} changes by {ratio}");
        }
    }
}

#[test]
fn a_sample_above_four_times_the_full_scale_clips_and_keeps_its_sign() {
    for sign in [1.0, -1.0] {
        for (input, feedback) in [
            (4.0, Feedback::MIN),
            (100.0, Feedback::MIN),
            (0.5, Feedback::MAX),
        ] {
            let level = sign * settled_level(sign * input, feedback);
            assert!((3.99..4.0).contains(&level), "{input} gives {level}");
        }
    }
}

#[test]
fn splits_change_nothing() {
    assert_splits_change_nothing(|| {
        let mut delay = Delay::new(time(301.7), feedback(0.7));
        let mut line = line();
        move |left: &mut [f32], right: &mut [f32]| delay.process(left, right, &mut line)
    });
}

#[test]
fn jumping_parameters_keep_the_output_finite() {
    let mut delay = Delay::new(Time::MIN, Feedback::MIN);
    let mut line = line();
    assert_stays_finite(|random, left, right| {
        let frames = random.between(64.0, 44_100.0);
        delay.set(time(frames), feedback(random.between(0.0, 0.95)));
        delay.process(left, right, &mut line);
    });
}

fn assert_repeats_end(frames: f32, seconds: u32) {
    let mut delay = Delay::new(time(frames), Feedback::MAX);
    let mut line = line();
    assert_stays_finite(|_, left, right| delay.process(left, right, &mut line));
    assert!(line.iter().any(|sample| *sample != 0));
    assert_falls_to(0.0, seconds, |left, right| {
        delay.process(left, right, &mut line);
    });
}

#[test]
fn the_longest_feedback_at_the_shortest_time_falls_to_exactly_zero() {
    assert_repeats_end(64.0, 1);
}

#[test]
fn the_longest_feedback_between_two_frames_falls_to_exactly_zero() {
    assert_repeats_end(1001.3, 8);
}

#[test]
fn the_longest_feedback_at_the_longest_time_falls_to_exactly_zero() {
    assert_repeats_end(44_100.0, 400);
}

#[test]
fn an_extreme_input_is_forgotten() {
    for extreme in [f32::MAX, f32::MIN, f32::INFINITY, f32::NAN] {
        let mut delay = Delay::new(Time::MIN, feedback(0.5));
        let mut line = line();
        delay.process(&mut [extreme; 101], &mut [-extreme; 101], &mut line);
        assert_falls_to(0.0, 1, |left, right| delay.process(left, right, &mut line));
        let mut left = [0.0; 256];
        left[0] = 1.0;
        delay.process(&mut left, &mut [0.0; 256], &mut line);
        assert!(left[64].abs() > 0.3, "no repeat after {extreme}");
    }
}

#[test]
fn repeats_of_a_separate_input_are_the_same() {
    let input = [sine(300.0, 0.5, 9000), sine(700.0, 0.4, 9000)];
    let [mut left, mut right] = input.clone();
    let mut in_place = Delay::new(time(1000.3), feedback(0.7));
    let mut separate = in_place;
    let (mut line, mut other_line) = (line(), line());
    for start in (0..9000).step_by(125) {
        let part = start..start + 125;
        let (left, right) = (&mut left[part.clone()], &mut right[part.clone()]);
        let mut outputs = [[f32::NAN; 125]; 2];
        let [first, second] = &mut outputs;
        let inputs = input.each_ref().map(|input| &input[part.clone()]);
        separate.render(inputs, first, second, &mut other_line);
        in_place.process(left, right, &mut line);
        assert_eq!([first, second], [left, right]);
    }
}
