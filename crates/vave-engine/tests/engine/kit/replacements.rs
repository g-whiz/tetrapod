use vave_dsp::{RingDown, StereoGain};
use vave_engine::voices::{Placement, Previous};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place,
    SlotIndex, Source, VoiceIndex,
};

use super::stage::{
    CYMBAL, Hit, KICK_808, NOISE, PITCH, Stage, TICK, decay, hit, largest, memory, number, render,
    sound,
};
use crate::envelopes::{ENVELOPE_ATTACK, assert_goes_on, places_of_replacement};

/// The sounds that a test replaces: a tone, noise, and two drum models.
const ENTRIES: [u8; 4] = [0, NOISE, KICK_808, CYMBAL];

fn select(stage: &mut Stage<'_>, entry: u8) {
    if entry > NOISE {
        stage.select(0, entry);
    } else {
        stage.set(0, number::SAMPLE, sound(entry));
    }
}

/// Plays a hit that a note of level 1 replaces, and which that note takes over in silence.
fn replaced(entry: u8, start: usize, frame: usize, frames: usize) -> [Vec<f32>; 2] {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    select(&mut stage, entry);
    stage.set(0, number::PAN, Norm::saturating(20_000));
    stage.play(&[hit(start, 0), hit(frame, 0)]);
    stage.run(frame / TICK * TICK);
    stage.set(0, number::LEVEL, Norm::ZERO);
    stage.run(frames);
    assert_eq!(largest(&stage.audio[0][frame / TICK * TICK + 1280..]), 0.0);
    stage.audio
}

#[test]
fn a_replaced_hit_goes_on_as_the_ring_down_of_its_last_samples() {
    const FRAMES: usize = 4096;
    for entry in ENTRIES {
        for (start, frame) in [(0, 40), (5, 64), (0, 1280), (17, 2047), (0, 2048)] {
            let audio = replaced(entry, start, frame, FRAMES);
            let set_up = |stage: &mut Stage<'_>| {
                select(stage, entry);
                stage.set(0, number::PAN, Norm::saturating(20_000));
            };
            let alone = render(set_up, &[hit(start, 0)], FRAMES);
            let stop = frame / TICK * TICK;
            for (channel, alone) in audio.iter().zip(&alone) {
                assert_eq!(channel[..stop], alone[..stop]);
                let mut last = [[0.0; TICK]; 2];
                let samples = alone[..stop].iter().rev();
                for (place, sample) in last.as_flattened_mut().iter_mut().rev().zip(samples) {
                    *place = *sample;
                }
                let mut ring_down = RingDown::new();
                let [first, second] = &last;
                ring_down.stop([first, second], &StereoGain::new(1.0, 1.0));
                let (mut left, mut right) = (vec![0.0; FRAMES - stop], vec![0.0; FRAMES - stop]);
                ring_down.add(&mut left, &mut right);
                for (actual, expected) in channel[stop..].iter().zip(&left) {
                    assert!(
                        (actual - expected).abs() < 0.000_01,
                        "{entry} {start} {frame}: {actual} {expected}"
                    );
                }
            }
        }
    }
}

/// The voice of a hit that ends one tick after its start held another hit before.
#[test]
fn a_young_hit_leaves_nothing_of_the_one_before_it() {
    let play = |before: bool| {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        stage.set(0, number::DECAY, decay(4.0));
        if before {
            stage.play(&[hit(0, 0)]);
        }
        stage.run(2048);
        stage.set(0, number::TONE_FREQUENCY, Norm::ZERO);
        stage.play(&[hit(2048, 0), hit(2080, 0)]);
        stage.run(2080);
        stage.set(0, number::LEVEL, Norm::ZERO);
        stage.run(8192);
        stage.audio[0].clone()
    };
    let expected = play(false);
    let mut rest = play(true);
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    stage.set(0, number::DECAY, decay(4.0));
    stage.play(&[hit(0, 0), hit(2048, 0)]);
    stage.run(2048);
    stage.set(0, number::LEVEL, Norm::ZERO);
    stage.run(8192);
    for (sample, first) in rest.iter_mut().zip(&stage.audio[0]) {
        *sample -= first;
    }
    for (actual, expected) in rest[2048..].iter().zip(&expected[2048..]) {
        assert!((actual - expected).abs() < 0.000_01);
    }
}

fn long(stage: &mut Stage<'_>) {
    for hit in 0..8 {
        stage.set(hit, number::DECAY, decay(4.0));
    }
}

#[test]
fn a_fifth_hit_replaces_the_quietest_and_a_repeat_the_same_one() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    long(&mut stage);
    for (number, level) in [(0, 100), (1, 60), (2, 90), (3, 128)] {
        stage.play(&[Hit {
            level,
            ..hit(0, number)
        }]);
    }
    stage.play(&[hit(640, 4), hit(1280, 3), hit(1920, 9)]);
    stage.run(1952);
    let started = |voice, previous| Placement::Started {
        voice: VoiceIndex::new(voice).unwrap(),
        previous,
    };
    assert_eq!(
        stage.placements[4..],
        [
            started(1, Previous::Sounding),
            started(3, Previous::Sounding),
            Placement::Dropped
        ]
    );
}

