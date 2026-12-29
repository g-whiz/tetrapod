use core::f64::consts::PI;

/// What happens to the high frequencies of a recording before it is encoded.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Treble {
    /// Nothing.
    Plain,
    /// They get louder by what a player with straight lines between the samples takes from
    /// them, up to 0.4 times the new rate. Above that, the gain stays the same. The
    /// decoders of `vave-dsp` need no such boost.
    Boosted,
}

/// The length of the filter on each side, in samples of the lower rate.
const REACH: f64 = 32.0;
/// The points of the table of the filter for each sample of the lower rate.
const DETAIL: f64 = 256.0;
const POINTS: u32 = 32 * 256;
/// The end of the band that the filter keeps, as a part of the lower rate.
const EDGE: f64 = 0.47;
/// The end of the band in which the boost grows, as a part of the new rate.
const BOOST_EDGE: f64 = 0.4;
const RESPONSE_STEPS: u32 = 1024;
/// The shape of the Kaiser window, for about 80 dB of attenuation.
const WINDOW: f64 = 8.0;

/// Spreads `samples` over `length` new samples of the same total time.
///
/// Before the first and after the last sample, the recording counts as silent.
///
/// # Panics
///
/// Panics if `samples` is empty or `length` is 0.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a recording has far fewer than 2 to the power of 52 samples, and each place is limited to it"
)]
pub fn resample(samples: &[f64], length: usize, treble: Treble) -> Vec<f64> {
    assert!(
        !samples.is_empty() && length > 0,
        "there is nothing to resample"
    );
    let ratio = samples.len() as f64 / length as f64;
    let scale = ratio.max(1.0);
    let filter = filter(treble, scale / ratio);
    let reach = REACH * scale;
    let sample = |place: usize| {
        let center = place as f64 * ratio;
        let first = (center - reach).ceil().max(0.0) as usize;
        let end = ((center + reach).ceil() as usize).min(samples.len());
        let inputs = samples.iter().enumerate().take(end).skip(first);
        let sum: f64 = inputs
            .map(|(input, sample)| {
                let point = (input as f64 - center).abs() / scale * DETAIL;
                match filter.get(point as usize..) {
                    Some([low, high, ..]) => sample * (low + (high - low) * point.fract()),
                    _ => 0.0,
                }
            })
            .sum();
        sum / scale
    };
    (0..length).map(sample).collect()
}

/// Returns one half of the filter. `new_rate` is the new rate as a multiple of the lower
/// one.
fn filter(treble: Treble, new_rate: f64) -> Vec<f64> {
    let step = EDGE / f64::from(RESPONSE_STEPS);
    let response: Vec<(f64, f64)> = (0..RESPONSE_STEPS)
        .map(|place| {
            let frequency = (f64::from(place) + 0.5) * step;
            let gain = match treble {
                Treble::Plain => 1.0,
                Treble::Boosted => boost(frequency / new_rate),
            };
            (2.0 * PI * frequency, 2.0 * gain * step)
        })
        .collect();
    (0..=POINTS)
        .map(|point| {
            let time = f64::from(point) / DETAIL;
            let sum: f64 = response
                .iter()
                .map(|(turn, gain)| gain * (turn * time).cos())
                .sum();
            let side = f64::from(point) / f64::from(POINTS);
            sum * bessel(WINDOW * (1.0 - side * side).sqrt()) / bessel(WINDOW)
        })
        .collect()
}

/// Returns the inverse of what straight lines between samples do to a frequency, given as
/// a part of the rate.
fn boost(frequency: f64) -> f64 {
    let turn = PI * frequency.min(BOOST_EDGE);
    (turn / turn.sin()).powi(2)
}

/// Returns the modified Bessel function of the first kind and order 0.
fn bessel(x: f64) -> f64 {
    let mut term = 1.0;
    let mut sum = 1.0;
    for place in 1..40 {
        term *= (x / (2.0 * f64::from(place))).powi(2);
        sum += term;
    }
    sum
}
