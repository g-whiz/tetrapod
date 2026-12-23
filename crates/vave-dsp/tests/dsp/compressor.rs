use vave_dsp::compressor::{Attack, Knee, Makeup, Ratio, Release, Threshold};

use crate::support::range::assert_range;

#[test]
fn an_attack_keeps_its_range() {
    assert_range(Attack::new, Attack::milliseconds, 1.0, 200.0);
}

#[test]
fn a_knee_keeps_its_range() {
    assert_range(Knee::new, Knee::decibels, 0.0, 24.0);
}

#[test]
fn a_makeup_gain_keeps_its_range() {
    assert_range(Makeup::new, Makeup::decibels, 0.0, 24.0);
}

#[test]
fn a_ratio_keeps_its_range() {
    assert_range(Ratio::new, Ratio::value, 1.0, 20.0);
}

#[test]
fn a_release_keeps_its_range() {
    assert_range(Release::new, Release::milliseconds, 10.0, 2_000.0);
}

#[test]
fn a_threshold_keeps_its_range() {
    assert_range(Threshold::new, Threshold::decibels, -60.0, 0.0);
}
