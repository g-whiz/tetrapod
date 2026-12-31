//! The pages of the sounds: which values each one shows, in the order of knobs 1 to 4.

use vave_engine::chops::ChopSettings;

use crate::{
    HitKind,
    sound::{KIT_PITCH, LEGATO},
};

/// The number of cards on the first screen of a synthesizer: the waves, the loudness,
/// the filter, and the voices.
pub(crate) const CARDS: u8 = 4;
/// The card that each page of a synthesizer belongs to.
const CARD_OF_PAGE: [u8; 7] = [0, 0, 1, 2, 1, 3, 3];

/// The number of the decay of the loudness in a synthesizer, and in a hit.
pub(crate) const DECAY: u8 = 11;
const HIT_DECAY: u8 = 9;
const NOISE_DECAY: u8 = 12;

/// The number of a value for each of knobs 1 to 4, counted from the hit for a drum, or `None` for a knob without a function.
pub(crate) type Knobs = [Option<u8>; 4];

/// What a page of a synthesizer shows above its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SynthesizerPicture {
    /// The waves of the two oscillators of a synthesizer.
    Waves,
    /// The sum of both waves.
    Mix,
    Filter,
    /// The envelope of the loudness.
    Envelope,
    /// The place between left and right, and the level.
    Output,
    Unison,
    /// The pitch and the loudness of two notes, one after the other.
    Glide,
}

/// The numbers of the values that change the pictures on the four cards of a synthesizer. The card
/// of the voices leaves out their width.
pub(crate) const DRAWN_ON_CARDS: [u8; 16] = [0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 21, 22];

impl SynthesizerPicture {
    /// Returns the numbers of the values that change the picture.
    pub(crate) const fn drawn(self) -> &'static [u8] {
        match self {
            Self::Waves => &[0, 1, 2, 3],
            Self::Mix => &[0, 1, 2, 3, 4, 5],
            Self::Filter => &[7, 8, 9],
            Self::Envelope => &[10, 11, 12, 13],
            Self::Output => &[19, 20],
            Self::Unison => &[14, 21, 22, 23],
            Self::Glide => &[10, 11, 12, 13, 16, 17, 18, LEGATO],
        }
    }
}

/// What a page of a hit shows above its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HitPicture {
    /// The tone of a drum with its loudness.
    Drum,
    /// The fall of its pitch.
    Sweep,
    /// The fall of the pitches of both tones.
    TwoTones,
    /// The click of a drum, or its noise.
    Click,
    /// A sound of metal, and which part of it passes its filters.
    Metal,
    /// The bursts of a clap, and which part of them passes its filters.
    Bursts,
    /// The main part of a sound and its tail.
    Tail,
    /// The place of a hit among the others.
    Hits,
}

impl HitPicture {
    /// Returns the numbers in the hit of the values that change the picture of a hit of a kind.
    pub(crate) const fn drawn(self, kind: HitKind) -> &'static [u8] {
        match self {
            Self::Drum if matches!(kind, HitKind::Fm) => &[3, 4, 5, 6, 7, 8, 9, 13],
            Self::Drum => &[3, 4, 5, 6, 9, 13],
            Self::Sweep => &[5, 6, 7, 9],
            Self::TwoTones => &[5, 6, 7, 8, 9],
            Self::Click if matches!(kind, HitKind::Kick) => &[1, 2, 8, 12],
            Self::Click => &[1, 2, 12],
            Self::Metal => &[2, 4, 7, 9],
            Self::Bursts => &[2, 4, 5, 9],
            Self::Tail => &[1, 3, 9, 12],
            Self::Hits => &[10, 11],
        }
    }
}

/// What a page shows above its values.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Picture {
    Synthesizer(SynthesizerPicture),
    Hit(HitPicture),
    /// The waveform of a chop as loud as the chop plays it.
    Chop,
}

/// A page of a sound.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Page {
    pub(crate) picture: Picture,
    pub(crate) knobs: Knobs,
}

const fn page(picture: Picture, knobs: Knobs) -> Page {
    Page { picture, knobs }
}

/// The main value of each card of a synthesizer.
pub(crate) const MAIN_VALUES: Knobs = [Some(5), Some(13), Some(8), Some(22)];

pub(crate) static SYNTHESIZER: [Page; CARD_OF_PAGE.len()] = [
    page(
        Picture::Synthesizer(SynthesizerPicture::Waves),
        [Some(0), Some(1), Some(2), Some(3)],
    ),
    page(
        Picture::Synthesizer(SynthesizerPicture::Mix),
        [Some(6), Some(4), Some(5), None],
    ),
    page(
        Picture::Synthesizer(SynthesizerPicture::Envelope),
        [Some(10), Some(11), Some(12), Some(13)],
    ),
    page(
        Picture::Synthesizer(SynthesizerPicture::Filter),
        [Some(7), Some(8), Some(9), Some(24)],
    ),
    page(
        Picture::Synthesizer(SynthesizerPicture::Output),
        [Some(19), Some(20), None, None],
    ),
    page(
        Picture::Synthesizer(SynthesizerPicture::Unison),
        [Some(14), Some(21), Some(22), Some(23)],
    ),
    page(
        Picture::Synthesizer(SynthesizerPicture::Glide),
        [Some(16), Some(17), Some(18), Some(LEGATO)],
    ),
];

