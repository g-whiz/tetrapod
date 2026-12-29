use crate::Block;

/// What the two channels of the audio output play.
#[derive(Clone, Copy, Debug)]
pub(super) enum Output {
    /// Both play half the sum of the left and the right channel, for a speaker that
    /// plays only one of them.
    Mono,
    /// Each plays its own channel.
    Stereo,
}

impl Output {
    pub(super) fn apply(self, block: &mut Block) {
        match self {
            Self::Mono => {
                for frame in block {
                    let [left, right] = *frame;
                    *frame = [left.midpoint(right); 2];
                }
            }
            Self::Stereo => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Output;
    use crate::{BLOCK_FRAMES, Block};

    const FULL_SCALE: i32 = 1 << 23;

    fn played(output: Output, frame: [i32; 2]) -> Block {
        let mut block = [frame; BLOCK_FRAMES];
        output.apply(&mut block);
        block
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
            let block = played(Output::Mono, frame);
            assert_eq!(block, [[sample; 2]; BLOCK_FRAMES], "{frame:?}");
        }
    }

    #[test]
    fn stereo_changes_no_sample() {
        for frame in [[0, 1_000], [-3, 7], [i32::MIN, i32::MAX]] {
            assert_eq!(played(Output::Stereo, frame), [frame; BLOCK_FRAMES]);
        }
    }
}
