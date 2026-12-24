use super::stage::{Stage, assert_plays, down, noise, plain, recording, reference, sample, up};

/// The frames in which the shortest attack ends.
const ATTACK: usize = 45;

#[test]
fn a_note_starts_its_slice_at_the_exact_sample() {
    let data = noise(24);
    for bars in 1..=4 {
        let recording = recording(&data, 12_001, bars);
        for slices in [1, 2, 4, 8, 16, 32, 64] {
            let count = u32::from(slices) * u32::from(bars);
            for number in [0, 1, count / 2, count - 1] {
                let Ok(number) = u8::try_from(number.min(count - 1).min(127)) else {
                    continue;
                };
                let output = Stage::play(&[recording], &plain(slices), &[down(0, number)], 300);
                let first = 12_001 * u32::from(number) / count;
                let expected = reference(&recording, first, 300);
                if expected.iter().any(|sample| sample.abs() > 0.01) {
                    assert_plays(&output[ATTACK..300], &expected[ATTACK..]);
                }
            }
        }
    }
}

#[test]
fn a_number_above_the_slices_of_all_bars_starts_nothing() {
    let data = noise(48);
    for (bars, slices, count) in [
        (1, 16, 16),
        (2, 16, 32),
        (3, 16, 48),
        (3, 32, 96),
        (1, 1, 1),
    ] {
        let recordings = [recording(&data, 24_001, bars)];
        for number in 0..128 {
            let mut stage = Stage::new(&recordings, &plain(slices));
            stage.press(&[down(0, number)]);
            stage.run(1);
            assert_eq!(stage.dropped, usize::from(number >= count), "{number}");
            assert_eq!(stage.is_idle(), number >= count);
        }
    }
}

#[test]
fn every_number_starts_a_slice_when_there_are_more_slices_than_numbers() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 3)];
    let output = Stage::play(&recordings, &plain(64), &[down(0, 127)], 300);
    let expected = reference(&recordings[0], 12_001 * 127 / 192, 300);
    assert_plays(&output[ATTACK..300], &expected[ATTACK..]);
}

#[test]
fn the_longest_recording_has_all_its_slices() {
    let data = vec![0; 192 * 100_000];
    let recordings = [recording(&data, 505 * 100_000, 4)];
    for number in [0, 63, 127] {
        let mut stage = Stage::new(&recordings, &plain(64));
        stage.press(&[down(0, number)]);
        stage.run(1);
        assert_eq!(stage.dropped, 0);
    }
}

#[test]
fn a_recording_with_fewer_bars_has_fewer_slices() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 3), recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &plain(16));
    stage.press(&[down(0, 40)]);
    stage.run(1000);
    assert_eq!(stage.dropped, 0);
    let (number, second) = sample(2);
    stage.set(number, second);
    stage.press(&[up(1100, 40), down(1200, 40), up(1300, 40), down(1400, 15)]);
    stage.run(1201);
    assert_eq!(stage.dropped, 1);
    stage.run(1500);
    assert_eq!(stage.dropped, 1);
}

#[test]
fn a_long_note_plays_on_into_the_next_slice() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let output = Stage::play(&recordings, &plain(64), &[down(0, 3)], 4000);
    let expected = reference(&recordings[0], 12_001 * 3 / 64, 4000);
    assert_plays(&output[ATTACK..4000], &expected[ATTACK..]);
}

#[test]
fn a_slice_ends_with_its_recording_and_frees_its_voice() {
    let data = noise(24);
    let recordings = [recording(&data, 12_000, 1)];
    let mut stage = Stage::new(&recordings, &plain(64));
    stage.press(&[down(0, 63)]);
    stage.run(1);
    assert!(!stage.is_idle());
    stage.run(400);
    assert!(stage.is_idle());
    let (sounding, silent) = stage.audio[0].split_at(12_000 - 12_000 * 63 / 64);
    assert!(sounding[180..].iter().any(|sample| *sample != 0.0));
    assert!(silent.iter().all(|sample| *sample == 0.0));
}
