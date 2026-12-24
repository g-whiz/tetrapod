use vave_dsp::{RingDown, StereoGain, TICK_FRAMES};

use crate::TickBuffer;

const TICK: usize = TICK_FRAMES as usize;

const _: () = assert!(
    TICK == RingDown::PART_FRAMES,
    "the last two ticks of a voice are what the ring-down reads"
);

/// The last two ticks of a voice, ahead of its gain.
///
/// The voice writes each tick over the older one. `older` is the place of that one, so the
/// caller changes it from 0 to 1 and back after each tick. All voices of an instrument can
/// share it.
#[derive(Clone, Debug)]
pub(crate) struct LastTicks([TickBuffer; 2]);

impl LastTicks {
    pub(crate) const SILENT: Self = Self([[0.0; TICK]; 2]);

    /// Returns the samples of the tick before, and those that the next tick replaces.
    pub(crate) const fn parts_mut(&mut self, older: usize) -> [&mut TickBuffer; 2] {
        let [first, second] = &mut self.0;
        if older == 0 {
            [second, first]
        } else {
            [first, second]
        }
    }

    /// Lets the voice go on in `ring_down`, after both ticks went through `gain`.
    pub(crate) fn stop(&self, older: usize, gain: &StereoGain, ring_down: &mut RingDown) {
        let [first, second] = &self.0;
        let last = if older == 0 {
            [first, second]
        } else {
            [second, first]
        };
        ring_down.stop(last, gain);
    }
}
