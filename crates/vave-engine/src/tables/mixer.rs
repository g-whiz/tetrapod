use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};

use super::{choice, level};

/// The mixer, which all tracks share: the delay, the reverb, the level of the sum, and a
/// mute for each track.
///
/// It belongs to no track, so neither a modulator nor the automation of a clip moves its
/// parameters.
pub static MIXER: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(0), &PARAMETERS);

static PARAMETERS: [Descriptor; 11] = [
    choice(0, "Delay note", DELAY_NOTES, 8),
    Descriptor::new(
        1,
        "Delay time",
        Unit::Seconds,
        Curve::Exponential {
            min: 0.002,
            octaves: 8.965_784,
        },
        Norm::saturating(27_233),
    ),
    Descriptor::new(
        2,
        "Feedback",
        Unit::Percent,
        Curve::Linear {
            min: 0.0,
            max: 0.95,
        },
        Norm::saturating(13_797),
    ),
    level(3, "Delay level", Norm::ONE),
    Descriptor::new(
        4,
        "Decay",
        Unit::Seconds,
        Curve::Exponential {
            min: 0.2,
            octaves: 6.643_856,
        },
        Norm::HALF,
    ),
    level(5, "Reverb level", Norm::ONE),
    level(6, "Master level", Norm::ONE),
    choice(8, "Mute 1", OFF_ON, 0),
    choice(9, "Mute 2", OFF_ON, 0),
    choice(10, "Mute 3", OFF_ON, 0),
    choice(11, "Mute 4", OFF_ON, 0),
];

const OFF_ON: &[&str] = &["Off", "On"];

/// T marks a triplet and a full stop a dotted note.
const DELAY_NOTES: &[&str] = &[
    "Free", "1/32", "1/16T", "1/16", "1/8T", "1/16.", "1/8", "1/4T", "1/8.", "1/4", "1/2",
];
