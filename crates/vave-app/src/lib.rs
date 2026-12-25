//! The instrument that the firmware runs: the interface, the song, and the sounds.
//!
//! The firmware owns the hardware and calls an [`App`] from its main loop. It passes on
//! each [`Input`] of the panel, asks for the next block of audio, sends each [`Region`]
//! of a picture to the display, and switches the lights that [`App::lights`] names. The
//! crate knows nothing of the recovery core, except the format of its [`LoadReport`],
//! so a later version may change everything behind this interface.
//!
//! The crate is portable. It uses only `core`, allocates nothing, and holds no unsafe
//! code. Only [`App::render`], [`App::give_way`], and [`limit`] are meant for the audio path.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod app;
mod clock;
mod input;
mod limit;
mod load;

pub use app::{App, BLOCK_FRAMES, Block, REGION_HEIGHT, Storage};
pub use input::{CONTROLS, Input, PacketKind};
pub use limit::limit;
pub use vave_recovery::LoadReport;
pub use vave_ui::{Region, Time};
