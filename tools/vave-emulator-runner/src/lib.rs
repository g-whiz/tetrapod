//! Boots the device images of vave-breaker in the FM-1 emulator and checks what
//! they emit.
//!
//! [`record`] runs an image without a display and returns its [`Recording`],
//! which holds the audio and the log. [`check_tone`] and [`check_results`] judge
//! a recording. [`check_recovery`] and [`check_block`] judge the recovery core,
//! the switch of the clock, and the status message. [`measure_load`] estimates the
//! cycles of the kernels that render a part of the full load.
//! The crate runs on the host only. It is a workspace of its own, so that the
//! firmware never depends on the emulator.
//!
//! The emulator computes `f32` with the processor of the host. A check that
//! passes therefore shows that the compiler generated the right code, and says
//! nothing about the arithmetic of the chip. An estimate of cycles counts what the
//! instructions take from RAM. Only a measurement on the chip shows its speed.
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
mod cost;
mod host_reads;
mod load;
mod machine;
mod recovery;
mod results;
mod tone;
mod unit;

pub use block::{BlockError, check_block};
pub use cost::{Cost, Meter};
pub use load::{BlockCost, CostError, measure_load};
pub use machine::{RecordError, Recording, StopAt, describe_log, holds_log_register, record};
pub use recovery::{RecoveryError, check_recovery};
pub use results::{ResultsError, check_results};
pub use tone::{SILENT_FRAMES, TONE_FRAMES, Tone, ToneError, check_tone};
