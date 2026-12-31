//! The instrument that the firmware runs: the interface, the song, and the sounds.
//!
//! The firmware owns the hardware and calls an [`App`] from its main loop. It passes on
//! each [`Input`] of the panel, asks for the next block of audio, sends each [`Region`]
//! of a picture to the display, and shows the lights that [`App::lights`] names. The
//! crate knows nothing of the recovery core, except the format of its [`LoadReport`],
//! so a later version may change everything behind this interface.
//!
//! The firmware also passes the [`Cores`] that render each block together.
//!
//! The crate is portable. It uses only `core`, allocates nothing, and holds no unsafe
//! code. Only [`App::render`], [`App::give_way`], and [`limit`] are meant for the audio path.
//! [`Dimmer`] and [`pulse_brightness`] are meant for the interrupt that scans the panel.
//!
//! # Features
//!
//! - `load-report`: Measures how long blocks, inputs, and drawing take, and counts blocks and
//!   pictures. A [`LoadReport`] holds zeros for them without it, and only the late blocks, the
//!   faults, and what the start has found. A build that somebody plays leaves it out. Off by
//!   default.
//! - `measurement`: Turns on `load-report`. Lets [`App::play_demo`] replace the instrument with a measurement of
//!   the sound engine, which takes over its memory. It also adds [`App::begin_split`] for a
//!   measurement of two processors beside each other. Only a test build turns it on. Off by
//!   default.

#![no_std]
#![forbid(unsafe_code)]

mod app;
mod clock;
mod cores;
mod input;
mod lights;
mod limit;
mod load;

#[cfg(feature = "measurement")]
pub use app::BothCores;
pub use app::{App, BLOCK_FRAMES, Block, Pause, REGION_HEIGHT, Storage};
pub use cores::Job;
pub use input::{Input, PacketKind};
pub use lights::{Dimmer, PanelLights, pulse_brightness};
pub use limit::limit;
pub use vave_demo::{KeepError, Keeper, KeeperMemory, RamFlash};
pub use vave_engine::{Cores, OneCore, Track};
#[cfg(feature = "measurement")]
pub use vave_kernels::Misses;
pub use vave_recovery::LoadReport;
pub use vave_ui::{ProjectRequest, Region, Session, Time};
