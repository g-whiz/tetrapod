//! The memory of the instrument, which starts as zeros.
//!
//! Zeros take no room in the flash, where the start values would take 24 KB. The start-up code
//! writes them before anything else runs. The instrument then makes each value new where it lies,
//! before it lends the memory to an interrupt or to the second processor.

use core::mem;

use vave_app::{Session, Storage};

pub(crate) static STORAGE: Storage = Storage::with(NO_SESSION);
#[expect(unsafe_code, reason = "Rust has no safe form of a value of zeros")]
// SAFETY: The compiler checks the value of a constant, and refuses one with a field that zeros do
// not fit.
const NO_SESSION: Session = unsafe { mem::zeroed() };
