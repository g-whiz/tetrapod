use vave_mod::VoiceIndex;

use super::{
    track::add_voices,
    voices::{Hit, Mixed, Slice, VoiceValues},
};

/// The hits of the drum kit that sound at the same time.
const HITS: usize = 4;

/// What the hits of a kit do to those that started before them.
#[derive(Clone, Copy, Debug)]
pub(super) enum Start {
    /// The earlier hits have ended.
    Free,
    /// Each hit takes the place of one that still sounds, which fades out over one
    /// control tick.
    Replacing,
}

/// The drum kit, which plays all of its hits at once.
#[derive(Clone, Debug)]
pub(super) struct Kit {
    hits: [Mixed<Hit>; HITS],
    replaced: [Mixed<Hit>; HITS],
    start: Start,
    is_fading: bool,
}

impl Kit {
    pub(super) fn new(start: Start) -> Self {
        let silent = [(); HITS].map(|()| Mixed::new(Hit::new()));
        Self {
            hits: silent.clone(),
            replaced: silent,
            start,
            is_fading: false,
        }
    }

    pub(super) const fn count(&self) -> usize {
        self.hits.len()
    }

    pub(super) fn start(&mut self) {
        if matches!(self.start, Start::Replacing) {
            self.replaced.clone_from(&self.hits);
            self.is_fading = true;
        }
        self.hits.iter_mut().for_each(Mixed::start);
    }

    /// Adds the next frames to both channels.
    pub(super) fn add_to(
        &mut self,
        values: impl Fn(VoiceIndex) -> VoiceValues,
        left: &mut Slice,
        right: &mut Slice,
    ) {
        add_voices(&mut self.hits, &values, left, right);
        if core::mem::take(&mut self.is_fading) {
            let faded = |voice| VoiceValues {
                level: 0.0,
                ..values(voice)
            };
            add_voices(&mut self.replaced, faded, left, right);
        }
    }
}
