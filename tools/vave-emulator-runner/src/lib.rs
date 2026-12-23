//! Boots the device images of vave-breaker in the FM-1 emulator and checks what
//! they emit.
//!
//! [`record`] runs an image without a display and returns its [`Recording`],
//! which holds the audio and the log. [`check_tone`] and [`check_results`] judge
//! a recording. [`check_recovery`] and [`check_block`] judge the recovery core,
//! the switch of the clock, and the status message. [`check_ram_reader`] judges
//! the program that reads RAM in download mode, without booting an image.
//! [`Package`] unpacks the application from a package for M-Flasher.
//! The crate runs on the host only. It is a workspace of its own, so that the
//! firmware never depends on the emulator.
//!
//! The emulator computes `f32` with the processor of the host. A check that
//! passes therefore shows that the compiler generated the right code, and says
//! nothing about the arithmetic or the speed of the chip.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![forbid(unsafe_code)]

mod block;
mod board;
mod bridge;
mod bus;
mod clock;
mod clock_and_status;
mod cpu1;
mod hold;
mod host_reads;
mod machine;
mod package;
mod ram_reader;
mod recovery;
mod results;
mod tone;
mod unit;

pub use block::{BlockError, check_block};
pub use machine::{RecordError, Recording, StopAt, describe_log, holds_log_register, record};
pub use package::{Package, PackageError};
pub use ram_reader::{RamReaderError, check_ram_reader};
pub use recovery::{RecoveryError, check_recovery};
pub use results::{ResultsError, check_results};
pub use tone::{SILENT_FRAMES, TONE_FRAMES, Tone, ToneError, check_tone};
