use core::{f64::consts::PI, ops::Range};

use vave_dsp::{
    Frequency, Ramp, TICK_FRAMES,
    oscillator::{Oscillator, Shape, Width},
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing,
    stability::assert_stays_finite,
};

mod widths;

const HERTZ: f32 = 997.3;

fn frequency(hertz: f32) -> Frequency {
    Frequency::new(hertz).unwrap()
}

const RISING_SAW: Shape = Shape::Saw(Width::MAX);

fn width(value: f32) -> Width {
    Width::new(value).unwrap()
}

fn saw(peak: f32) -> Shape {
    Shape::Saw(width(peak))
}

/// Returns a pulse that is high for a part of each cycle.
fn pulse(part: f32) -> Shape {
    Shape::Pulse(Width::limited((part - 0.05) / 0.9))
}

fn sine(clip: f32) -> Shape {
    Shape::Sine(width(clip))
}

fn random_pitched_shape(random: &mut Random) -> Shape {
    let width = width(random.between(0.0, 1.0));
    match random.word() >> 30 {
        0 => Shape::Sine(width),
        1 => Shape::Pulse(width),
        _ => Shape::Saw(width),
    }
}

fn random_shape(random: &mut Random) -> Shape {
    if random.word() >> 30 == 0 {
        Shape::Noise(width(random.between(0.0, 1.0)))
    } else {
        random_pitched_shape(random)
    }
}

fn steady(shape: Shape) -> Vec<f32> {
    let mut signal = vec![0.0; 16_384 + 128];
    Oscillator::new(frequency(HERTZ)).render(shape, &mut signal);
    signal.split_off(128)
}

fn harmonics(below: f64) -> Vec<f64> {
    (0..=22_u8)
        .map(|n| f64::from(n) * f64::from(HERTZ))
        .take_while(|hertz| *hertz < below)
        .collect()
}

fn assert_aliases_are_low(shape: Shape) {
    let signal = steady(shape);
    let spectrum = Spectrum::new(&signal);
    let fundamental = amplitude(&signal, f64::from(HERTZ));
    let aliases = |band: Range<f64>| {
        decibels(spectrum.peak(band, &harmonics(SAMPLE_RATE / 2.0)) / fundamental)
    };
    let (low, high) = (aliases(0.0..5000.0), aliases(5000.0..10_000.0));
    assert!(low <= -60.0, "an alias below 5 kHz is at {low} dB");
    assert!(high <= -50.0, "an alias below 10 kHz is at {high} dB");
}

fn assert_harmonics(shape: Shape, expected: impl Fn(f64) -> f64) {
    let signal = steady(shape);
    for hertz in &harmonics(5000.0)[1..] {
        let n = (hertz / f64::from(HERTZ)).round();
        let error = decibels(amplitude(&signal, *hertz) / expected(n));
        assert!(error.abs() <= 0.5, "harmonic {n} is off by {error} dB");
    }
}

/// One sample of an oscillator with parameters of its own.
#[derive(Clone, Copy, Debug)]
struct Step {
    hertz: f32,
    shape: Shape,
}

#[expect(clippy::cast_possible_truncation, reason = "an oscillator takes f32")]
fn to_f32(value: f64) -> f32 {
    value as f32
}

/// Returns the plain value of a wave with a pitch at a place in its cycle.
fn plain(shape: Shape, turn: f64) -> f64 {
    match shape {
        Shape::Saw(peak) => {
            let peak = f64::from(peak.value());
            if turn < peak {
                2.0 * turn / peak - 1.0
            } else {
                2.0 * (1.0 - turn) / (1.0 - peak) - 1.0
            }
        }
        Shape::Pulse(width) if turn < 0.05 + 0.9 * f64::from(width.value()) => 1.0,
        Shape::Pulse(_) => -1.0,
        Shape::Sine(width) => {
            let sine = -(2.0 * PI * turn).cos();
            let clipped = 1.5 * sine - 0.5 * sine.powi(3);
            sine + f64::from(width.value()) * (clipped - sine)
        }
        Shape::Noise(_) => panic!("a noise has no cycle"),
    }
}

