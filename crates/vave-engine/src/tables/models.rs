use vave_dsp::drums::{clap, kick, metal, snare};
use vave_mod::{Curve, Descriptor, Norm, Unit};

use super::{PITCH, SHARE, level, time};

/// The number of the first model in the list of `Sample`.
const FIRST: u8 = 66;

pub(crate) const HOLD: Curve = Curve::Square { max: 0.25 };
pub(crate) const SWELL_TIME: Curve = Curve::Square { max: 1.0 };
pub(crate) const SPACING: Curve = Curve::Exponential {
    min: 0.002,
    octaves: 4.643_856,
};

/// The time that `Decay` and `Smp decay` of a hit cover in seconds, and the one that they
/// cover for a [`Model::Metal`].
pub(super) const LONGEST_DECAY: f32 = 4.0;
const LONGEST_METAL_DECAY: f32 = 8.0;

/// The longest decay of a burst of a [`Model::Clap`], in seconds.
const LONGEST_BURST_DECAY: f32 = 0.5;

/// The factor from a decay of a hit to that of a [`Model::Metal`] with the same stored value.
pub(crate) const METAL_DECAY: f32 = LONGEST_METAL_DECAY / LONGEST_DECAY;

/// The factor from a decay of a hit to that of a burst of a [`Model::Clap`] with the same
/// stored value.
pub(crate) const BURST_DECAY: f32 = LONGEST_BURST_DECAY / LONGEST_DECAY;

/// The type of a drum hit.
#[expect(
    clippy::exhaustive_enums,
    reason = "a screen has to name and draw every type"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitType {
    /// A bass drum.
    Kick,
    /// A snare.
    Snare,
    /// A clap.
    Clap,
    /// A closed hi-hat.
    ClosedHat,
    /// An open hi-hat.
    OpenHat,
    /// A cymbal.
    Cymbal,
    /// A tom.
    Tom,
    /// A rim shot.
    Rim,
    /// Claves.
    Claves,
    /// A cowbell.
    Cowbell,
}

impl HitType {
    /// Every type, in the order in which a control goes through them.
    pub const ALL: [Self; 10] = [
        Self::Kick,
        Self::Snare,
        Self::Clap,
        Self::ClosedHat,
        Self::OpenHat,
        Self::Cymbal,
        Self::Tom,
        Self::Rim,
        Self::Claves,
        Self::Cowbell,
    ];
}

/// What makes the sound of a drum hit.
#[expect(
    clippy::exhaustive_enums,
    reason = "a screen has to name and draw every engine"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitEngine {
    /// A model of the TR-808.
    Tr808,
    /// A model of the TR-909.
    Tr909,
    /// A tone with frequency modulation, and noise.
    Fm,
    /// Noise alone, until somebody turns the tone up.
    Noise,
}

impl HitEngine {
    /// Every engine, in the order in which a control goes through them.
    pub const ALL: [Self; 4] = [Self::Tr808, Self::Tr909, Self::Fm, Self::Noise];
}

/// The drum model that an entry of `Sample` names.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Model {
    Kick(kick::Kind),
    Snare(snare::Kind),
    Metal(metal::Kind),
    Clap(clap::Kind),
    /// No model of a machine, but a tone and noise.
    Parts,
}

/// The type and the engine of an entry, its model, and its default values in the order of
/// [`PLACES`].
type Entry = ((HitType, HitEngine), Model, [u16; 11]);

