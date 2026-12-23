use vave_mod::{
    CHANNEL_PARAMETERS, Descriptor, MACRO_PARAMETERS, ModuleDescriptor, ModuleKind, Norm,
};

use super::{level, pan};

/// The channel of a track: the macros, the level and the pan after the inserts, and how
/// much goes to the delay and to the reverb.
pub static CHANNEL: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(0), &PARAMETERS);

static PARAMETERS: [Descriptor; CHANNEL_PARAMETERS] = {
    let [first, second, third, fourth] = MACRO_PARAMETERS;
    [
        first,
        second,
        third,
        fourth,
        level(4, "Level", Norm::saturating(29_491)),
        pan(5, "Pan"),
        level(6, "Delay send", Norm::ZERO),
        level(7, "Reverb send", Norm::ZERO),
    ]
};
