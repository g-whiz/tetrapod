use vave_dsp::{
    Frequency, compressor,
    compressor::Compressor,
    distortion::{Bias, Distortion, Drive, Kind, Mix as DistortionMix, Options, Tone},
    eq::{BandFrequency, Bell, EdgeType, Eq, Gain, MiddleType, Quality, Shelf},
    gate,
    gate::Gate,
    ring_modulator::{Mix, RingModulator},
};
use vave_engine::{COMPRESSOR, DISTORTION, EQ, GATE, RING_MODULATOR, added_mix};
use vave_mod::{ModuleDescriptor, Norm};

use super::{ALL, Rack, TICK, Tick, bits, tone};
use crate::random::Random;

/// Moves every parameter of a module except `On` to a random place.
fn shuffle(rack: &mut Rack, module: &ModuleDescriptor, random: &mut Random) {
    for parameter in &module.parameters()[1..] {
        let steps = u16::try_from(random.below(32_768)).unwrap();
        rack.set(parameter.number(), Norm::saturating(steps));
    }
}

/// Plays a tone of two levels and compares each tick with that of `kernel`, which gets the
/// rack to read its parameters. They change every 30 ticks, except a `Mix` that the kernel does
/// not have, which stays at its default.
fn assert_bits(module: &'static ModuleDescriptor, mut kernel: impl FnMut(&Rack, &mut Tick)) {
    let mut random = Random::new(17);
    let mut rack = Rack::new(Some(module));
    let mut changed = 0;
    for tick in 0..3000 {
        if tick % 30 == 0 {
            shuffle(&mut rack, module, &mut random);
            if let Some(mix) = added_mix(module.kind()) {
                rack.set(mix, Norm::ONE);
            }
            if module.kind() == EQ.kind() {
                for (number, entry) in [(12, 3), (13, 1), (14, 3), (15, 3)] {
                    rack.set(number, Norm::for_choice(entry, 4));
                }
            }
        }
        let level = if tick % 20 < 10 { 1.0 } else { 0.01 };
        let input = tone(110.0, 0.1, tick).map(|channel| channel.map(|sample| level * sample));
        let output = rack.process(input);
        let mut expected = input;
        kernel(&rack, &mut expected);
        assert_eq!(bits(output), bits(expected), "tick {tick}");
        changed += u32::from(bits(output) != bits(input));
    }
    assert!(changed > 400, "{changed}");
}

/// All four bands ask for the steepest slope of their type, and only the lowest gets it.
#[test]
fn the_equalizer_gives_the_bits_of_its_kernel() {
    let mut eq = None;
    assert_bits(&EQ, |rack, [left, right]| {
        let frequency = |number| BandFrequency::new(rack.value(number)).unwrap();
        let gain = |number| Gain::new(rack.value(number)).unwrap();
        let quality = |number| Quality::new(rack.value(number)).unwrap();
        let low = Shelf::new(frequency(1), gain(2)).with_type(EdgeType::Cut24);
        let first = Bell::new(frequency(3), gain(4), quality(5));
        let first = first.with_type(MiddleType::Bell6);
        let second = Bell::new(frequency(6), gain(7), quality(8));
        let second = second.with_type(MiddleType::Notch6);
        let high = Shelf::new(frequency(9), gain(10)).with_type(EdgeType::Cut12);
        let eq = eq.get_or_insert_with(|| Eq::new(low, first, second, high));
        eq.set(low, first, second, high);
        eq.process(left, right);
    });
}

#[test]
fn the_compressor_gives_the_bits_of_its_kernel() {
    use compressor::{Attack, Knee, Makeup, Ratio, Release, Threshold};
    let mut compressor = None;
    assert_bits(&COMPRESSOR, |rack, [left, right]| {
        let threshold = Threshold::new(rack.value(1)).unwrap();
        let ratio = Ratio::new(rack.value(2)).unwrap();
        let knee = Knee::new(rack.value(3)).unwrap();
        let attack = Attack::new(1000.0 * rack.value(4)).unwrap();
        let release = Release::new(1000.0 * rack.value(5)).unwrap();
        let makeup = Makeup::new(rack.value(6)).unwrap();
        let compressor = compressor.get_or_insert_with(|| {
            let mut new = Compressor::new(threshold, ratio, knee, attack, release, makeup);
            new.start_from(left, right);
            new
        });
        compressor.set(threshold, ratio, knee, attack, release, makeup);
        compressor.process(left, right);
    });
}

