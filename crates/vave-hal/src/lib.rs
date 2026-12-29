//! The driver for the part of flash that holds the projects.
//!
//! [`StoreFlash`] implements [`ProjectFlash`](vave_project::ProjectFlash) with the flash chip of
//! the M-VAVE FM-1. The module [`store_range`] holds the range of the store and the only
//! calculation of an address in it.
//!
//! The chip cannot be read while it erases or programs, and the firmware runs from it. The
//! driver therefore works with code in RAM, with interrupts off. It writes nothing but the
//! store, and it refuses to begin when the device is not in the state that a write needs.
//! The module `routine` holds the code of one operation, which knows the device only through
//! [`Registers`], so the tests run it with a simulated chip.
//!
//! An image that uses the driver links with the script `store.ld` of this crate after the one
//! of `fm1`.
//!
//! # Features
//!
//! - `flash-read`: Adds `Device`, which links the routine that reads the flash chip into an image
//!   for the device and has no values on the host. The driver then checks the device and loads
//!   projects, and it refuses every write. Off by default.
//! - `flash-sector`: Turns on `flash-read`, and links the routine that erases and programs
//!   flash, which then refuses every address outside one sector of the store. Off by default.
//! - `flash-store`: Turns on `flash-sector`, and lets the routine write the whole store. Off by
//!   default. Only an image for the emulator turns it on.
//! - `simulated-chip`: Adds a model of the flash chip and of the bus to
//!   it, for tests on the host and for the emulator. Off by default.

#![no_std]
#![cfg_attr(target_os = "none", feature(asm_experimental_arch))]
#![expect(
    clippy::inline_always,
    reason = "the routines in RAM must not call a function in flash"
)]

#[cfg(all(not(target_os = "none"), feature = "flash-read"))]
mod absent;
#[cfg(all(target_os = "none", feature = "flash-read"))]
mod device;
mod flash;
mod refusal;
mod registers;
mod reports;
#[cfg_attr(
    not(any(
        feature = "simulated-chip",
        all(target_os = "none", feature = "flash-sector")
    )),
    expect(dead_code, reason = "only a chip to write to uses all of the routines")
)]
mod routine;
#[cfg(feature = "simulated-chip")]
pub mod simulated;
pub mod store_range;

#[cfg(all(not(target_os = "none"), feature = "flash-read"))]
pub use absent::Device;
#[cfg(all(target_os = "none", feature = "flash-read"))]
pub use device::Device;
pub use flash::{Found, HEADER_WORDS, Hardware, StoreFlash, crc32};
pub use refusal::Refusal;
pub use registers::{RamWord, Register, Registers};
pub use reports::{Reporter, Reports};
pub use routine::{Facts, Job, Look};
