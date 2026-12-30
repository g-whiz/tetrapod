use crate::{
    Access, Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, STEPS, Unit,
    cycles::Ratio,
    modulator::{Polarity, Restart, Shape},
};

/// The numbers of the parameters, which are also their places in the tables.
pub(super) mod lfo {
    pub(in crate::modulator) const SHAPE: u8 = 0;
    pub(in crate::modulator) const RATE: u8 = 1;
    pub(in crate::modulator) const DIVISION: u8 = 2;
    pub(in crate::modulator) const PHASE: u8 = 3;
    pub(in crate::modulator) const SKEW: u8 = 4;
    pub(in crate::modulator) const RESTART: u8 = 5;
    pub(in crate::modulator) const POLARITY: u8 = 6;
}

pub(super) mod envelope {
    pub(in crate::modulator) const ATTACK: u8 = 0;
    pub(in crate::modulator) const HOLD: u8 = 1;
    pub(in crate::modulator) const DECAY: u8 = 2;
    pub(in crate::modulator) const SUSTAIN: u8 = 3;
    pub(in crate::modulator) const RELEASE: u8 = 4;
    pub(in crate::modulator) const BEND: u8 = 5;
}

pub(super) mod steps {
    pub(in crate::modulator) const LENGTH: u8 = 0;
    pub(in crate::modulator) const RATE: u8 = 1;
    pub(in crate::modulator) const DIVISION: u8 = 2;
    pub(in crate::modulator) const SLEW: u8 = 3;
    pub(in crate::modulator) const RESTART: u8 = 4;
}

pub(super) mod random {
    pub(in crate::modulator) const RATE: u8 = 0;
    pub(in crate::modulator) const DIVISION: u8 = 1;
    pub(in crate::modulator) const SMOOTHNESS: u8 = 2;
    pub(in crate::modulator) const RANGE: u8 = 3;
    pub(in crate::modulator) const STEP: u8 = 4;
    pub(in crate::modulator) const RESTART: u8 = 5;
    pub(in crate::modulator) const POLARITY: u8 = 6;
    pub(in crate::modulator) const REPEAT: u8 = 7;
}

/// The name of each entry of a list, and what it selects.
pub(super) type Choices<T, const COUNT: usize> = [(&'static str, T); COUNT];

pub(super) const SHAPES: Choices<Shape, 4> = [
    ("Sine", Shape::Sine),
    ("Triangle", Shape::Triangle),
    ("Saw", Shape::Saw),
    ("Square", Shape::Square),
];

/// The cycles in a quarter note, or none for a free rate.
pub(super) const DIVISIONS: Choices<Option<Ratio>, 13> = [
    ("Free", None),
    ("1/32", Some(ratio(8, 0))),
    ("1/16T", Some(ratio(6, 0))),
    ("1/16", Some(ratio(4, 0))),
    ("1/8T", Some(ratio(3, 0))),
    ("1/8", Some(ratio(2, 0))),
    ("1/4T", Some(ratio(3, 1))),
    ("1/4", Some(ratio(1, 0))),
    ("1/2T", Some(ratio(3, 2))),
    ("1/2", Some(ratio(1, 1))),
    ("1/1", Some(ratio(1, 2))),
    ("2/1", Some(ratio(1, 3))),
    ("4/1", Some(ratio(1, 4))),
];

pub(super) const RESTARTS: Choices<Restart, 3> = [
    ("Note", Restart::Note),
    ("Clip", Restart::Clip),
    ("Never", Restart::Never),
];

pub(super) const POLARITIES: Choices<Polarity, 2> = [
    ("Bipolar", Polarity::Bipolar),
    ("Unipolar", Polarity::Unipolar),
];

const SHAPE_NAMES: &[&str] = &names(&SHAPES);
const DIVISION_NAMES: &[&str] = &names(&DIVISIONS);
const RESTART_NAMES: &[&str] = &names(&RESTARTS);
const POLARITY_NAMES: &[&str] = &names(&POLARITIES);

/// The number of steps after which a pattern repeats, which each entry gives by
/// its place.
const REPEATS: &[&str] = &[
    "Off", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];

/// The same numbers without `Off`.
const LENGTHS: &[&str] = match REPEATS {
    [_, lengths @ ..] => lengths,
    [] => &[],
};

const _: () = assert!(
    LENGTHS.len() == STEPS,
    "the names of the lengths do not match the number of steps"
);

const fn ratio(factor: u32, shift: u32) -> Ratio {
    Ratio { factor, shift }
}

const fn names<T, const COUNT: usize>(choices: &Choices<T, COUNT>) -> [&'static str; COUNT] {
    let mut names = [""; COUNT];
    let mut index = 0;
    while index < COUNT {
        names[index] = choices[index].0;
        index += 1;
    }
    names
}

const SHARE: Curve = Curve::Linear { min: 0.0, max: 1.0 };

const TEN_SECONDS: Curve = Curve::Square { max: 10.0 };

/// Describes a parameter that selects an entry of a list, and `default` is the number of one.
///
/// A project stores this number, so the default has the value that a stored number leads to.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a list has far fewer than 256 names"
)]
const fn choice(
    number: u8,
    name: &'static str,
    names: &'static [&'static str],
    default: usize,
) -> Descriptor {
    let default = Norm::for_choice(default as u8, names.len() as u8);
    Descriptor::new(number, name, Unit::None, Curve::Choices(names), default)
        .with_access(Access::AutomatedOnly)
}

