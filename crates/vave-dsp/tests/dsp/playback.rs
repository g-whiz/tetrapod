//! Tests of the interpolation that the decoders of both formats share.

use core::f64::consts::{PI, TAU};
use vave_dsp::{
    decoder::{self, Place, Speed},
    three_bit,
};

use crate::support::decibels;

const FORMATS: [Format; 2] = [Format::ThreeBit, Format::FourBit];

#[derive(Clone, Copy, Debug)]
enum Format {
    ThreeBit,
    FourBit,
}

impl Format {
    fn codes(self) -> Vec<u8> {
        match self {
            Self::ThreeBit => (0..16).step_by(2).collect(),
            Self::FourBit => (0..16).collect(),
        }
    }

    /// Writes a block that starts at `place`, without its codes.
    fn header(self, place: Place) -> Vec<u8> {
        let [low, high] = place.sample().to_le_bytes();
        match self {
            Self::ThreeBit => vec![low, high, place.step_index()],
            Self::FourBit => vec![low, high, place.step_index(), 0],
        }
    }

    fn pack(self, codes: [u8; 8]) -> Vec<u8> {
        match self {
            Self::ThreeBit => three_bit::pack(codes).into(),
            Self::FourBit => {
                let pairs = codes.as_chunks::<2>().0.iter();
                pairs.map(|[first, second]| first | second << 4).collect()
            }
        }
    }

    fn play(self, data: &[u8], start: u32, speed: f32, frames: usize) -> Vec<f32> {
        let speed = Speed::new(speed).unwrap();
        let mut output = vec![9.0; frames];
        match self {
            Self::ThreeBit => {
                let mut decoder = three_bit::Decoder::new(speed);
                decoder.start_at(start);
                decoder.render(data, &mut output).unwrap();
            }
            Self::FourBit => {
                let mut decoder = decoder::Decoder::new(speed);
                decoder.start_at(start);
                decoder.render(data, &mut output).unwrap();
            }
        }
        output
    }

    /// Encodes `samples` from -1 to 1 with the closest code for each. The first block starts
    /// `lead` samples before them, and the samples decode to the same values for each `lead`.
    fn encode(self, samples: &[f64], lead: usize) -> Vec<u8> {
        #[expect(clippy::cast_possible_truncation, reason = "the samples are below 1")]
        let wanted: Vec<i16> = samples.iter().map(|x| (x * 32_768.0) as i16).collect();
        let mut place = Place::START;
        let mut steps: Vec<_> = (0..lead).map(|_| (place, 0)).collect();
        for wanted in wanted {
            let distance = |code: &u8| place.follow(*code).sample().abs_diff(wanted);
            let code = self.codes().into_iter().min_by_key(distance).unwrap();
            place = place.follow(code);
            steps.push((place, code));
        }
        let mut data = Vec::new();
        for block in steps.chunks(505) {
            let (first, others) = block.split_first().unwrap();
            data.extend(self.header(first.0));
            let mut codes: Vec<u8> = others.iter().map(|(_, code)| *code).collect();
            codes.resize(504, 0);
            data.extend(
                codes
                    .as_chunks()
                    .0
                    .iter()
                    .flat_map(|codes| self.pack(*codes)),
            );
        }
        data
    }
}

enum Voice {
    ThreeBit(three_bit::Decoder),
    FourBit(decoder::Decoder),
}

impl Voice {
    fn new(format: Format) -> Self {
        let speed = Speed::new(1.0).unwrap();
        match format {
            Format::ThreeBit => Self::ThreeBit(three_bit::Decoder::new(speed)),
            Format::FourBit => Self::FourBit(decoder::Decoder::new(speed)),
        }
    }

    fn start_at(&mut self, sample: u32) {
        match self {
            Self::ThreeBit(decoder) => decoder.start_at(sample),
            Self::FourBit(decoder) => decoder.start_at(sample),
        }
    }

    /// Returns the next frames, also as an error if a header is wrong.
    fn render(&mut self, data: &[u8], speed: f32, frames: usize) -> Result<Vec<f32>, Vec<f32>> {
        let speed = Speed::new(speed).unwrap();
        let mut output = vec![9.0; frames];
        let result = match self {
            Self::ThreeBit(decoder) => {
                decoder.set(speed);
                decoder.render(data, &mut output)
            }
            Self::FourBit(decoder) => {
                decoder.set(speed);
                decoder.render(data, &mut output)
            }
        };
        if result.is_ok() {
            Ok(output)
        } else {
            Err(output)
        }
    }
}

