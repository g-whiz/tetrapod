use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};

use super::{CUTOFF, FILTER_TYPES, FLAT, ON_OFF, RESONANCE, choice, level};

/// The filter as an insert effect.
pub static FILTER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(1), &FILTER_PARAMETERS);

static FILTER_PARAMETERS: [Descriptor; 4] = [
    choice(0, "On", ON_OFF, 0),
    choice(1, "Type", FILTER_TYPES, 0),
    Descriptor::new(2, "Cutoff", Unit::Hertz, CUTOFF, Norm::ONE),
    Descriptor::new(3, "Resonance", Unit::None, RESONANCE, FLAT),
];

/// The distortion as an insert effect.
pub static DISTORTION: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(2), &DISTORTION_PARAMETERS);

static DISTORTION_PARAMETERS: [Descriptor; 3] = [
    choice(0, "On", ON_OFF, 0),
    Descriptor::new(1, "Drive", Unit::None, DRIVE, Norm::ZERO),
    level(2, "Level", Norm::ONE),
];

/// Decibels, and not the factor that a curve for a level gives.
const DRIVE: Curve = Curve::Linear {
    min: 0.0,
    max: 36.0,
};
