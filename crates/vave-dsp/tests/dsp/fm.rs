use vave_dsp::fm::{Feedback, Index, Ratio};

use crate::support::range::assert_range;

#[test]
fn a_feedback_keeps_its_range() {
    assert_range(Feedback::new, Feedback::radians, 0.0, 1.0);
}

#[test]
fn an_index_keeps_its_range() {
    assert_range(Index::new, Index::radians, 0.0, 10.0);
}

#[test]
fn a_ratio_keeps_its_range() {
    assert_range(Ratio::new, Ratio::value, 0.125, 16.0);
}
