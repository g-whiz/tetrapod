//! Values of zeros for memory whose start value is large.
//!
//! Zeros take no room in the flash, where the start values of a session and of a track would take
//! 36 KB, and that of an empty project 16.7 KB. The start-up code writes them before anything
//! else runs. The program then makes each value new where it lies, before it lends the memory to
//! an interrupt or to the second processor.

use core::mem;

#[cfg(any(feature = "store", feature = "emulator-prototype"))]
use vave_app::KeeperMemory;
use vave_app::{Session, Track};

#[expect(unsafe_code, reason = "Rust has no safe form of a value of zeros")]
// SAFETY: The compiler checks the value of a constant, and refuses one with a field that zeros do
// not fit.
pub(crate) const SESSION: Session = unsafe { mem::zeroed() };
#[expect(unsafe_code, reason = "Rust has no safe form of a value of zeros")]
// SAFETY: As above.
pub(crate) const TRACK: Track = unsafe { mem::zeroed() };
#[cfg(any(feature = "store", feature = "emulator-prototype"))]
#[expect(unsafe_code, reason = "Rust has no safe form of a value of zeros")]
// SAFETY: As above.
pub(crate) const KEEPER: KeeperMemory = unsafe { mem::zeroed() };
