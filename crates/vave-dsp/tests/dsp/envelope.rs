use vave_dsp::{
    RangeError, TICK_FRAMES,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

type Settings = (Attack, Decay, Sustain, Release);

fn settings([attack, decay, sustain, release]: [f32; 4]) -> Settings {
    let new = || -> Result<Settings, RangeError> {
        Ok((
            Attack::new(attack)?,
            Decay::new(decay)?,
            Sustain::new(sustain)?,
            Release::new(release)?,
        ))
    };
    new().unwrap()
}

fn set(envelope: &mut Envelope, values: [f32; 4]) {
    let (attack, decay, sustain, release) = settings(values);
    envelope.set(attack, decay, sustain, release);
}

fn envelope(values: [f32; 4]) -> Envelope {
    let (attack, decay, sustain, release) = settings(values);
    Envelope::new(attack, decay, sustain, release)
}

fn started(values: [f32; 4]) -> Envelope {
    let mut envelope = envelope(values);
    envelope.start();
    envelope
}

/// Returns the level of each of the next frames.
fn levels(envelope: &mut Envelope, frames: usize) -> Vec<f32> {
    let mut samples = vec![1.0; frames];
    envelope.process(&mut samples);
    assert!((envelope.level() - samples[frames - 1]).abs() < 1e-6);
    samples
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a test lasts seconds"
)]
fn frames(seconds: f64) -> usize {
    (seconds * SAMPLE_RATE).round() as usize
}

#[track_caller]
fn assert_near(value: f32, expected: f32, tolerance: f32) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} and not {expected}"
    );
}

#[test]
fn an_attack_keeps_its_range() {
    assert_range(Attack::new, Attack::seconds, 0.001, 10.0);
}

#[test]
fn a_decay_keeps_its_range() {
    assert_range(Decay::new, Decay::seconds, 0.002, 10.0);
}

#[test]
fn a_sustain_level_keeps_its_range() {
    assert_range(Sustain::new, Sustain::value, 0.0, 1.0);
}

#[test]
fn a_release_keeps_its_range() {
    assert_range(Release::new, Release::seconds, 0.03, 10.0);
}

#[test]
fn an_envelope_is_silent_until_it_starts() {
    let mut envelope = envelope([0.001, 0.01, 0.5, 0.03]);
    for _ in 0..2 {
        assert!(envelope.is_finished() && !envelope.is_rising());
        assert_eq!(levels(&mut envelope, 40), [0.0; 40]);
        envelope.release();
        envelope.scale(3.0);
    }
}

#[test]
fn an_attack_is_a_straight_line_of_its_length() {
    for seconds in [0.001, 0.02, 1.0, 10.0] {
        let mut envelope = started([seconds, 0.01, 1.0, 0.03]);
        let length = frames(seconds.into());
        assert!(envelope.is_rising());
        let levels = levels(&mut envelope, length + 2);
        let slope = levels[length / 2] - levels[length / 2 - 1];
        assert_near(levels[0], slope, 1e-6);
        assert_near(levels[length / 2 - 1], 0.5, 0.012);
        assert_near(levels[length / 4 - 1], 0.25, 0.012);
        assert!(levels[length - 2] < 1.0);
        assert_eq!(levels[length..], [1.0, 1.0]);
        assert!(!envelope.is_rising());
    }
}

#[test]
fn a_decay_loses_60_db_of_its_way_in_its_time() {
    for seconds in [0.002, 0.05, 1.0, 10.0] {
        for sustain in [0.0, 0.25] {
            let mut envelope = started([0.001, seconds, sustain, 0.03]);
            levels(&mut envelope, frames(0.001));
            let levels = levels(&mut envelope, frames(seconds.into()));
            for (part, fall) in [(1, 60.0), (2, 30.0)] {
                let distance = (levels[levels.len() / part - 1] - sustain) / (1.0 - sustain);
                let error = decibels(distance.into()) + fall;
                assert!(error.abs() < 0.35, "{seconds} s to {sustain}: {error} dB");
            }
            assert!(levels.is_sorted_by(|one, next| one >= next));
        }
    }
}

#[test]
fn a_held_note_rests_at_the_sustain_level() {
    let mut envelope = started([0.001, 0.01, 0.7, 0.03]);
    let levels = levels(&mut envelope, 100_000);
    assert_eq!(levels[99_999].to_bits(), 0.7_f32.to_bits());
    assert!(!envelope.is_finished());
}

#[test]
fn a_decay_approaches_the_sustain_level_without_a_jump() {
    let mut envelope = started([0.001, 0.2, 0.5, 0.03]);
    levels(&mut envelope, 44);
    for (level, frame) in levels(&mut envelope, 20_000).iter().zip(1_u16..) {
        let expected = 0.5 + 0.5 * 10.0_f64.powf(-3.0 * f64::from(frame) / (0.2 * SAMPLE_RATE));
        let error = f64::from(*level) - expected;
        assert!(error.abs() < 0.000_01, "off by {error} in frame {frame}");
    }
}