/// The models in the order of the list.
#[rustfmt::skip]
static MODELS: [Entry; 29] = [
    ((HitType::Kick, HitEngine::Tr808), Model::Kick(kick::Kind::Kick808), [31_559, 20_844, 32_331, 5458, 22_460, 4171, 4666, 27_886, 19_932, 1810, 4227]),
    ((HitType::Kick, HitEngine::Tr909), Model::Kick(kick::Kind::Kick909), [30_875, 17_459, 32_003, 5747, 19_456, 14_800, 15_564, 23_888, 13_727, 7508, 15_729]),
    ((HitType::Tom, HitEngine::Tr808), Model::Kick(kick::Kind::Tom808), [30_085, 10_035, 31_090, 8832, 21_572, 2176, 7810, 0, 12_531, 1311, 14_320]),
    ((HitType::Tom, HitEngine::Tr909), Model::Snare(snare::Kind::Tom909), [23_737, 17_654, 32_768, 7569, 2499, 22_750, 21_349, 2533, 11_136, 5532, 21_725]),
    ((HitType::Snare, HitEngine::Tr808), Model::Snare(snare::Kind::Snare808), [28_141, 16_384, 30_538, 12_722, 5482, 2317, 18_643, 20_742, 7254, 7526, 15_139]),
    ((HitType::Snare, HitEngine::Tr909), Model::Snare(snare::Kind::Snare909), [28_350, 17_270, 31_130, 12_434, 9148, 7239, 16_782, 6128, 7345, 20_200, 20_972]),
    ((HitType::Rim, HitEngine::Tr808), Model::Snare(snare::Kind::Rim808), [30_840, 16_384, 29_022, 18_743, 6, 4013, 22_673, 24_904, 2506, 2111, 32_768]),
    ((HitType::Rim, HitEngine::Tr909), Model::Snare(snare::Kind::Rim909), [29_176, 16_384, 30_485, 14_274, 4526, 4970, 18_396, 17_662, 3747, 2425, 32_768]),
    ((HitType::Claves, HitEngine::Tr808), Model::Snare(snare::Kind::Claves808), [12_685, 16_384, 32_530, 27_779, 1208, 32_768, 17_643, 7504, 4010, 1253, 19_268]),
    ((HitType::ClosedHat, HitEngine::Tr808), Model::Metal(metal::Kind::ClosedHat), [0, 16_384, 32_768, 16_384, 0, 16_384, 10_650, 0, 4096, 0, 16_384]),
    ((HitType::OpenHat, HitEngine::Tr808), Model::Metal(metal::Kind::OpenHat), [0, 16_384, 32_768, 16_384, 0, 16_384, 4194, 0, 22_012, 0, 16_384]),
    ((HitType::Cymbal, HitEngine::Tr808), Model::Metal(metal::Kind::Cymbal), [31_076, 16_384, 32_768, 16_384, 26_214, 16_384, 5102, 10_928, 19_507, 27_988, 18_274]),
    ((HitType::Cowbell, HitEngine::Tr808), Model::Metal(metal::Kind::Cowbell), [31_076, 16_384, 32_768, 16_384, 0, 16_384, 42, 0, 2901, 9939, 16_384]),
    ((HitType::Clap, HitEngine::Tr808), Model::Clap(clap::Kind::Clap808), [26_304, 16_384, 32_768, 16_384, 17_538, 0, 0, 0, 6504, 16_789, 0]),
    ((HitType::Clap, HitEngine::Tr909), Model::Clap(clap::Kind::Clap909), [32_162, 16_384, 32_768, 16_384, 16_485, 0, 0, 0, 6354, 12_293, 0]),
    ((HitType::Kick, HitEngine::Fm), Model::Parts, [18_557, 21_504, 32_768, 5173, 20_480, 9830, 14_043, 2294, 17_948, 2317, 1638]),
    ((HitType::Snare, HitEngine::Fm), Model::Parts, [29_932, 19_456, 30_345, 13_146, 6827, 5676, 16_782, 4588, 6554, 7685, 0]),
    ((HitType::ClosedHat, HitEngine::Fm), Model::Parts, [23_769, 28_672, 32_268, 31_737, 0, 0, 16_691, 22_938, 5181, 4634, 16_384]),
    ((HitType::OpenHat, HitEngine::Fm), Model::Parts, [23_769, 28_672, 31_076, 31_737, 0, 0, 16_691, 22_938, 12_691, 11_585, 16_384]),
    ((HitType::Cymbal, HitEngine::Fm), Model::Parts, [23_769, 25_600, 31_709, 29_409, 0, 0, 17_667, 27_853, 23_170, 19_386, 22_938]),
    ((HitType::Tom, HitEngine::Fm), Model::Parts, [0, 16_384, 32_768, 9799, 6144, 10_362, 14_043, 1966, 12_691, 0, 0]),
    ((HitType::Rim, HitEngine::Fm), Model::Parts, [25_133, 22_528, 32_768, 21_945, 4096, 3277, 17_706, 6554, 3664, 2007, 0]),
    ((HitType::Claves, HitEngine::Fm), Model::Parts, [0, 16_384, 32_768, 28_412, 0, 0, 14_043, 983, 4335, 0, 0]),
    ((HitType::Cowbell, HitEngine::Fm), Model::Parts, [0, 16_384, 32_268, 19_530, 0, 0, 16_691, 5571, 11_351, 0, 4915]),
    ((HitType::Snare, HitEngine::Noise), Model::Parts, [32_768, 16_384, 0, 13_146, 0, 0, 14_043, 0, 0, 7327, 0]),
    ((HitType::Clap, HitEngine::Noise), Model::Parts, [32_768, 11_776, 0, 13_146, 0, 0, 14_043, 0, 0, 9693, 0]),
    ((HitType::ClosedHat, HitEngine::Noise), Model::Parts, [32_768, 25_600, 0, 13_146, 0, 0, 14_043, 0, 0, 5181, 0]),
    ((HitType::OpenHat, HitEngine::Noise), Model::Parts, [32_768, 26_624, 0, 13_146, 0, 0, 14_043, 0, 0, 12_691, 0]),
    ((HitType::Cymbal, HitEngine::Noise), Model::Parts, [32_768, 24_064, 0, 13_146, 0, 0, 14_043, 0, 0, 23_170, 0]),
];