#[test]
fn the_gate_gives_the_bits_of_its_kernel() {
    use gate::{Attack, Floor, Hold, Release, Threshold};
    let mut gate = None;
    assert_bits(&GATE, |rack, [left, right]| {
        let threshold = Threshold::new(rack.value(1)).unwrap();
        let floor = Floor::new(rack.value(2)).unwrap();
        let attack = Attack::new(1000.0 * rack.value(3)).unwrap();
        let hold = Hold::new(1000.0 * rack.value(4)).unwrap();
        let release = Release::new(1000.0 * rack.value(5)).unwrap();
        let gate = gate.get_or_insert_with(|| {
            let mut new = Gate::new(threshold, floor, attack, hold, release);
            new.start_from(left, right);
            new
        });
        gate.set(threshold, floor, attack, hold, release);
        gate.process(left, right);
    });
}

#[test]
fn the_ring_modulator_gives_the_bits_of_its_kernel() {
    let mut modulator = None;
    assert_bits(&RING_MODULATOR, |rack, [left, right]| {
        let frequency = Frequency::new(rack.value(1)).unwrap();
        let mix = Mix::new(rack.value(2)).unwrap();
        let modulator = modulator.get_or_insert_with(|| RingModulator::new(frequency, mix));
        modulator.set(frequency, mix);
        modulator.process(left, right);
    });
}

#[test]
fn a_new_effect_leaves_a_tone_almost_as_it_is() {
    for module in [&EQ, &COMPRESSOR, &GATE, &RING_MODULATOR] {
        let mut rack = Rack::new(Some(module));
        for tick in 0..400 {
            let input = tone(110.0, 0.0, tick).map(|channel| channel.map(|sample| 0.7 * sample));
            let output = rack.process(input);
            for (output, input) in output.iter().zip(&input).filter(|_| tick >= 200) {
                for (output, input) in output.iter().zip(input) {
                    let error = (output - input).abs();
                    assert!(
                        error < 1e-3,
                        "{:?}: {output} and not {input}",
                        module.kind()
                    );
                }
            }
        }
    }
}

#[test]
fn silence_stays_silent_at_any_setting() {
    let mut random = Random::new(99);
    let mut rack = Rack::new(None);
    for change in 0..2000 {
        let module = ALL[usize::try_from(random.below(6)).unwrap()];
        if change % 3 == 0 {
            rack.load(Some(module));
        }
        let place = vave_mod::Place::Insert(rack.index);
        if let Some(present) = rack.modulation.patch().module(place) {
            shuffle(&mut rack, present, &mut random);
        }
        for _ in 0..5 {
            let output = rack.process([[0.0; TICK]; 2]);
            assert_eq!(output, [[0.0; TICK]; 2], "change {change}");
        }
    }
}

#[test]
fn a_distortion_gives_the_bits_of_its_kernel_with_each_type() {
    for (entry, kind) in (0..).zip(Kind::ALL) {
        let mut rack = Rack::new(Some(&DISTORTION));
        rack.set(1, Norm::for_choice(entry, 8));
        rack.set(2, Norm::HALF);
        rack.set(3, Norm::saturating(20_000));
        rack.set(4, Norm::saturating(10_000));
        rack.set(5, Norm::saturating(25_000));
        rack.process([[0.0; TICK]; 2]);
        let options = Options::new(
            kind,
            Bias::new(rack.value(3)).unwrap(),
            Tone::new(rack.value(4)).unwrap(),
            DistortionMix::new(rack.value(5)).unwrap(),
        );
        let mut distortion = Distortion::with_options(Drive::new(rack.value(2)).unwrap(), options);
        let [mut left, mut right] = [[0.0; TICK]; 2];
        distortion.process(&mut left, &mut right);
        for tick in 0..40 {
            let input = tone(110.0, 0.1, tick);
            let [mut left, mut right] = input;
            distortion.process(&mut left, &mut right);
            assert_eq!(bits(rack.process(input)), bits([left, right]), "{kind:?}");
        }
    }
}
