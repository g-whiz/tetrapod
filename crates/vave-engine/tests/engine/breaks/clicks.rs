use core::{f64::consts::TAU, ops::Range};

use vave_dsp::{SAMPLE_RATE, decoder::STEP_SIZES};
use vave_engine::{Recording, SampleFormat};

use super::stage::{Press, Stage, down, plain, up};

const WINDOW: usize = 2048;
/// The frame at which the event begins, in the middle of the window.
const EVENT: u32 = 2048;
/// The length of the sound in frames, up to the end of the window.
const LENGTH: usize = EVENT as usize + WINDOW / 2;

/// The largest speed. A low tone then has so many samples in a cycle that the noise of
/// 3 bits lies far below a click.
const SPEED: u16 = 4;

const PHASES: usize = 16;

/// The most energy that the end of a replaced slice may put between 500 Hz and 2 kHz, in
/// decibels relative to all energy.
const REPLACED: f64 = -54.5;
const RELEASED: f64 = -44.5;

/// Returns the energy that an event adds from 500 Hz to 2 kHz, in decibels relative to all
/// energy of the sound with the event. A Hann window weights both.
fn click(without: &[f64], with: &[f64]) -> f64 {
    let added: Vec<f64> = without.iter().zip(with).map(|(a, b)| a - b).collect();
    decibels(energies(&added).0, energies(with).1)
}

fn decibels(part: f64, all: f64) -> f64 {
    10.0 * (part / all).log10()
}

/// Returns the energy from 500 Hz to 2 kHz, and all energy.
fn energies(signal: &[f64]) -> (f64, f64) {
    let circle: Vec<f64> = (0..WINDOW)
        .map(|place| (TAU * to_f64(place) / to_f64(WINDOW)).cos())
        .collect();
    let weighted: Vec<f64> = signal
        .iter()
        .zip(&circle)
        .map(|(sample, cosine)| sample * (0.5 - 0.5 * cosine))
        .collect();
    let energy = |bin: usize| {
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (place, sample) in weighted.iter().enumerate() {
            real += sample * circle[place * bin % WINDOW];
            imaginary += sample * circle[(place * bin + WINDOW / 4) % WINDOW];
        }
        real * real + imaginary * imaginary
    };
    let band: Range<f64> = 500.0..2000.0;
    let bin_width = f64::from(SAMPLE_RATE) / to_f64(WINDOW);
    let of_band: f64 = (0..=WINDOW / 2)
        .filter(|bin| band.contains(&(to_f64(*bin) * bin_width)))
        .map(energy)
        .sum();
    let squares: f64 = weighted.iter().map(|sample| sample * sample).sum();
    let all = 0.5 * (to_f64(WINDOW) * squares + energy(0) + energy(WINDOW / 2));
    (of_band, all)
}

fn to_f64(number: usize) -> f64 {
    f64::from(u32::try_from(number).unwrap())
}

/// Returns a sine whose event comes at `phase`, in parts of half a turn. As many samples of
/// silence follow it, which are the second slice.
fn sine(hertz: f64, phase: usize) -> Vec<u8> {
    let step = hertz / (f64::from(SAMPLE_RATE) * f64::from(SPEED));
    let event = f64::from(EVENT) * f64::from(SPEED);
    let half = to_f64(phase) / to_f64(2 * PHASES);
    let length = LENGTH.next_multiple_of(505) * usize::from(SPEED);
    let samples: Vec<i32> = (0..length)
        .map(|place| (TAU * (step * (to_f64(place) - event) + half)).sin())
        .map(|sample| {
            #[expect(clippy::cast_possible_truncation, reason = "the product has 16 bits")]
            let sample = (0.9 * 32_768.0 * sample) as i32;
            sample
        })
        .collect();
    let mut data: Vec<u8> = samples.chunks(505).flat_map(encode).collect();
    data.resize(2 * data.len(), 0);
    data
}