/// Returns the value between `samples` at `place` for a sound without anything above half
/// their rate.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "all places are positive and below 10,000"
)]
fn ideal(samples: &[f32], place: f64) -> f64 {
    const REACH: f64 = 40.0;
    let first = (place - REACH).max(0.0).ceil() as usize;
    let last = ((place + REACH) as usize).min(samples.len() - 1);
    let terms = (first..=last).map(|number| {
        let distance = place - number as f64;
        let window = (PI * distance / (2.0 * REACH)).cos().powi(2);
        let sinc = if distance.abs() < 1e-9 {
            1.0
        } else {
            (PI * distance).sin() / (PI * distance)
        };
        f64::from(samples[number]) * sinc * window
    });
    terms.sum()
}

fn line(samples: &[f32], place: f64) -> f64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "all places are positive and below 10,000"
    )]
    let whole = place as usize;
    let [first, second] = [0, 1].map(|next| f64::from(samples[whole + next]));
    first + (second - first) * place.fract()
}

/// Returns the level of the difference between both sounds, in decibels below `expected`.
fn error(output: &[f64], expected: &[f64]) -> f64 {
    let difference: f64 = output
        .iter()
        .zip(expected)
        .map(|(a, b)| (a - b).powi(2))
        .sum();
    let power: f64 = expected.iter().map(|x| x * x).sum();
    decibels((difference / power).sqrt())
}

fn sine(cycles_per_sample: f64, count: u16) -> Vec<f64> {
    let phases = (0..count).map(|number| TAU * cycles_per_sample * f64::from(number));
    phases.map(|phase| 0.5 * phase.sin()).collect()
}

fn places(speed: f32, frames: u16) -> impl Iterator<Item = f64> {
    (0..frames).map(move |frame| f64::from(speed) * f64::from(frame))
}

/// A straight line misses each limit by at least 8 dB. The noise of the codes is a part of the
/// errors, so the limits hold only for these levels.
#[test]
fn a_tone_keeps_its_level_and_its_shape_between_the_samples() {
    for (tone, limit) in [(0.15, -33.0), (0.25, -27.0), (0.35, -18.0)] {
        for format in FORMATS {
            let data = format.encode(&sine(tone, 3000), 0);
            let samples = format.play(&data, 0, 1.0, 3000);
            for (speed, frames) in [
                (0.3, 2400),
                (0.59, 2400),
                (0.811, 2400),
                (1.1, 2400),
                (1.5, 1900),
                (2.7, 1050),
                (3.9, 750),
            ] {
                let output = format.play(&data, 0, speed, frames.into());
                let expected = places(speed, frames).map(|p| ideal(&samples, p));
                let expected: Vec<f64> = expected.collect();
                let output: Vec<f64> = output.into_iter().map(f64::from).collect();
                let found = error(&output[100..], &expected[100..]);
                assert!(found < limit, "{format:?} {tone} at {speed}: {found}");
                let lines: Vec<f64> = places(speed, frames).map(|p| line(&samples, p)).collect();
                let line = error(&lines[100..], &expected[100..]);
                assert!(line > limit + 8.0, "{format:?} {tone} at {speed}: {line}");
            }
        }
    }
}

#[test]
fn a_constant_level_stays_exactly_as_it_is_between_the_samples() {
    for format in FORMATS {
        let data = format.encode(&[0.25; 505], 0);
        let place = Place::new(8_192, 0).unwrap();
        let mut level = format.header(place);
        level.resize(data.len(), 0);
        let output = format.play(&level, 8, 1.0 / 64.0, 480 * 64);
        assert!(output.iter().all(|sample| *sample == 0.25), "{format:?}");
    }
}

/// Silence stands before the first sample and after the last one.
#[test]
fn the_first_and_the_last_samples_are_interpolated_like_the_others() {
    for format in FORMATS {
        let mut wanted = vec![0.0; 505];
        for (sample, wave) in wanted.iter_mut().rev().zip(sine(0.1, 60)) {
            *sample = wave;
        }
        for (sample, wave) in wanted.iter_mut().zip(sine(0.1, 60)) {
            *sample = -wave;
        }
        let data = format.encode(&wanted, 0);
        let samples = format.play(&data, 0, 1.0, 505);
        let output = format.play(&data, 0, 0.25, 505 * 4);
        let expected: Vec<f64> = places(0.25, 505 * 4).map(|p| ideal(&samples, p)).collect();
        let output: Vec<f64> = output.into_iter().map(f64::from).collect();
        for range in [0..200, 505 * 4 - 200..505 * 4 - 4] {
            let found = error(&output[range.clone()], &expected[range.clone()]);
            assert!(found < -30.0, "{format:?} {range:?}: {found}");
        }
    }
}

