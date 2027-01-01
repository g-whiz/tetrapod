use core::{f64::consts::TAU, ops::Range};

use super::{SAMPLE_RATE, decibels, random::Random};

/// The amplitudes of the sines that a signal consists of, one for each step of
/// the sample rate divided by the length of the signal.
///
/// A window keeps a sine out of all bins but the nearest ones, where the
/// remainder is more than 90 dB below the sine.
pub(crate) struct Spectrum {
    amplitudes: Vec<f64>,
    bin: f64,
}

/// The number of bins on each side of a sine that hold a part of it.
const LEAKAGE: f64 = 5.0;

/// The bins that a noise of equal power would fill, for the window below.
const NOISE_BANDWIDTH: f64 = 2.004_353;

impl Spectrum {
    /// Analyzes `signal`, whose length is a power of two.
    pub(crate) fn new(signal: &[f32]) -> Self {
        let length = signal.len();
        let mut spectrum: Vec<[f64; 2]> = signal
            .iter()
            .enumerate()
            .map(|(place, sample)| [f64::from(*sample) * window(place, length), 0.0])
            .collect();
        transform(&mut spectrum);
        let scale = 2.0 / window_sum(length);
        Self {
            amplitudes: spectrum[..length / 2]
                .iter()
                .map(|[real, imaginary]| real.hypot(*imaginary) * scale)
                .collect(),
            bin: SAMPLE_RATE / as_f64(length),
        }
    }

    /// Returns the largest amplitude in `band`, given in hertz, away from the
    /// frequencies in `except`. An offset of the signal counts as a sine of 0 Hz.
    pub(crate) fn peak(&self, band: Range<f64>, except: &[f64]) -> f64 {
        self.within(band, except).fold(0.0, f64::max)
    }

    /// Returns the largest amplitude in `band`, given in hertz, away from every multiple of
    /// `spacing`.
    pub(crate) fn peak_between_multiples(&self, band: Range<f64>, spacing: f64) -> f64 {
        self.amplitudes
            .iter()
            .enumerate()
            .map(|(place, amplitude)| (as_f64(place) * self.bin, *amplitude))
            .filter(|(hertz, _)| {
                let distance = hertz - (hertz / spacing).round() * spacing;
                band.contains(hertz) && distance.abs() > LEAKAGE * self.bin
            })
            .fold(0.0, |peak, (_, amplitude)| peak.max(amplitude))
    }

    /// Returns the power in `band`, given in hertz, away from the frequencies in
    /// `except`. A sine with an amplitude of 1 has a power of 0.5.
    pub(crate) fn power(&self, band: Range<f64>, except: &[f64]) -> f64 {
        self.within(band, except)
            .map(|amplitude| amplitude * amplitude / 2.0)
            .sum::<f64>()
            / NOISE_BANDWIDTH
    }

    fn within(&self, band: Range<f64>, except: &[f64]) -> impl Iterator<Item = f64> {
        self.amplitudes
            .iter()
            .enumerate()
            .filter(move |(place, _)| {
                let hertz = as_f64(*place) * self.bin;
                band.contains(&hertz)
                    && except
                        .iter()
                        .all(|other| (hertz - other).abs() > LEAKAGE * self.bin)
            })
            .map(|(_, amplitude)| *amplitude)
    }
}

/// Returns the amplitude of the sine of `hertz` in `signal`, also when the
/// frequency lies between two bins of a [`Spectrum`].
///
/// Another sine has to be five bins or more away.
pub(crate) fn amplitude(signal: &[f32], hertz: f64) -> f64 {
    let (mut real, mut imaginary) = (0.0, 0.0);
    for (place, sample) in signal.iter().enumerate() {
        let (sin, cos) = (TAU * hertz / SAMPLE_RATE * as_f64(place)).sin_cos();
        let weighted = f64::from(*sample) * window(place, signal.len());
        real += weighted * cos;
        imaginary += weighted * sin;
    }
    real.hypot(imaginary) * 2.0 / window_sum(signal.len())
}

