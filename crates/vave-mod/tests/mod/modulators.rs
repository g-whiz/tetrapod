use vave_mod::{
    Amount, Connection, Curve, ModulatorKind, Norm, NoteValues, ParameterIndex, PatchChange, Place,
    SlotIndex, SongPosition, Source, StepIndex, Sum, TICK_FRAMES, TICK_SECONDS,
};

use crate::{
    random::Random,
    setup::{FIRST_VOICE_PARAMETER, Track, assert_close, slot, voice_index},
};

const SAW: Norm = Norm::for_choice(2, 4);
const NEVER: Norm = Norm::for_choice(2, 3);
const CLIP: Norm = Norm::for_choice(1, 3);
const UNIPOLAR: Norm = Norm::for_choice(1, 2);

/// The place in a time parameter that is close to `seconds`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests use times from 0 to 10 seconds"
)]
fn time(seconds: f32) -> Norm {
    Norm::new(((seconds / 10.0).sqrt() * 32_768.0).round() as u16).unwrap()
}

/// The place of a rate that is close to `hertz`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests use rates from 0.01 to 40 Hz"
)]
fn rate(hertz: f32) -> Norm {
    Norm::new(((hertz / 0.01).log2() / 11.965_784 * 32_768.0).round() as u16).unwrap()
}

/// The place of the largest step of a random modulator, as a share of its range.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests use shares from 0.01 to 1"
)]
fn random_step(share: f32) -> Norm {
    Norm::new(((share - 0.01) / 0.99 * 32_768.0).round() as u16).unwrap()
}

fn division(index: u8) -> Norm {
    Norm::for_choice(index, 13)
}

fn modulator(kind: ModulatorKind) -> (Track, Place, ParameterIndex) {
    let mut track = Track::new();
    let place = track.set_slot(0, kind);
    let probe = track.probe(slot(0), FIRST_VOICE_PARAMETER);
    (track, place, probe)
}

fn set_steps(track: &mut Track, values: &[Amount]) {
    for (index, value) in (0..).zip(values) {
        let step = StepIndex::new(index).unwrap();
        track.apply(PatchChange::Step(SlotIndex::new(0).unwrap(), step, *value));
    }
}

#[test]
fn a_free_oscillator_keeps_its_rate() {
    for hertz in [0.01, 0.3, 40.0] {
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
        track.set(place, 0, SAW);
        track.set(place, 1, rate(hertz));
        let curve = Curve::Exponential {
            min: 0.01,
            octaves: 11.965_784,
        };
        let hertz = f64::from(curve.apply(Sum::from(rate(hertz))));
        let count = 100_000;
        let mut previous = 0.0;
        let mut whole = 0.0;
        for _ in 0..count {
            track.modulation.tick(SongPosition::START);
            let phase = f64::from(track.modulation.track_value(probe));
            if phase < previous {
                whole += 1.0;
            }
            previous = phase;
        }
        let expected = hertz * f64::from(count) * f64::from(TICK_FRAMES) * 544.0 / 24_000_000.0;
        let error = ((whole + previous) / expected - 1.0).abs();
        assert!(error < 1e-4, "{hertz} Hz has a relative error of {error}");
    }
}

#[test]
fn a_synchronized_oscillator_matches_the_song_position() {
    let cycles = [
        (8, 1),
        (6, 1),
        (4, 1),
        (3, 1),
        (2, 1),
        (3, 2),
        (1, 1),
        (3, 4),
        (1, 2),
        (1, 4),
        (1, 8),
        (1, 16),
    ];
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
    track.set(place, 0, SAW);
    track.set(place, 5, NEVER);
    let mut random = Random::new(0x3c6e_f372);
    for (index, (factor, divisor)) in (1..).zip(cycles) {
        track.set(place, 2, division(index));
        for _ in 0..500 {
            let (quarters, fraction) = (random.below(100_000), random.word());
            track.modulation.tick(SongPosition::new(quarters, fraction));
            let position = u128::from(quarters) << 32 | u128::from(fraction);
            let units = position * factor % (divisor << 32);
            #[expect(clippy::cast_precision_loss, reason = "the test compares f32 values")]
            let expected = units as f32 / (divisor << 32) as f32;
            let phase = track.modulation.track_value(probe);
            let difference = (phase - expected).abs();
            assert!(
                difference.min(1.0 - difference) < 1e-6,
                "{phase} differs from {expected} at {quarters} + {fraction}/2^32"
            );
        }
    }
}

