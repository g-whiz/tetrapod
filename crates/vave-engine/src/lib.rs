//! Turns the notes of a track into sound.
//!
//! The crate holds what the instruments and effects of a track share. [`BREAKS`],
//! [`KIT`], and [`SYNTHESIZER`] describe the parameters of the instruments, [`FILTER`]
//! and [`DISTORTION`] those of the insert effects, and [`CHANNEL`] and [`MIXER`] those of
//! the mixer. [`voices`] finds a voice for each note and lets a replaced slice of a break
//! fade out. [`note`] holds the values and the pan of a note, and [`context`] what an
//! instrument reads in a tick. A [`Recording`] is a checked sample of a break or a drum. A [`TrackReport`]
//! counts what went wrong in the audio path, which returns no errors.
//!
//! The crate computes no sound of its own yet, apart from the end of a slice. The modules
//! [`breaks`], [`kit`], and [`synthesizer`] are places for the instruments and are empty.
//!
//! The crate is portable. It builds on `vave-dsp`, `vave-mod`, and `vave-seq`, uses only
//! `core`, allocates nothing, and holds no unsafe code. It is meant for the firmware.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

pub mod breaks;
pub mod context;
mod counts;
pub mod kit;
pub mod note;
mod recording;
mod report;
pub mod synthesizer;
mod tables;
pub mod voices;

pub(crate) use counts::INSTRUMENT_BYTES;
pub use counts::{
    BREAK_TRACKS, DRUM_TRACKS, InstrumentLimit, SHOWN_PARAMETERS, SOUNDING_HITS,
    SYNTHESIZER_VOICES, check_instruments,
};
pub use recording::{Recording, RecordingError, SampleFormat};
pub use report::{Fault, TrackReport};
pub use tables::{BREAKS, CHANNEL, DISTORTION, FILTER, KIT, MIXER, SYNTHESIZER};

/// The samples of one channel for a control tick.
pub type TickBuffer = [f32; vave_dsp::TICK_FRAMES as usize];
