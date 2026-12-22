//! The parameters of an FM pair, in which one sine, the modulator, moves the
//! phase of another, the carrier.
//!
//! [`Frequency`](crate::Frequency) sets the pitch of the carrier.

use crate::parameter::parameter;

parameter! {
    /// The frequency of the modulator divided by that of the carrier, from 0.125
    /// to 16.
    ///
    /// A whole number gives a harmonic sound.
    Ratio as value from 0.125 to 16.0
}

parameter! {
    /// The largest phase shift of the carrier, from 0 to 10 radians.
    ///
    /// A higher value gives a brighter sound, and at 0 the carrier is a pure sine.
    Index as radians from 0.0 to 10.0
}

parameter! {
    /// The largest phase shift of the modulator by its own output, from 0 to 1
    /// radian.
    Feedback as radians from 0.0 to 1.0
}
