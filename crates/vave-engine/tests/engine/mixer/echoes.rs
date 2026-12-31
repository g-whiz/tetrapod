use vave_dsp::{
    StereoGain, TICK_FRAMES,
    reverb::{Decay, Reverb},
};
use vave_engine::{
    MIXER, StereoBlock, TrackAudio,
    mixer::{DELAY_SAMPLES, Echoes, Mixer, Performance},
};
use vave_mod::{Norm, Sum};
use vave_seq::{BlockOutput, TRACKS};

use super::stage::{Stage, track};
use crate::random::Random;

const DECAY: u8 = 4;
const LEVEL: u8 = 5;

/// The reverb as it runs after the sum, with what the tracks send in the same block.
struct Reference {
    kernel: Option<Reverb>,
    line: Vec<i16>,
    level: f32,
    gain: StereoGain,
}

impl Reference {
    fn new() -> Self {
        Self {
            kernel: None,
            line: vec![0; Reverb::LINE_SAMPLES],
            level: 0.0,
            gain: StereoGain::new(0.0, 0.0),
        }
    }

    fn render(&mut self, input: &StereoBlock, [decay, level]: [Norm; 2]) -> [Vec<f32>; 2] {
        let decay = Decay::new(value(DECAY, decay)).unwrap();
        let level = 0.25 * value(LEVEL, level);
        if self.kernel.is_none() {
            self.level = level;
            self.gain = StereoGain::new(level, level);
        }
        let kernel = self.kernel.get_or_insert_with(|| Reverb::new(decay));
        kernel.set(decay);
        let [mut left, mut right] = [input.left().to_vec(), input.right().to_vec()];
        kernel.process(&mut left, &mut right, &mut self.line);
        let distance = level - self.level;
        self.level = level;
        let tick = usize::from(TICK_FRAMES);
        let ticks = left.chunks_mut(tick).zip(right.chunks_mut(tick));
        for ((left, right), rest) in ticks.zip([0.75, 0.5, 0.25, 0.0]) {
            let gain = level - distance * rest;
            self.gain.set(gain, gain);
            self.gain.process(left, right);
        }
        [left, right]
    }
}

fn value(number: u8, norm: Norm) -> f32 {
    let mut parameters = MIXER.parameters().iter();
    let parameter = parameters.find(|entry| entry.number() == number).unwrap();
    parameter.curve().apply(Sum::new(norm.to_f32()))
}

fn norm(random: &mut Random) -> Norm {
    Norm::new(u16::try_from(random.below(32_769)).unwrap()).unwrap()
}

