//! Turns the controls of the device into changes of a song, and a song into
//! pictures.
//!
//! An [`Interface`] knows which screen shows and what each held control means.
//! It takes an [`Event`] for each press, release, and turn, and changes the
//! [`Session`], which holds the song, the sequencer, and the mixer. It also says
//! which [`Lights`] are on.
//!
//! [`Interface::draw`] draws the present screen on a [`canvas::Canvas`], which
//! holds a strip of the display. A [`Picture`] goes through the strips and returns
//! only the [`Region`]s that differ from what the display already shows, so no
//! memory holds a whole picture.
//!
//! An interface has a list of projects only after [`Interface::offer_projects`], so a
//! device that cannot save leaves that call out. [`ProjectMemory`] keeps projects in RAM.
//!
//! The crate is portable. It builds on `vave-canvas`, `vave-dsp`, `vave-engine`, `vave-mod`,
//! and `vave-seq`, uses only `core`, allocates nothing, and holds no unsafe code. Nothing in
//! it is meant for the audio path except [`Session::next_block`], [`Session::tempo`],
//! [`Session::mixer`], [`Session::chops`], [`Session::sounds`] with the functions of
//! [`Sounds`], [`Session::effects`] with those of [`Effects`], [`Session::modulation`] with those
//! of [`Modulation`], [`Session::modulation_changes`], [`Session::set_modulator_positions`], and
//! [`Session::set_peak`].
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod battery;
mod breakwater;
pub mod canvas;
mod chop;
mod control;
mod demo;
mod draw;
mod effects;
mod interface;
mod live;
mod loudness;
mod mixer;
mod modulators;
mod notes;
mod pages;
mod picture;
mod projects;
mod schedule;
mod session;
mod shown;
mod sound;
mod spectrum;
mod tetrapods;
mod theme;
mod waves;

use vave_canvas::shapes;

pub use control::{Button, Control, Event, Key, Knob, Lights, Time};
pub use demo::fill_with_demo;
pub use effects::{Effect, EffectKind, Effects};
pub use interface::{Interface, Screen};
pub use mixer::{Mixer, MixerRow, Send, Strip, stored_level};
pub use modulators::{Assignment, Modulation, ModulatorSettings, Modulators};
pub use picture::{Picture, Region, SIZE};
pub use projects::{
    Miniature, ProjectMemory, ProjectNumber, ProjectRequest, RequestOutcome, StoredProject,
};
pub use schedule::{Schedule, Turn};
pub use session::{NotShown, Session, SessionParts, TrackKind};
pub use shown::Shown;
pub use sound::{HitIndex, HitKind, KitSound, Sounds, SynthesizerSound};
