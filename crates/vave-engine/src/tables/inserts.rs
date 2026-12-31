use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};

use super::{CUTOFF, FLAT, ON_OFF, RESONANCE, SHARE, choice, level, time};

/// The numbers of the `Mix` of the effects behind which the slot adds the unchanged signal.
pub(crate) mod mix {
    pub(crate) const FILTER: u8 = 5;
    pub(crate) const EQ: u8 = 11;
    pub(crate) const COMPRESSOR: u8 = 7;
    pub(crate) const GATE: u8 = 6;
}

/// The number of the slope of [`FILTER`], and its entry for 24 dB per octave.
pub(crate) const SLOPE: u8 = 4;
pub(crate) const STEEP: u8 = 2;

/// The type, the bias, the tone, and the mix of [`DISTORTION`]. With the first type and the
/// defaults of the others, it only bends the signal.
pub(crate) const DISTORTION_OPTIONS: [u8; 4] = [1, 3, 4, 5];

/// The types of the four bands of [`EQ`].
pub(crate) const EQ_TYPES: [u8; 4] = [12, 13, 14, 15];

/// The filter as an insert effect.
pub static FILTER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(1), &FILTER_PARAMETERS);

static FILTER_PARAMETERS: [Descriptor; 6] = [
    choice(0, "On", ON_OFF, 0),
    choice(1, "Type", &["Low", "Band", "High"], 0),
    Descriptor::new(2, "Cutoff", Unit::Hertz, CUTOFF, Norm::ONE),
    Descriptor::new(3, "Resonance", Unit::None, RESONANCE, FLAT),
    choice(SLOPE, "Slope", &["6 dB", "12 dB", "24 dB"], 1),
    wet(mix::FILTER),
];

/// The distortion as an insert effect.
pub static DISTORTION: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(2), &DISTORTION_PARAMETERS);

static DISTORTION_PARAMETERS: [Descriptor; 7] = [
    choice(0, "On", ON_OFF, 0),
    choice(1, "Type", DISTORTION_TYPES, 0),
    decibels(2, "Drive", 0.0, 36.0, Norm::ZERO),
    Descriptor::new(3, "Bias", Unit::Percent, BIAS, Norm::HALF),
    decibels(4, "Tone", -12.0, 12.0, Norm::HALF),
    wet(5),
    level(6, "Level", Norm::ONE),
];

const DISTORTION_TYPES: &[&str] = &[
    "Soft",
    "Tube",
    "Hard",
    "Fold",
    "Sine fold",
    "Rectify",
    "Bits",
    "Rate",
];

const BIAS: Curve = Curve::Linear {
    min: -1.0,
    max: 1.0,
};

/// The equalizer as an insert effect: a low shelf or cut, two bells or notches, and a high
/// shelf or cut.
pub static EQ: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(3), &EQ_PARAMETERS);

static EQ_PARAMETERS: [Descriptor; 16] = [
    choice(0, "On", ON_OFF, 0),
    band_frequency(1, "Low freq", Norm::saturating(5_011)),
    band_gain(2, "Low gain"),
    band_frequency(3, "Mid 1 freq", Norm::saturating(13_813)),
    band_gain(4, "Mid 1 gain"),
    quality(5, "Mid 1 Q"),
    band_frequency(6, "Mid 2 freq", Norm::saturating(22_616)),
    band_gain(7, "Mid 2 gain"),
    quality(8, "Mid 2 Q"),
    band_frequency(9, "High freq", Norm::saturating(28_977)),
    band_gain(10, "High gain"),
    wet(mix::EQ),
    choice(12, "Low type", LOW_TYPES, 0).added_later(),
    choice(13, "Mid 1 type", MIDDLE_TYPES, 0).added_later(),
    choice(14, "Mid 2 type", MIDDLE_TYPES, 0).added_later(),
    choice(15, "High type", HIGH_TYPES, 0).added_later(),
];

const LOW_TYPES: &[&str] = &["Shelf", "High 6 dB", "High 12 dB", "High 24 dB"];
const MIDDLE_TYPES: &[&str] = &["Bell 6 dB", "Bell 12 dB", "Notch 6 dB", "Notch 12 dB"];
const HIGH_TYPES: &[&str] = &["Shelf", "Low 6 dB", "Low 12 dB", "Low 24 dB"];

