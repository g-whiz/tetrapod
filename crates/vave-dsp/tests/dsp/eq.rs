use vave_dsp::{
    RangeError,
    eq::{BandFrequency, Gain, Peak, Quality, Shelf},
};

use crate::support::range::assert_range;

#[test]
fn a_band_frequency_keeps_its_range() {
    assert_range(BandFrequency::new, BandFrequency::hertz, 40.0, 16_000.0);
}

#[test]
fn a_gain_keeps_its_range() {
    assert_range(Gain::new, Gain::decibels, -18.0, 18.0);
}

#[test]
fn a_quality_keeps_its_range() {
    assert_range(Quality::new, Quality::value, 0.25, 4.0);
}

#[test]
fn a_band_keeps_its_setting() -> Result<(), RangeError> {
    let (frequency, gain) = (BandFrequency::new(250.0)?, Gain::new(-6.0)?);
    let quality = Quality::new(1.5)?;
    let shelf = Shelf::new(frequency, gain);
    assert_eq!((shelf.frequency(), shelf.gain()), (frequency, gain));
    let peak = Peak::new(frequency, gain, quality);
    assert_eq!(
        (peak.frequency(), peak.gain(), peak.quality()),
        (frequency, gain, quality)
    );
    Ok(())
}