#[test]
fn of_five_hits_in_one_frame_four_sound() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    let hits: Vec<_> = (0..5).map(|number| hit(3, number)).collect();
    stage.play(&hits);
    stage.run(640);
    let lost = stage.placements.iter();
    assert_eq!(
        lost.filter(|placement| placement.has_lost_note()).count(),
        1
    );
    let [expected, _] = render(|_| {}, &hits[1..], 640);
    for (actual, expected) in stage.audio[0].iter().zip(&expected) {
        assert!((actual - expected).abs() < 0.000_001);
    }
}

#[test]
fn a_lower_limit_ends_the_quietest_hits_until_it_rises_again() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    long(&mut stage);
    for (number, level) in [(0, 60), (1, 100), (2, 70), (3, 128)] {
        stage.play(&[Hit {
            level,
            ..hit(0, number)
        }]);
    }
    stage.run(640);
    let before = stage.audio[0].len();
    stage.kit.limit_voices(2, &mut stage.modulation);
    stage.run(6400);
    let loud = [(1, 100), (3, 128)].map(|(number, level)| Hit {
        level,
        ..hit(0, number)
    });
    let [expected, _] = render(long, &loud, 6400);
    for (actual, expected) in stage.audio[0].iter().zip(&expected).skip(before + 1280) {
        assert!((actual - expected).abs() < 0.000_001);
    }

    stage.placements.clear();
    stage.play(&[hit(6400, 4), hit(6432, 5)]);
    stage.run(6464);
    let replaces = |placement: &Placement| matches!(placement, Placement::Started { previous, .. } if *previous == Previous::Sounding);
    assert!(stage.placements.iter().all(replaces));
    stage.kit.limit_voices(4, &mut stage.modulation);
    stage.play(&[hit(6464, 6), hit(6464, 7)]);
    stage.run(6496);
    assert!(!stage.placements[2..].iter().any(replaces));
}

#[test]
fn the_hit_that_started_first_can_be_ended_on_its_own() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    long(&mut stage);
    let hits = [(0, 2, 128), (32, 0, 60), (64, 1, 100)].map(|(frame, number, level)| Hit {
        level,
        ..hit(frame, number)
    });
    stage.play(&hits);
    stage.run(640);
    assert!(stage.kit.end_oldest_hit(&mut stage.modulation));
    let mut before = stage.audio[0].clone();
    stage.run(6400);
    let [rest, _] = render(long, &hits[1..], 6400);
    for (actual, expected) in stage.audio[0].iter().zip(&rest).skip(640 + 1280) {
        assert!((actual - expected).abs() < 0.000_001);
    }
    let step = |samples: &[f32]| (samples[640] - samples[639]).abs();
    before.push(rest[640]);
    assert!(step(&stage.audio[0]) < 0.1 * step(&before));

    assert!(stage.kit.end_oldest_hit(&mut stage.modulation));
    assert!(stage.kit.end_oldest_hit(&mut stage.modulation));
    assert!(!stage.kit.end_oldest_hit(&mut stage.modulation));
    stage.run(6400 + 1280 + TICK);
    assert_eq!(largest(&stage.audio[0][6400 + 1280..]), 0.0);
}

#[test]
fn a_limit_of_no_hits_silences_the_kit() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    long(&mut stage);
    stage.play(&[hit(0, 0), hit(640, 1)]);
    stage.run(640);
    stage.kit.limit_voices(0, &mut stage.modulation);
    stage.run(6400);
    assert_eq!(stage.placements[1], Placement::Dropped);
    assert_eq!(largest(&stage.audio[0][640 + 1280..]), 0.0);
}

/// Returns the values of `Pitch` after each tick, which an envelope with a slow attack
/// moves. A hit starts in each of the given ticks.
fn pitch_with_envelope(starts: &[usize]) -> Vec<f32> {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    long(&mut stage);
    let slot = SlotIndex::new(0).unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope);
    stage.apply(PatchChange::Slot(slot, Some(envelope)));
    let patch = stage.modulation.patch();
    let attack = patch.parameter(Place::Slot(slot), ENVELOPE_ATTACK).unwrap();
    let moved = patch.parameter(Place::Instrument, PITCH).unwrap();
    stage.apply(PatchChange::Base(attack, Norm::saturating(8192)));
    let connection = Connection::new(Source::Slot(slot), moved, Amount::new(4096).unwrap());
    let place = ConnectionIndex::new(0).unwrap();
    stage.apply(PatchChange::Connection(place, Some(connection)));
    let hits: Vec<_> = starts.iter().map(|start| hit(start * TICK, 0)).collect();
    stage.play(&hits);
    let values = (0..2000).map(|_| {
        stage.tick();
        let voice = VoiceIndex::new(0).unwrap();
        stage.modulation.voice_value(moved, voice)
    });
    let values = values.collect();
    let replaced = stage.placements.iter().skip(1).all(|placement| {
        matches!(placement, Placement::Started { previous, .. } if *previous == Previous::Sounding)
    });
    assert!(replaced);
    values
}

#[test]
fn a_replaced_hit_lets_the_envelope_rise_from_its_present_level() {
    let alone = pitch_with_envelope(&[0]);
    for start in places_of_replacement(&alone) {
        assert_goes_on(&pitch_with_envelope(&[0, start]), &alone, start);
    }
}
