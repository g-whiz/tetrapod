//! Sends messages to an FM-1 over USB MIDI and decodes its answers, and the
//! records that the vave-breaker firmware leaves in RAM.
//!
//! The crate is a program for a Linux computer and is not portable. It takes the
//! message header, the boot record, and the reasons for download mode from
//! `vave-recovery`, and no firmware image contains it. Download mode is the state
//! in which the ROM of the chip accepts firmware over USB.
//!
//! [`run`] carries out one command. It prints lines of the form `name = value`,
//! and it reaches the computer only through [`Computer`], which a test replaces.
//! No command takes the bytes of a message, so only the fixed messages of this
//! crate can be sent.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![forbid(unsafe_code)]

mod command;
mod computer;
mod connection;
mod error;
mod linux;
mod message;
mod prove;
mod records;
mod step;
mod sysex;

pub use command::{Outcome, USAGE, run};
pub use computer::{Computer, DownloadDevice, MidiDevice};
pub use error::Error;
pub use linux::LinuxComputer;