/// Gives the steep part of a saw half a sample if it has less. Only the ends have a step.
fn limited(shape: Shape, hertz: f32) -> Shape {
    let shortest = hertz / vave_dsp::SAMPLE_RATE / 2.0;
    match shape {
        Shape::Saw(Width::MIN | Width::MAX) => shape,
        Shape::Saw(peak) => saw(peak.value().clamp(shortest, 1.0 - shortest)),
        _ => shape,
    }
}

/// Averages the plain waveform around each sample with a triangle that reaches to
/// the sample before and to the one after, which is what the correction stands for. A new
/// shape waits for the end of a cycle. A width moves over a control tick, and a step is only the
/// last sample of one.
fn averaged(steps: &[Step]) -> Vec<f64> {
    const PARTS: u32 = 1024;
    /// The oscillator counts its phase in whole parts of this size.
    const UNITS: f64 = 4_294_967_296.0;
    let mut output = vec![0.0; steps.len() + 1];
    let mut phase = 0.0;
    let mut turns = 0.0;
    let mut shape = limited(steps[0].shape, steps[0].hertz);
    let mut last = shape.width().value();
    for (place, step) in steps.iter().enumerate() {
        let increment = f64::from(step.hertz * (1.0 / vave_dsp::SAMPLE_RATE));
        let increment = (increment * UNITS).floor() / UNITS;
        let goal = step.shape.width().value();
        let way = to_f32((turns + 1.0 - phase) / increment).min(1.0);
        let left = (1.0 - way) / f32::from(TICK_FRAMES);
        let moved = Width::limited(goal + (last - goal) * left);
        let next = limited(step.shape.with_width(moved), step.hertz);
        last = goal;
        for part in 0..PARTS {
            let time = (f64::from(part) + 0.5) / f64::from(PARTS);
            let position = phase + increment * time;
            let current = if position.floor() > turns {
                next
            } else {
                shape
            };
            let value = plain(current, position.fract());
            output[place] += value * (1.0 - time) / f64::from(PARTS);
            output[place + 1] += value * time / f64::from(PARTS);
        }
        phase += increment;
        if phase.floor() > turns {
            turns = phase.floor();
            shape = next;
        }
    }
    output
}

/// Compares each sample with the averaged waveform. A change of the slope by a new pitch
/// is not spread, so it leaves a difference of a sixth of the change. The first sample is half
/// of the plain value.
fn assert_follows(steps: &[Step], tolerance: f64) {
    let mut oscillator = Oscillator::new(frequency(1.0));
    for (place, (step, expected)) in steps.iter().zip(averaged(steps)).enumerate() {
        let mut sample = [0.0];
        oscillator.set(frequency(step.hertz));
        oscillator.render(step.shape, &mut sample);
        let error = f64::from(sample[0]) - expected;
        assert!(
            place == 0 || error.abs() <= tolerance,
            "sample {place} is off by {error} for {step:?}"
        );
    }
}

#[test]
fn a_width_keeps_its_range() {
    assert_range(Width::new, Width::value, 0.0, 1.0);
}

#[test]
fn the_harmonics_of_a_saw_fall_with_their_number() {
    for shape in [RISING_SAW, saw(0.0)] {
        assert_harmonics(shape, |n| 2.0 / (PI * n));
    }
}

#[test]
fn a_width_moves_the_peak_of_a_saw() {
    for peak in [0.1, 0.3, 0.9] {
        assert_harmonics(saw(peak), |n| {
            let peak = f64::from(peak);
            2.0 * (PI * n * peak).sin().abs() / (PI * PI * n * n * peak * (1.0 - peak))
        });
    }
}

#[test]
fn a_width_adds_low_odd_harmonics_to_a_sine() {
    let sizes = |clip| {
        let signal = steady(sine(clip));
        [1.0, 2.0, 3.0, 5.0].map(|n| amplitude(&signal, n * f64::from(HERTZ)))
    };
    for (size, expected) in sizes(0.0).into_iter().zip([1.0, 0.0, 0.0, 0.0]) {
        assert!((size - expected).abs() < 0.001, "{size} is not {expected}");
    }
    for (size, expected) in sizes(1.0).into_iter().zip([1.125, 0.0, 0.125, 0.0]) {
        assert!((size - expected).abs() < 0.001, "{size} is not {expected}");
    }
}

