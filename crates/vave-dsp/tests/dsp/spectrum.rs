//! The levels of the frequencies in a sound.

use core::iter;

use vave_dsp::spectrum::{LEVELS, LOWEST_LEVEL, Ring, Spectrum};

const SAMPLES: usize = 2048;

#[expect(clippy::cast_possible_truncation, reason = "the samples are rounded")]
fn sine(hertz: f64, level: f64) -> Vec<f32> {
    let step = hertz / 44_100.0 * core::f64::consts::TAU;
    let frames = (0..3000).map(f64::from);
    frames
        .map(|frame| (level * (step * frame).sin()) as f32)
        .collect()
}

fn levels(ring: &Ring) -> [f32; LEVELS] {
    let mut spectrum = Spectrum::new();
    let mut steps = iter::repeat_with(|| spectrum.step(ring)).take(4);
    steps.find_map(|levels| levels).unwrap()
}

/// Returns the number and the level of the loudest one.
fn loudest(levels: &[f32; LEVELS]) -> (usize, f32) {
    let levels = levels.iter().copied().enumerate();
    levels
        .max_by(|(_, one), (_, other)| one.total_cmp(other))
        .unwrap()
}

#[test]
fn a_sine_appears_at_its_frequency_and_keeps_its_level() {
    for (number, place) in (0..LEVELS).zip((0..).map(f64::from)).skip(4) {
        let octaves = 10.0 * (place + 0.5) / 51.0;
        let hertz = 20.0 * octaves.exp2();
        for (level, expected) in [(1.0, 0.0), (0.1, -20.0)] {
            let ring = Ring::new();
            let sound = sine(hertz, level);
            for part in sound.chunks(128) {
                ring.add(part, part);
            }
            let levels = levels(&ring);
            let (place, found) = loudest(&levels);
            assert!(
                place.abs_diff(number) <= usize::from(number < 14),
                "{hertz}: {place}"
            );
            assert!(
                (-1.7..0.2).contains(&(found - expected)),
                "{hertz}: {found}"
            );
            for (other, found) in levels.iter().enumerate() {
                let is_far = other.abs_diff(number) > 15;
                assert!(
                    !is_far || *found < expected - 55.0,
                    "{hertz}: {other} {found}"
                );
            }
        }
    }
}

#[test]
fn silence_has_the_lowest_level_also_after_a_sound() {
    let ring = Ring::new();
    assert_eq!(levels(&ring), [LOWEST_LEVEL; LEVELS]);
    let sound = sine(1000.0, 1.0);
    ring.add(&sound, &sound);
    assert!(loudest(&levels(&ring)).1 > -2.0);
    ring.clear();
    assert_eq!(levels(&ring), [LOWEST_LEVEL; LEVELS]);
    ring.add(&sound, &sound);
    for _ in 0..SAMPLES / 128 {
        ring.add(&[0.0; 128], &[0.0; 128]);
    }
    assert_eq!(levels(&ring), [LOWEST_LEVEL; LEVELS]);
}

#[test]
fn both_channels_count_by_half_and_opposite_ones_cancel() {
    let sound = sine(1000.0, 0.5);
    let opposite: Vec<f32> = sound.iter().map(|sample| -sample).collect();
    let silent = vec![0.0; sound.len()];
    let of = |left: &[f32], right: &[f32]| {
        let ring = Ring::new();
        ring.add(left, right);
        loudest(&levels(&ring)).1
    };
    let both = of(&sound, &sound);
    assert!((of(&sound, &silent) - both + 6.02).abs() < 0.05);
    assert!((of(&silent, &sound) - both + 6.02).abs() < 0.05);
    assert_eq!(of(&sound, &opposite), LOWEST_LEVEL);
}
