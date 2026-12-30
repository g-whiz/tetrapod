use vave_ui::Time;

use crate::{BLOCK_FRAMES, Block};

/// How long a plug has to be in without a break. The switch of the jack bounces for about
/// 150 ms.
const SETTLED_MILLIS: u32 = 250;
/// The bits of a sample that the fade leaves out, so that a product fits.
const FADE_BITS: u32 = 8;
const FADE_FRAMES: i32 = 1 << FADE_BITS;
const _: () = assert!(FADE_FRAMES as usize == BLOCK_FRAMES);

/// What the two channels of the audio output play: half the sum of the left and the right
/// channel, for a speaker that plays only one of them, or each its own channel.
#[derive(Debug)]
pub(super) struct Output {
    is_stereo: bool,
    /// How far the output is from mono, up to [`FADE_FRAMES`] for stereo.
    width: i32,
    /// Since when a plug has been in without a break.
    inserted: Option<Time>,
}

impl Output {
    pub(super) const fn new() -> Self {
        Self {
            is_stereo: false,
            width: 0,
            inserted: None,
        }
    }

    pub(super) const fn set_stereo(&mut self, is_stereo: bool) {
        self.is_stereo = is_stereo;
    }

    pub(super) const fn is_stereo(&self) -> bool {
        self.is_stereo
    }

    pub(super) fn set_headphones(&mut self, is_inserted: bool, now: Time) {
        self.inserted = is_inserted.then(|| self.inserted.unwrap_or(now));
        self.is_stereo = self
            .inserted
            .is_some_and(|since| now.millis_since(since) >= SETTLED_MILLIS);
    }

    pub(super) fn apply(&mut self, block: &mut Block) {
        let (target, step) = if self.is_stereo {
            (FADE_FRAMES, 1)
        } else {
            (0, -1)
        };
        if self.width == target {
            if !self.is_stereo {
                for [left, right] in block {
                    let middle = middle_of(*left, *right);
                    (*left, *right) = (middle, middle);
                }
            }
            return;
        }
        for frame in block {
            if self.width != target {
                self.width += step;
            }
            let [left, right] = *frame;
            let middle = middle_of(left, right);
            *frame = [left, right].map(|sample| {
                let side = sample.saturating_sub(middle) >> FADE_BITS;
                middle.saturating_add(side * self.width)
            });
        }
    }
}

/// Returns half the sum and rounds toward 0, as [`i32::midpoint`] does. On the device, that
/// function divides 64 bits, which takes several times as long.
#[inline]
const fn middle_of(left: i32, right: i32) -> i32 {
    let differing = left ^ right;
    let below = (left & right) + (differing >> 1);
    below + (below >> 31 & differing & 1)
}

#[cfg(test)]
mod tests {
    use vave_ui::Time;

    use super::{Output, SETTLED_MILLIS, middle_of};
    use crate::{BLOCK_FRAMES, Block};

    const FULL_SCALE: i32 = 1 << 23;

    fn played(output: &mut Output, frame: [i32; 2]) -> Block {
        let mut block = [frame; BLOCK_FRAMES];
        output.apply(&mut block);
        block
    }

    fn stereo() -> Output {
        let mut output = Output::new();
        output.set_stereo(true);
        played(&mut output, [0; 2]);
        output
    }

    #[test]
    fn the_middle_is_the_midpoint() {
        let edges = [
            i32::MIN,
            i32::MIN + 1,
            -FULL_SCALE,
            FULL_SCALE,
            i32::MAX - 1,
            i32::MAX,
        ];
        let samples = || (-5..=5).chain(edges);
        for (left, right) in samples().flat_map(|left| samples().map(move |right| (left, right))) {
            assert_eq!(
                middle_of(left, right),
                left.midpoint(right),
                "{left}, {right}"
            );
        }
    }

    #[test]
    fn mono_plays_half_the_sum_in_both_channels() {
        for (frame, sample) in [
            ([0, 1_000], 500),
            ([1_000, 0], 500),
            ([-1_000, -1_000], -1_000),
            ([1_000, -1_000], 0),
            ([FULL_SCALE; 2], FULL_SCALE),
            ([-FULL_SCALE; 2], -FULL_SCALE),
            ([i32::MAX; 2], i32::MAX),
            ([i32::MIN; 2], i32::MIN),
        ] {
            let block = played(&mut Output::new(), frame);
            assert_eq!(block, [[sample; 2]; BLOCK_FRAMES], "{frame:?}");
        }
    }

    #[test]
    fn stereo_changes_no_sample() {
        for frame in [[0, 1_000], [-3, 7], [i32::MIN, i32::MAX]] {
            assert_eq!(played(&mut stereo(), frame), [frame; BLOCK_FRAMES]);
        }
    }

    #[test]
    fn a_change_fades_over_a_block_and_is_never_louder() {
        const LARGEST_STEP: i32 = FULL_SCALE / super::FADE_FRAMES;
        for frame in [[FULL_SCALE, -FULL_SCALE], [0, FULL_SCALE]] {
            let mut output = Output::new();
            let mut last = played(&mut output, frame)[0];
            for is_stereo in [true, false] {
                output.set_stereo(is_stereo);
                for next in played(&mut output, frame) {
                    for (sample, before) in next.into_iter().zip(last) {
                        assert!((sample - before).abs() <= LARGEST_STEP, "{next:?}");
                        assert!(sample.abs() <= FULL_SCALE, "{next:?}");
                    }
                    last = next;
                }
                let settled = played(&mut output, frame)[0];
                assert_eq!(last, settled);
                assert_eq!(settled == frame, is_stereo);
            }
        }
    }

    #[test]
    fn extreme_samples_do_not_overflow_in_a_fade() {
        let mut output = Output::new();
        output.set_stereo(true);
        let block = played(&mut output, [i32::MIN, i32::MAX]);
        assert!(block.iter().all(|[left, right]| left <= right));
    }

    #[test]
    fn only_a_plug_that_stays_in_gives_stereo() {
        let mut output = Output::new();
        let mut at = |millis, is_inserted| {
            output.set_headphones(is_inserted, Time::from_millis(millis));
            output.is_stereo()
        };
        for millis in 0..150 {
            assert!(!at(millis, millis % 7 < 5));
        }
        assert!(!at(150, false));
        for millis in 151..151 + SETTLED_MILLIS {
            assert!(!at(millis, true));
        }
        assert!(at(151 + SETTLED_MILLIS, true));
        assert!(!at(500, false));
        assert!(!at(501, true));
        assert!(!at(500 + SETTLED_MILLIS, true));
        assert!(at(501 + SETTLED_MILLIS, true));
    }
}
