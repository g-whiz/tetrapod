use vave_dsp::delay::{Feedback, Time};

use crate::support::range::assert_range;

#[test]
fn a_feedback_keeps_its_range() {
    assert_range(Feedback::new, Feedback::value, 0.0, 0.95);
}

#[test]
fn a_time_keeps_its_range() {
    assert_range(Time::new, Time::frames, 64.0, 44_100.0);
}
