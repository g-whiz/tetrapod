//! The test tone, a sine of 1,000 Hz at -40 dB relative to full scale.

use fm1::audio::{Block, FRAME_RATE};
use vave_dsp::sine;

const PEAK: f32 = 83_886.08;

const PHASE_STEP: u32 = phase_step(1000);

/// Fills `block` with the tone from `phase` on, and returns the phase after it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the sine exceeds 1 by less than 0.000005, so a sample stays far inside 24 bits"
)]
pub(crate) fn render(block: &mut Block, mut phase: u32) -> u32 {
    for frame in block {
        *frame = [(sine(phase) * PEAK) as i32; 2];
        phase = phase.wrapping_add(PHASE_STEP);
    }
    phase
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the step of a frequency below the sample rate fits 32 bits"
)]
const fn phase_step(hertz: u32) -> u32 {
    let (numerator, denominator) = (FRAME_RATE.0 as u64, FRAME_RATE.1 as u64);
    (((((hertz as u64) * denominator) << 32) + numerator / 2) / numerator) as u32
}
