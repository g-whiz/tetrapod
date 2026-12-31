//! Decides when the recovery core of vave-breaker feeds the watchdog, clears
//! its failed-boot counter, or enters download mode, the state in which the ROM
//! of the chip accepts firmware over USB.
//!
//! The crate uses only `core`, holds no unsafe code, and touches no hardware.
//! Its caller reads the timer, the key, and the received bytes, passes them in,
//! and carries out what comes back. [`Supervisor`] makes the decisions while the
//! firmware runs, [`StartDecision`] the one at a start, and [`RecHold`] reads the
//! key. The module [`interface`] holds what the recovery core and the firmware
//! that embeds it must agree on. The messages, [`StatusReport`], [`LoadReport`], [`ClockRecord`],
//! [`CodeWindows`], [`FailingStarts`], [`SecondCoreStart`], [`StepReport`],
//! [`SecondCoreAnswer`], and [`FlashAnswer`] are what the firmware and a host must agree on.
//!
//! ```
//! use vave_recovery::{Parameters, Reason, Record, Supervisor};
//!
//! let parameters = Parameters::new(300, 30).with_exchange_before_clearing();
//! let mut supervisor = Supervisor::new(parameters, Record::default(), 0, 0);
//!
//! let message = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];
//! let entry = message.into_iter().find_map(|byte| supervisor.receive(byte));
//! assert_eq!(entry, Some(Reason::Message));
//! ```
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod clock_record;
mod code_windows;
mod connection;
mod crash_mark;
mod failing_starts;
mod flash_answer;
pub mod interface;
mod load_report;
mod message;
mod packet_queue;
mod parameters;
mod progress;
mod rec_hold;
mod record;
mod second_core;
mod second_core_answer;
mod supervisor;
mod sysex;
mod words;

pub use clock_record::{ClockRecord, ClockResult};
pub use code_windows::CodeWindows;
pub use connection::Connection;
pub use crash_mark::CrashMark;
pub use failing_starts::{FailingStarts, StartFailure};
pub use flash_answer::{
    FLASH_ANSWER, FLASH_MESSAGE, FlashAnswer, SECTOR_ANSWER, SECTOR_MESSAGE, SectorAnswer,
    SectorMark, SectorState, WRITE_SECTOR_MESSAGE,
};
pub use load_report::LoadReport;
pub use message::{
    DOWNLOAD_MESSAGE, KEEP_ALIVE_ANSWER, KEEP_ALIVE_MESSAGE, STATUS_ANSWER, STATUS_BYTES,
    STATUS_MESSAGE, STATUS_VERSION, StatusReport, SupplyFlags, TestCommand, status_answer,
};
pub use packet_queue::PacketQueue;
pub use parameters::Parameters;
pub use progress::{Path, Progress, Reports};
pub use rec_hold::{Contact, HoldState, RecHold};
pub use record::{Hold, Reason, Record, StartDecision};
pub use second_core::{
    LastPass, Mailbox, Phase, SecondCoreStart, Step, StepMark, StepOutcome, StepReport, judge_hold,
    judge_reset,
};
pub use second_core_answer::{SECOND_CORE_ANSWERS, SECOND_CORE_MESSAGES, SecondCoreAnswer};
pub use supervisor::{ANSWER_BYTES, Bridge, Duties, Supervisor};
pub use sysex::{MESSAGE_BYTES, MESSAGE_HEADER, SysExReader, sysex_bytes};

/// Counts of the 24 MHz crystal in one millisecond.
pub const TICKS_PER_MS: u32 = 24_000;
