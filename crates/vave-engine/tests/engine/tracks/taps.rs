use core::iter;

use vave_dsp::spectrum::{LEVELS, Ring, Spectrum};
use vave_engine::{EQ, SYNTHESIZER, Track};
use vave_mod::{InsertIndex, Norm, PatchChange, Place};

use crate::song::{Material, Stage, bits};

/// The gain of the first bell, which lies at 500 Hz, and the level that stands for this frequency.
const GAIN: u8 = 4;
const BOOSTED: usize = 23;

/// Returns what comes out of a slot of a track with an equalizer in the slot 1, and the bits of
/// the track.
fn play(gain: Norm, tapped: Option<u8>) -> ([f32; LEVELS], Vec<u32>) {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    let insert = Place::Insert(InsertIndex::new(1).unwrap());
    stage.equip(0, &SYNTHESIZER);
    stage.change(0, PatchChange::Module(insert, Some(&EQ)));
    stage.set(0, insert, GAIN, gain);
    stage.load(0);
    stage.press(0, 0, 0, (40, 128));
    let (ring, mut track) = (Ring::new(), Track::new());
    let mut sound = Vec::new();
    for _ in 0..64 {
        stage.next_block();
        let input = stage.input(0);
        track.render(&match tapped {
            Some(slot) => input.with_tap(InsertIndex::new(slot).unwrap(), &ring),
            None => input,
        });
        stage.finish_block();
        sound.extend(track.audio().channels().into_iter().flat_map(bits));
    }
    let mut spectrum = Spectrum::new();
    let mut steps = iter::repeat_with(|| spectrum.step(&ring));
    (steps.find_map(|levels| levels).unwrap(), sound)
}

#[test]
fn a_tap_takes_what_comes_out_of_its_slot() {
    let flat = [0, 1, 2].map(|slot| play(Norm::HALF, Some(slot)).0);
    let boosted = [0, 1, 2].map(|slot| play(Norm::ONE, Some(slot)).0);
    assert!(flat[1][BOOSTED] > -60.0);
    assert_eq!(boosted[0], flat[0], "the slot before the equalizer");
    assert_eq!(
        boosted[1], boosted[2],
        "an empty slot lets the sound through"
    );
    let gain = |level: usize| boosted[1][level] - flat[1][level];
    assert!((16.0..19.0).contains(&gain(BOOSTED)), "{}", gain(BOOSTED));
    assert!(gain(45).abs() < 1.5, "{}", gain(45));
}

#[test]
fn a_tap_changes_no_bit_of_the_track() {
    let (_, plain) = play(Norm::ONE, None);
    assert!(plain.iter().any(|sample| *sample != 0));
    for slot in 0..3 {
        assert!(play(Norm::ONE, Some(slot)).1 == plain, "slot {slot}");
    }
}
