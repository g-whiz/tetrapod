use vave_mod::{
    Amount, Curve, ModulatorKind, Norm, ParameterIndex, PatchChange, Place, Scope, SlotIndex,
    SongPosition, StepIndex, Sum, TICK_SECONDS,
};

use crate::{
    random::Random,
    setup::{FIRST_VOICE_PARAMETER, Track, assert_close, slot, ticks, voice_index},
};

const SAW: Norm = Norm::for_choice(2, 4);
const NEVER: Norm = Norm::for_choice(2, 3);
const CLIP: Norm = Norm::for_choice(1, 3);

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

fn division(index: u8) -> Norm {
    Norm::for_choice(index, 13)
}

fn modulator(kind: ModulatorKind, scope: Scope) -> (Track, Place, ParameterIndex) {
    let mut track = Track::new();
    let place = track.set_slot(0, kind, scope);
    let number = match scope {
        Scope::Track => 0,
        Scope::Voice => FIRST_VOICE_PARAMETER,
    };
    let probe = track.probe(slot(0), number);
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
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Track);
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
        let expected = hertz * f64::from(count) * 32.0 * 544.0 / 24_000_000.0;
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
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Track);
    track.set(place, 0, SAW);
    track.set(place, 6, NEVER);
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
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Track);
        track.set(place, 0, Norm::for_choice(shape, 4));
        track.set(place, 2, division(7));
        track.set(place, 6, NEVER);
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
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Track);
    track.set(place, 0, SAW);
    track.set(place, 2, division(7));
    track.set(place, 6, NEVER);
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
fn a_fade_in_starts_again_with_each_note() {
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Voice);
    track.set(place, 0, Norm::ONE);
    track.set(place, 1, Norm::ZERO);
    track.set(place, 5, time(1.0));
    for count in 0..2 {
        track.note_on(0, count);
        track.run(0.5);
        assert_close(track.voice_probe(probe, 0), 0.5, 1e-3);
        track.run(0.6);
        assert_close(track.voice_probe(probe, 0), 1.0, 1e-6);
    }
}

#[test]
fn an_oscillator_that_never_restarts_has_one_phase_for_all_notes() {
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Voice);
    track.set(place, 0, SAW);
    track.set(place, 6, NEVER);
    track.note_on(0, 0);
    track.run(0.3);
    track.note_on(5, 1);
    track.tick();
    let first = track.voice_probe(probe, 0);
    assert_eq!(first.to_bits(), track.voice_probe(probe, 5).to_bits());

    track.set(place, 6, Norm::ZERO);
    track.note_on(6, 2);
    track.tick();
    assert_close(track.voice_probe(probe, 6), -1.0, 2e-3);
}

#[test]
fn a_new_clip_restarts_what_follows_the_clip() {
    for index in [0, 7] {
        let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Voice);
        track.set(place, 0, SAW);
        track.set(place, 2, division(index));
        track.set(place, 6, CLIP);
        track.note_on(0, 0);
        track.run(0.3);
        assert!(track.voice_probe(probe, 0) > -0.9);
        track.modulation.start_clip();
        track.tick();
        assert_close(track.voice_probe(probe, 0), -1.0, 5e-3);
        track.run(0.1);
        track.note_on(1, 1);
        track.tick();
        let first = track.voice_probe(probe, 0);
        assert_eq!(first.to_bits(), track.voice_probe(probe, 1).to_bits());
    }
}

struct Stages {
    attack: f32,
    hold: f32,
    decay: f32,
    release: f32,
}

fn envelope(scope: Scope, stages: &Stages) -> (Track, ParameterIndex) {
    let (mut track, place, probe) = modulator(ModulatorKind::Envelope, scope);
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
    let (mut track, probe) = envelope(Scope::Voice, &STAGES);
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
fn a_sounding_voice_restarts_its_envelope_from_the_current_level() {
    let (mut track, probe) = envelope(Scope::Voice, &STAGES);
    track.note_on(0, 0);
    track.run(0.7);
    track.note_on(0, 1);
    track.tick();
    assert_close(track.voice_probe(probe, 0), 0.5, 5e-3);
    track.run(0.1);
    assert_close(track.voice_probe(probe, 0), 0.75, 1e-2);

    track.modulation.end_voice(voice_index(0));
    track.note_on(0, 2);
    track.tick();
    assert_close(track.voice_probe(probe, 0), 0.0, 5e-3);
}

#[test]
fn stages_of_no_length_are_over_at_once() {
    let none = Stages {
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        release: 0.0,
    };
    let (mut track, probe) = envelope(Scope::Voice, &none);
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
        let (mut track, probe) = envelope(Scope::Voice, &STAGES);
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
    let (mut track, probe) = envelope(Scope::Track, &STAGES);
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
    let (mut track, place, probe) = modulator(ModulatorKind::Steps, Scope::Track);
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
    let (mut track, place, probe) = modulator(ModulatorKind::Random, Scope::Track);
    track.set(place, 1, division(7));
    track.set(place, 4, NEVER);
    track.apply(PatchChange::Seed(1234));
    let values = random_steps(&mut track, probe, 4);
    for (value, expected) in
        values
            .into_iter()
            .zip([0.728_422_9, 0.078_791_1, -0.878_902_2, -0.099_822_6])
    {
        assert_close(value, expected, 1e-6);
    }
}

#[test]
fn random_values_cover_their_range_evenly() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random, Scope::Track);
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
    let (mut track, place, probe) = modulator(ModulatorKind::Random, Scope::Track);
    track.set(place, 1, division(7));
    track.set(place, 3, Norm::for_choice(5, 17));
    let values = random_steps(&mut track, probe, 15);
    assert_eq!(values[..5], values[5..10]);
    assert_eq!(values[..5], values[10..]);
    assert_ne!(values[0], values[1]);
}

#[test]
fn each_note_has_random_values_of_its_own() {
    let (mut track, place, probe) = modulator(ModulatorKind::Random, Scope::Voice);
    track.note_on(0, 0);
    track.note_on(1, 1);
    track.tick();
    assert_ne!(track.voice_probe(probe, 0), track.voice_probe(probe, 1));
    track.set(place, 4, NEVER);
    track.note_on(2, 2);
    track.note_on(3, 3);
    track.tick();
    assert_eq!(track.voice_probe(probe, 2), track.voice_probe(probe, 3));
}

#[test]
fn a_change_from_a_note_value_to_a_rate_keeps_the_phase() {
    let (mut track, place, probe) = modulator(ModulatorKind::Lfo, Scope::Track);
    track.set(place, 0, SAW);
    track.set(place, 1, rate(0.1));
    track.set(place, 2, division(7));
    track.set(place, 6, NEVER);
    track.modulation.tick(SongPosition::new(9, 3 << 30));
    let before = track.track_probe(probe);
    track.set(place, 2, division(0));
    track.tick();
    assert_close(track.track_probe(probe), before, 2.0 * 0.11 * TICK_SECONDS);
    assert_eq!(ticks(TICK_SECONDS), 1);
}