#[test]
fn a_level_above_1_falls_slowly_and_then_with_the_decay() {
    let mut envelope = started([0.001, 0.002, 0.0, 0.03]);
    levels(&mut envelope, 44);
    envelope.scale(4.0);
    envelope.start();
    assert!(!envelope.is_rising());
    let levels = levels(&mut envelope, 1000);
    let end = levels.iter().position(|level| *level <= 1.0).unwrap();
    let expected = 0.03 * decibels(4.0) / 60.0 * SAMPLE_RATE;
    assert!(
        (to_f64(end) - expected).abs() < 3.0,
        "{end} and not {expected}"
    );
    let ratio = |place: usize| levels[place + 1] / levels[place];
    assert_near(ratio(0), 0.994_8, 0.000_1);
    assert_near(ratio(end - 2), 0.994_8, 0.000_1);
    assert_near(ratio(end), 0.924_6, 0.000_2);
}

#[test]
fn a_level_above_1_falls_with_a_decay_that_is_slower() {
    let mut envelope = started([0.001, 1.0, 0.0, 0.03]);
    levels(&mut envelope, 44);
    envelope.scale(4.0);
    let levels = levels(&mut envelope, 20_000);
    assert_near(levels[1] / levels[0], 0.999_843, 0.000_001);
    assert_near(levels[19_999] / levels[19_998], 0.999_843, 0.000_001);
}

#[test]
fn a_scale_without_a_finite_result_gives_a_level_of_1() {
    for ratio in [f32::INFINITY, f32::NAN, f32::MAX] {
        for (before, is_released) in [(20, false), (60, false), (5000, false), (60, true)] {
            let mut envelope = started([0.001, 0.05, 0.5, 0.03]);
            levels(&mut envelope, before);
            if is_released {
                envelope.release();
            }
            if ratio.is_finite() {
                envelope.scale(8.0);
            }
            envelope.scale(ratio);
            assert_near(envelope.level(), 1.0, 0.0);
            envelope.start();
            levels(&mut envelope, 5000);
            assert_near(envelope.level(), 0.5, 1e-5);
            envelope.release();
            levels(&mut envelope, 5000);
            assert!(envelope.is_finished());
        }
    }
}

fn to_f64(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap())
}

/// Checks that `levels` fall to -80 dB in 4/3 of `seconds` and are 0 afterwards.
fn assert_ends(levels: &[f32], seconds: f64) {
    let end = levels.iter().position(|level| *level == 0.0).unwrap();
    let expected = seconds * 80.0 / 60.0 * SAMPLE_RATE;
    let error = to_f64(end) / expected - 1.0;
    assert!(error.abs() < 0.02, "it ends off by {error}");
    assert!(
        (0.000_1..0.000_11).contains(&levels[end - 1]),
        "{}",
        levels[end - 1]
    );
    assert!(levels[end..].iter().all(|level| *level == 0.0));
}

#[test]
fn a_release_falls_from_the_present_level_and_ends_at_zero() {
    for before in [30, 44, 2000] {
        let mut envelope = started([0.001, 0.01, 0.5, 0.05]);
        let from = levels(&mut envelope, before)[before - 1];
        envelope.release();
        assert_near(envelope.level(), from, 1e-6);
        let first = levels(&mut envelope, 1)[0];
        assert!(first < from && first > 0.99 * from, "{first} after {from}");
        envelope.release();
        let mut rest = levels(&mut envelope, 4000);
        assert!(envelope.is_finished());
        assert!(rest.iter().rposition(|level| *level > 0.0) < Some(3000));
        rest.dedup();
        assert!(rest.is_sorted_by(|one, next| one > next));
    }
    let mut envelope = started([0.001, 0.01, 1.0, 2.0]);
    levels(&mut envelope, 100);
    envelope.release();
    assert_ends(&levels(&mut envelope, 200_000), 2.0);
}

#[test]
fn a_decay_to_a_sustain_level_of_zero_ends() {
    let mut envelope = started([0.001, 0.4, 0.0, 0.03]);
    levels(&mut envelope, 44);
    assert_ends(&levels(&mut envelope, 40_000), 0.4);
    assert!(envelope.is_finished());
}

#[test]
fn a_restart_rises_from_the_present_level_in_a_part_of_the_time() {
    let mut envelope = started([0.01, 0.01, 0.75, 0.05]);
    levels(&mut envelope, 5000);
    envelope.start();
    let length = frames(0.01) / 4;
    let levels = levels(&mut envelope, length + 1);
    assert!(levels[0] > 0.75 && levels[0] < 0.76, "{}", levels[0]);
    assert_near(levels[length / 2 - 1], 0.875, 0.005);
    assert!(levels[length - 3] < 1.0);
    assert_near(levels[length], 1.0, 0.02);
}

