use vave_mod::{Amount, LaneMode, Norm, NoteValues, Source, Sum};

use crate::{
    random::Random,
    setup::{FIRST_VOICE_PARAMETER, Track, assert_close, voice_index},
};

const STRANGE: [f32; 5] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::MAX,
    f32::MIN_POSITIVE,
];

fn sum(inputs: [f32; 6], mode: LaneMode) -> Sum {
    let [base, lane, note, amount, source, scaling] = inputs;
    Sum::new(base)
        .lane(lane, mode)
        .offset(note)
        .connection(amount, source, Some(scaling))
}

#[test]
fn strange_numbers_at_any_input_give_a_defined_value() {
    for mode in [LaneMode::Replace, LaneMode::Add] {
        for first in 0..6 {
            for second in 0..6 {
                for one in STRANGE {
                    for other in STRANGE.into_iter().flat_map(|value| [value, -value]) {
                        let mut inputs = [0.5; 6];
                        inputs[first] = one;
                        inputs[second] = other;
                        let sum = sum(inputs, mode);
                        let value = sum.limited();
                        assert!((0.0..=1.0).contains(&value), "{inputs:?} gives {value}");
                        if sum.unlimited().is_nan() {
                            assert_eq!(value.to_bits(), 0, "{inputs:?} gives {value}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_nan_at_any_input_gives_0() {
    for input in 0..6 {
        let mut inputs = [0.5; 6];
        inputs[input] = f32::NAN;
        assert_eq!(sum(inputs, LaneMode::Add).limited().to_bits(), 0);
        let replaced = sum(inputs, LaneMode::Replace).limited();
        let expected: f32 = if input == 0 { 1.0 } else { 0.0 };
        assert_eq!(replaced.to_bits(), expected.to_bits(), "input {input}");
    }
}

#[test]
fn a_pitch_that_is_no_number_gives_a_defined_key() {
    let mut track = Track::new();
    let key = track.probe(Source::KeyTracking, FIRST_VOICE_PARAMETER);
    for (pitch, expected) in [
        (f32::NAN, 0.0),
        (f32::INFINITY, 1.0),
        (f32::NEG_INFINITY, -1.0),
        (f32::MAX, 1.0),
        (90.0, 0.5),
        (-20.0, -1.0),
    ] {
        let note = NoteValues::new(0, pitch, Norm::ONE);
        track.modulation.note_on(voice_index(0), &note);
        track.tick();
        assert_close(track.voice_probe(key, 0), expected, 1e-6);
    }
}

#[test]
fn the_longest_sum_stays_close_to_one_in_f64() {
    let mut random = Random::new(0x51f1_5e33);
    for _ in 0..10_000 {
        let (base, lane, note) = (random.norm(), random.norm(), random.amount());
        let mut sum = Sum::from(base)
            .lane(lane.to_f32(), LaneMode::Add)
            .offset(note.to_f32());
        let mut exact = f64::from(base.to_f32()) + 2.0 * f64::from(lane.to_f32()) - 1.0
            + f64::from(note.to_f32());
        for _ in 0..32 {
            let [amount, source, scaling]: [Amount; 3] = [(); 3].map(|()| random.amount());
            let scaling = (random.below(2) == 0).then_some(scaling.to_f32());
            sum = sum.connection(amount.to_f32(), source.to_f32(), scaling);
            exact += f64::from(amount.to_f32())
                * f64::from(source.to_f32())
                * scaling.map_or(1.0, f64::from);
        }
        let error = (f64::from(sum.unlimited()) - exact).abs();
        assert!(error <= 1e-4, "the error is {error}");
    }
}
