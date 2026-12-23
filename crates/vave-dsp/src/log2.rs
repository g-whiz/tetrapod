use core::f32::consts::LOG2_E;

/// Returns the logarithm of `x` to base 2.
///
/// The function turns a frequency ratio into octaves and, after a
/// multiplication by about `6.0206`, a level into decibels. A series on the
/// fraction gives an absolute error below `0.000_01`, and powers of two give
/// exact results. An `x` below the smallest normal number, which includes 0 and
/// negative numbers, counts as that number and gives -126, and so does a NaN. An
/// infinite `x` counts as the largest number, so the result is always finite.
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::log2;
///
/// assert_eq!(log2(0.25), -2.0);
/// assert!((log2(10.0) - 3.321_928).abs() < 0.000_01);
/// ```
#[expect(
    clippy::cast_precision_loss,
    reason = "the exponent lies between -126 and 128, which an f32 holds exactly"
)]
#[must_use]
pub fn log2(x: f32) -> f32 {
    const ROOT_OF_HALF: u32 = 0x3f35_04f3;
    let x = if x > f32::MIN_POSITIVE {
        x
    } else {
        f32::MIN_POSITIVE
    };
    let x = if x < f32::MAX { x } else { f32::MAX };
    let exponent = (x.to_bits().cast_signed() - ROOT_OF_HALF.cast_signed()) >> 23;
    let fraction = f32::from_bits(x.to_bits().wrapping_add_signed(-(exponent << 23)));
    let ratio = (fraction - 1.0) / (fraction + 1.0);
    let square = ratio * ratio;
    let series = 1.0 + square * (1.0 / 3.0 + square * (0.2 + square * (1.0 / 7.0)));
    exponent as f32 + 2.0 * LOG2_E * ratio * series
}
