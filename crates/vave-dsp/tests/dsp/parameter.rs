use vave_dsp::Frequency;

use crate::support::range::assert_range;

#[test]
fn a_frequency_keeps_its_range() {
    assert_range(Frequency::new, Frequency::hertz, 1.0, 20_000.0);
}

#[test]
fn the_ends_of_a_range_are_named() {
    assert_eq!(Frequency::new(1.0), Ok(Frequency::MIN));
    assert_eq!(Frequency::new(20_000.0), Ok(Frequency::MAX));
}

#[test]
fn a_refused_parameter_says_so() {
    let error = Frequency::new(0.0).unwrap_err();
    assert_eq!(error.to_string(), "parameter out of range");
}