/// The third harmonic of the last two pitches would lie above half the sample rate.
#[test]
fn a_sine_follows_its_formula_at_every_pitch() {
    for (hertz, third) in [
        (27.5, 0.125),
        (440.0, 0.125),
        (5_000.0, 0.125),
        (7_400.0, 0.0),
        (12_543.9, 0.0),
    ] {
        let mut signal = [0.0; 1024];
        let mut oscillator = Oscillator::new(frequency(hertz));
        for tick in signal.chunks_mut(32) {
            oscillator.render(sine(1.0), tick);
        }
        let increment = f64::from(hertz * (1.0 / vave_dsp::SAMPLE_RATE));
        let mut turns = increment;
        for (place, sample) in signal.iter().enumerate().skip(1) {
            let sine = -(2.0 * PI * turns).cos();
            let expected = (1.0 + third) * sine + third * (3.0 * sine - 4.0 * sine.powi(3));
            let error = f64::from(*sample) - expected;
            assert!(
                error.abs() < 0.000_06,
                "sample {place} at {hertz} Hz is off by {error}"
            );
            turns += increment;
        }
    }
}

#[test]
fn a_width_sets_how_bright_a_noise_is_and_keeps_its_level() {
    for (value, share) in [(0.0, 1.0 / 32.0), (0.5, 0.176_777), (1.0, 1.0)] {
        let mut signal = vec![0.0; 1 << 17];
        Oscillator::new(frequency(HERTZ)).render(Shape::Noise(width(value)), &mut signal);
        let power = |signal: &[f32]| {
            let squares = signal.iter().map(|sample| f64::from(*sample).powi(2));
            squares.sum::<f64>()
        };
        let level = decibels((power(&signal) / 131_072.0).sqrt());
        assert!(
            (level + 7.87).abs() < 0.6,
            "a width of {value} gives {level} dB"
        );
        let steps: Vec<f32> = signal.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let brightness = power(&steps) / power(&signal);
        let error = brightness / (2.0 * share) - 1.0;
        assert!(error.abs() < 0.03, "a width of {value} is off by {error}");
    }
}

#[test]
fn every_seed_gives_a_noise_of_its_own() {
    let noise = |seed| {
        let mut signal = [0.0; 4096];
        let oscillator = Oscillator::new(frequency(HERTZ));
        oscillator
            .with_seed(seed)
            .render(Shape::Noise(Width::MAX), &mut signal);
        signal
    };
    let (first, second) = (noise(1), noise(2));
    let products = first
        .iter()
        .zip(&second)
        .map(|(first, second)| first * second);
    let likeness = products.sum::<f32>() / first.iter().map(|sample| sample * sample).sum::<f32>();
    assert!(likeness.abs() < 0.06, "{likeness}");
}

#[test]
fn the_harmonics_of_a_pulse_depend_on_its_width() {
    for width in [0.1, 0.3, 0.45] {
        assert_harmonics(pulse(width), |n| {
            4.0 / (PI * n) * (PI * n * f64::from(width)).sin().abs()
        });
    }
}

#[test]
fn the_aliases_of_a_saw_are_low() {
    for peak in [0.0, 0.01, 0.2, 0.5, 0.97, 0.999, 1.0] {
        assert_aliases_are_low(saw(peak));
    }
}

#[test]
fn the_aliases_of_a_square_are_low() {
    assert_aliases_are_low(pulse(0.5));
}