const fn restart(number: u8) -> Descriptor {
    choice(number, "Restart", RESTART_NAMES, 0).with_access(Access::Fixed)
}

const fn polarity(number: u8) -> Descriptor {
    choice(number, "Polarity", POLARITY_NAMES, 0)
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
    choice(number, "Division", DIVISION_NAMES, 0)
}

const fn share(number: u8, name: &'static str, default: Norm) -> Descriptor {
    Descriptor::new(number, name, Unit::Percent, SHARE, default)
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

/// Declares a modulator, in whose table each parameter lies at the place of its
/// number.
const fn modulator(kind: u8, parameters: &'static [Descriptor]) -> ModuleDescriptor {
    let mut place = 0;
    while place < parameters.len() {
        assert!(
            parameters[place].number() as usize == place,
            "a modulator parameter does not lie at the place of its number"
        );
        place += 1;
    }
    ModuleDescriptor::declare(ModuleKind::new(kind), parameters)
}

pub(super) const LFO: ModuleDescriptor = modulator(
    0,
    &[
        choice(lfo::SHAPE, "Shape", SHAPE_NAMES, 0),
        rate(lfo::RATE),
        division(lfo::DIVISION),
        share(lfo::PHASE, "Phase", Norm::ZERO),
        Descriptor::new(
            lfo::SKEW,
            "Skew",
            Unit::Percent,
            Curve::Linear {
                min: 0.01,
                max: 0.99,
            },
            Norm::HALF,
        ),
        restart(lfo::RESTART),
        polarity(lfo::POLARITY),
    ],
);

pub(super) const ENVELOPE: ModuleDescriptor = modulator(
    1,
    &[
        time(envelope::ATTACK, "Attack", 1024),
        time(envelope::HOLD, "Hold", 0),
        time(envelope::DECAY, "Decay", 6554),
        Descriptor::new(
            envelope::SUSTAIN,
            "Sustain",
            Unit::Percent,
            SHARE,
            Norm::HALF,
        ),
        time(envelope::RELEASE, "Release", 6554),
        Descriptor::new(
            envelope::BEND,
            "Bend",
            Unit::None,
            Curve::Exponential {
                min: 0.0625,
                octaves: 8.0,
            },
            Norm::HALF,
        ),
    ],
);

pub(super) const STEP_SEQUENCE: ModuleDescriptor = modulator(
    2,
    &[
        choice(steps::LENGTH, "Length", LENGTHS, STEPS - 1),
        rate(steps::RATE),
        division(steps::DIVISION),
        share(steps::SLEW, "Slew", Norm::ZERO),
        restart(steps::RESTART),
    ],
);

pub(super) const RANDOM: ModuleDescriptor = modulator(
    3,
    &[
        rate(random::RATE),
        division(random::DIVISION),
        share(random::SMOOTHNESS, "Smoothness", Norm::ZERO),
        share(random::RANGE, "Range", Norm::ONE),
        Descriptor::new(
            random::STEP,
            "Step",
            Unit::Percent,
            Curve::Linear {
                min: 0.01,
                max: 1.0,
            },
            Norm::ONE,
        ),
        restart(random::RESTART),
        polarity(random::POLARITY),
        choice(random::REPEAT, "Repeat", REPEATS, 0),
    ],
);
