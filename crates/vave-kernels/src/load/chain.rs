use vave_dsp::{
    compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold},
    eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf},
};

/// Returns a compressor with a soft knee, at the threshold and the ratio.
pub(super) fn compressor(threshold: f32, ratio: f32) -> Compressor {
    let (threshold, ratio, knee, attack, release, makeup) = compression(threshold, ratio);
    Compressor::new(threshold, ratio, knee, attack, release, makeup)
}

pub(super) fn set_compressor(compressor: &mut Compressor, threshold: f32, ratio: f32) {
    let (threshold, ratio, knee, attack, release, makeup) = compression(threshold, ratio);
    compressor.set(threshold, ratio, knee, attack, release, makeup);
}

fn compression(threshold: f32, ratio: f32) -> (Threshold, Ratio, Knee, Attack, Release, Makeup) {
    (
        Threshold::new(threshold).unwrap_or(Threshold::MAX),
        Ratio::new(ratio).unwrap_or(Ratio::MIN),
        Knee::new(6.0).unwrap_or(Knee::MIN),
        Attack::MIN,
        Release::new(100.0).unwrap_or(Release::MIN),
        Makeup::new(3.0).unwrap_or(Makeup::MIN),
    )
}

/// Returns an equalizer with one frequency and one gain in decibels for each band.
pub(super) fn equalizer(frequencies: [f32; 4], gains: [f32; 4]) -> Eq {
    let (low, first, second, high) = bands(frequencies, gains);
    Eq::new(low, first, second, high)
}

pub(super) fn set_equalizer(eq: &mut Eq, frequencies: [f32; 4], gains: [f32; 4]) {
    let (low, first, second, high) = bands(frequencies, gains);
    eq.set(low, first, second, high);
}

fn bands(frequencies: [f32; 4], gains: [f32; 4]) -> (Shelf, Peak, Peak, Shelf) {
    let [low, first, second, high] = frequencies.map(|hertz| {
        let limited = hertz.clamp(40.0, 16_000.0);
        BandFrequency::new(limited).unwrap_or(BandFrequency::MIN)
    });
    let [low_gain, first_gain, second_gain, high_gain] =
        gains.map(|gain| Gain::new(gain).unwrap_or(Gain::MIN));
    let quality = Quality::new(1.0).unwrap_or(Quality::MIN);
    (
        Shelf::new(low, low_gain),
        Peak::new(first, first_gain, quality),
        Peak::new(second, second_gain, quality),
        Shelf::new(high, high_gain),
    )
}