/// The highest keys have the loudest aliases. A pulse has more than a saw, and a sine has none.
#[test]
fn aliases_below_5_khz_are_low_for_every_shape_width_and_key() {
    let shapes: [fn(Width) -> Shape; 3] = [Shape::Saw, Shape::Pulse, Shape::Sine];
    let widths = [0.0, 0.02, 0.3, 0.5, 0.95, 1.0];
    for key in (47..=127_u8).step_by(5) {
        let limit = if key <= 96 { -60.0 } else { -49.0 };
        let hertz = 440.3 * ((f32::from(key) - 69.0) / 12.0).exp2();
        let harmonics: Vec<f64> = (0..=300_u16)
            .map(|n| f64::from(n) * f64::from(hertz))
            .collect();
        for (number, shape) in shapes.iter().enumerate() {
            let limit = if number == 2 { -90.0 } else { limit };
            for value in widths {
                let mut signal = vec![0.0; 16_384 + 128];
                Oscillator::new(frequency(hertz)).render(shape(width(value)), &mut signal);
                let peak = Spectrum::new(&signal[128..]).peak(20.0..5000.0, &harmonics);
                let alias = decibels(peak);
                assert!(
                    alias < limit,
                    "{alias} dB for {:?} at {hertz} Hz",
                    shape(width(value))
                );
            }
        }
    }
}

#[test]
fn pitch_modulation_at_audio_rate_leaves_every_step_smooth() {
    for shape in [saw(0.3), pulse(0.3)] {
        let steps: Vec<Step> = (0..4096_u16)
            .map(|frame| Step {
                hertz: 1600.0 + 1400.0 * (f32::from(frame) * 0.043).sin(),
                shape,
            })
            .collect();
        assert_follows(&steps, 0.013);
    }
}

#[test]
fn random_jumps_of_the_pitch_and_the_width_leave_every_step_smooth() {
    let mut random = Random::new(0x0dd);
    let steps: Vec<Step> = (0..10_000)
        .map(|_| Step {
            hertz: random.between(1.0, 20_000.0),
            shape: pulse(random.between(0.05, 0.95)),
        })
        .collect();
    assert_follows(&steps, 0.003);
}

/// The oscillator plays a sine as it is and not averaged, which differs for high ones.
#[test]
fn a_new_shape_or_width_leaves_every_step_and_corner_smooth() {
    let mut random = Random::new(0x5a4e);
    for hertz in [40.0, 997.3, 4000.0, 12_543.9] {
        let steps: Vec<Step> = (0..10_000)
            .map(|_| random_pitched_shape(&mut random))
            .filter(|shape| hertz < 1000.0 || !matches!(shape, Shape::Sine(_)))
            .map(|shape| Step { hertz, shape })
            .collect();
        assert_follows(&steps, 0.02);
    }
}

/// Returns the largest step between two samples in the tick after a change of the shape, over many
/// starts. The output is one sample late, so the first step still belongs to the shape before.
fn largest_step(before: Shape, after: Shape) -> [f32; 2] {
    let mut most = [0.0_f32; 2];
    for start in 0..64_u8 {
        let mut oscillator = Oscillator::new(frequency(110.0)).with_seed(start.into());
        let mut signal = vec![0.0; 640 + usize::from(start) * 7];
        oscillator.render(before, &mut signal);
        let place = signal.len();
        signal.extend([0.0; 32]);
        oscillator.render(after, &mut signal[place..]);
        for (number, pair) in signal[place - 1..].windows(2).enumerate() {
            let most = &mut most[number.min(1)];
            *most = most.max((pair[1] - pair[0]).abs());
        }
    }
    most
}

/// A dark noise is so smooth that a step into another wave would be heard as a click.
#[test]
fn a_change_between_a_noise_and_a_wave_jumps_no_more_than_the_waves() {
    let largest_step = |before, after| {
        let [first, others] = largest_step(before, after);
        first.max(others)
    };
    let noise = Shape::Noise(Width::MIN);
    for wave in [
        sine(0.0),
        sine(1.0),
        saw(0.3),
        saw(0.0),
        RISING_SAW,
        pulse(0.5),
    ] {
        let limit = largest_step(wave, wave).max(largest_step(noise, noise)) + 0.05;
        let (to_noise, to_wave) = (largest_step(wave, noise), largest_step(noise, wave));
        assert!(to_noise < limit, "{to_noise} from {wave:?}");
        assert!(to_wave < limit, "{to_wave} to {wave:?}");
    }
}