/// The four-term window of Blackman and Harris.
fn window(place: usize, length: usize) -> f64 {
    let turn = TAU * as_f64(place) / as_f64(length);
    0.358_75 - 0.488_29 * turn.cos() + 0.141_28 * (2.0 * turn).cos() - 0.011_68 * (3.0 * turn).cos()
}

fn window_sum(length: usize) -> f64 {
    0.358_75 * as_f64(length)
}

fn as_f64(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap())
}

fn transform(values: &mut [[f64; 2]]) {
    let length = values.len();
    assert!(length.is_power_of_two(), "{length} is not a power of two");
    let shift = usize::BITS - length.trailing_zeros();
    for place in 1..length {
        let other = place.reverse_bits() >> shift;
        if place < other {
            values.swap(place, other);
        }
    }
    let mut half = 1;
    while half < length {
        let turns: Vec<(f64, f64)> = (0..half)
            .map(|step| (-TAU * as_f64(step) / as_f64(2 * half)).sin_cos())
            .collect();
        for group in values.chunks_exact_mut(2 * half) {
            let (first, second) = group.split_at_mut(half);
            for ((a, b), (sin, cos)) in first.iter_mut().zip(second).zip(&turns) {
                let turned = [b[0] * cos - b[1] * sin, b[0] * sin + b[1] * cos];
                *b = [a[0] - turned[0], a[1] - turned[1]];
                *a = [a[0] + turned[0], a[1] + turned[1]];
            }
        }
        half *= 2;
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn signal(sample: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..16_384_u32)
        .map(|frame| sample(f64::from(frame) / SAMPLE_RATE) as f32)
        .collect()
}

#[test]
fn a_sine_is_measured_with_its_amplitude_and_nothing_beside_it() {
    let sine = signal(|time| 0.1 + 0.5 * (TAU * 997.3 * time + 0.4).sin());
    let error = decibels(amplitude(&sine, 997.3) / 0.5);
    assert!(error.abs() < 0.001, "the amplitude is off by {error} dB");

    let spectrum = Spectrum::new(&sine);
    let rest = decibels(spectrum.peak(0.0..20_000.0, &[0.0, 997.3]));
    assert!(rest < -90.0, "{rest} dB lie beside the sine");
    let power = spectrum.power(500.0..2000.0, &[]) / 0.125;
    assert!((power - 1.0).abs() < 0.001, "the power is off by {power}");
}

#[test]
fn a_faint_sine_beside_a_loud_one_is_measured() {
    let sines = signal(|time| (TAU * 997.3 * time).sin() + 0.001 * (TAU * 1250.7 * time).sin());
    let error = decibels(amplitude(&sines, 1250.7) / 0.001);
    assert!(error.abs() < 0.05, "the amplitude is off by {error} dB");
    let peak = decibels(Spectrum::new(&sines).peak(0.0..20_000.0, &[997.3]));
    assert!((-61.0..-59.9).contains(&peak), "the peak is {peak} dB");
}

#[test]
fn the_power_of_noise_is_measured() {
    let mut noise = vec![0.0; 16_384];
    Random::new(7).fill(&mut noise);
    let power = Spectrum::new(&noise).power(0.0..SAMPLE_RATE / 2.0, &[]);
    assert!((power * 3.0 - 1.0).abs() < 0.05, "the power is {power}");
}

#[test]
fn the_aliases_of_a_plain_saw_are_detected() {
    let fundamental = 997.3;
    let harmonics: Vec<f64> = (0..=22_u8)
        .map(|n| f64::from(n) * fundamental)
        .take_while(|hertz| *hertz < SAMPLE_RATE / 2.0)
        .collect();
    let clean = signal(|time| {
        harmonics[1..]
            .iter()
            .map(|hertz| (TAU * hertz * time).sin() * fundamental / hertz)
            .sum()
    });
    let plain = signal(|time| 1.0 - 2.0 * (fundamental * time).fract());
    let aliases = |saw: &[f32]| {
        let peak = Spectrum::new(saw).peak(0.0..5000.0, &harmonics);
        decibels(peak / amplitude(saw, fundamental))
    };
    assert!(aliases(&clean) < -85.0, "{}", aliases(&clean));
    assert!(aliases(&plain) > -60.0, "{}", aliases(&plain));
}