#[test]
fn the_shapes_run_through_their_known_points() {
    let quarter = 1 << 30;
    for (shape, expected) in [
        (0, [0.0, 1.0, 0.0, -1.0]),
        (1, [0.0, 1.0, 0.0, -1.0]),
        (2, [-1.0, -0.5, 0.0, 0.5]),
        (3, [1.0, 1.0, -1.0, -1.0]),
    ] {
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
        track.set(place, 0, Norm::for_choice(shape, 4));
        track.set(place, 2, division(7));
        track.set(place, 5, NEVER);
        for (index, expected) in (0..).zip(expected) {
            track.modulation.tick(SongPosition::new(5, index * quarter));
            assert_close(track.track_probe(probe), expected, 1e-5);
        }
        track.set(place, 3, Norm::HALF);
        track.modulation.tick(SongPosition::new(5, quarter));
        assert_close(track.track_probe(probe), expected[3], 1e-5);
    }
}

#[test]
fn the_skew_moves_the_middle_of_the_wave() {
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
    track.set(place, 0, SAW);
    track.set(place, 2, division(7));
    track.set(place, 5, NEVER);
    for (skew, middle) in [(Norm::ZERO, 0.01), (Norm::HALF, 0.5), (Norm::ONE, 0.99)] {
        track.set(place, 4, skew);
        for (place_in_cycle, expected) in [
            (0.0, -1.0),
            (middle / 2.0, -0.5),
            (middle, 0.0),
            (f64::midpoint(1.0, middle), 0.5),
        ] {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the place lies between 0 and 1"
            )]
            let fraction = (place_in_cycle * 4_294_967_296.0_f64) as u32;
            track.modulation.tick(SongPosition::new(0, fraction));
            assert_close(track.track_probe(probe), expected, 1e-4);
        }
    }
}

#[test]
fn a_unipolar_oscillator_moves_its_target_to_one_side() {
    for shape in 0..4 {
        let play = |polarity| {
            let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
            track.set(place, 0, Norm::for_choice(shape, 4));
            track.set(place, 1, rate(10.0));
            track.set(place, 6, polarity);
            track.note_on(0, 0);
            let values = (0..200).map(|_| {
                track.tick();
                track.voice_probe(probe, 0)
            });
            values.collect::<Vec<_>>()
        };
        let (bipolar, unipolar) = (play(Norm::ZERO), play(UNIPOLAR));
        for (wave, value) in bipolar.iter().zip(&unipolar) {
            assert_close(*value, f32::midpoint(*wave, 1.0), 1e-6);
        }
        let (lowest, highest) = unipolar
            .iter()
            .fold((1.0_f32, 0.0_f32), |(lowest, highest), value| {
                (lowest.min(*value), highest.max(*value))
            });
        assert_close(lowest, 0.0, 0.02);
        assert_close(highest, 1.0, 0.02);
    }
}

#[test]
fn the_polarity_of_an_envelope_and_of_the_steps_moves_the_same_shape_to_one_or_both_sides() {
    for (kind, number) in [(ModulatorKind::Envelope, 6), (ModulatorKind::Steps, 5)] {
        let play = |polarity: Option<Norm>| {
            let (mut track, place, probe) = modulator(kind);
            if kind == ModulatorKind::Steps {
                track.set(place, 1, rate(10.0));
                track.set(place, 3, Norm::HALF);
                let values = [-16_384, 0, 5_000, 16_384].map(|steps| Amount::new(steps).unwrap());
                set_steps(&mut track, &values);
            }
            if let Some(polarity) = polarity {
                track.set(place, number, polarity);
            }
            track.tick();
            let rest = track.track_probe(probe);
            track.note_on(0, 0);
            let values = (0..1_400).map(|tick| {
                if tick == 600 {
                    track.modulation.note_off(voice_index(0));
                }
                track.tick();
                track.track_probe(probe)
            });
            let values: Vec<_> = values.collect();
            (rest, values)
        };
        let [bipolar, unipolar] = [Norm::ZERO, UNIPOLAR].map(|polarity| play(Some(polarity)));
        for (wave, value) in bipolar.1.iter().zip(&unipolar.1) {
            assert_close(*value, f32::midpoint(*wave, 1.0), 1e-6);
        }
        for (values, wanted) in [(&bipolar.1, -1.0), (&unipolar.1, 0.0)] {
            let lowest = values.iter().copied().fold(f32::INFINITY, f32::min);
            assert_close(lowest, wanted, 0.02);
        }
        let default = if kind == ModulatorKind::Envelope {
            assert_eq!([bipolar.0, unipolar.0], [-1.0, 0.0], "without a note");
            unipolar
        } else {
            bipolar
        };
        assert!(play(None) == default, "{kind:?}");
    }
}

