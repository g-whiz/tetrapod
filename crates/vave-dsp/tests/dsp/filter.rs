use vave_dsp::filter::{Cutoff, Resonance};

use crate::support::range::assert_range;

#[test]
fn a_cutoff_keeps_its_range() {
    assert_range(Cutoff::new, Cutoff::hertz, 20.0, 20_000.0);
}

#[test]
fn a_resonance_keeps_its_range() {
    assert_range(Resonance::new, Resonance::value, 0.5, 40.0);
}
