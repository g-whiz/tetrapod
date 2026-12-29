//! A limiter that no sample passes above a ceiling, whatever made it.

use core::hint::cold_path;

use crate::SAMPLE_RATE;

/// The factor by which the reduction of the gain shrinks in each frame.
///
/// With n frames in the time constant, the exact factor is exp(-1/n), from which this
/// fraction differs by less than its rounding.
const RECOVERY: f32 = {
    const FRAMES: f32 = 0.1 * SAMPLE_RATE;
    (FRAMES - 0.5) / (FRAMES + 0.5)
};

/// The last step before the output, which keeps every sample within
/// [`CEILING`](Self::CEILING).
///
/// Both channels share one gain, so the stereo image keeps its place. The gain falls
/// within the frame that would be too loud and recovers with a time constant of 100 ms.
/// A signal that never exceeds the ceiling passes unchanged, and no sample is delayed.
///
/// The gain falls without a warning, so it bends each peak that is louder than the ones
/// before. That distorts loud, low tones, although less than a plain clip does.
///
/// A constant input stays at the ceiling, because the limiter does not remove an offset.
/// No parameter exists, so nothing can switch the limiter off.
///
/// # Examples
///
/// ```
/// use vave_dsp::limiter::Limiter;
///
/// let mut limiter = Limiter::new();
/// let (mut left, mut right) = ([0.5, 2.0 * Limiter::CEILING, f32::NAN], [0.25, 0.5, 0.0]);
/// limiter.process(&mut left, &mut right);
/// assert_eq!(left, [0.5, Limiter::CEILING, 0.0]);
/// assert_eq!(right, [0.25, 0.25, 0.0]);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Limiter {
    /// The part of the full gain that is taken away.
    reduction: f32,
}

impl Limiter {
    /// The largest size of a sample at the output, about -1 dB relative to full scale.
    pub const CEILING: f32 = 0.891;

    /// Creates a limiter at full gain.
    #[must_use]
    pub const fn new() -> Self {
        Self { reduction: 0.0 }
    }

    /// Limits one slice of each channel in place.
    ///
    /// Any input is allowed. A sample that is infinite or not a number becomes 0. Both
    /// slices have the same length, and the frames that only one of them has become
    /// silent. The function is safe to call in the audio path. Each frame costs the same,
    /// apart from samples that are not finite.
    #[inline(never)]
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let (left, left_only) = left.split_at_mut(frames);
        let (right, right_only) = right.split_at_mut(frames);
        left_only.fill(0.0);
        right_only.fill(0.0);

        let mut reduction = self.reduction;
        let (lefts, left) = left.as_chunks_mut::<4>();
        let (rights, right) = right.as_chunks_mut::<4>();
        for ([a, b, c, d], [e, f, g, h]) in lefts.iter_mut().zip(rights) {
            reduction = limit(reduction, a, e);
            reduction = limit(reduction, b, f);
            reduction = limit(reduction, c, g);
            reduction = limit(reduction, d, h);
        }
        for (left, right) in left.iter_mut().zip(right) {
            reduction = limit(reduction, left, right);
        }
        self.reduction = reduction;
    }
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

/// Limits one frame, and returns the reduction of its gain.
#[inline]
#[expect(
    clippy::manual_clamp,
    reason = "a minimum and a maximum take one cycle each on the chip, and clamp takes twice as long"
)]
fn limit(reduction: f32, left_sample: &mut f32, right_sample: &mut f32) -> f32 {
    const CEILING: f32 = Limiter::CEILING;
    let (mut left, mut right) = (*left_sample, *right_sample);
    let mut peak = size(left).max(size(right));
    if peak >= f32::INFINITY.to_bits() {
        cold_path();
        left = finite_or_zero(left);
        right = finite_or_zero(right);
        peak = size(left).max(size(right));
    }
    let needed = 1.0 - CEILING / f32::from_bits(peak).max(CEILING);
    let reduction = (reduction * RECOVERY).max(needed);
    let gain = 1.0 - reduction;
    *left_sample = (left * gain).min(CEILING).max(-CEILING);
    *right_sample = (right * gain).min(CEILING).max(-CEILING);
    reduction
}

/// Returns the bits of the absolute value of `sample`, which have the order of the
/// absolute values. Infinity and NaN come last.
#[inline]
const fn size(sample: f32) -> u32 {
    sample.abs().to_bits()
}

#[inline]
const fn finite_or_zero(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}