#[test]
fn a_start_of_the_song_repeats_the_random_values_that_belong_to_no_note() {
    let seed = PatchChange::Seed {
        project: 7,
        track: 1,
    };
    for (restart, is_started) in [(Norm::ZERO, false), (CLIP, true), (NEVER, true)] {
        let (mut track, place, probe) = modulator(ModulatorKind::Random);
        track.set(place, 0, rate(10.0));
        track.set(place, 5, restart);
        track.apply(seed);
        let mut play = |ticks: usize| {
            let values = (0..ticks).map(|_| {
                track.tick();
                track.track_probe(probe)
            });
            let values: Vec<_> = values.collect();
            track.modulation.start_song();
            values
        };
        let first = play(1_000);
        assert_eq!(play(1_000) == first, is_started);
        play(777);
        assert_eq!(play(1_000) == first, is_started);
    }
}

/// Returns 1,000 values of a free modulator that never restarts, after 777 ticks and `change`.
fn values_after(kind: ModulatorKind, change: impl FnOnce(&mut Track)) -> Vec<f32> {
    let (mut track, place, probe) = modulator(kind);
    let [number_of_rate, number_of_restart] = match kind {
        ModulatorKind::Lfo => [1, 5],
        ModulatorKind::Steps => [1, 4],
        ModulatorKind::Random => [0, 5],
        ModulatorKind::Envelope => panic!("an envelope follows the notes"),
    };
    track.set(place, number_of_rate, rate(3.0));
    track.set(place, number_of_restart, NEVER);
    if kind == ModulatorKind::Steps {
        set_steps(&mut track, &[[Amount::ONE, Amount::ZERO]; 8].concat());
    }
    for _ in 0..777 {
        track.tick();
    }
    change(&mut track);
    let values = (0..1_000).map(|_| {
        track.tick();
        track.track_probe(probe)
    });
    values.collect()
}

#[test]
fn a_start_of_the_song_leaves_an_lfo_and_the_steps_at_their_phase() {
    for kind in [ModulatorKind::Lfo, ModulatorKind::Steps] {
        let still = values_after(kind, |_| {});
        assert!(still.iter().any(|value| (value - still[0]).abs() > 0.5));
        let started = values_after(kind, |track| track.modulation.start_song());
        assert!(started == still, "{kind:?}");
    }
}

#[test]
fn a_seed_changes_the_random_values_and_not_their_place() {
    let seeded = |project| {
        let seed = PatchChange::Seed { project, track: 1 };
        values_after(ModulatorKind::Random, |track| track.apply(seed))
    };
    let still = values_after(ModulatorKind::Random, |_| {});
    let jumps = |values: &[f32]| -> Vec<bool> {
        let pairs = values.iter().zip(values.iter().skip(1));
        pairs
            .map(|(old, new)| old.to_bits() != new.to_bits())
            .collect()
    };
    let new = seeded(7);
    assert_ne!(new, still);
    assert_eq!(jumps(&new), jumps(&still));
}

#[test]
fn a_new_clip_restarts_what_follows_the_clip() {
    for index in [0, 7] {
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
        track.set(place, 0, SAW);
        track.set(place, 2, division(index));
        track.set(place, 5, CLIP);
        track.note_on(0, 0);
        track.run(0.3);
        assert!(track.track_probe(probe) > -0.9);
        track.modulation.start_clip(track.position);
        track.tick();
        assert_close(track.track_probe(probe), -1.0, 5e-3);
        track.run(0.1);
        let before = track.track_probe(probe);
        track.note_on(1, 1);
        track.tick();
        assert!(track.track_probe(probe) > before);
    }
}

struct Stages {
    attack: f32,
    hold: f32,
    decay: f32,
    release: f32,
}

fn envelope(stages: &Stages) -> (Track, ParameterIndex) {
    let (mut track, place, probe) = modulator(ModulatorKind::Envelope);
    for (number, seconds) in [
        (0, stages.attack),
        (1, stages.hold),
        (2, stages.decay),
        (4, stages.release),
    ] {
        track.set(place, number, time(seconds));
    }
    (track, probe)
}

const STAGES: Stages = Stages {
    attack: 0.2,
    hold: 0.1,
    decay: 0.4,
    release: 0.2,
};