const fn band_frequency(number: u8, name: &'static str, default: Norm) -> Descriptor {
    let curve = Curve::Exponential {
        min: 40.0,
        octaves: 8.643_856,
    };
    Descriptor::new(number, name, Unit::Hertz, curve, default)
}

const fn band_gain(number: u8, name: &'static str) -> Descriptor {
    decibels(number, name, -18.0, 18.0, Norm::HALF)
}

const fn quality(number: u8, name: &'static str) -> Descriptor {
    let curve = Curve::Exponential {
        min: 0.25,
        octaves: 4.0,
    };
    Descriptor::new(number, name, Unit::None, curve, Norm::HALF)
}

/// The compressor as an insert effect.
///
/// Number 8 is kept for the track whose level it follows.
pub static COMPRESSOR: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(4), &COMPRESSOR_PARAMETERS);

static COMPRESSOR_PARAMETERS: [Descriptor; 8] = [
    choice(0, "On", ON_OFF, 0),
    decibels(1, "Threshold", -60.0, 0.0, Norm::ONE),
    Descriptor::new(2, "Ratio", Unit::None, RATIO, Norm::saturating(15_164)),
    decibels(3, "Knee", 0.0, 24.0, Norm::saturating(8_192)),
    attack(4, Norm::saturating(14_241)),
    release(5, Norm::saturating(14_241)),
    decibels(6, "Makeup", 0.0, 24.0, Norm::ZERO),
    wet(mix::COMPRESSOR),
];

const RATIO: Curve = Curve::Exponential {
    min: 1.0,
    octaves: 4.321_928,
};

/// The gate as an insert effect.
///
/// Number 7 is kept for the track whose level it follows.
pub static GATE: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(5), &GATE_PARAMETERS);

static GATE_PARAMETERS: [Descriptor; 7] = [
    choice(0, "On", ON_OFF, 0),
    decibels(1, "Threshold", -80.0, 0.0, Norm::ZERO),
    level(2, "Floor", Norm::ZERO),
    attack(3, Norm::ZERO),
    time(4, "Hold", 0.5, Norm::saturating(10_362)),
    release(5, Norm::saturating(14_241)),
    wet(mix::GATE),
];

/// The ring modulator as an insert effect.
pub static RING_MODULATOR: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(6), &RING_MODULATOR_PARAMETERS);

static RING_MODULATOR_PARAMETERS: [Descriptor; 3] = [
    choice(0, "On", ON_OFF, 0),
    Descriptor::new(
        1,
        "Frequency",
        Unit::Hertz,
        CARRIER,
        Norm::saturating(17_873),
    ),
    Descriptor::new(2, "Mix", Unit::Percent, SHARE, Norm::ZERO),
];

const CARRIER: Curve = Curve::Exponential {
    min: 4.0,
    octaves: 11.0,
};

/// Describes the share of the changed sound in the output, which starts with all of it.
const fn wet(number: u8) -> Descriptor {
    Descriptor::new(number, "Mix", Unit::Percent, SHARE, Norm::ONE)
}

/// Describes a value in decibels, and not the factor that a curve for a level gives.
const fn decibels(number: u8, name: &'static str, min: f32, max: f32, default: Norm) -> Descriptor {
    Descriptor::new(
        number,
        name,
        Unit::None,
        Curve::Linear { min, max },
        default,
    )
}

/// Describes a time constant from 1 to 200 ms.
const fn attack(number: u8, default: Norm) -> Descriptor {
    constant(number, "Attack", 0.001, default)
}

/// Describes a time constant from 10 to 2,000 ms.
const fn release(number: u8, default: Norm) -> Descriptor {
    constant(number, "Release", 0.01, default)
}

/// Describes a time constant from `min` seconds to 200 times as many.
const fn constant(number: u8, name: &'static str, min: f32, default: Norm) -> Descriptor {
    let curve = Curve::Exponential {
        min,
        octaves: 7.643_856,
    };
    Descriptor::new(number, name, Unit::Seconds, curve, default)
}
