//! Processes audio and control signals for the vave-breaker firmware.
//!
//! The crate uses only `core` and holds no unsafe code, so the same code runs
//! in the firmware and in tests on the host. [`Ramp`] moves a parameter to a
//! new value in a straight line, which avoids the click of a sudden change.
//! [`sine`] turns a phase into a sine, and [`exp2`] turns octaves into a ratio.
//!
//! ```
//! use vave_dsp::Ramp;
//!
//! let mut gain = Ramp::new(0.0);
//! gain.set_target(1.0, 4);
//!
//! let mut block = [1.0_f32; 6];
//! for sample in &mut block {
//!     *sample *= gain.advance();
//! }
//! assert_eq!(block, [0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
//! ```
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod exp2;
mod ramp;
mod sine;

pub use exp2::exp2;
pub use ramp::Ramp;
pub use sine::sine;
