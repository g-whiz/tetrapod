use core::f32::consts::{FRAC_PI_2, FRAC_PI_4};

/// Returns the tangent of `x`, an angle in radians from -1.5 to 1.5.
///
/// The coefficients of a filter need the tangent of half the angle that its
/// frequency turns in one sample. At a frequency of 20,000 Hz that is about
/// `1.424`. A polynomial on an eighth of a turn gives a relative error below
/// `0.000_005`. An `x` outside the range counts as the nearer limit, and a NaN
/// counts as -1.5, so the result is always finite. The function is safe to call
/// in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::tan;
///
/// assert_eq!(tan(0.0), 0.0);
/// assert!((tan(1.0) - 1.557_407_7).abs() < 0.000_01);
/// ```
#[must_use]
#[inline(never)]
pub fn tan(x: f32) -> f32 {
    let x = if x > -1.5 { x } else { -1.5 };
    let x = if x < 1.5 { x } else { 1.5 };
    if x > FRAC_PI_4 {
        1.0 / near_zero(FRAC_PI_2 - x)
    } else if x < -FRAC_PI_4 {
        -1.0 / near_zero(FRAC_PI_2 + x)
    } else {
        near_zero(x)
    }
}

fn near_zero(x: f32) -> f32 {
    let square = x * x;
    x * (1.000_003_1
        + square
            * (0.333_083_9
                + square * (0.136_483_46 + square * (0.040_487_07 + square * 0.043_748_144))))
}
