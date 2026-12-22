use core::f32::consts::LN_2;

/// Returns 2 to the power of `x`.
///
/// The function turns octaves into a frequency ratio and, after a division by
/// about `6.0206`, decibels into a gain factor. A polynomial of degree 5 on the
/// fraction gives a relative error below `0.000_000_5`, and whole numbers give
/// exact results. An `x` outside -126 to 127 counts as the nearer limit, and a
/// NaN counts as -126, so the result is always finite and positive. The function
/// is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::exp2;
///
/// assert_eq!(exp2(-1.0), 0.5);
/// assert!((exp2(0.5) - 1.414_213_6).abs() < 0.000_001);
/// ```
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "the limited exponent plus 126.5 lies between 0 and 254"
)]
#[must_use]
pub fn exp2(x: f32) -> f32 {
    let x = if x > -126.0 { x } else { -126.0 };
    let x = if x < 127.0 { x } else { 127.0 };
    let nearest = (x + 126.5) as u32;
    let f = x - (nearest as f32 - 126.0);
    let fraction = 1.0
        + f * (LN_2
            + f * (0.240_223_5 + f * (0.055_503_81 + f * (0.009_666_368 + f * 0.001_338_130_3))));
    fraction * f32::from_bits((nearest + 1) << 23)
}
