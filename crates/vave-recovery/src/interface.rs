//! The table at the start of the linked recovery core, and the memory that the
//! core shares with the firmware.

use core::ffi::c_void;

/// The first word of the table.
pub const MARKER: u32 = u32::from_le_bytes(*b"VBRC");

/// The version of the table and of its entry points.
pub const VERSION: u32 = 2;

/// The version of the answer to the keep-alive message.
pub const ANSWER_VERSION: u32 = 1;

/// The bytes that the firmware reserves for the state of the core, aligned to
/// four.
pub const STATE_BYTES: usize = 128;

/// The address of the boot record in RAM that keeps its contents over a reset.
pub const BOOT_RECORD_ADDRESS: usize = 0x01c7_f000;

/// The table that starts the linked core.
///
/// Every entry point up to `answer_sent` takes the address of the same [`STATE_BYTES`]
/// bytes, which `start` fills and which only the core accesses afterwards. Except for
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
    /// Holds the second processor unless it is held already, and returns 1 if the hold reads
    /// back, otherwise 0.
    pub hold_second_core: extern "C" fn() -> u32,
    /// Opens the access to the debug registers, or closes it when `open` is 0. Returns 1 if it
    /// was open, otherwise 0.
    pub set_debug_access: extern "C" fn(open: u32) -> u32,
    /// Returns the faults that both processors share. It uses no stack, so the handler of an
    /// exception may call it on either processor.
    pub shared_faults: extern "C" fn() -> u32,
    /// Clears these faults, while the access to the debug registers is open.
    pub clear_shared_faults: extern "C" fn(faults: u32),
}
