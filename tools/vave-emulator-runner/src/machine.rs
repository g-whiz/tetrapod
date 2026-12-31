use core::{error::Error, fmt, ops::Range};

use vave_kernels::LOG_REGISTER;

use crate::{
    block::{CLOCK_TICKS, CORE_ADDRESSES, clock_ticks, clock_ticks_at, with_clock_ticks},
    board::{Board, Stop},
    cost::Meter,
};

pub(crate) const FLASH_WINDOW: u32 = 0x0200_0000;
pub(crate) const FLASH_WINDOW_BYTES: u32 = 0x0100_0000;
pub(crate) const ENTRY_OFFSET: u16 = 0x120;
pub(crate) const NOMINAL_MHZ: u32 = 240;
const INSTRUCTIONS_PER_STEP: u32 = 100_000;
const DESCRIBED_BYTES: usize = 128;

/// Returns whether `image` holds the address of [`LOG_REGISTER`] outside the
/// place of the recovery core.
///
/// On the chip this register records the cause of a fault, so an image for the
/// device must not write to it. Code loads the address as one constant, and any
/// address in the 16 bytes around the register counts. The recovery core reads
/// the register and uses two neighbours, and the image holds the same core with
/// and without the log, so its place is left out.
#[must_use]
pub fn holds_log_register(image: &[u8]) -> bool {
    let [low, upper @ ..] = LOG_REGISTER.to_le_bytes();
    let core = place_in_image(CORE_ADDRESSES);
    image.windows(4).enumerate().any(|(offset, bytes)| {
        !core.contains(&offset) && bytes[0] & 0xf0 == low & 0xf0 && bytes[1..] == upper[..3]
    })
}

/// Returns the bytes of an image that the flash window shows at `addresses`.
pub(crate) fn place_in_image(addresses: Range<u32>) -> Range<usize> {
    let offset = |address: u32| {
        let offset = address - FLASH_WINDOW - u32::from(ENTRY_OFFSET);
        usize::try_from(offset).unwrap_or(usize::MAX)
    };
    offset(addresses.start)..offset(addresses.end)
}

/// Describes `log` for an error message: its length, and its end with every
/// byte that is not printable escaped.
#[must_use]
pub fn describe_log(log: &[u8]) -> String {
    let end = &log[log.len().saturating_sub(DESCRIBED_BYTES)..];
    let cut = if end.len() < log.len() { "..." } else { "" };
    format!("log of {} bytes \"{cut}{}\"", log.len(), end.escape_ascii())
}

/// The event that ends a recording.
#[expect(
    clippy::exhaustive_enums,
    reason = "a recording ends in no other way, and a caller names the event"
)]
#[derive(Clone, Copy, Debug)]
pub enum StopAt<'a> {
    /// The image has played this number of stereo frames.
    Frames(usize),
    /// The log ends with these bytes.
    LogEnd(&'a [u8]),
}

/// What an image emitted while it ran.
#[derive(Clone, Debug)]
pub struct Recording {
    log: Vec<u8>,
    frames: Vec<[i16; 2]>,
}

impl Recording {
    /// Returns the bytes that the image wrote to the log of the emulator.
    #[must_use]
    pub fn log(&self) -> &[u8] {
        &self.log
    }

    /// Returns the frames that the image played, left sample first.
    #[must_use]
    pub fn frames(&self) -> &[[i16; 2]] {
        &self.frames
    }
}

/// The reason why an image gave no recording.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordError {
    /// The processor met an instruction or an access that it cannot perform, the
    /// image reset the chip, or it used almost all of a stack.
    Fault {
        /// The description that the emulator gives.
        reason: String,
        /// The log up to the fault.
        log: Vec<u8>,
    },
    /// The awaited event did not happen within the limit of emulated time.
    Timeout {
        /// The limit in milliseconds of emulated time.
        limit_ms: u64,
        /// The log up to the limit.
        log: Vec<u8>,
    },
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fault { reason, log } => {
                write!(f, "the processor faulted: {reason}, {}", describe_log(log))
            }
            Self::Timeout { limit_ms, log } => {
                write!(
                    f,
                    "no end within {limit_ms} emulated ms, {}",
                    describe_log(log)
                )
            }
        }
    }
}

impl Error for RecordError {}

/// Creates a board with `image`, whose clock ticks fit the emulated clock.
pub(crate) fn power_on(image: &[u8]) -> Board {
    if clock_ticks(image) == Some(CLOCK_TICKS) {
        let image = with_clock_ticks(image, clock_ticks_at(NOMINAL_MHZ));
        Board::power_on(&image, NOMINAL_MHZ)
    } else {
        Board::power_on(image, NOMINAL_MHZ)
    }
}

/// Creates a board like [`power_on`] for a firmware image, which starts the second processor.
pub(crate) fn power_on_firmware(image: &[u8]) -> Board {
    let mut board = power_on(image);
    board.bus().expect_second_core();
    board
}

/// Executes one instruction and adds its cost to `meter`.
pub(crate) fn metered_step(
    board: &mut Board,
    meter: &mut Meter,
    limit_ms: u64,
) -> Result<(), RecordError> {
    let result = board.step(meter);
    let is_late = board.has_reached(limit_ms);
    let soc = board.soc();
    if let Err(reason) = result {
        let log = soc.console.clone();
        return Err(RecordError::Fault { reason, log });
    }
    if is_late {
        let log = soc.console.clone();
        return Err(RecordError::Timeout { limit_ms, log });
    }
    Ok(())
}

/// Boots `image`, the raw contents of the application flash, and records it
/// until `stop` happens.
///
/// An image that expects the ticks of 320 MHz runs with the ticks of the
/// emulated clock. Any other image runs as it is.
///
/// # Errors
///
/// Returns [`RecordError::Fault`] when the processor faults, and
/// [`RecordError::Timeout`] when `stop` has not happened after `limit_ms`
/// milliseconds of emulated time.
pub fn record(image: &[u8], stop: StopAt<'_>, limit_ms: u64) -> Result<Recording, RecordError> {
    let mut board = power_on(image);
    loop {
        let reason = match board.run(INSTRUCTIONS_PER_STEP) {
            Ok(Stop::Budget | Stop::Waited) => None,
            Ok(Stop::CoreReset { .. } | Stop::ResetDue) => {
                Some("the image reset the chip".to_owned())
            }
            Err(reason) => Some(reason),
        };
        let soc = board.soc();
        if let Some(reason) = reason {
            return Err(RecordError::Fault {
                reason,
                log: soc.console.clone(),
            });
        }
        let (frames, _) = soc.periph.audio.as_chunks::<2>();
        let ended = match stop {
            StopAt::Frames(count) => frames.len() >= count,
            StopAt::LogEnd(end) => soc.console.ends_with(end),
        };
        if ended {
            return Ok(Recording {
                log: soc.console.clone(),
                frames: frames.to_vec(),
            });
        }
        if soc.periph.ms() >= limit_ms {
            return Err(RecordError::Timeout {
                limit_ms,
                log: soc.console.clone(),
            });
        }
    }
}
