use vave_dsp::distortion::Drive;

use crate::support::range::assert_range;

#[test]
fn a_drive_keeps_its_range() {
    assert_range(Drive::new, Drive::decibels, 0.0, 36.0);
}
