//! The parameters of an oscillator with a saw and a pulse.
//!
//! [`Frequency`](crate::Frequency) sets the pitch.

use crate::parameter::parameter;

parameter! {
    /// The part of a cycle for which a pulse is high, from 0.05 to 0.95.
    ///
    /// A value of 0.5 gives a square.
    Width as value from 0.05 to 0.95
}

/// The waveform of an oscillator.
#[expect(
    clippy::exhaustive_enums,
    reason = "a new shape has to be handled wherever a shape is chosen"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A line that rises from -1 to 1 in each cycle.
    Saw,
    /// A value of 1 for the part [`Width`] of each cycle, and of -1 for the rest.
    Pulse(Width),
}
