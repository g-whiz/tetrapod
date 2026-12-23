//! The parameter and the errors of a decoder for compressed samples.
//!
//! The samples are in the 4-bit format IMA ADPCM, which stores each sample as a
//! step from the one before. A block has 256 bytes and holds 505 samples of one
//! channel. It starts with the first sample in 16 bits, the index of the step
//! size, and a zero byte.

use crate::parameter::parameter;

parameter! {
    /// The number of samples that a decoder moves ahead for each frame of its
    /// output, from 1/64 to 4.
    ///
    /// At 1, a recording plays at its original pitch if it was made at the
    /// [sample rate](crate::SAMPLE_RATE) of the output. At 2 it sounds an octave
    /// higher.
    Speed as value from 0.015_625 to 4.0
}

/// The reason why compressed samples were rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The data ends inside a block.
    Truncated,
    /// The header of a block holds an index above 88, for which there is no step
    /// size.
    StepIndex,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Truncated => "data ends inside a block",
            Self::StepIndex => "step index above 88",
        })
    }
}

impl core::error::Error for DecodeError {}