/// The numbers of a hit whose meaning depends on the model.
const PLACES: [u8; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 13];

impl Model {
    /// Returns the model of an entry of `Sample`, or `None` if it names none.
    pub(crate) fn of(entry: u8) -> Option<Self> {
        Self::with_defaults(entry).map(|(_, model, _)| *model)
    }

    fn with_defaults(entry: u8) -> Option<&'static Entry> {
        MODELS.get(usize::from(entry.checked_sub(FIRST)?))
    }

    /// Describes what the model reads from a number of its hit.
    fn descriptor(self, number: u8, default: Norm) -> Option<Descriptor> {
        let level = |name| level(number, name, default);
        let shift = |name| Descriptor::new(number, name, Unit::Semitones, PITCH, default);
        let share = |name| Descriptor::new(number, name, Unit::Percent, SHARE, default);
        let time = |name, longest| time(number, name, longest, default);
        let decay = |name| time(name, LONGEST_DECAY);
        let descriptor = match (self, number) {
            (Self::Parts, 7) => super::kit::ratio(number, "FM ratio", default),
            (Self::Parts, 8) => super::kit::index(number, "FM index", default),
            (Self::Parts, 13) => Descriptor::new(number, "Feedback", Unit::None, SHARE, default),
            (Self::Kick(_), 1) => level("Clk level"),
            (Self::Kick(_), 2) => shift("Clk tone"),
            (Self::Kick(_), 7) => Descriptor::new(number, "Hold", Unit::Seconds, HOLD, default),
            (Self::Kick(_), 8) => share("Clk noise"),
            (Self::Kick(_), 12) => decay("Clk decay"),
            (Self::Snare(_) | Self::Parts, 1) => level("Nse level"),
            (Self::Snare(_) | Self::Parts, 2) => shift("Nse tone"),
            (Self::Snare(_), 7) => super::kit::ratio(number, "Ratio", default),
            (Self::Snare(_), 8) => share("Balance"),
            (Self::Snare(_) | Self::Parts, 12) => decay("Nse decay"),
            (Self::Kick(_) | Self::Snare(_) | Self::Parts, 3) => level("Tone level"),
            (Self::Kick(_) | Self::Snare(_) | Self::Parts, 4) => {
                super::kit::tone_frequency(number, "Tone freq", default)
            }
            (Self::Kick(_) | Self::Snare(_) | Self::Parts, 5) => {
                super::kit::sweep(number, "Sweep", default)
            }
            (Self::Kick(_) | Self::Snare(_) | Self::Parts, 6) => time("Sweep time", 1.0),
            (Self::Kick(_) | Self::Snare(_) | Self::Parts, 9) => decay("Decay"),
            (Self::Kick(_) | Self::Snare(_), 13) => share("Drive"),
            (Self::Metal(_) | Self::Clap(_), 1) => level("Tail level"),
            (Self::Metal(_) | Self::Clap(_), 2) => shift("Tone"),
            (Self::Metal(_) | Self::Clap(_), 4) => shift("Low cut"),
            (Self::Metal(_), 3) => level("Main level"),
            (Self::Metal(_), 5) => share("Swell"),
            (Self::Metal(_), 6) => time("Atk decay", 1.0),
            (Self::Metal(_), 7) => share("Bite"),
            (Self::Metal(_), 8) => share("Attack"),
            (Self::Metal(_), 9) => time("Decay", LONGEST_METAL_DECAY),
            (Self::Metal(_), 12) => time("Tail decay", LONGEST_METAL_DECAY),
            (Self::Metal(_), 13) => {
                Descriptor::new(number, "Swell time", Unit::Seconds, SWELL_TIME, default)
            }
            (Self::Clap(_), 3) => level("Bst level"),
            (Self::Clap(_), 5) => {
                Descriptor::new(number, "Spacing", Unit::Seconds, SPACING, default)
            }
            (Self::Clap(_), 9) => time("Bst decay", LONGEST_BURST_DECAY),
            (Self::Clap(_), 12) => decay("Tail decay"),
            _ => return None,
        };
        Some(descriptor)
    }
}

