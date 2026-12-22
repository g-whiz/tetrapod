use vave_dsp::reverb::Decay;

use crate::support::range::assert_range;

#[test]
fn a_decay_keeps_its_range() {
    assert_range(Decay::new, Decay::seconds, 0.2, 20.0);
}
