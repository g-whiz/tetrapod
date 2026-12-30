use core::f64::consts::TAU;

use vave_engine::{COMPRESSOR, EQ, FILTER, GATE};
use vave_mod::{ModuleDescriptor, Norm};

use super::{Rack, SAMPLE_RATE, TICK, Tick, bits, to_f64, tone};

/// The effects whose mix is added behind their kernels, with the number of the mix.
const MIXED: [(&ModuleDescriptor, u8); 4] = [(&FILTER, 5), (&EQ, 11), (&COMPRESSOR, 7), (&GATE, 6)];

/// Returns an effect that changes a tone of 110 Hz clearly.
fn strong(module: &'static ModuleDescriptor) -> Rack {
    let mut rack = Rack::new(Some(module));
    let settings: &[(u8, u16)] = if module.kind() == FILTER.kind() {
        &[(2, 6_000), (3, 8_000)]
    } else if module.kind() == EQ.kind() {
        &[(2, 32_768), (4, 0)]
    } else if module.kind() == COMPRESSOR.kind() {
        &[(1, 10_000), (6, 10_000)]
    } else {
        &[(1, 32_768), (2, 20_000)]
    };
    for (number, value) in settings {
        rack.set(*number, Norm::saturating(*value));
    }
    rack
}

fn is_near(output: Tick, expected: Tick) -> bool {
    let pairs = output.iter().flatten().zip(expected.iter().flatten());
    pairs
        .into_iter()
        .all(|(output, expected)| (output - expected).abs() < 1e-5)
}

#[test]
fn a_mix_takes_its_share_of_both_signals() {
    for (module, number) in MIXED {
        let mut wet = strong(module);
        let mut half = strong(module);
        half.set(number, Norm::HALF);
        let mut dry = strong(module);
        dry.set(number, Norm::ZERO);
        let mut differs = false;
        for tick in 0..200 {
            let input = tone(110.0, 0.1, tick);
            let changed = wet.process(input);
            differs |= !is_near(changed, input);
            let mean = core::array::from_fn(|channel| {
                core::array::from_fn(|frame| {
                    input[channel][frame].midpoint(changed[channel][frame])
                })
            });
            assert!(is_near(half.process(input), mean), "{:?}", module.kind());
            assert_eq!(bits(dry.process(input)), bits(input));
        }
        assert!(differs, "{:?}", module.kind());
    }
}

#[test]
fn an_effect_goes_on_while_its_mix_is_at_0() {
    for (module, number) in MIXED {
        let mut wet = strong(module);
        let mut turned = strong(module);
        turned.set(number, Norm::ZERO);
        for tick in 0..200 {
            if tick == 100 {
                turned.set(number, Norm::ONE);
            }
            let input = tone(110.0, 0.1, tick);
            let outputs = [&mut wet, &mut turned].map(|rack| bits(rack.process(input)));
            assert!(
                tick < 101 || outputs[0] == outputs[1],
                "{:?}, tick {tick}",
                module.kind()
            );
        }
    }
}

/// The steps of a twelfth of an octave from 40 Hz to 20 kHz.
const STEPS: u32 = 108;

/// Returns the level of an effect in decibels at each step.
fn levels(mut rack: Rack) -> Vec<f64> {
    let mut response = Vec::new();
    for tick in 0..256 {
        let mut input = [[0.0; TICK]; 2];
        if tick == 0 {
            input[0][0] = 1.0;
        }
        response.extend(rack.process(input)[0]);
    }
    let level = |step| {
        let turn = TAU * frequency(step) / SAMPLE_RATE;
        let sums = response
            .iter()
            .enumerate()
            .fold([0.0; 2], |[cosine, sine], (frame, sample)| {
                let angle = turn * to_f64(frame);
                let sample = f64::from(*sample);
                [cosine + sample * angle.cos(), sine + sample * angle.sin()]
            });
        20.0 * sums[0].hypot(sums[1]).log10()
    };
    (0..=STEPS).map(level).collect()
}

fn frequency(step: u32) -> f64 {
    40.0 * 2.0_f64.powf(f64::from(step) / 12.0)
}

/// Returns the frequency of the deepest place of an effect with a mix, with its level there
/// against that of the quieter one of the dry and the changed signal.
fn deepest(make: &dyn Fn(u16) -> Rack, mix: u16) -> (f64, f64) {
    let [wet, mixed] = [32_768, mix].map(|mix| levels(make(mix)));
    let depths = wet
        .iter()
        .zip(mixed)
        .map(|(wet, mixed)| mixed - wet.min(0.0));
    let deepest = (0..)
        .zip(depths)
        .min_by(|(_, one), (_, other)| one.total_cmp(other));
    deepest
        .map(|(step, depth)| (frequency(step), depth))
        .unwrap()
}

fn filter(kind: u8, slope: u8, resonance: u16, mix: u16) -> Rack {
    let mut rack = Rack::new(Some(&FILTER));
    rack.set(1, Norm::for_choice(kind, 3));
    rack.set(2, Norm::saturating(18_560));
    rack.set(3, Norm::saturating(resonance));
    rack.set(4, Norm::for_choice(slope, 3));
    rack.set(5, Norm::saturating(mix));
    rack
}

/// The cutoff is 1 kHz and the resonance 0.6. The last two values of each case limit the deepest
/// place at a mix of 50%.
#[test]
fn the_steeper_a_filter_the_deeper_the_dip_of_its_mix() {
    let cases = [
        (0, 0, -0.1, 0.1),
        (0, 1, -1.0, -0.3),
        (0, 2, -13.0, -11.0),
        (1, 1, -0.1, 0.1),
        (2, 0, -0.1, 0.1),
        (2, 1, -1.0, -0.3),
        (2, 2, -13.0, -11.0),
    ];
    for (kind, slope, least, most) in cases {
        let make = |mix| filter(kind, slope, 1_743, mix);
        let (hertz, depth) = deepest(&make, 16_384);
        assert!(
            (least..most).contains(&depth),
            "type {kind}, slope {slope}: {depth} dB at {hertz} Hz"
        );
        assert!(depth > -0.1 || (800.0..1250.0).contains(&hertz), "{hertz}");
    }
}

#[test]
fn a_mix_of_an_equalizer_has_no_dip() {
    let settings: [&[(u8, u16)]; 5] = [
        &[(2, 0)],
        &[(4, 32_768)],
        &[(7, 0)],
        &[(10, 32_768)],
        &[(2, 0), (3, 20_000), (4, 32_768), (7, 0), (10, 32_768)],
    ];
    for values in settings {
        let make = |mix| {
            let mut rack = Rack::new(Some(&EQ));
            for (number, value) in values {
                rack.set(*number, Norm::saturating(*value));
            }
            rack.set(11, Norm::saturating(mix));
            rack
        };
        let (hertz, depth) = deepest(&make, 16_384);
        assert!(depth > -2.0, "{depth} dB at {hertz} Hz of {values:?}");
    }
}
