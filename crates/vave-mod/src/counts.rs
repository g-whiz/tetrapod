use vave_dsp::SAMPLE_RATE;

/// The number of modulator slots of a track.
pub const SLOTS: usize = 8;

/// The largest number of slots that run once per voice.
pub const VOICE_SLOTS: usize = 4;

/// The number of connections of a track.
pub const CONNECTIONS: usize = 32;

/// The largest number of connections that run once per voice.
pub const VOICE_CONNECTIONS: usize = 16;

/// The number of macros of a track, which are the first parameters of its
/// channel.
pub const MACROS: usize = 4;

/// The number of parameters that the automation of a clip can move at once.
pub const LANES: usize = 8;

/// The largest number of voices of a track.
pub const VOICES: usize = 8;

/// The number of values that the step modulator holds.
pub const STEPS: usize = 16;

/// The number of insert effects of a track.
pub const INSERTS: usize = 3;

/// The largest number of parameters of an instrument.
pub const INSTRUMENT_PARAMETERS: usize = 128;

/// The largest number of parameters of an insert effect.
pub const INSERT_PARAMETERS: usize = 12;

/// The largest number of parameters of the note effects together.
pub const NOTE_EFFECT_PARAMETERS: usize = 36;

/// The largest number of parameters of the channel, macros included.
pub const CHANNEL_PARAMETERS: usize = 8;

/// The largest number of parameters of a modulator.
pub const SLOT_PARAMETERS: usize = 8;

/// The number of places for parameters in a track.
pub const PARAMETERS: usize = SLOTS * SLOT_PARAMETERS
    + INSTRUMENT_PARAMETERS
    + INSERTS * INSERT_PARAMETERS
    + NOTE_EFFECT_PARAMETERS
    + CHANNEL_PARAMETERS;

/// The number of frames between two evaluations of the modulation.
pub const TICK_FRAMES: u16 = 32;

/// The time between two evaluations of the modulation, in seconds, at the
/// [`SAMPLE_RATE`].
pub const TICK_SECONDS: f32 = TICK_FRAMES as f32 / SAMPLE_RATE;

pub(crate) const NOTE_VALUES: usize = 3;

/// The places for the sources of a connection, which are the slots, the macros,
/// the values of a note, and the number 1. A power of two makes the check of an
/// index a mask.
pub(crate) const SOURCES: usize = (SLOTS + MACROS + NOTE_VALUES + 1).next_power_of_two();

/// The places for what a note adds to a parameter, of which the last is always 0.
pub(crate) const OFFSETS: usize = (NOTE_VALUES + 1).next_power_of_two();

pub(crate) const TARGETS: usize = CONNECTIONS + NOTE_VALUES;

pub(crate) const VOICE_TARGETS: usize = VOICE_CONNECTIONS + NOTE_VALUES;
