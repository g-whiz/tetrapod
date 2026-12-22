//! The parameters of a state-variable filter, which computes a low-pass, a
//! band-pass, and a high-pass output of the second order at once.

use crate::parameter::parameter;

parameter! {
    /// The frequency at which a filter starts to act, from 20 to 20,000 Hz.
    Cutoff as hertz from 20.0 to 20_000.0
}

parameter! {
    /// The quality factor Q of a filter, from 0.5 to 40, without a unit.
    ///
    /// At 0.5 the filter does not ring. A high value emphasizes the frequencies
    /// around the cutoff, where the low-pass and the high-pass gain is Q.
    Resonance as value from 0.5 to 40.0
}

/// The output that a filter gives.
#[expect(
    clippy::exhaustive_enums,
    reason = "the structure of the filter has exactly these outputs"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The frequencies below the cutoff.
    Low,
    /// The frequencies around the cutoff, with a gain of 1 at the cutoff itself.
    Band,
    /// The frequencies above the cutoff.
    High,
}
