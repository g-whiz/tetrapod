use vave_dsp::{RingDown, TICK_FRAMES};
use vave_mod::VoiceIndex;

use super::voices::{Hit, Mixed, Slice, VoiceValues};

/// The hits of the drum kit that sound at the same time.
pub(super) const HITS: usize = 4;

/// The drum kit, which plays all of its hits at once.
#[derive(Clone, Debug)]
pub(super) struct Kit {
    hits: [Mixed<Hit>; HITS],
    /// The last two control ticks of each hit, before its gain.
    samples: [[Slice; 2]; HITS],
    /// The place of the older tick in `samples`.
    older: usize,
    ring_down: RingDown,
    replacing: usize,
}

impl Kit {
    /// Creates a kit in which the first `replacing` hits take the places of hits that
    /// still sound, which ring down. The others start after earlier hits have ended.
    pub(super) fn new(replacing: usize) -> Self {
        Self {
            hits: [1.0, 1.25, 0.75, 1.5].map(|pitch| Mixed::new(Hit::new(pitch))),
            samples: [[[0.0; TICK_FRAMES as usize]; 2]; HITS],
            older: 0,
            ring_down: RingDown::new(),
            replacing,
        }
    }

    pub(super) const fn count(&self) -> usize {
        self.hits.len()
    }

    pub(super) fn start(&mut self) {
        for (hit, samples) in self.hits.iter().zip(&self.samples).take(self.replacing) {
            let [first, second] = samples;
            let last = if self.older == 0 {
                [first, second]
            } else {
                [second, first]
            };
            self.ring_down.stop(last, hit.gain());
        }
        for hit in &mut self.hits {
            hit.start();
        }
        for samples in &mut self.samples {
            samples[1 - self.older].fill(0.0);
        }
    }

    /// Writes the next frames over both channels.
    pub(super) fn render(
        &mut self,
        values: impl Fn(VoiceIndex) -> VoiceValues,
        left: &mut Slice,
        right: &mut Slice,
    ) {
        let hits = self.hits.iter_mut().zip(&mut self.samples);
        for ((hit, samples), index) in hits.zip(VoiceIndex::all()) {
            let samples = &mut samples[self.older];
            let gain = hit.render(&values(index), samples);
            if index.number() == 0 {
                gain.render(samples, left, right);
            } else {
                gain.add(samples, left, right);
            }
        }
        self.older = 1 - self.older;
        self.ring_down.add(left, right);
    }
}