#[test]
fn an_envelope_takes_the_time_of_each_stage() {
    let (mut track, probe) = envelope(&STAGES);
    track.note_on(0, 0);
    let mut expect = |seconds, level| {
        track.run(seconds);
        assert_close(track.voice_probe(probe, 0), level, 1e-2);
    };
    expect(0.1, 0.5);
    expect(0.1, 1.0);
    expect(0.09, 1.0);
    expect(0.21, 0.75);
    expect(0.2, 0.5);
    expect(3.0, 0.5);
    track.modulation.note_off(voice_index(0));
    let mut expect = |seconds, level| {
        track.run(seconds);
        assert_close(track.voice_probe(probe, 0), level, 1e-2);
    };
    expect(0.1, 0.25);
    expect(0.11, 0.0);
    expect(1.0, 0.0);
}

#[test]
fn a_new_note_restarts_an_envelope_from_its_current_level() {
    let (mut track, probe) = envelope(&STAGES);
    track.note_on(0, 0);
    track.run(0.7);
    track.note_on(0, 1);
    track.tick();
    assert_close(track.voice_probe(probe, 0), 0.5, 6.0 * TICK_SECONDS);
    track.run(0.1);
    assert_close(track.voice_probe(probe, 0), 0.75, 1e-2);

    track.modulation.end_voice(voice_index(0));
    track.run(0.3);
    track.note_on(0, 2);
    track.tick();
    assert_close(track.voice_probe(probe, 0), 0.0, 6.0 * TICK_SECONDS);
}

#[test]
fn stages_of_no_length_are_over_at_once() {
    let none = Stages {
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        release: 0.0,
    };
    let (mut track, probe) = envelope(&none);
    track.note_on(0, 0);
    track.tick();
    assert_close(track.voice_probe(probe, 0), 0.5, 1e-6);
    track.modulation.note_off(voice_index(0));
    track.tick();
    assert_close(track.voice_probe(probe, 0), 0.0, 1e-6);
}

#[test]
fn the_bend_moves_every_stage_and_keeps_its_ends() {
    for (bend, middle) in [
        (Norm::ZERO, 16.0 / 17.0),
        (Norm::HALF, 0.5),
        (Norm::ONE, 1.0 / 17.0),
    ] {
        let (mut track, probe) = envelope(&STAGES);
        track.set(Place::Slot(SlotIndex::new(0).unwrap()), 5, bend);
        track.note_on(0, 0);
        track.run(0.1);
        assert_close(track.voice_probe(probe, 0), middle, 1e-2);
        track.run(0.12);
        assert_close(track.voice_probe(probe, 0), 1.0, 1e-6);
    }
}

#[test]
fn an_envelope_of_the_track_follows_the_last_voice() {
    let (mut track, probe) = envelope(&STAGES);
    track.note_on(0, 0);
    track.run(0.7);
    assert_close(track.track_probe(probe), 0.5, 1e-2);
    track.note_on(1, 1);
    track.run(0.25);
    assert_close(track.track_probe(probe), 1.0, 1e-2);
    track.modulation.note_off(voice_index(0));
    track.run(0.5);
    assert_close(track.track_probe(probe), 0.5, 1e-2);
    track.modulation.end_voice(voice_index(1));
    track.run(0.3);
    assert_close(track.track_probe(probe), 0.0, 1e-6);
}

#[test]
fn steps_play_their_values_and_slew_between_them() {
    let values = [16_384, -8192, 4096].map(|steps| Amount::new(steps).unwrap());
    let (mut track, place, probe) = modulator(ModulatorKind::Steps);
    set_steps(&mut track, &values);
    track.set(place, 0, Norm::for_choice(2, 16));
    track.set(place, 2, division(7));
    track.set(place, 4, NEVER);
    for quarter in 0..7 {
        track.modulation.tick(SongPosition::new(quarter, 1 << 20));
        let expected = values[quarter as usize % 3].to_f32();
        assert_close(track.track_probe(probe), expected, 1e-6);
    }
    track.set(place, 3, Norm::HALF);
    for (position, expected) in [
        (SongPosition::new(4, 0), 1.0),
        (SongPosition::new(4, 1 << 30), 0.25),
        (SongPosition::new(4, 1 << 31), -0.5),
        (SongPosition::new(0, 1 << 30), 0.625),
    ] {
        track.modulation.tick(position);
        assert_close(track.track_probe(probe), expected, 1e-6);
    }
}

fn random_steps(track: &mut Track, probe: ParameterIndex, count: u32) -> Vec<f32> {
    (0..count)
        .map(|quarter| {
            track.modulation.tick(SongPosition::new(quarter, 1 << 31));
            track.track_probe(probe)
        })
        .collect()
}

