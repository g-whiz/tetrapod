//! The sounds of the instrument: the four tracks and the mixer of `vave-engine`, played by a
//! [`Session`](vave_ui::Session).
//!
//! [`Sound`] plays a drum kit, a sampler, and two synthesizers, and brings every value that the
//! screens change into their patches and into the mixer. Two processors can share the work of a
//! block, for which the caller passes [`Cores`]. The breaks of the sampler are computed from
//! simple drums when the sounds are created, unless the caller lends the recordings of the
//! firmware. The crate holds no samples.
//!
//! The crate is portable. It uses only `core`, allocates nothing, and holds no
//! unsafe code. [`Memory`] holds everything that is too large for a stack.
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
mod recorded;
mod sound;

pub use cores::{Cores, Job, OneCore};
pub use sound::{Frame, Memory, Parts, Sound};
