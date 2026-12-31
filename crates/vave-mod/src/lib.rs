//! Computes the parameters of a track from their base values, the automation of
//! a clip, the values of the notes, and the modulators.
//!
//! Every module of a track, such as an instrument or an effect, declares its
//! parameters in a [`ModuleDescriptor`]. A [`Patch`] holds the modules, the base
//! values, the modulators, and the [`Connection`]s from the modulators to the
//! parameters, and accepts only a [`PatchChange`] that keeps it valid. A
//! [`TrackModulation`] follows the same changes and evaluates everything at each
//! control tick, a step of [`TICK_FRAMES`] frames. A [`Segment`] moves an
//! automated parameter between two keyframes.
//!
//! All parameters share the range from 0 to 1 until a [`Curve`] turns the
//! [`Sum`] into hertz, seconds, or a gain factor.
//!
//! The crate is portable. It builds on `vave-dsp`, uses only `core`, allocates
//! nothing, and holds no unsafe code. It is meant for the engine, the sequencer,
//! and the project format.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod counts;
mod curve;
mod cycles;
mod descriptor;
mod hash;
mod modulator;
mod number;
mod patch;
mod place;
mod segment;
mod source;
mod sum;
mod targets;
mod track;
mod voice;

pub use counts::{
    CHANNEL_PARAMETERS, CONNECTIONS, INSERT_PARAMETERS, INSERTS, INSTRUMENT_PARAMETERS, LANES,
    MACROS, NOTE_EFFECT_PARAMETERS, PARAMETERS, SLOT_PARAMETERS, SLOTS, STEPS, TICK_SECONDS,
    VOICE_CONNECTIONS, VOICES,
};
pub use curve::Curve;
pub use cycles::SongPosition;
pub use descriptor::{
    Access, Descriptor, DescriptorError, MACRO_PARAMETERS, ModuleDescriptor, ModuleKind, NoteValue,
    Scope, Unit,
};
pub use hash::hash;
pub use modulator::{
    Modulator, ModulatorCurve, ModulatorKind, ModulatorPosition, Polarity,
    numbers as modulator_numbers,
};
pub use number::{
    Amount, ConnectionIndex, InsertIndex, LaneIndex, MacroIndex, Norm, ParameterIndex, RangeError,
    SlotIndex, StepIndex, VoiceIndex,
};
pub use patch::{Connection, Lane, Patch, PatchChange, PatchError, Source};
pub use place::Place;
pub use segment::{ClipTime, Interpolation, Keyframe, Segment};
pub use sum::Sum;
pub use track::TrackModulation;
pub use vave_dsp::TICK_FRAMES;
pub use voice::{NoteValues, VoiceRow};