/// Describes the parameter `number` of a hit, from 0 to 14, for the entry `sample` of its
/// parameter `Sample`.
///
/// A drum model gives most numbers of a hit another name, curve, and default than
/// [`KIT`](crate::KIT) does. The stored value and what may move it stay the same. The name
/// leaves out the number of the hit, because all hits share these tables.
///
/// The result is `None` if `sample` is no drum model, if the model does not read the number,
/// and for the numbers that every sound of a hit shares. These are `Sample`, `Level`, `Pan`,
/// and `Choke`, which [`KIT`](crate::KIT) describes.
///
/// # Examples
///
/// ```
/// use vave_engine::kit::model_descriptor;
///
/// let cymbal = 77;
/// assert_eq!(model_descriptor(cymbal, 12).map(|tail| tail.name()), Some("Tail decay"));
/// let clap = 79;
/// assert!(model_descriptor(clap, 6).is_none());
/// ```
#[must_use]
pub fn model_descriptor(sample: u8, number: u8) -> Option<Descriptor> {
    let (_, model, defaults) = Model::with_defaults(sample)?;
    let place = PLACES.iter().position(|place| *place == number)?;
    model.descriptor(number, Norm::saturating(*defaults.get(place)?))
}

/// Returns the type and the engine of an entry of the parameter `Sample`, or `None` for `Off`,
/// a recording, plain noise, and a number without an entry.
///
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::kit::{HitEngine, HitType, choice_of};
///
/// assert_eq!(choice_of(67), Some((HitType::Kick, HitEngine::Tr909)));
/// assert_eq!(choice_of(0), None);
/// ```
#[must_use]
pub fn choice_of(sample: u8) -> Option<(HitType, HitEngine)> {
    Model::with_defaults(sample).map(|(choice, _, _)| *choice)
}

/// Returns the entry of the parameter `Sample` that plays a type with an engine, or `None` if
/// the engine has no sound for it.
///
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::kit::{HitEngine, HitType, entry_of};
///
/// assert_eq!(entry_of(HitType::Kick, HitEngine::Tr909), Some(67));
/// assert_eq!(entry_of(HitType::Claves, HitEngine::Tr909), None);
/// ```
#[must_use]
pub fn entry_of(hit: HitType, engine: HitEngine) -> Option<u8> {
    let mut entries = (FIRST..).zip(&MODELS);
    let entry = entries.find(|(_, (choice, _, _))| *choice == (hit, engine));
    entry.map(|(entry, _)| entry)
}
