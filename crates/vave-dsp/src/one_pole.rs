//! A low-pass filter with one pole, which integrates with the trapezoidal rule.

/// Returns the part of the way to the input that the filter goes in half a frame. `angle` is
/// the tangent of half the angle that the cutoff turns in one sample.
#[inline]
pub(crate) fn part(angle: f32) -> f32 {
    angle / (1.0 + angle)
}

/// Moves the state by one frame and returns the output.
#[inline]
pub(crate) fn step(part: f32, sample: f32, state: &mut f32) -> f32 {
    let way = part * (sample - *state);
    let low = *state + way;
    *state = low + way;
    low
}
