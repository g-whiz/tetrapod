use core::f64::consts::TAU;

use vave_dsp::reverb::{Decay, Reverb};

use crate::support::{
    SAMPLE_RATE, decibels,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing_for,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = vave_dsp::TICK_FRAMES as usize;

fn decay(seconds: f32) -> Decay {
    Decay::new(seconds).unwrap()
}

fn line() -> Vec<i16> {
    vec![0; Reverb::LINE_SAMPLES]
}

/// Returns a sine of 1,000 Hz with `level` that stops after `loud` frames and is
/// followed by `silent` ones.
#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn interrupted_sine(level: f64, loud: u32, silent: u32) -> Vec<f32> {
    (0..loud + silent)
        .map(|frame| {
            let level = if frame < loud { level } else { 0.0 };
            (level * (TAU * 1000.0 / SAMPLE_RATE * f64::from(frame)).sin()) as f32
        })
        .collect()
}

/// Returns the time in which a sine of 1,000 Hz falls by 60 dB after its end.
///
/// The time is twice that of the fall from -5 to -35 dB of the energy that is
/// still to come, as for a room.
fn decay_time(level: f64, seconds: u8, tenths: u8) -> f64 {
    const LOUD: u32 = 88_200;
    let setting = f32::from(seconds) + f32::from(tenths) / 10.0;
    let (window, silent) = if seconds == 0 {
        (441, 44_100)
    } else {
        (2205, 88_200 * u32::from(seconds))
    };
    let mut left = interrupted_sine(level, LOUD, silent);
    let mut right = left.clone();
    Reverb::new(decay(setting)).process(&mut left, &mut right, &mut line());
    let start = usize::try_from(LOUD).unwrap();
    let mut left_over: Vec<f64> = left[start..]
        .chunks_exact(window)
        .zip(right[start..].chunks_exact(window))
        .rev()
        .scan(0.0, |sum, (left, right)| {
            *sum += amplitude(left, 1000.0).powi(2) + amplitude(right, 1000.0).powi(2);
            Some(*sum)
        })
        .collect();
    left_over.reverse();
    let level = |energy: f64| 0.5 * decibels(energy / left_over[0]);
    let falls_to = |limit: f64| {
        let (place, pair) = (0_u32..)
            .zip(left_over.windows(2))
            .find(|(_, pair)| level(pair[1]) < limit)
            .unwrap();
        let part = (level(pair[0]) - limit) / (level(pair[0]) - level(pair[1]));
        (f64::from(place) + part) * f64::from(u32::try_from(window).unwrap()) / SAMPLE_RATE
    };
    2.0 * (falls_to(-35.0) - falls_to(-5.0))
}

#[test]
fn a_decay_keeps_its_range() {
    assert_range(Decay::new, Decay::seconds, 0.2, 20.0);
}

#[test]
fn the_state_is_small() {
    assert!(size_of::<Reverb>() <= 256, "{} bytes", size_of::<Reverb>());
}

fn assert_decays_in_the_set_time(level: f64) {
    for (seconds, tenths) in [(0, 2), (0, 5), (1, 0), (2, 0), (5, 0), (10, 0), (20, 0)] {
        let setting = f64::from(seconds) + f64::from(tenths) / 10.0;
        let actual = decay_time(level, seconds, tenths);
        println!("{setting} s: {actual:.3} s");
        assert!(
            (actual / setting - 1.0).abs() < 0.2,
            "the decay takes {actual} s instead of {setting} s"
        );
    }
}

#[test]
fn a_sine_of_1000_hz_at_minus_6_dbfs_decays_in_the_set_time() {
    assert_decays_in_the_set_time(0.5);
}

#[test]
fn a_sine_of_1000_hz_at_minus_26_dbfs_decays_in_the_set_time() {
    assert_decays_in_the_set_time(0.05);
}

#[test]
fn a_sine_of_1000_hz_at_minus_40_dbfs_decays_in_the_set_time() {
    assert_decays_in_the_set_time(0.01);
}

#[test]
fn a_block_ahead_of_its_input_has_the_same_bits() {
    const BLOCK: usize = Reverb::BLOCK_FRAMES;
    let first = decay(1.5);
    let mut reverbs = [Reverb::new(first), Reverb::new(first)];
    let [behind, ahead] = &mut reverbs;
    let [mut behind_line, mut ahead_line] = [line(), line()];
    let mut state = 1_u32;
    let mut random = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f32::from(u16::try_from(state >> 16).unwrap()) / 32_768.0 - 1.0
    };
    let mut last = None;
    let mut setting = first;
    let mut is_heard = false;
    for block in 0..6000 {
        if block % 37 == 5 || block % 111 == 6 {
            setting = decay(0.2 + 9.0 * (random() + 1.0));
        }
        let level = if block % 700 < 400 { 0.8 } else { 0.0 };
        let input = [(); 2].map(|()| [(); BLOCK].map(|()| level * random()));
        let [mut left, mut right] = input;
        behind.set(setting);
        behind.process(&mut left, &mut right, &mut behind_line);
        let [mut early_left, mut early_right] = [[1.0; BLOCK]; 2];
        let sent = last
            .as_ref()
            .map(|[left, right]: &[[f32; BLOCK]; 2]| [left, right]);
        ahead.render_next(
            sent,
            setting,
            &mut early_left,
            &mut early_right,
            ahead_line.first_chunk_mut().unwrap(),
        );
        assert_eq!(
            left.map(f32::to_bits),
            early_left.map(f32::to_bits),
            "{block}"
        );
        assert_eq!(
            right.map(f32::to_bits),
            early_right.map(f32::to_bits),
            "{block}"
        );
        is_heard |= left.iter().any(|sample| sample.abs() > 0.1);
        last = Some(input);
    }
    assert!(is_heard);
}