#[test]
fn random_values_never_change_between_releases() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random);
    track.set(place, 1, division(7));
    track.set(place, 5, NEVER);
    track.apply(PatchChange::Seed {
        project: 1234,
        track: 2,
    });
    let values = random_steps(&mut track, probe, 4);
    for (value, expected) in values
        .into_iter()
        .zip([-0.764_941, 0.858_111, -0.976_381, 0.121_546])
    {
        assert_close(value, expected, 1e-6);
    }
}

#[test]
fn random_values_cover_their_range_evenly() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random);
    track.set(place, 1, division(7));
    let values = random_steps(&mut track, probe, 4000);
    for quarter in [-1.0, -0.5, 0.0, 0.5] {
        let inside = values
            .iter()
            .filter(|value| (quarter..quarter + 0.5).contains(*value))
            .count();
        assert!((900..1100).contains(&inside), "{inside} from {quarter}");
    }
}

#[test]
fn a_repeat_length_gives_a_looping_pattern() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random);
    track.set(place, 1, division(7));
    track.set(place, 7, Norm::for_choice(5, 17));
    let values = random_steps(&mut track, probe, 15);
    assert_eq!(values[..5], values[5..10]);
    assert_eq!(values[..5], values[10..]);
    assert_ne!(values[0], values[1]);
}

#[test]
fn a_small_step_keeps_each_random_value_near_the_one_before() {
    for (step, repeat) in [
        (0.01, 0),
        (0.05, 0),
        (0.3, 0),
        (0.6, 0),
        (0.05, 16),
        (0.3, 7),
    ] {
        let (mut track, place, probe) = modulator(ModulatorKind::Random);
        track.set(place, 1, division(7));
        track.set(place, 4, random_step(step));
        track.set(place, 5, NEVER);
        track.set(place, 7, Norm::for_choice(repeat, 17));
        let values = random_steps(&mut track, probe, 4000);
        let largest = values
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            (step..2.0 * step + 1e-4).contains(&largest),
            "a step of {step} repeated after {repeat} moves by {largest}"
        );
        assert!(values.iter().all(|value| value.abs() <= 1.0));
        if repeat == 0 {
            for sign in [-1.0, 1.0] {
                let farthest = values.iter().map(|value| sign * value).fold(0.0, f32::max);
                assert!(farthest > 0.8, "{farthest} on the side of {sign} at {step}");
            }
        } else {
            let repeat = usize::from(repeat);
            assert_eq!(values[..repeat], values[repeat..2 * repeat]);
        }
    }
}

#[test]
fn a_new_step_or_repeat_length_counts_from_the_next_random_value_on() {
    let create = || {
        let (mut track, place, probe) = modulator(ModulatorKind::Random);
        track.set(place, 1, division(7));
        track.set(place, 5, NEVER);
        (track, place, probe)
    };
    let change = |track: &mut Track, place| {
        track.set(place, 4, random_step(0.1));
        track.set(place, 7, Norm::for_choice(5, 17));
    };
    let (mut kept, place, probe) = create();
    let first = random_steps(&mut kept, probe, 8);
    let (mut track, _, _) = create();
    let before = random_steps(&mut track, probe, 7);
    change(&mut track, place);
    track.modulation.tick(SongPosition::new(6, 3 << 30));
    assert_eq!(track.track_probe(probe), before[6]);
    let (mut other, _, _) = create();
    change(&mut other, place);
    let expected = random_steps(&mut other, probe, 12);
    track.modulation.tick(SongPosition::new(7, 1 << 31));
    assert_eq!(track.track_probe(probe), expected[7]);
    assert_ne!(expected[7], first[7]);
}

#[test]
fn random_values_that_keep_near_each_other_are_the_same_after_a_jump() {
    let create = || {
        let (mut track, place, probe) = modulator(ModulatorKind::Random);
        track.set(place, 1, division(7));
        track.set(place, 2, Norm::ONE);
        track.set(place, 4, random_step(0.02));
        track.set(place, 5, NEVER);
        (track, probe)
    };
    let (mut played, probe) = create();
    let values = random_steps(&mut played, probe, 300);
    for quarter in [299, 1, 128, 127, 40, 256] {
        let (mut jumped, probe) = create();
        jumped.modulation.tick(SongPosition::new(quarter, 1 << 31));
        let value = jumped.track_probe(probe);
        assert_eq!(value.to_bits(), values[quarter as usize].to_bits());
    }
}

