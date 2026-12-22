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

/// The time between two evaluations of the modulation, in seconds.
///
/// The audio clock of the device divides 24 MHz by 544, which gives about
/// 44,118 frames per second.
pub const TICK_SECONDS: f32 = TICK_FRAMES as f32 * 544.0 / 24_000_000.0;

pub(crate) const NOTE_VALUES: usize = 3;

pub(crate) const TARGETS: usize = CONNECTIONS + LANES + NOTE_VALUES;

pub(crate) const VOICE_TARGETS: usize = VOICE_CONNECTIONS + NOTE_VALUES;
