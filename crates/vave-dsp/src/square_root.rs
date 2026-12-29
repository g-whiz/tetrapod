/// Returns the square root of `x`, a normal number above 0.
///
/// Half the exponent gives a first value that is off by at most 6.1%. Two steps of the
/// method of Newton bring the error below `0.000_002`, at less cost than a logarithm. The
/// function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::square_root;
///
/// assert!((square_root(9.0) - 3.0).abs() < 0.000_006);
/// ```
#[must_use]
pub fn square_root(x: f32) -> f32 {
    const HALF_OF_ONE: u32 = 1.0_f32.to_bits() / 2;
    let first = f32::from_bits(x.to_bits() / 2 + HALF_OF_ONE);
    let twice_the_second = first + x / first;
    0.25 * twice_the_second + x / twice_the_second
}