#[test]
fn the_range_and_the_polarity_limit_the_random_values() {
    let play = |range, polarity| {
        let (mut track, place, probe) = modulator(ModulatorKind::Random);
        track.set(place, 1, division(7));
        track.set(place, 3, range);
        track.set(place, 6, polarity);
        random_steps(&mut track, probe, 200)
    };
    let whole = play(Norm::ONE, Norm::ZERO);
    for (range, limit) in [(Norm::ZERO, 0.0), (Norm::HALF, 0.5), (Norm::ONE, 1.0)] {
        let (bipolar, unipolar) = (play(range, Norm::ZERO), play(range, UNIPOLAR));
        for ((value, bipolar), unipolar) in whole.iter().zip(bipolar).zip(unipolar) {
            assert_close(bipolar, limit * value, 1e-6);
            assert_close(unipolar, limit * f32::midpoint(*value, 1.0), 1e-6);
        }
    }
}

#[test]
fn random_values_keep_near_each_other() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random);
    track.set(place, 0, rate(40.0));
    track.set(place, 4, random_step(0.05));
    track.note_on(0, 0);
    track.tick();
    let mut before = track.track_probe(probe);
    let (mut lowest, mut highest) = (before, before);
    for _ in 0..2000 {
        track.tick();
        let value = track.track_probe(probe);
        assert!((value - before).abs() < 0.101);
        (lowest, highest) = (lowest.min(value), highest.max(value));
        before = value;
    }
    assert!(highest - lowest > 0.2);
}

#[test]
fn each_note_has_random_values_of_its_own() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random);
    let mut play = |restart, count| {
        track.set(place, 5, restart);
        track.note_on(0, count);
        track.tick();
        track.track_probe(probe)
    };
    assert_ne!(play(Norm::ZERO, 0), play(Norm::ZERO, 1));
    assert_eq!(play(NEVER, 2), play(NEVER, 3));
}

#[test]
fn a_change_from_a_note_value_to_a_rate_keeps_the_phase() {
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
    track.set(place, 0, SAW);
    track.set(place, 1, rate(0.1));
    track.set(place, 2, division(7));
    track.set(place, 5, NEVER);
    track.modulation.tick(SongPosition::new(9, 3 << 30));
    let before = track.track_probe(probe);
    track.set(place, 2, division(0));
    track.tick();
    assert_close(track.track_probe(probe), before, 2.0 * 0.11 * TICK_SECONDS);
}

/// A synchronized saw in quarter notes, whose phase is the value of the probe.
fn synchronized_saw(restart: Norm) -> (Track, ParameterIndex) {
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
    track.set(place, 0, SAW);
    track.set(place, 2, division(7));
    track.set(place, 5, restart);
    (track, probe)
}

const HUNDREDTH: u32 = 42_949_673;

fn hundredths(count: u32) -> SongPosition {
    SongPosition::new(count / 100, count % 100 * HUNDREDTH)
}

fn assert_phase(track: &Track, probe: ParameterIndex, voice: u8, expected: f32) {
    let phase = track.modulation.voice_value(probe, voice_index(voice));
    assert_close(phase, expected, 1e-5);
}

#[test]
fn a_synchronized_oscillator_starts_with_its_note() {
    let (mut track, probe) = synchronized_saw(Norm::ZERO);
    for (start, voice) in [(530, 0), (580, 1)] {
        track.modulation.tick(hundredths(start));
        track.note_on(voice, 0);
        track.modulation.tick(hundredths(start + 20));
        assert_phase(&track, probe, voice, 0.2);
    }
}

#[test]
fn a_note_or_clip_that_starts_at_a_jump_starts_at_the_new_position() {
    for restart in [Norm::ZERO, CLIP] {
        for (before, after) in [(1025, 0), (1025, 340), (340, 1025)] {
            let (mut track, probe) = synchronized_saw(restart);
            track.modulation.tick(hundredths(before));
            track.modulation.set_position(hundredths(after));
            track.modulation.start_clip(hundredths(after));
            track.note_on(0, 0);
            for elapsed in [1, 30, 90] {
                track.modulation.tick(hundredths(after + elapsed));
                let expected = f32::from(u8::try_from(elapsed).unwrap()) / 100.0;
                assert_phase(&track, probe, 0, expected);
            }
        }
    }
}

#[test]
fn a_new_track_joins_in_the_middle_of_a_song() {
    for restart in [Norm::ZERO, CLIP] {
        let (mut track, probe) = synchronized_saw(restart);
        track.modulation.set_position(hundredths(765));
        track.note_on(0, 0);
        track.modulation.tick(hundredths(775));
        assert_phase(&track, probe, 0, 0.1);
    }
}

