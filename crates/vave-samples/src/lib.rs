//! Turns WAV files into the compressed samples that vave-breaker plays.
//!
//! The crate is a program for a computer, and no firmware image contains it. [`run`]
//! is the whole program, from the arguments to the printed facts. It reads a WAV file,
//! sums its channels, cuts and fades the wanted part, changes the sample rate, and
//! searches for the codes with the smallest error. The input is not trusted, so each
//! step checks its limits and returns an [`Error`].
//!
//! # Features
//!
//! The crate has no Cargo features.

#![forbid(unsafe_code)]

mod command;
mod encode;
mod error;
mod resample;
mod wav;

pub use command::{USAGE, run};
pub use encode::{BLOCK_SAMPLES, Format, encode};
pub use error::Error;
pub use resample::{Treble, resample};
pub use wav::Recording;
