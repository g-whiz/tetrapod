use crate::{exp2, log2};

/// The number of decibels for a factor of 2 in amplitude.
const DECIBELS_PER_OCTAVE: f32 = 6.020_6;

/// Returns the factor that changes an amplitude by `decibels`.
///
/// The result is finite and positive for every input, as that of [`exp2`]. The
/// function is safe to call in the audio path. It costs one multiplication and one
/// [`exp2`].
///
/// # Examples
///
/// ```
/// use vave_dsp::decibels_to_gain;
///
/// assert_eq!(decibels_to_gain(0.0), 1.0);
/// assert!((decibels_to_gain(-20.0) - 0.1).abs() < 0.000_001);
/// ```
#[must_use]
pub fn decibels_to_gain(decibels: f32) -> f32 {
    exp2(decibels * (1.0 / DECIBELS_PER_OCTAVE))
}

/// Returns the level of an amplitude in decibels, with the limits of [`log2`].
pub(crate) fn gain_to_decibels(gain: f32) -> f32 {
    log2(gain) * DECIBELS_PER_OCTAVE
}