#[test]
fn a_takeover_keeps_the_loudness_at_every_moment() {
    let mut random = Random::new(3);
    for _ in 0..1000 {
        let gains = [random.between(0.01, 1.0), random.between(0.01, 1.0)];
        let mut envelope = started([0.01, 0.02, 0.5, 0.05]);
        let before = 1 + usize::try_from(random.word() >> 22).unwrap();
        levels(&mut envelope, before);
        if random.word() >> 31 == 0 {
            envelope.release();
            levels(&mut envelope, 1 + before / 2);
        }
        let old = envelope.level();
        envelope.scale(gains[0] / gains[1]);
        envelope.start();
        let scaled = envelope.level();
        assert_near(scaled * gains[1], old * gains[0], 1e-6);
        assert_eq!(envelope.is_rising(), scaled < 1.0);
        let next = levels(&mut envelope, 1)[0];
        let largest_step = (0.01 * scaled).max(1.0 / 440.0);
        assert_near(next, scaled, 1.01 * largest_step);
        levels(&mut envelope, 40_000);
        assert_near(envelope.level(), 0.5, 1e-6);
    }
}

#[test]
fn a_change_of_the_gain_alone_keeps_the_stage() {
    let mut rising = started([0.01, 0.02, 0.5, 0.05]);
    levels(&mut rising, 221);
    rising.scale(0.5);
    assert!(rising.is_rising());
    assert_near(rising.level(), 0.25, 0.002);
    rising.scale(8.0);
    assert!(!rising.is_rising());
    assert_near(rising.level(), 2.0, 0.02);

    let mut falling = started([0.001, 0.02, 0.5, 0.05]);
    levels(&mut falling, 10_000);
    falling.scale(1.5);
    assert_near(falling.level(), 0.75, 1e-6);
    assert!(levels(&mut falling, 100)[99] < 0.75);
}

#[test]
fn new_parameters_move_no_level() {
    let mut random = Random::new(4);
    let mut envelope = started([0.05, 0.1, 0.5, 0.1]);
    for tick in 0..100_000_u32 {
        let before = envelope.level();
        set(&mut envelope, random_values(&mut random));
        assert_near(envelope.level(), before, 1e-6);
        levels(&mut envelope, TICK_FRAMES.into());
        match tick % 50 {
            0 => envelope.start(),
            25 => envelope.release(),
            _ => {}
        }
    }
}

#[test]
fn new_parameters_apply_to_the_present_stage() {
    let mut envelope = started([10.0, 10.0, 0.5, 10.0]);
    levels(&mut envelope, 64);
    set(&mut envelope, [0.001, 10.0, 0.5, 10.0]);
    levels(&mut envelope, 44);
    assert!(!envelope.is_rising());
    set(&mut envelope, [0.001, 0.002, 0.2, 10.0]);
    levels(&mut envelope, 300);
    assert_near(envelope.level(), 0.2, 1e-4);
    set(&mut envelope, [0.001, 0.002, 0.9, 10.0]);
    levels(&mut envelope, 300);
    assert_near(envelope.level(), 0.9, 1e-4);
    envelope.release();
    levels(&mut envelope, 64);
    set(&mut envelope, [0.001, 0.002, 0.9, 0.03]);
    levels(&mut envelope, 2000);
    assert!(envelope.is_finished());
}

fn random_values(random: &mut Random) -> [f32; 4] {
    [
        random.between(0.001, 10.0),
        random.between(0.002, 10.0),
        random.between(0.0, 1.0),
        random.between(0.03, 10.0),
    ]
}

#[test]
fn an_envelope_gives_the_same_result_for_any_split() {
    for (values, ratio) in [
        ([0.02, 0.05, 0.4, 0.1], 1.0),
        ([0.001, 0.05, 0.0, 0.1], 1.0),
        ([0.05, 0.002, 0.0, 0.1], 1.0),
        ([0.001, 0.002, 0.3, 0.1], 5.0),
        ([0.001, 0.002, 1.0, 0.1], 5.0),
    ] {
        assert_splits_change_nothing(|| {
            let mut held = started(values);
            if ratio > 1.0 {
                held.process(&mut [0.0; 50]);
                held.scale(ratio);
            }
            let mut released = started(values);
            released.process(&mut [0.0; 77]);
            released.release();
            move |left: &mut [f32], right: &mut [f32]| {
                held.process(left);
                released.process(right);
            }
        });
    }
}

#[test]
fn an_envelope_stays_within_its_range_and_falls_silent() {
    let mut envelope = started([0.001, 0.01, 0.5, 0.03]);
    assert_stays_finite(|random, left, right| {
        set(&mut envelope, random_values(random));
        match random.word() >> 28 {
            0 => envelope.start(),
            1 => envelope.release(),
            _ => {}
        }
        envelope.process(left);
        assert!((0.0..=1.0).contains(&envelope.level()));
        right.copy_from_slice(left);
    });
    envelope.start();
    set(&mut envelope, [0.001, 0.01, 0.5, 0.03]);
    envelope.release();
    assert_falls_to(0.0, 1, |left, right| {
        left.fill(1.0);
        envelope.process(left);
        right.copy_from_slice(left);
    });
}

#[test]
fn the_state_of_an_envelope_is_small() {
    assert!(size_of::<Envelope>() <= 32);
}
