use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, NoteValue, Unit};

use super::{
    CHOKE_GROUPS, CUTOFF, FLAT, ON_OFF, RESONANCE, SHARE, choice, level, pan, pitch, time,
};
use crate::SYNTHESIZER_VOICES;

/// The sampler, which plays chops of recordings.
pub static SAMPLER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(1), &SAMPLER_PARAMETERS);

/// The number of the level in [`SAMPLER`].
pub const SAMPLER_LEVEL: u8 = 0;
/// The number of the pitch in [`SAMPLER`].
pub const SAMPLER_PITCH: u8 = 1;
/// The number of the pan in [`SAMPLER`].
pub const SAMPLER_PAN: u8 = 2;

/// The number of the shift of the cycles in [`SAMPLER`].
pub const SAMPLER_CYCLE: u8 = 3;
/// The number of the shift of the free length in [`SAMPLER`].
pub const SAMPLER_LENGTH: u8 = 4;

static SAMPLER_PARAMETERS: [Descriptor; 5] = [
    level(SAMPLER_LEVEL, "Level", Norm::ONE).per_voice(),
    pitch(SAMPLER_PITCH, "Pitch").with_note_value(NoteValue::Engine),
    pan(SAMPLER_PAN, "Pan").per_voice(),
    octaves(SAMPLER_CYCLE, "Cycle"),
    octaves(SAMPLER_LENGTH, "Length"),
];

/// The values of a chop, each at the place of its number. They belong to the chop and not to
/// the patch, so no modulator and no lane moves them.
///
/// The pitch in semitones, the level in decibels, and the pan add to those of [`SAMPLER`], which
/// belong to all chops together. Its shifts in octaves multiply the cycle and the length.
pub static CHOP: [Descriptor; 11] = [
    choice(0, "Speed", &["Fixed", "Tempo", "Stretch", "Free"], 0),
    pitch(1, "Pitch"),
    level(2, "Level", Norm::ONE),
    pan(3, "Pan"),
    choice(4, "Mode", &["Shot", "Env"], 0),
    Descriptor::new(5, "Fade-out", Unit::Percent, SHARE, Norm::ZERO),
    time(6, "Attack", 0.1, Norm::saturating(3277)),
    time(7, "Release", 1.0, Norm::saturating(5734)),
    Descriptor::new(8, "Cycle", Unit::Seconds, CYCLE, Norm::saturating(23_211)),
    Descriptor::new(9, "Length", Unit::Percent, LENGTH, Norm::saturating(13_107)),
    choice(10, "Choke", CHOKE_GROUPS, 1),
];

/// The octaves between the ends of the ranges of a cycle and of a free length.
const OCTAVES: f32 = 5.0;
/// From 3 to 96 ms.
const CYCLE: Curve = Curve::Exponential {
    min: 0.003,
    octaves: OCTAVES,
};
/// From a quarter to 8 times the own length.
const LENGTH: Curve = Curve::Exponential {
    min: 0.25,
    octaves: OCTAVES,
};

/// Describes a shift that moves a value from any place of its range to any other one.
const fn octaves(number: u8, name: &'static str) -> Descriptor {
    let curve = Curve::Linear {
        min: -OCTAVES,
        max: OCTAVES,
    };
    Descriptor::new(number, name, Unit::None, curve, Norm::HALF).per_voice()
}

/// The virtual analogue synthesizer, which filters the sum of two oscillators.
pub static SYNTHESIZER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(3), &SYNTHESIZER_PARAMETERS);

/// The octaves by which the cutoff rises with each octave of the pitch.
const KEY_TRACK: Curve = Curve::Linear { min: 0.0, max: 2.5 };

static SYNTHESIZER_PARAMETERS: [Descriptor; 25] = [
    choice(0, "Osc 1 shape", SHAPES, 1),
    width(1, "Osc 1 width"),
    choice(2, "Osc 2 shape", SHAPES, 1),
    width(3, "Osc 2 width"),
    Descriptor::new(4, "Interval", Unit::Semitones, INTERVAL, Norm::HALF).per_voice(),
    Descriptor::new(5, "Mix", Unit::Percent, SHARE, Norm::HALF).per_voice(),
    pitch(6, "Pitch").per_voice(),
    choice(7, "Filter", FILTERS, 1),
    Descriptor::new(8, "Cutoff", Unit::Hertz, CUTOFF, Norm::saturating(21_845))
        .with_note_value(NoteValue::Engine),
    Descriptor::new(9, "Resonance", Unit::None, RESONANCE, FLAT).per_voice(),
    time(10, "Attack", 10.0, Norm::saturating(733)),
    time(11, "Decay", 10.0, Norm::saturating(6554)),
    Descriptor::new(
        12,
        "Sustain",
        Unit::Percent,
        SHARE,
        Norm::saturating(22_938),
    ),
    time(13, "Release", 10.0, Norm::saturating(4634)),
    choice(14, "Mode", &["Mono", "Poly"], 1),
    choice(15, "Retrigger", ON_OFF, 0),
    time(16, "Glide time", 5.0, Norm::ZERO),
    choice(17, "Glide curve", &["Even", "Settling"], 0),
    choice(18, "Glide when", &["Always", "Connected"], 0),
    level(19, "Level", Norm::saturating(26_214)).per_voice(),
    pan(20, "Pan").per_voice(),
    choice(21, "Unison", UNISON_COUNTS, 0),
    Descriptor::new(
        22,
        "Detune",
        Unit::Semitones,
        DETUNE,
        Norm::saturating(13_107),
    ),
    Descriptor::new(23, "Spread", Unit::Percent, SHARE, Norm::HALF),
    Descriptor::new(24, "Key track", Unit::Percent, KEY_TRACK, Norm::ZERO)
        .per_voice()
        .added_later(),
];

const DETUNE: Curve = Curve::Square { max: 1.0 };
const SHAPES: &[&str] = &["Sine", "Saw", "Pulse", "Noise"];
const FILTERS: &[&str] = &[
    "Low 6", "Low 12", "Low 24", "Band", "High 6", "High 12", "High 24",
];
/// The number of voices that play one note.
const UNISON_COUNTS: &[&str] = &["1", "2", "3", "4"];
const INTERVAL: Curve = Curve::Linear {
    min: -24.0,
    max: 24.0,
};

const _: () = assert!(
    UNISON_COUNTS.len() <= SYNTHESIZER_VOICES,
    "a synthesizer has enough voices for one note"
);

/// Describes the width of an oscillator, whose default makes the saw rise through the whole
/// cycle.
const fn width(number: u8, name: &'static str) -> Descriptor {
    Descriptor::new(number, name, Unit::Percent, SHARE, Norm::ONE).per_voice()
}
