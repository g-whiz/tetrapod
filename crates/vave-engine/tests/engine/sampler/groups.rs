//! Two chops at once, and which of them end each other.

use vave_dsp::{FadeOut, RingDown};
use vave_engine::{
    Recording,
    chops::{Chop, ChopSettings},
};
use vave_mod::Norm;

use super::{
    speeds::constant,
    stage::{PLAIN, Press, Stage, TICK, chop, down, noise, recording, with},
};

const FADE: usize = FadeOut::FRAMES;
const FRAMES: u32 = 8000;

fn group(group: u8) -> (u8, Norm) {
    (ChopSettings::CHOKE, Norm::for_choice(group, 5))
}

/// Returns four chops that last longer than each test, with these choke groups.
fn chops(groups: [u8; 4]) -> Vec<Chop> {
    let starts = [0, 1500, 3000, 4500].into_iter();
    let chops = starts.zip(groups);
    chops
        .map(|(start, number)| with(chop(0, start, 24_000), &[group(number)]))
        .collect()
}

fn press(frame: u32, number: u8, level: u8) -> Press {
    let note = Some((number, level));
    Press {
        frame,
        key: number,
        note,
    }
}

/// Plays chops and returns the left channel and the number of dropped notes.
fn play(groups: [u8; 4], presses: &[Press]) -> (Vec<f32>, usize) {
    let data = noise(48);
    let recordings: [Recording<'_>; 1] = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &chops(groups), &PLAIN);
    stage.press(presses);
    stage.run(FRAMES);
    let [left, _] = stage.audio;
    (left, stage.dropped)
}

/// Asserts that a part of `output` is the sum of what these notes give alone.
#[track_caller]
fn assert_sum(output: &[f32], range: core::ops::Range<usize>, notes: &[Press]) {
    let parts = notes.iter().map(|note| play([0; 4], &[*note]).0);
    let parts: Vec<_> = parts.collect();
    for frame in range {
        let expected: f32 = parts.iter().map(|part| part[frame]).sum();
        let found = output[frame];
        assert!(
            (found - expected).abs() < 1e-5,
            "{frame}: {found} {expected}"
        );
    }
}

#[test]
fn chops_of_other_groups_or_of_none_sound_together() {
    let (first, second) = (down(0, 0), down(1007, 1));
    for groups in [[1, 2, 0, 0], [1, 0, 0, 0], [0, 1, 0, 0], [0; 4]] {
        let (output, dropped) = play(groups, &[first, second]);
        assert_eq!(dropped, 0);
        assert_sum(&output, 0..FRAMES as usize, &[first, second]);
    }
}

#[test]
fn a_chop_ends_only_those_of_its_group() {
    let notes = [down(0, 0), down(500, 1), down(2000, 2)];
    let (output, _) = play([1, 2, 1, 0], &notes);
    assert_sum(&output, 2000 + FADE..FRAMES as usize, &[notes[1], notes[2]]);
    let (output, _) = play([1, 2, 2, 0], &notes);
    assert_sum(&output, 2000 + FADE..FRAMES as usize, &[notes[0], notes[2]]);
}

#[test]
fn a_chop_without_a_group_still_replaces_itself() {
    let again = Press {
        key: 20,
        ..down(2000, 1)
    };
    let notes = [down(0, 0), down(500, 1), again];
    let (output, _) = play([0; 4], &notes);
    assert_sum(&output, 2000 + FADE..FRAMES as usize, &[notes[0], again]);
}

#[test]
fn a_third_chop_ends_the_quieter_one_and_then_the_older_one() {
    let third = down(2000, 2);
    for (levels, staying) in [([128, 128], 1), ([128, 90], 0), ([90, 128], 1)] {
        let notes = [press(0, 0, levels[0]), press(500, 1, levels[1])];
        let (output, dropped) = play([0; 4], &[notes[0], notes[1], third]);
        assert_eq!(dropped, 0);
        let expected = [notes[staying], third];
        assert_sum(&output, 2000 + FADE..FRAMES as usize, &expected);
    }
}

#[test]
fn a_third_chop_ends_none_that_is_younger_than_a_fade() {
    let (first, second) = (down(0, 0), down(1000, 1));
    let loud = press(1100, 2, 128);
    let (output, dropped) = play([0; 4], &[first, press(1000, 1, 60), loud]);
    assert_eq!(dropped, 0, "the older one goes, although it is louder");
    assert_sum(
        &output,
        1100 + FADE..FRAMES as usize,
        &[press(1000, 1, 60), loud],
    );
    let together = [first, down(100, 1), down(200, 2)];
    let (output, dropped) = play([0; 4], &together);
    assert_eq!(dropped, 1);
    assert_sum(&output, 0..FRAMES as usize, &together[..2]);
    let (output, dropped) = play([1, 2, 2, 0], &[first, second, down(1100, 2)]);
    assert_eq!(dropped, 1, "a chop of its group is too young");
    assert_sum(&output, 0..FRAMES as usize, &[first, second]);
}

/// The tail holds one of two chops that end together, and the ring-down the other one, whose
/// recording has one value, so that a cut would show.
#[test]
fn two_chops_can_end_in_the_same_tick() {
    let (still, moving) = (constant(48), noise(48));
    let recordings = [recording(&still, 24_000, 1), recording(&moving, 24_000, 1)];
    let mut chops = chops([1, 2, 1, 0]);
    for (old, start) in chops.iter_mut().skip(1).zip([1500, 3000, 4500]) {
        *old = chop(1, start, 24_000).with_settings(old.settings());
    }
    let end = 2000 / TICK * TICK;
    let play = |presses: &[Press]| {
        let mut stage = Stage::new(&recordings, &chops, &PLAIN);
        stage.press(presses);
        stage.run(1920);
        let second = with(chop(1, 1500, 24_000), &PLAIN);
        stage.sampler.chops_mut().set(1, Some(second)).unwrap();
        stage.run(2048);
        let is_fading = [stage.sampler.has_tail(), stage.sampler.is_ringing_down()];
        stage.run(FRAMES);
        assert!(!stage.sampler.has_tail() && !stage.sampler.is_ringing_down());
        let [left, _] = stage.audio;
        (left, is_fading)
    };
    let (first, second, third) = (down(0, 0), down(500, 1), down(2000, 2));
    let (both, is_fading) = play(&[first, second, third]);
    assert_eq!(is_fading, [true, true]);
    let (without_first, _) = play(&[second, third]);
    let rest: Vec<f32> = both
        .iter()
        .zip(&without_first)
        .map(|(a, b)| a - b)
        .collect();
    let last = rest[end - 1];
    assert!(last > 0.1, "the first chop sounds at {last}");
    assert!(
        (rest[end] - last).abs() < 0.05 * last,
        "{} after {last}",
        rest[end]
    );
    let silent = end + RingDown::FRAMES + TICK;
    let falls = rest[end..silent]
        .windows(2)
        .all(|pair| pair[1] <= pair[0] + 0.01 * last);
    assert!(falls, "the first chop fades out");
    assert!(rest[silent..].iter().all(|sample| sample.abs() < 1e-5));
}

/// A break in the group 1 goes on as before while another chop sounds over it.
#[test]
fn a_chop_over_a_break_leaves_the_break_alone() {
    let cuts = [down(0, 0), down(1500, 1), down(3003, 0), down(5000, 1)];
    let over = down(2500, 3);
    let (alone, _) = play([1, 1, 1, 0], &cuts);
    let mut notes = cuts.to_vec();
    notes.push(over);
    notes.sort_by_key(|note| note.frame);
    let (output, dropped) = play([1, 1, 1, 0], &notes);
    assert_eq!(dropped, 0);
    let (of_effect, _) = play([0; 4], &[over]);
    for (frame, sample) in output.iter().enumerate() {
        let expected = alone[frame] + of_effect[frame];
        assert!((sample - expected).abs() < 1e-5, "{frame}");
    }
}

fn drop_voice(stage: &mut Stage<'_>) -> bool {
    stage.sampler.drop_voice(&mut stage.modulation)
}

/// The levels say which of the two chops ends at 1024.
#[test]
fn a_sampler_that_gives_up_a_voice_ends_the_quieter_chop_with_a_fade() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    for (levels, staying) in [([128, 128], 1), ([128, 90], 0), ([90, 128], 1)] {
        let notes = [press(0, 0, levels[0]), press(500, 1, levels[1])];
        let mut stage = Stage::new(&recordings, &chops([0; 4]), &PLAIN);
        stage.press(&notes);
        stage.run(1024);
        assert!(drop_voice(&mut stage));
        assert!(stage.sampler.is_ringing_down() && !stage.sampler.has_tail());
        stage.run(FRAMES);
        let output = &stage.audio[0];
        assert_sum(output, 0..1024, &notes);
        let silent = 1024 + RingDown::FRAMES + TICK;
        assert_sum(output, silent..FRAMES as usize, &[notes[staying]]);
        let (alone, _) = play([0; 4], &[notes[staying]]);
        let is_fading = output[1024..1024 + TICK]
            .iter()
            .zip(&alone[1024..])
            .any(|(output, alone)| (output - alone).abs() > 0.001);
        assert!(is_fading, "the chop {} is cut", 1 - staying);
    }
}

#[test]
fn a_sampler_that_gave_up_a_voice_plays_one_chop_at_a_time() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &chops([0; 4]), &PLAIN);
    stage.press(&[down(0, 0), down(500, 1)]);
    stage.run(1024);
    assert!(drop_voice(&mut stage));
    assert!(!drop_voice(&mut stage), "one chop is left");
    stage.press(&[down(3000, 2)]);
    stage.run(FRAMES);
    assert_eq!(stage.dropped, 0);
    let output = &stage.audio[0];
    assert_sum(output, 3000 + FADE..FRAMES as usize, &[down(3000, 2)]);
}

#[test]
fn a_sampler_with_one_chop_keeps_both_voices() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &chops([0; 4]), &PLAIN);
    assert!(!drop_voice(&mut stage));
    let notes = [down(0, 0), down(2000, 1)];
    stage.press(&notes);
    stage.run(1024);
    assert!(!drop_voice(&mut stage));
    stage.run(FRAMES);
    assert_sum(&stage.audio[0], 0..FRAMES as usize, &notes);
}
