use vave_samples::{Error, Wav};

use crate::signal::{riff, wav};

#[track_caller]
fn assert_refused(file: &[u8]) {
    let result = Wav::new(file);
    assert!(matches!(result, Err(Error::Wav(_))), "{result:?}");
}

fn all(wav: &Wav<'_>) -> Vec<f64> {
    wav.part(0..wav.length()).unwrap()
}

#[test]
fn both_sample_sizes_are_read() {
    let samples = [0.0, 0.5, -0.25, -1.0];
    for bits in [16, 24] {
        let file = wav(44_100, 1, bits, &samples);
        let recording = Wav::new(&file).unwrap();
        assert_eq!(all(&recording), samples, "{bits} bits");
        assert_eq!(recording.rate(), 44_100);
    }
}

#[test]
fn two_channels_are_summed_and_halved() {
    let samples = [0.5, 0.25, -1.0, -1.0, 0.5, -0.5];
    let file = wav(48_000, 2, 16, &samples);
    let recording = Wav::new(&file).unwrap();
    assert_eq!(all(&recording), [0.375, -1.0, 0.0]);
    assert_eq!(recording.part(1..2).unwrap(), [-1.0]);
    for outside in [2..4, 4..4, 0..usize::MAX] {
        assert_eq!(recording.part(outside), None);
    }
}

#[test]
fn other_chunks_are_skipped() {
    let plain = wav(44_100, 1, 16, &[0.5]);
    let (format, data) = (&plain[20..36], &plain[44..46]);
    let file = riff(&[
        (b"LIST", b"odd"),
        (b"fmt ", format),
        (b"cue ", b""),
        (b"data", data),
    ]);
    assert_eq!(all(&Wav::new(&file).unwrap()), [0.5]);
}

#[test]
fn every_cut_file_is_refused() {
    let file = wav(44_100, 2, 24, &[0.1; 8]);
    for length in 0..file.len() {
        assert_refused(&file[..length]);
    }
}

#[test]
fn wrong_formats_are_refused() {
    for (rate, channels, bits) in [
        (7_999, 1, 16),
        (192_001, 1, 16),
        (44_100, 3, 16),
        (44_100, 1, 8),
    ] {
        assert_refused(&wav(rate, channels, bits, &[]));
    }
    let good = wav(44_100, 1, 16, &[0.5, 0.5]);
    for (part, place, value) in [
        ("kind", 20, 3),
        ("frame length", 32, 3),
        ("no frame length", 32, 0),
        ("half a frame", 40, 3),
        ("samples after the end", 43, 255),
        ("format after the end", 17, 255),
    ] {
        let mut file = good.clone();
        file[place] = value;
        let result = Wav::new(&file);
        assert!(matches!(result, Err(Error::Wav(_))), "{part}: {result:?}");
    }
    assert_refused(&riff(&[(b"data", &[0; 4])]));
}

#[test]
fn no_change_of_one_byte_makes_the_reader_panic() {
    let good = wav(44_100, 2, 16, &[0.5; 4]);
    for place in 0..good.len() {
        for value in 0..=u8::MAX {
            let mut file = good.clone();
            file[place] = value;
            if let Ok(recording) = Wav::new(&file) {
                assert!(all(&recording).iter().all(|sample| sample.abs() <= 1.0));
            }
        }
    }
}
