use crate::Block;

const FADE_BITS: u32 = 8;
const FULL: i32 = 1 << FADE_BITS;
const _: () = assert!(FULL as usize == crate::BLOCK_FRAMES);

/// The number of silent blocks after which an output with two buffers holds nothing else,
/// even if the last block still waits for its turn.
const SILENT_BLOCKS: u8 = 4;

/// Fades the output to silence while something else needs the processor for longer than a
/// block.
///
/// The output repeats its last buffers then, so they have to be silent.
#[derive(Debug)]
pub(super) struct Silence {
    level: i32,
    /// The number of silent blocks in a row, up to [`SILENT_BLOCKS`].
    blocks: u8,
}

impl Silence {
    pub(super) const fn new() -> Self {
        Self {
            level: FULL,
            blocks: 0,
        }
    }

    /// Returns whether the output holds nothing but silence.
    pub(super) const fn is_reached(&self) -> bool {
        self.blocks >= SILENT_BLOCKS
    }

    /// Fades to silence, or back from it, over a block.
    pub(super) fn apply(&mut self, block: &mut Block, is_wanted: bool) {
        if is_wanted && self.level == 0 {
            block.fill([0; 2]);
            self.blocks = self.blocks.saturating_add(1).min(SILENT_BLOCKS);
            return;
        }
        self.blocks = 0;
        let (target, step) = if is_wanted { (0, -1) } else { (FULL, 1) };
        if self.level == target {
            return;
        }
        for frame in block {
            if self.level != target {
                self.level += step;
            }
            *frame = frame.map(|sample| (sample >> FADE_BITS) * self.level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Silence;
    use crate::{BLOCK_FRAMES, Block};

    const LOUD: i32 = 1 << 23;
    /// What an output with two buffers can still play or repeat: both of them, and the block
    /// that waits for its turn.
    const HELD: usize = 3;

    fn played(silence: &mut Silence, is_wanted: bool) -> Block {
        let mut block = [[LOUD, -LOUD]; BLOCK_FRAMES];
        silence.apply(&mut block, is_wanted);
        block
    }

    #[test]
    fn the_output_fades_and_is_silent_for_some_blocks_before_it_counts() {
        let mut silence = Silence::new();
        assert_eq!(played(&mut silence, false), [[LOUD, -LOUD]; BLOCK_FRAMES]);
        let mut last = LOUD;
        for [left, right] in played(&mut silence, true) {
            assert_eq!(left, -right);
            assert!((0..=LOUD / 256).contains(&(last - left)));
            last = left;
        }
        assert_eq!(last, 0);
        let mut held = [[[LOUD; 2]; BLOCK_FRAMES]; HELD];
        let mut blocks = 0;
        while !silence.is_reached() {
            held.rotate_right(1);
            held[0] = played(&mut silence, true);
            assert_eq!(held[0], [[0; 2]; BLOCK_FRAMES]);
            blocks += 1;
            assert!(blocks < 10, "the silence never counts");
        }
        assert_eq!(held, [[[0; 2]; BLOCK_FRAMES]; HELD]);
        for [left, _] in played(&mut silence, false) {
            assert!((0..=LOUD / 256).contains(&(left - last)));
            last = left;
        }
        assert_eq!(last, LOUD);
        assert!(!silence.is_reached());
    }
}