#[test]
fn an_impulse_on_one_channel_spreads_over_both() {
    let (mut left, mut right) = (vec![0.0; 8820], vec![0.0; 8820]);
    left[0] = 1.0;
    Reverb::new(decay(2.0)).process(&mut left, &mut right, &mut line());
    assert_ne!(left, right);
    for channel in [left, right] {
        let heard = channel.iter().filter(|sample| **sample != 0.0).count();
        assert!(heard > 4410, "only {heard} samples are heard");
    }
}

#[test]
fn a_new_decay_does_not_click() {
    for (first, second) in [(2.0, 2.0), (20.0, 0.2), (0.2, 20.0)] {
        let mut reverb = Reverb::new(decay(first));
        let mut line = line();
        let mut left = interrupted_sine(0.25, 32_768, 0);
        let mut right = left.clone();
        let slices = left.chunks_mut(TICK).zip(right.chunks_mut(TICK));
        for (tick, (left, right)) in slices.enumerate() {
            reverb.set(decay(if tick < 640 { first } else { second }));
            reverb.process(left, right, &mut line);
        }
        let spectrum = Spectrum::new(&left[16_384..]);
        let ratio = spectrum.power(3000.0..22_000.0, &[]) / spectrum.power(0.0..3000.0, &[]);
        let above = 10.0 * ratio.log10();
        println!("{first} to {second} s: {above:.1} dB");
        assert!(above < -50.0, "{first} to {second} s makes {above} dB");
    }
}

#[test]
fn a_new_decay_holds_for_the_sound_in_the_line() {
    let mut reverb = Reverb::new(Decay::MAX);
    let mut line = line();
    let mut left = interrupted_sine(0.5, 44_100, 0);
    let mut right = left.clone();
    reverb.process(&mut left, &mut right, &mut line);
    reverb.set(Decay::MIN);
    assert_falls_to(0.001, 1, |left, right| {
        reverb.process(left, right, &mut line);
    });
}

#[test]
fn a_line_of_any_length_is_accepted() {
    let needed = Reverb::LINE_SAMPLES;
    for length in [0, 1, 100, needed - 1, needed, needed + 1, 50_000] {
        let mut left = interrupted_sine(0.5, 8820, 0);
        let mut right = left.clone();
        Reverb::new(Decay::MAX).process(&mut left, &mut right, &mut vec![0; length]);
        let silent = left.iter().chain(&right).all(|sample| *sample == 0.0);
        assert_eq!(silent, length < needed, "a line of {length} samples");
    }
}

#[test]
fn splits_change_nothing_for_a_whole_turn_of_the_moving_diffusers() {
    assert_splits_change_nothing_for(352, || {
        let mut reverb = Reverb::new(decay(1.3));
        let mut line = line();
        move |left: &mut [f32], right: &mut [f32]| reverb.process(left, right, &mut line)
    });
}

#[test]
fn jumping_parameters_keep_the_output_finite() {
    let mut reverb = Reverb::new(Decay::MIN);
    let mut line = line();
    assert_stays_finite(|random, left, right| {
        reverb.set(decay(random.between(0.2, 20.0)));
        reverb.process(left, right, &mut line);
    });
}

#[test]
fn the_longest_decay_falls_to_exactly_zero() {
    let mut reverb = Reverb::new(Decay::MAX);
    let mut line = line();
    assert_stays_finite(|_, left, right| reverb.process(left, right, &mut line));
    assert!(line.iter().any(|sample| *sample != 0));
    assert_falls_to(0.0, 80, |left, right| {
        reverb.process(left, right, &mut line);
    });
    assert!(line.iter().all(|sample| *sample == 0));
}

#[test]
fn an_extreme_input_is_forgotten() {
    for extreme in [f32::MAX, f32::MIN, f32::INFINITY, f32::NAN] {
        let mut reverb = Reverb::new(Decay::MIN);
        let mut line = line();
        reverb.process(&mut [extreme; 101], &mut [extreme; 101], &mut line);
        assert_falls_to(0.0, 4, |left, right| reverb.process(left, right, &mut line));
        let (mut left, mut right) = (vec![0.0; 8820], vec![0.0; 8820]);
        left[0] = 1.0;
        reverb.process(&mut left, &mut right, &mut line);
        assert!(left.iter().any(|sample| *sample != 0.0));
    }
}