#[test]
fn a_jump_keeps_the_phase_of_what_sounds_unless_it_follows_the_song() {
    for (restart, expected) in [(Norm::ZERO, 0.45), (CLIP, 0.55), (NEVER, 0.35)] {
        for (before, after) in [(520, 110), (520, 910)] {
            let (mut track, probe) = synchronized_saw(restart);
            track.modulation.set_position(hundredths(before - 30));
            track.modulation.start_clip(hundredths(before - 30));
            track.modulation.tick(hundredths(before - 20));
            track.note_on(0, 0);
            track.modulation.tick(hundredths(before));
            track.modulation.set_position(hundredths(after));
            track.modulation.tick(hundredths(after + 25));
            assert_phase(&track, probe, 0, expected);
        }
    }
}

#[test]
fn only_the_chosen_event_restarts_an_oscillator_of_the_track() {
    let run = |restart, event: fn(&mut Track)| {
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo);
        track.set(place, 0, SAW);
        track.set(place, 5, restart);
        track.run(0.3);
        event(&mut track);
        track.tick();
        track.modulation.track_value(probe)
    };
    let note: fn(&mut Track) = |track| track.note_on(0, 0);
    let clip: fn(&mut Track) = |track| track.modulation.start_clip(track.position);
    for (restart, after_note, after_clip) in
        [(Norm::ZERO, 0.0, 0.3), (CLIP, 0.3, 0.0), (NEVER, 0.3, 0.3)]
    {
        assert_close(run(restart, note), after_note, 2e-3);
        assert_close(run(restart, clip), after_clip, 2e-3);
    }
}

#[test]
fn free_steps_and_random_values_follow_their_rate() {
    let run = |kind, number| {
        let (mut track, place, probe) = modulator(kind);
        if kind == ModulatorKind::Steps {
            let values = [16_384, -8192, 4096].map(|steps| Amount::new(steps).unwrap());
            set_steps(&mut track, &values);
            track.set(place, 0, Norm::for_choice(2, 16));
        }
        track.set(place, number, rate(10.0));
        let (mut changes, mut previous) = (0, None);
        for _ in 0..44_118 / TICK_FRAMES {
            track.tick();
            let value = track.track_probe(probe).to_bits();
            changes += u32::from(previous.is_some_and(|previous| previous != value));
            previous = Some(value);
        }
        (changes, track.track_probe(probe))
    };
    let (changes, last) = run(ModulatorKind::Steps, 1);
    assert!((9..=10).contains(&changes), "{changes} steps in a second");
    assert_close(last, if changes == 9 { 1.0 } else { -0.5 }, 1e-6);
    let (changes, _) = run(ModulatorKind::Random, 0);
    assert!((9..=10).contains(&changes), "{changes} values in a second");
}

#[test]
fn random_values_move_smoothly_from_the_one_before() {
    for repeat in [0, 3] {
        let (mut track, place, probe) = modulator(ModulatorKind::Random);
        track.set(place, 1, division(7));
        track.set(place, 7, Norm::for_choice(repeat, 17));
        track.set(place, 5, NEVER);
        let values = random_steps(&mut track, probe, 5);
        track.set(place, 2, Norm::HALF);
        for step in 0..5 {
            let before = match (step, repeat) {
                (0, 0) => values[0],
                (0, _) => values[2],
                (step, _) => values[step - 1],
            };
            let quarter = SongPosition::new(u32::try_from(step).unwrap(), 1 << 30);
            track.modulation.tick(quarter);
            let expected = f32::midpoint(before, values[step]);
            assert_close(track.track_probe(probe), expected, 1e-6);
        }
    }
}

#[test]
fn a_note_that_ends_early_releases_from_its_level() {
    for (held, level) in [(0.1, 0.5), (0.25, 1.0), (0.5, 0.75)] {
        let (mut track, probe) = envelope(&STAGES);
        track.note_on(0, 0);
        track.run(held);
        track.modulation.note_off(voice_index(0));
        track.run(0.1);
        assert_close(track.voice_probe(probe, 0), level / 2.0, 1e-2);
        track.modulation.note_off(voice_index(0));
        track.run(0.05);
        assert_close(track.voice_probe(probe, 0), level / 4.0, 1e-2);
        track.run(0.06);
        assert_close(track.voice_probe(probe, 0), 0.0, 1e-6);
    }
}

