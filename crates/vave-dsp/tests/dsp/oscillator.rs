use vave_dsp::oscillator::Width;

use crate::support::range::assert_range;

#[test]
fn a_width_keeps_its_range() {
    assert_range(Width::new, Width::value, 0.05, 0.95);
}