/// The sound of a chop, its time-stretch, what it ends, and how it begins and ends. The speed and
/// the pitch keep their knobs on the second page, because they are a part of the stretch.
pub(crate) static CHOP: [Page; 4] = [
    page(
        Picture::Chop,
        [
            Some(ChopSettings::SPEED),
            Some(ChopSettings::PITCH),
            Some(ChopSettings::LEVEL),
            Some(ChopSettings::PAN),
        ],
    ),
    page(
        Picture::Chop,
        [
            Some(ChopSettings::SPEED),
            Some(ChopSettings::PITCH),
            Some(ChopSettings::CYCLE),
            Some(ChopSettings::LENGTH),
        ],
    ),
    page(Picture::Chop, [None, None, Some(ChopSettings::CHOKE), None]),
    page(
        Picture::Chop,
        [
            Some(ChopSettings::MODE),
            Some(ChopSettings::FADE_OUT),
            Some(ChopSettings::ATTACK),
            Some(ChopSettings::RELEASE),
        ],
    ),
];

/// Returns the first page of a card of a synthesizer.
pub(crate) fn first_page(card: u8) -> u8 {
    let mut pages = (0..).zip(CARD_OF_PAGE);
    pages
        .find(|(_, other)| *other == card)
        .map_or(0, |(page, _)| page)
}

/// Returns the card that a page of a synthesizer belongs to.
pub(crate) fn card_of(page: u8) -> u8 {
    let card = CARD_OF_PAGE.get(usize::from(page));
    card.copied().unwrap_or_default()
}

/// The values on the first screen of a drum kit. That of knob 1 belongs to the whole kit,
/// and the others belong to the selected hit.
pub(crate) const KIT_VALUES: Knobs = [Some(KIT_PITCH), Some(11), Some(14), Some(10)];

const HITS: Page = page(
    Picture::Hit(HitPicture::Hits),
    [Some(0), Some(11), Some(14), Some(10)],
);
const METAL: Page = page(
    Picture::Hit(HitPicture::Metal),
    [Some(7), Some(9), Some(2), Some(4)],
);
const TAIL: Page = page(
    Picture::Hit(HitPicture::Tail),
    [None, Some(12), Some(3), Some(1)],
);

const KICK: [Page; 4] = [
    page(
        Picture::Hit(HitPicture::Drum),
        [Some(4), Some(9), Some(13), Some(3)],
    ),
    page(
        Picture::Hit(HitPicture::Sweep),
        [Some(5), Some(6), Some(7), None],
    ),
    page(
        Picture::Hit(HitPicture::Click),
        [Some(2), Some(12), Some(8), Some(1)],
    ),
    HITS,
];
const SNARE: [Page; 4] = [
    page(
        Picture::Hit(HitPicture::Drum),
        [Some(4), Some(9), Some(13), Some(3)],
    ),
    page(
        Picture::Hit(HitPicture::TwoTones),
        [Some(5), Some(6), Some(7), Some(8)],
    ),
    page(
        Picture::Hit(HitPicture::Click),
        [Some(2), Some(12), None, Some(1)],
    ),
    HITS,
];
const CLAP: [Page; 3] = [
    page(
        Picture::Hit(HitPicture::Bursts),
        [Some(5), Some(9), Some(2), Some(4)],
    ),
    TAIL,
    HITS,
];

const FM: [Page; 4] = [
    page(
        Picture::Hit(HitPicture::Drum),
        [Some(4), Some(9), Some(13), Some(3)],
    ),
    page(
        Picture::Hit(HitPicture::Drum),
        [Some(5), Some(6), Some(7), Some(8)],
    ),
    page(
        Picture::Hit(HitPicture::Click),
        [Some(2), Some(12), None, Some(1)],
    ),
    HITS,
];
const NOISE: [Page; 2] = [
    page(
        Picture::Hit(HitPicture::Click),
        [Some(2), Some(12), None, Some(1)],
    ),
    HITS,
];

/// Returns the number of the decay of the loudness in a hit of a kind.
pub(crate) const fn decay_of_hit(kind: HitKind) -> u8 {
    match kind {
        HitKind::Noise => NOISE_DECAY,
        HitKind::Kick
        | HitKind::Snare
        | HitKind::HiHat
        | HitKind::Cymbal
        | HitKind::Cowbell
        | HitKind::Clap
        | HitKind::Fm => HIT_DECAY,
    }
}

/// Returns the pages of a hit of a kind. Their numbers are those of the first hit.
pub(crate) const fn of_hit(kind: HitKind) -> &'static [Page] {
    match kind {
        HitKind::Kick => &KICK,
        HitKind::Snare => &SNARE,
        HitKind::HiHat => &[METAL, HITS],
        HitKind::Cymbal | HitKind::Cowbell => &[METAL, TAIL, HITS],
        HitKind::Clap => &CLAP,
        HitKind::Fm => &FM,
        HitKind::Noise => &NOISE,
    }
}