#[test]
fn each_slot_has_a_state_of_its_own() {
    let mut track = Track::new();
    let kinds = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Lfo,
    ];
    for (index, kind) in (0..).zip(kinds) {
        track.set_slot(index, kind);
    }
    let place = |index| Place::Slot(SlotIndex::new(index).unwrap());
    track.set(place(0), 0, Norm::ONE);
    track.set(place(1), 0, Norm::ZERO);
    track.set(place(1), 2, Norm::ZERO);
    let step = StepIndex::new(0).unwrap();
    let first_step = |slot, value| {
        PatchChange::Step(
            SlotIndex::new(slot).unwrap(),
            step,
            Amount::new(value).unwrap(),
        )
    };
    track.apply(first_step(2, 4096));
    track.set(place(3), 0, SAW);
    let probes: [_; 4] =
        [0, 1, 2, 3].map(|index| track.probe(slot(index), FIRST_VOICE_PARAMETER + index));
    let expect = |track: &mut Track, expected: [f32; 4]| {
        track.modulation.end_voice(voice_index(3));
        track.note_on(3, 0);
        track.tick();
        for (probe, expected) in probes.into_iter().zip(expected) {
            assert_close(track.voice_probe(probe, 3), expected, 2.5 * TICK_SECONDS);
        }
    };
    expect(&mut track, [1.0, 0.5, 0.25, -1.0]);

    track.apply(PatchChange::Slot(SlotIndex::new(1).unwrap(), None));
    track.set_slot(1, ModulatorKind::Steps);
    track.apply(first_step(1, -4096));
    let target = track.instrument(FIRST_VOICE_PARAMETER + 1);
    track.connect(Connection::new(slot(1), target, Amount::new(8192).unwrap()));
    expect(&mut track, [1.0, -0.25, 0.25, -1.0]);
}

#[test]
fn the_last_note_modulates_a_modulator() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Envelope);
    for number in [0, 2, 3] {
        track.set(place, number, Norm::ZERO);
    }
    let sustain = track.parameter(place, 3);
    track.connect(Connection::new(Source::NoteLevel, sustain, Amount::ONE));
    let probe = track.probe(slot(0), FIRST_VOICE_PARAMETER);
    for (voice, steps) in [(2, 8192), (3, 24_576)] {
        let note = NoteValues::new(0, 60.0, Norm::new(steps).unwrap());
        track.modulation.note_on(voice_index(voice), &note);
    }
    track.tick();
    assert_close(track.voice_probe(probe, 2), 0.75, 1e-6);
    assert_close(track.voice_probe(probe, 3), 0.75, 1e-6);
}

#[test]
fn the_random_value_of_a_note_depends_on_the_note_the_track_and_the_seed() {
    let value = |project, track_number, count| {
        let mut track = Track::new();
        track.apply(PatchChange::Seed {
            project,
            track: track_number,
        });
        let probe = track.probe(Source::NoteRandom, FIRST_VOICE_PARAMETER);
        track.note_on(0, count);
        track.tick();
        let value = track.voice_probe(probe, 0);
        track.run(0.1);
        assert_eq!(value.to_bits(), track.voice_probe(probe, 0).to_bits());
        value
    };
    for (project, track, count, expected) in [
        (1234, 0, 0, 0.887_117),
        (1234, 0, 1, -0.844_077),
        (1234, 3, 0, -0.519_190),
        (1235, 0, 0, 0.349_849),
    ] {
        assert_close(value(project, track, count), expected, 1e-6);
    }
}

#[test]
fn a_clip_that_starts_in_the_middle_has_the_phase_of_one_that_played() {
    for (kind, restart, rate) in [
        (ModulatorKind::Lfo, 5, 2),
        (ModulatorKind::Steps, 4, 2),
        (ModulatorKind::Random, 5, 1),
    ] {
        let create = || {
            let (mut track, place, probe) = modulator(kind);
            track.set(place, rate, division(4));
            track.set(place, restart, CLIP);
            if kind == ModulatorKind::Steps {
                let values: Vec<_> = (0..16)
                    .map(|step| Amount::new(step * 1000 - 8000).unwrap())
                    .collect();
                set_steps(&mut track, &values);
                track.set(place, 3, Norm::HALF);
            }
            (track, probe)
        };
        let origin = hundredths(825);
        let (mut played, probe) = create();
        played.modulation.set_position(origin);
        played.modulation.start_clip(origin);
        played.note_on(0, 0);
        for position in 826..1237 {
            played.modulation.tick(hundredths(position));
        }
        for before in [0, 300, 99_950] {
            let (mut jumped, _) = create();
            jumped.modulation.tick(hundredths(before));
            jumped.modulation.set_position(hundredths(1236));
            jumped.modulation.start_clip(origin);
            jumped.note_on(0, 0);
            let mut played = played.modulation.clone();
            for position in 1237..1500 {
                played.tick(hundredths(position));
                jumped.modulation.tick(hundredths(position));
                let [expected, value] = [&played, &jumped.modulation]
                    .map(|track| track.voice_value(probe, voice_index(0)).to_bits());
                assert_eq!(value, expected, "{kind:?} at {position}");
            }
        }
    }
}
