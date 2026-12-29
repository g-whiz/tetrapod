//! The simple sounds with which the interface is tried out.
//!
//! [`Sound`] plays the four tracks of a [`Session`](vave_ui::Session): a bass and
//! pads with the synthesizer of `vave-engine`, chops with its sampler, and drums that a
//! sine and a noise stand in for. [`Breaks`] says whether the sampler plays the recordings of
//! the firmware, which the caller lends, or breaks that are computed from such drums. A
//! mixer with a delay and a reverb adds them. The crate holds no samples.
//!
//! The crate is portable. It uses only `core`, allocates nothing, and holds no
//! unsafe code. [`Memory`] and [`ComputedBreaks`] hold everything that is too large for a
//! stack.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod breaks;
mod bus;
mod drums;
mod recorded;
mod sound;

pub use bus::Lines;
pub use sound::{Breaks, ComputedBreaks, Frame, Memory, Sound};
