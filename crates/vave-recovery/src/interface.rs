//! The table at the start of the linked recovery core, and the memory that the
//! core shares with the firmware.

use core::ffi::c_void;

/// The first word of the table.
pub const MARKER: u32 = u32::from_le_bytes(*b"VBRC");

/// The version of the table, of its entry points, and of the answer message.
pub const VERSION: u32 = 1;

/// The bytes that the firmware reserves for the state of the core, aligned to
/// four.
pub const STATE_BYTES: usize = 128;

/// The address of the boot record in RAM that keeps its contents over a reset.
pub const BOOT_RECORD_ADDRESS: usize = 0x01c7_f000;

/// The table that starts the linked core.
///
/// Every entry point takes the address of the same [`STATE_BYTES`] bytes, which
/// `start` fills and which only the core accesses afterwards. Except for
/// `progress`, no call may interrupt another.
#[expect(
    clippy::exhaustive_structs,
    reason = "the core builds the table, and a new field is a new version"
)]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    /// Holds [`MARKER`].
    pub marker: u32,
    /// Holds [`VERSION`].
    pub version: u32,
    /// Holds [`STATE_BYTES`].
    pub state_bytes: u32,
    /// Runs the start sequence, with interrupts masked, and fills the state. It
    /// returns only when the firmware may go on.
    pub start: unsafe extern "C" fn(state: *mut c_void),
    /// Notes that the path with this number has run. It may interrupt any other
    /// entry point and be interrupted by any.
    pub progress: unsafe extern "C" fn(state: *mut c_void, path: u32),
    /// Takes one byte of a `SysEx` message.
    pub receive: unsafe extern "C" fn(state: *mut c_void, byte: u32),
    /// Feeds the watchdog, clears the failed-boot counter, or enters download
    /// mode, once each millisecond.
    pub tick: unsafe extern "C" fn(state: *mut c_void),
    /// Writes a pending answer of [`ANSWER_BYTES`](crate::ANSWER_BYTES) bytes to
    /// `buffer`, and returns its length, which is 0 when none is pending.
    pub answer: unsafe extern "C" fn(state: *mut c_void, buffer: *mut u8) -> u32,
    /// Notes that the USB driver has accepted the whole answer.
    pub answer_sent: unsafe extern "C" fn(state: *mut c_void),
}
