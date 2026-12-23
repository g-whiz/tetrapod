use core::f32::consts::PI;

/// Returns the sine of `phase`, where 2 to the power of 32 is one turn.
///
/// An odd polynomial of degree 7 on a quarter turn gives an error below
/// `0.000_001`. The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::sine;
///
/// assert_eq!(sine(0), 0.0);
/// assert!((sine(1 << 30) - 1.0).abs() < 0.000_001);
/// ```
#[expect(
    clippy::cast_precision_loss,
    reason = "a phase rounded to 24 bits is far finer than the error of the polynomial"
)]
#[inline]
#[must_use]
pub fn sine(phase: u32) -> f32 {
    const QUARTER: u32 = 1 << 30;
    let from_peak = phase.wrapping_sub(QUARTER).cast_signed().unsigned_abs();
    let folded = QUARTER.wrapping_sub(from_peak).cast_signed();
    let x = folded as f32 * (PI / 2_147_483_648.0);
    let square = x * x;
    x * (0.999_996_6
        + square * (-0.166_648_28 + square * (0.008_306_325 + square * -0.000_183_636_54)))
}
