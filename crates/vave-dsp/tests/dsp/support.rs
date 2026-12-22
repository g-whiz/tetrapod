pub(crate) mod random;
pub(crate) mod range;
pub(crate) mod response;
pub(crate) mod spectrum;
pub(crate) mod splits;
pub(crate) mod stability;

pub(crate) const SAMPLE_RATE: f64 = 24_000_000.0 / 544.0;

/// Turns a ratio of two amplitudes into decibels.
pub(crate) fn decibels(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

#[test]
fn the_sample_rate_of_the_crate_is_the_reference_rate() {
    assert_eq!(
        f64::from(vave_dsp::SAMPLE_RATE).round(),
        SAMPLE_RATE.round()
    );
}
