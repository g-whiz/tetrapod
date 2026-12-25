//! The pages of the sounds: which values each one shows, in the order of knobs 1 to 4.

use crate::sound::{ENVELOPE, OPENING};

/// The number of cards on the first screen of a synthesizer. Each one has two pages.
pub(crate) const CARDS: u8 = 4;
pub(crate) const PAGES_OF_CARD: u8 = 2;

/// The number of a value for each of knobs 1 to 4, or `None` for a knob without a function.
pub(crate) type Knobs = [Option<u8>; 4];

/// What a page shows above its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picture {
    /// The waves of the two oscillators of a synthesizer.
    Waves,
    /// The sum of both waves.
    Mix,
    Filter,
    FilterEnvelope,
    Envelope,
    /// The place between left and right, and the level.
    Output,
    Unison,
    Glide,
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
pub(crate) const MAIN_VALUES: Knobs = [Some(5), Some(8), Some(13), Some(22)];

pub(crate) static SYNTHESIZER: [Page; (CARDS * PAGES_OF_CARD) as usize] = [
    page(Picture::Waves, [Some(0), Some(1), Some(2), Some(3)]),
    page(Picture::Mix, [Some(6), Some(4), Some(5), None]),
    page(Picture::Filter, [Some(7), Some(8), Some(9), Some(OPENING)]),
    page(
        Picture::FilterEnvelope,
        [
            Some(ENVELOPE),
            Some(ENVELOPE + 2),
            Some(ENVELOPE + 3),
            Some(ENVELOPE + 4),
        ],
    ),
    page(Picture::Envelope, [Some(10), Some(11), Some(12), Some(13)]),
    page(Picture::Output, [Some(19), Some(20), Some(15), None]),
    page(Picture::Unison, [Some(14), Some(21), Some(22), Some(23)]),
    page(Picture::Glide, [Some(16), Some(17), Some(18), None]),
];