/// Encodes a block and takes for each sample the code that comes nearest to it.
fn encode(samples: &[i32]) -> Vec<u8> {
    let (mut sample, mut index) = (samples[0], 0_usize);
    let first = (samples[1] - sample).unsigned_abs();
    while index < 88 && u32::from(STEP_SIZES[index]) < first {
        index += 1;
    }
    let mut block = sample.to_le_bytes()[..2].to_vec();
    block.push(u8::try_from(index).unwrap());
    let codes: Vec<u32> = samples[1..]
        .iter()
        .map(|wanted| {
            let step = i32::from(STEP_SIZES[index]);
            let sizes = [0, step >> 1, step, step + (step >> 1)].map(|size| size + (step >> 3));
            let distance = wanted - sample;
            let error = |code: &usize| (sizes[*code] - distance.abs()).abs();
            let code = (0..4).min_by_key(error).unwrap();
            sample += sizes[code] * if distance < 0 { -1 } else { 1 };
            index = [
                index.saturating_sub(1),
                index.saturating_sub(1),
                index + 2,
                index + 6,
            ][code]
                .min(88);
            u32::from(distance < 0) << 2 | u32::try_from(code).unwrap()
        })
        .collect();
    for group in codes.chunks(8) {
        let codes = group.iter().rev().fold(0, |codes, code| codes << 3 | code);
        block.extend(&codes.to_le_bytes()[..3]);
    }
    block
}

/// Returns the sound of `presses` in the window around the event.
fn window(data: &[u8], presses: &[Press]) -> Vec<f64> {
    let samples = u32::try_from(data.len() / 192 * 505).unwrap();
    let rate = SAMPLE_RATE * f32::from(SPEED);
    let recording = Recording::new(SampleFormat::ThreeBit, data, rate, samples, 1).unwrap();
    let frames = u32::try_from(LENGTH).unwrap();
    let sound = Stage::play(&[recording], &plain(2), presses, frames);
    let part = &sound[LENGTH - WINDOW..LENGTH];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

/// Returns the loudest click of `event` for sines of 40 and 55 Hz at all phases.
fn worst_click(event: impl Fn(&[u8], &[f64]) -> Vec<f64>) -> f64 {
    let mut worst = f64::NEG_INFINITY;
    for hertz in [40.0, 55.0] {
        for phase in 0..PHASES {
            let data = sine(hertz, phase);
            let held = window(&data, &[down(0, 0)]);
            worst = worst.max(click(&held, &event(&data, &held)));
        }
    }
    worst
}

#[test]
fn the_noise_of_the_format_lies_far_below_a_click() {
    for hertz in [40.0, 55.0] {
        let held = window(&sine(hertz, 0), &[down(0, 0)]);
        let (of_band, all) = energies(&held);
        assert!(decibels(of_band, all) < REPLACED - 10.0);
    }
}

#[test]
fn a_replaced_slice_clicks_no_more_than_its_fade_may() {
    let worst = worst_click(|data, _| window(data, &[down(0, 0), down(EVENT, 1)]));
    assert!(worst < REPLACED, "{worst} dB");
    assert!(worst > REPLACED - 2.0, "{worst} dB");
}

#[test]
fn a_released_slice_clicks_no_more_than_the_shortest_release_may() {
    let worst = worst_click(|data, _| window(data, &[down(0, 0), up(EVENT, 0)]));
    assert!(worst < RELEASED, "{worst} dB");
    assert!(worst > RELEASED - 2.0, "{worst} dB");
}

#[test]
fn a_linear_fade_over_a_tick_fails_both_limits() {
    let worst = worst_click(|_, held| {
        let mut faded = held.to_vec();
        for (passed, sample) in faded[WINDOW / 2..].iter_mut().enumerate() {
            *sample *= (1.0 - to_f64(passed + 1) / 32.0).max(0.0);
        }
        faded
    });
    assert!(worst > RELEASED + 10.0, "{worst} dB");
}
