//! The parameter of a distortion, which rounds off the peaks of a signal.

use crate::parameter::parameter;

parameter! {
    /// The gain ahead of the curve of a distortion, from 0 to 36 dB.
    ///
    /// At 0 dB, a small signal passes with its level unchanged.
    Drive as decibels from 0.0 to 36.0
}
