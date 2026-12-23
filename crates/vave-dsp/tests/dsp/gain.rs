use vave_dsp::{Ramp, StereoGain};

use crate::support::{random::Random, splits::assert_splits_change_nothing};

/// Multiplies `samples` by a gain that moves from `from` to `to` in 32 frames.
fn faded(samples: &[f32], from: f32, to: f32) -> Vec<f32> {
    let mut ramp = Ramp::new(from);
    ramp.set_target(to, 32);
    samples
        .iter()
        .map(|sample| sample * ramp.advance())
        .collect()
}

fn random_block(random: &mut Random) -> [f32; 100] {
    let mut block = [0.0; 100];
    random.fill(&mut block);
    block
}

#[test]
fn each_channel_gets_the_input_times_its_ramp() {
    let mut random = Random::new(5);
    let (input, before) = (random_block(&mut random), random_block(&mut random));
    let mut gain = StereoGain::new(0.2, 0.9);
    gain.set(0.7, 0.0);
    let expected = [faded(&input, 0.2, 0.7), faded(&input, 0.9, 0.0)];

    let (mut left, mut right) = ([9.0; 100], [9.0; 100]);
    gain.clone().render(&input, &mut left, &mut right);
    assert_eq!([&left[..], &right], expected);

    let (mut left, mut right) = (before, before);
    gain.clone().add(&input, &mut left, &mut right);
    for (sum, expected) in [left, right].iter().zip(&expected) {
        for ((sum, before), expected) in sum.iter().zip(before).zip(expected) {
            assert_eq!(sum.to_bits(), (before + expected).to_bits());
        }
    }

    let (mut left, mut right) = (input, input);
    gain.process(&mut left, &mut right);
    assert_eq!([&left[..], &right], expected);
}

#[test]
fn frames_that_only_some_slices_have_stay_as_they_are() {
    let mut gain = StereoGain::new(1.0, 1.0);
    let (mut left, mut right) = ([5.0; 6], [5.0; 9]);
    gain.render(&[1.0; 7], &mut left, &mut right);
    assert_eq!(left, [1.0; 6]);
    assert_eq!(right, [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 5.0, 5.0, 5.0]);

    StereoGain::new(2.0, 3.0).process(&mut left, &mut right);
    assert_eq!(left, [2.0; 6]);
    assert_eq!(right, [3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 5.0, 5.0, 5.0]);
}

#[test]
fn a_split_during_a_change_changes_nothing() {
    assert_splits_change_nothing(|| {
        let mut gain = StereoGain::new(0.0, 1.0);
        gain.set(1.0, 0.3);
        move |left: &mut [f32], right: &mut [f32]| gain.process(left, right)
    });
}
