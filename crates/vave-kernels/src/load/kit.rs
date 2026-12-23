use vave_mod::VoiceIndex;

use super::{
    track::mix_voices,
    voices::{Fading, Hit, Mixed, Slice, VoiceValues},
};

/// The hits of the drum kit that sound at the same time.
pub(super) const HITS: usize = 4;

/// The drum kit, which plays all of its hits at once.
#[derive(Clone, Debug)]
pub(super) struct Kit {
    hits: [Mixed<Hit>; HITS],
    replaced: [Option<Fading<Hit>>; HITS],
    replacing: usize,
}

impl Kit {
    /// Creates a kit in which the first `replacing` hits take the places of hits that
    /// still sound, which fade out. The others start after earlier hits have ended.
    pub(super) fn new(replacing: usize) -> Self {
        Self {
            hits: [(); HITS].map(|()| Mixed::new(Hit::new())),
            replaced: [const { None }; HITS],
            replacing,
        }
    }

    pub(super) const fn count(&self) -> usize {
        self.hits.len()
    }

    pub(super) fn start(&mut self) {
        let sounding = self.hits.iter().zip(&mut self.replaced);
        for (hit, replaced) in sounding.take(self.replacing) {
            *replaced = Some(hit.fading());
        }
        for hit in &mut self.hits {
            hit.start();
        }
    }

    /// Writes the next frames over both channels. What `samples` holds has no effect.
    pub(super) fn render(
        &mut self,
        values: impl Fn(VoiceIndex) -> VoiceValues,
        samples: &mut Slice,
        left: &mut Slice,
        right: &mut Slice,
    ) {
        mix_voices(&mut self.hits, values, samples, left, right);
        for replaced in &mut self.replaced {
            if let Some(hit) = replaced {
                hit.add_to(samples, left, right);
                if hit.is_over() {
                    *replaced = None;
                }
            }
        }
    }
}
