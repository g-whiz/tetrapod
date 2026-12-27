use vave_dsp::{StereoGain, TICK_FRAMES};

use crate::TickBuffer;

const TICK: usize = TICK_FRAMES as usize;

/// The sum of the voices of an instrument in a tick.
///
/// Both channels still hold the tick before. The first voice replaces it, which saves the time
/// to silence them. A voice adds its frames from the first to the last one, in one piece or in
/// several, and goes on to the end of the tick.
#[derive(Debug)]
pub(crate) struct TickSum<'a> {
    left: &'a mut TickBuffer,
    right: &'a mut TickBuffer,
    /// The frames that belong to this tick. All later ones hold the tick before.
    written: usize,
}

impl<'a> TickSum<'a> {
    pub(crate) const fn new(left: &'a mut TickBuffer, right: &'a mut TickBuffer) -> Self {
        Self {
            left,
            right,
            written: 0,
        }
    }

    /// Adds `samples`, whose first one belongs to the frame `start`, with `gain`.
    #[inline]
    pub(crate) fn add(&mut self, gain: &mut StereoGain, start: usize, samples: &[f32]) {
        let start = start.min(TICK);
        if self.written < TICK {
            self.silence_until(start);
            if self.written == start {
                let (_, left) = self.left.split_at_mut(start);
                let (_, right) = self.right.split_at_mut(start);
                gain.add_to_silence(samples, left, right);
                self.written = TICK.min(start + samples.len());
                return;
            }
            self.silence_until(TICK);
        }
        let (_, left) = self.left.split_at_mut(start);
        let (_, right) = self.right.split_at_mut(start);
        gain.add(samples, left, right);
    }

    /// Returns both channels, whose frames without a voice are silent.
    #[inline]
    pub(crate) fn finish(mut self) -> [&'a mut TickBuffer; 2] {
        self.silence_until(TICK);
        [self.left, self.right]
    }

    #[inline]
    fn silence_until(&mut self, end: usize) {
        if self.written < end {
            for channel in [&mut *self.left, &mut *self.right] {
                if let Some(rest) = channel.get_mut(self.written..end) {
                    rest.fill(0.0);
                }
            }
            self.written = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{StereoGain, TICK, TickSum};

    /// Adds parts of ones, given by their first frame and their length, to a tick that still
    /// holds old samples.
    fn sum(parts: &[(usize, usize)]) -> [f32; TICK] {
        let (mut left, mut right) = ([9.0; TICK], [9.0; TICK]);
        let mut sum = TickSum::new(&mut left, &mut right);
        for (start, frames) in parts {
            sum.add(
                &mut StereoGain::new(1.0, 0.5),
                *start,
                &[1.0; TICK][..*frames],
            );
        }
        let [left, right] = sum.finish();
        assert_eq!(left.map(|sample| 0.5 * sample), *right);
        *left
    }

    fn expected(parts: &[(usize, usize)]) -> [f32; TICK] {
        let mut expected = [0.0; TICK];
        for (start, frames) in parts {
            for sample in &mut expected[*start..start + frames] {
                *sample += 1.0;
            }
        }
        expected
    }

    #[test]
    fn a_tick_holds_only_its_own_voices() {
        for parts in [
            &[][..],
            &[(0, TICK)],
            &[(0, TICK), (0, TICK)],
            &[(5, TICK - 5)],
            &[(5, TICK - 5), (0, TICK)],
            &[(0, 5), (5, TICK - 5)],
            &[(0, 5), (5, TICK - 5), (0, TICK), (9, TICK - 9)],
            &[(9, TICK - 9), (0, 5), (5, TICK - 5)],
            &[(0, 0), (0, TICK)],
        ] {
            assert_eq!(sum(parts), expected(parts), "{parts:?}");
        }
    }
}