#[test]
fn a_jump_of_the_width_of_a_noise_steps_no_more_than_the_noise() {
    let widths = [0.0, 0.3, 0.7, 1.0].map(|value| Shape::Noise(width(value)));
    for before in widths {
        for after in widths {
            let [_, limit] = largest_step(after, after);
            let [_, step] = largest_step(before, after);
            assert!(step < limit * 1.1, "{step} from {before:?} to {after:?}");
        }
    }
}

#[test]
fn added_samples_are_those_that_are_written() {
    for shape in [RISING_SAW, pulse(0.3)] {
        let mut writing = Oscillator::new(frequency(HERTZ));
        let mut adding = writing;
        let (mut written, mut sum) = ([9.0; 101], [0.25; 101]);
        writing.render(shape, &mut written);
        adding.add(shape, &mut sum);
        assert_eq!(sum, written.map(|sample| 0.25 + sample));
    }
}

#[test]
fn splits_change_nothing() {
    for shape in [RISING_SAW, pulse(0.3)] {
        assert_splits_change_nothing(|| {
            let mut oscillator = Oscillator::new(frequency(HERTZ));
            move |left: &mut [f32], _: &mut [f32]| oscillator.render(shape, left)
        });
    }
}

#[test]
fn the_output_stays_finite_while_every_parameter_jumps() {
    let mut oscillator = Oscillator::new(frequency(440.0));
    assert_stays_finite(|random, left, _| {
        oscillator.set(frequency(random.between(1.0, 20_000.0)));
        oscillator.render(random_shape(random), left);
        assert!(left.iter().all(|sample| sample.abs() <= 2.5));
    });
}

#[test]
fn the_state_fits_its_limit() {
    let size = size_of::<Oscillator>();
    assert!(size <= 32, "the state has {size} bytes");
}

#[test]
fn a_phase_starts_the_same_wave_at_a_later_place() {
    let frequency = frequency(vave_dsp::SAMPLE_RATE / 64.0);
    for shape in [RISING_SAW, pulse(0.3)] {
        let (mut early, mut late) = ([0.0; 128], [0.0; 128]);
        Oscillator::new(frequency).render(shape, &mut early);
        Oscillator::with_phase(frequency, 1 << 30).render(shape, &mut late);
        for (early, late) in early[17..].iter().zip(&late[1..]) {
            assert!((early - late).abs() < 1e-3, "{early} {late}");
        }
    }
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn a_long_run_gives_the_same_bits_as_single_samples() {
    for hertz in [
        1.0, 27.5, 997.3, 5512.5, 11_024.0, 11_025.0, 11_026.0, 14_700.0, 20_000.0,
    ] {
        for shape in [
            RISING_SAW,
            saw(0.3),
            pulse(0.05),
            pulse(0.5),
            pulse(0.95),
            Shape::Noise(width(0.3)),
        ] {
            for phase in [0, 1 << 30, u32::MAX - 7] {
                let mut together = Oscillator::with_phase(frequency(hertz), phase);
                let mut single = together;
                let (mut run, mut samples) = ([0.0; 1001], [0.0; 1001]);
                together.render(shape, &mut run);
                for sample in samples.chunks_mut(1) {
                    single.render(shape, sample);
                }
                assert_eq!(bits(&run), bits(&samples), "{shape:?} at {hertz} Hz");
            }
        }
    }
}

#[test]
fn a_blend_gives_the_same_bits_as_a_second_signal() {
    for shape in [RISING_SAW, pulse(0.3)] {
        for amount in [0.0, 0.3, 1.0] {
            let mut first = [0.0; 101];
            Oscillator::new(frequency(311.1)).render(RISING_SAW, &mut first);
            let mut expected = first;
            let mut oscillator = Oscillator::new(frequency(HERTZ));
            let mut second = [0.0; 101];
            oscillator.clone().render(shape, &mut second);
            Ramp::new(amount).blend(&mut expected, &second);
            oscillator.blend(shape, amount, &mut first);
            assert_eq!(bits(&first), bits(&expected), "{shape:?} by {amount}");
        }
    }
}
