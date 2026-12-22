use crate::{
    Access, Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit,
    descriptor::DescriptorError,
};

const SHAPES: &[&str] = &["Sine", "Triangle", "Saw", "Square"];

/// `Free`, followed by the names of the entries of `DIVISIONS` in the clock.
const DIVISION_NAMES: &[&str] = &[
    "Free", "1/32", "1/16T", "1/16", "1/8T", "1/8", "1/4T", "1/4", "1/2T", "1/2", "1/1", "2/1",
    "4/1",
];

const RESTARTS: &[&str] = &["Note", "Clip", "Never"];

const LENGTHS: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];

const REPEATS: &[&str] = &[
    "Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];

const SHARE: Curve = Curve::Linear { min: 0.0, max: 1.0 };

const TEN_SECONDS: Curve = Curve::Square { max: 10.0 };

const fn choice(
    number: u8,
    name: &'static str,
    names: &'static [&'static str],
    default: Norm,
) -> Descriptor {
    Descriptor::new(number, name, Unit::None, Curve::Choices(names), default)
        .with_access(Access::AutomatedOnly)
}

const fn restart(number: u8) -> Descriptor {
    choice(number, "Restart", RESTARTS, Norm::ZERO).with_access(Access::Fixed)
}

/// From 0.01 to 40 Hz, with 1 Hz as the default.
const fn rate(number: u8) -> Descriptor {
    let curve = Curve::Exponential {
        min: 0.01,
        octaves: 11.965_784,
    };
    Descriptor::new(number, "Rate", Unit::Hertz, curve, Norm::saturating(18_194))
}

const fn division(number: u8) -> Descriptor {
    choice(number, "Division", DIVISION_NAMES, Norm::ZERO)
}

const fn slew(number: u8) -> Descriptor {
    Descriptor::new(number, "Slew", Unit::Percent, SHARE, Norm::ZERO)
}

const fn time(number: u8, name: &'static str, default: u16) -> Descriptor {
    Descriptor::new(
        number,
        name,
        Unit::Seconds,
        TEN_SECONDS,
        Norm::saturating(default),
    )
}

#[expect(
    clippy::panic,
    reason = "only constants call this function, so a fault stops the compiler"
)]
const fn checked(table: Result<ModuleDescriptor, DescriptorError>) -> ModuleDescriptor {
    match table {
        Ok(table) => table,
        Err(_) => panic!("a table of modulator parameters is invalid"),
    }
}

pub(super) const LFO: ModuleDescriptor = checked(ModuleDescriptor::new(
    ModuleKind::new(0),
    &[
        choice(0, "Shape", SHAPES, Norm::ZERO),
        rate(1),
        division(2),
        Descriptor::new(3, "Phase", Unit::Percent, SHARE, Norm::ZERO),
        Descriptor::new(
            4,
            "Skew",
            Unit::Percent,
            Curve::Linear {
                min: 0.01,
                max: 0.99,
            },
            Norm::HALF,
        ),
        time(5, "Fade-in", 0),
        restart(6),
    ],
));

pub(super) const ENVELOPE: ModuleDescriptor = checked(ModuleDescriptor::new(
    ModuleKind::new(1),
    &[
        time(0, "Attack", 1024),
        time(1, "Hold", 0),
        time(2, "Decay", 6554),
        Descriptor::new(3, "Sustain", Unit::Percent, SHARE, Norm::HALF),
        time(4, "Release", 6554),
        Descriptor::new(
            5,
            "Bend",
            Unit::None,
            Curve::Exponential {
                min: 0.0625,
                octaves: 8.0,
            },
            Norm::HALF,
        ),
    ],
));

pub(super) const STEP_SEQUENCE: ModuleDescriptor = checked(ModuleDescriptor::new(
    ModuleKind::new(2),
    &[
        choice(0, "Length", LENGTHS, Norm::ONE),
        rate(1),
        division(2),
        slew(3),
        restart(4),
    ],
));

pub(super) const RANDOM: ModuleDescriptor = checked(ModuleDescriptor::new(
    ModuleKind::new(3),
    &[
        rate(0),
        division(1),
        slew(2),
        choice(3, "Repeat", REPEATS, Norm::ZERO),
        restart(4),
    ],
));
