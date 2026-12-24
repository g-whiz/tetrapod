use vave_dsp::{
    decoder::{self, Speed},
    three_bit,
};
use vave_samples::{BLOCK_SAMPLES, Format, encode};

use crate::signal::{noise, power, sine};

const FORMATS: [Format; 2] = [Format::ThreeBit, Format::FourBit];

fn decode(data: &[u8], format: Format) -> Vec<f64> {
    let speed = Speed::new(1.0).unwrap();
    let mut output = vec![0.0; data.len() / bytes(format) * BLOCK_SAMPLES];
    let result = if format == Format::ThreeBit {
        three_bit::Decoder::new(speed).render(data, &mut output)
    } else {
        decoder::Decoder::new(speed).render(data, &mut output)
    };
    result.unwrap();
    output.into_iter().map(f64::from).collect()
}

fn bytes(format: Format) -> usize {
    if format == Format::ThreeBit { 192 } else { 256 }
}

/// Returns what the decoder adds to the samples.
fn error(samples: &[f64], format: Format, shaping: f64) -> Vec<f64> {
    let decoded = decode(&encode(samples, format, shaping), format);
    decoded.iter().zip(samples).map(|(a, b)| a - b).collect()
}

/// Returns how far the error lies below the signal, in decibels.
fn quality(samples: &[f64], format: Format) -> f64 {
    let error = error(samples, format, 0.0);
    10.0 * (power(samples.iter().copied()) / power(error.into_iter())).log10()
}

#[test]
fn a_last_block_is_filled() {
    for format in FORMATS {
        for (samples, blocks) in [(0, 0), (1, 1), (505, 1), (506, 2)] {
            let data = encode(&vec![0.1; samples], format, 0.0);
            assert_eq!(data.len(), blocks * bytes(format), "{samples} samples");
        }
    }
}

#[test]
fn silence_stays_silent() {
    for format in FORMATS {
        let decoded = decode(&encode(&[0.0; 1010], format, 0.0), format);
        assert!(decoded.iter().all(|sample| *sample == 0.0), "{format:?}");
    }
}

#[test]
fn the_first_sample_of_each_block_is_exact() {
    let samples = noise(0.9, 5050);
    for format in FORMATS {
        let error = error(&samples, format, 0.0);
        let mut firsts = error.iter().step_by(BLOCK_SAMPLES);
        assert!(firsts.all(|error| error.abs() <= 0.5 / 32_768.0));
    }
}

#[test]
fn the_error_stays_far_below_the_signal() {
    let tone = sine(0.02, 0.8, 5050);
    let noise = noise(0.8, 5050);
    for (format, for_tone, for_noise) in [
        (Format::ThreeBit, 30.0, 11.0),
        (Format::FourBit, 38.0, 17.0),
    ] {
        let (tone, noise) = (quality(&tone, format), quality(&noise, format));
        assert!(
            tone > for_tone && noise > for_noise,
            "{format:?}: {tone} dB and {noise} dB"
        );
    }
}

#[test]
fn shaping_moves_the_error_to_low_frequencies() {
    let samples = noise(0.5, 10_100);
    let slope = |shaping| {
        let error = error(&samples, Format::ThreeBit, shaping);
        let changes = error.windows(2).map(|pair| pair[1] - pair[0]);
        power(changes) / power(error.iter().copied())
    };
    let (even, shaped) = (slope(0.0), slope(0.5));
    assert!(shaped < 0.8 * even, "{even} and {shaped}");
}

#[test]
fn values_above_full_scale_are_clipped() {
    for format in FORMATS {
        let decoded = decode(&encode(&[3.0; 505], format, 0.0), format);
        assert!(decoded.iter().all(|sample| *sample > 0.99), "{format:?}");
    }
}
