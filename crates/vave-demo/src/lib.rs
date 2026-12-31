//! The sounds of the instrument: the four tracks and the mixer of `vave-engine`, played by a
//! [`Session`](vave_ui::Session).
//!
//! [`Sound`] plays a drum kit, a sampler, and two synthesizers, and brings every value that the
//! screens change into their patches and into the mixer. Two processors can share the work of a
//! block, for which the caller passes [`Cores`](vave_engine::Cores). [`Breaks`] says whether the sampler plays the
//! recordings of the firmware, which the caller lends, or breaks that are computed from simple
//! drums. The crate holds no samples.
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
mod changes;
mod cores;
mod drums;
mod modulators;
mod recorded;
mod shown;
mod sound;

pub use cores::Job;
pub use sound::{Breaks, ComputedBreaks, Dividing, Frame, Memory, Parts, Sound};
