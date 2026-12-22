use core::f32::consts::PI;

/// Returns the sine of `phase`, where 2 to the power of 32 is one turn.
///
/// An odd polynomial of degree 9 on a quarter turn gives an error below
/// `0.000_005`. The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::sine;
///
/// assert_eq!(sine(0), 0.0);
/// assert!((sine(1 << 30) - 1.0).abs() < 0.000_005);
/// ```
#[expect(
    clippy::cast_precision_loss,
    reason = "a phase rounded to 24 bits is far finer than the error of the polynomial"
)]
#[must_use]
pub fn sine(phase: u32) -> f32 {
    const QUARTER: i32 = 1 << 30;
    let turn = phase.cast_signed();
    let folded = if (-QUARTER..=QUARTER).contains(&turn) {
        turn
    } else {
        (1_u32 << 31).wrapping_sub(phase).cast_signed()
    };
    let x = folded as f32 * (PI / 2_147_483_648.0);
    let square = x * x;
    x * (1.0
        + square
            * (-1.666_666_7e-1
                + square * (8.333_333e-3 + square * (-1.984_127e-4 + square * 2.755_731_9e-6))))
}