#[test]
fn the_border_of_a_block_changes_nothing() {
    for format in FORMATS {
        let samples = sine(0.2, 2000);
        let play = |lead: u16, speed: f32| {
            let data = format.encode(&samples, lead.into());
            format.play(&data, u32::from(lead) + 10, speed, 1900)
        };
        for speed in [0.015_625, 0.59, 1.0] {
            let expected = play(0, speed);
            for lead in [1, 2, 7, 8, 9, 250, 494, 495, 496, 504] {
                assert_eq!(play(lead, speed), expected, "{format:?} {lead} at {speed}");
            }
        }
    }
}

/// The filter reads the samples before the start, also those of the block before.
#[test]
fn a_start_at_any_sample_goes_on_at_any_speed_like_the_whole_recording() {
    for format in FORMATS {
        let data = format.encode(&sine(0.2, 1515), 0);
        let whole = format.play(&data, 0, 0.75, 2020);
        for (part, start) in (0..1500).step_by(3).enumerate() {
            let frames = (whole.len() - 4 * part).min(40);
            let output = format.play(&data, start, 0.75, frames);
            assert_eq!(
                output,
                whole[4 * part..][..frames],
                "{format:?} from {start}"
            );
        }
    }
}

/// At twice the speed, a tone at 0.3 cycles for each sample folds to 0.4 for each frame, as
/// it would with any filter that leaves it in.
#[test]
fn a_fast_speed_reads_the_samples_as_they_are() {
    for format in FORMATS {
        let data = format.encode(&sine(0.3, 3000), 0);
        let samples = format.play(&data, 0, 1.0, 3000);
        for speed in [2_u8, 3, 4] {
            let output = format.play(&data, 0, f32::from(speed), 700);
            let expected: Vec<f32> = samples.iter().step_by(speed.into()).copied().collect();
            assert_eq!(output, expected[..700], "{format:?} at {speed}");
        }
    }
}

#[test]
fn a_wrong_header_counts_as_silence_in_the_filter() {
    let samples = sine(0.05, 1_300);
    for format in FORMATS {
        let data = format.encode(&samples, 0);
        let block = data.len() / 3;
        let step_index = |number: usize| number * block + 2;
        let mut damaged = data.clone();
        damaged[step_index(1)] = 89;
        let mut silent = data.clone();
        silent[block..].fill(0);

        for speed in [0.3, 0.5, 0.75, 1.5, 3.7] {
            for length in [1, 7, 32, 128] {
                let mut voice = Voice::new(format);
                voice.render(&data, 1.0, 32).unwrap();
                voice.start_at(480);
                let expected = format.play(&silent, 480, speed, 128);
                let mut places = places(speed, 128).map(|place| 480.0 + place);
                for expected in expected.chunks(length) {
                    let found = voice.render(&damaged, speed, expected.len());
                    let output = found.unwrap_or_else(|output| output);
                    for ((found, expected), place) in output.iter().zip(expected).zip(&mut places) {
                        let expected = if place > 504.0 { 0.0 } else { *expected };
                        assert_eq!(*found, expected, "{format:?} {speed} {length} at {place}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_start_does_not_need_the_header_of_the_block_before() {
    let samples = sine(0.05, 1_300);
    for format in FORMATS {
        let data = format.encode(&samples, 0);
        let mut damaged = data.clone();
        damaged[2] = 89;
        for start in 505..=508 {
            let mut voice = Voice::new(format);
            voice.render(&data, 1.0, 32).unwrap();
            voice.start_at(start);
            let output = voice.render(&damaged, 0.75, 200).unwrap();
            let expected = format.play(&data, start, 0.75, 200);
            assert_eq!(output[4..], expected[4..], "{format:?} at {start}");
        }
    }
}

#[test]
fn a_used_decoder_starts_as_a_new_one() {
    let samples = sine(0.05, 1_300);
    for format in FORMATS {
        let data = format.encode(&samples, 0);
        for start in 0..=4 {
            let mut voice = Voice::new(format);
            voice.start_at(700);
            voice.render(&data, 0.75, 50).unwrap();
            voice.start_at(start);
            let output = voice.render(&data, 0.75, 200).unwrap();
            assert_eq!(
                output,
                format.play(&data, start, 0.75, 200),
                "{format:?} at {start}"
            );
        }
    }
}