/// Returns noise whose sends change in each tick, or silence.
fn noise(random: &mut Random, is_silent: bool, has_sends: bool) -> TrackAudio {
    let mut audio = TrackAudio::SILENT;
    if is_silent {
        return audio;
    }
    for (_, mut tick) in audio.ticks_mut() {
        if has_sends {
            tick.set_sends([norm(random).to_f32(), norm(random).to_f32()]);
        }
        for sample in tick.channels().into_iter().flatten() {
            *sample = norm(random).to_f32() - 0.5;
        }
    }
    audio
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn a_reverb_ahead_of_the_sum_has_the_bits_of_one_behind_it() {
    let (mut heard, mut quiet, mut songs) = (0, 0, 0);
    for seed in 1..=4 {
        let mut random = Random::new(seed);
        let (mut stage, mut reference) = (Stage::new(), Reference::new());
        let defaults = [DECAY, LEVEL].map(|number| {
            let mut parameters = MIXER.parameters().iter();
            let parameter = parameters.find(|entry| entry.number() == number);
            parameter.unwrap().default_value()
        });
        let mut values = defaults;
        let (mut is_silent, mut has_sends) = (seed % 2 == 0, true);
        for block in 0..6000 {
            match random.below(120) {
                0..12 => values[0] = norm(&mut random),
                12..24 => values[1] = norm(&mut random),
                24..27 => values[1] = Norm::ZERO,
                27..30 => values[1] = Norm::ONE,
                30 => is_silent = !is_silent,
                31 => has_sends = !has_sends,
                32 => {
                    let place = track(random.byte_below(4));
                    let on = random.below(2) == 0;
                    stage.performance = stage.performance.with_reverb_throw(place, on);
                }
                33 => {
                    stage.performance = Performance::NONE;
                    stage.set_tempo(60 + u16::from(random.byte_below(120)));
                    for parameter in MIXER.parameters() {
                        stage.set(parameter.number(), parameter.default_value());
                    }
                    values = defaults;
                    songs += 1;
                }
                _ => {}
            }
            if block % 1500 == 700 {
                (is_silent, values) = (true, [Norm::ZERO, Norm::ONE]);
            }
            if block % 1500 == 1400 {
                is_silent = false;
            }
            stage.set(DECAY, values[0]);
            stage.set(LEVEL, values[1]);
            let tracks = [(); TRACKS].map(|()| noise(&mut random, is_silent, has_sends));
            stage.render(tracks.each_ref());
            let (sum, _, reverb, _) = stage.mixer.split();
            let [left, right] = reference.render(sum.reverb(), values);
            let output = reverb.output();
            assert!(
                bits(output.left()) == bits(&left) && bits(output.right()) == bits(&right),
                "block {block} with the seed {seed}"
            );
            let is_heard = left.iter().chain(&right).any(|sample| *sample != 0.0);
            *(if is_heard { &mut heard } else { &mut quiet }) += 1;
        }
    }
    println!("{heard} blocks with echoes, {quiet} without, {songs} songs");
    assert!(heard > 10_000 && quiet > 1_000 && songs > 50);
}

#[test]
fn lost_echoes_are_silent_and_the_rest_plays_on() {
    let mut random = Random::new(9);
    let events = BlockOutput::new();
    let mut lost = Mixer::new();
    let mut dry = Mixer::new();
    let lines = || {
        let delay: Box<[i16; DELAY_SAMPLES]> = vec![0; DELAY_SAMPLES].try_into().unwrap();
        let reverb: Box<[i16; Reverb::LINE_SAMPLES]> =
            vec![0; Reverb::LINE_SAMPLES].try_into().unwrap();
        (delay, reverb)
    };
    let ((mut lost_delay, mut lost_reverb), (mut dry_delay, _)) = (lines(), lines());
    let [mut lost_output, mut dry_output] = [StereoBlock::SILENT, StereoBlock::SILENT];
    let mut differs = false;
    for block in 0..2000 {
        let echoes = if block < 400 {
            lost.reverb_work(&mut lost_reverb).run();
            Echoes::Rendered
        } else {
            Echoes::Lost
        };
        let mut tracks = [(); TRACKS].map(|()| noise(&mut random, block % 200 > 100, true));
        for audio in &mut tracks {
            for (_, mut tick) in audio.ticks_mut() {
                for sample in tick.channels().into_iter().flatten() {
                    *sample *= 0.05;
                }
            }
        }
        let audio = tracks.each_ref();
        let performance = &Performance::NONE;
        lost.finish(
            audio,
            performance,
            &events,
            &mut lost_delay,
            echoes,
            &mut lost_output,
        );
        let echoes = Echoes::Lost;
        dry.finish(
            audio,
            performance,
            &events,
            &mut dry_delay,
            echoes,
            &mut dry_output,
        );
        assert_eq!(
            lost.split().1.output().left(),
            dry.split().1.output().left()
        );
        let outputs = [&lost_output, &dry_output].map(|output| [output.left(), output.right()]);
        let pairs = outputs[0].iter().zip(outputs[1]);
        let distance = pairs
            .flat_map(|(one, other)| one.iter().zip(other))
            .fold(0.0_f32, |most, (one, other)| most.max((one - other).abs()));
        differs |= block < 400 && distance > 0.001;
        assert!(
            block < 400 + 1000 || distance < 1e-6,
            "block {block}: {distance}"
        );
    }
    assert!(differs, "the echoes were never heard");
}
