//! The parts of a timed run that do not depend on a timer: what goes into each
//! block, and what remains of the times of all blocks.
//!
//! A run first processes [`LEAD_BLOCKS`] blocks without timing them, and then
//! [`TIMED_BLOCKS`] blocks with timing.
//!
//! ```
//! use vave_kernels::timing::{TIMED_BLOCKS, statistics};
//!
//! let mut times = [2000; TIMED_BLOCKS];
//! times[7] = 1990;
//! times[9] = 2400;
//! let times = statistics(&mut times);
//! assert_eq!(
//!     (times.smallest(), times.median(), times.largest()),
//!     (1990, 2000, 2400)
//! );
//! ```

use crate::{
    BLOCK_FRAMES,
    random::Random,
    record::{Input, Times},
};

/// The number of blocks before the first timed one, which bring a kernel into the
/// state that the run measures.
pub const LEAD_BLOCKS: usize = 64;

/// The number of blocks whose times a run records.
pub const TIMED_BLOCKS: usize = 1024;

/// Finds the smallest, the median, and the largest of the times, and changes their
/// order.
///
/// The median is the smallest time that half of the blocks did not exceed. The
/// function works in place, so it needs neither an allocation nor a large stack.
/// It is not for the audio path.
#[must_use]
pub fn statistics(times: &mut [u32; TIMED_BLOCKS]) -> Times {
    let (lesser, &mut median, greater) = times.select_nth_unstable(TIMED_BLOCKS / 2 - 1);
    let smallest = lesser.iter().copied().fold(median, u32::min);
    let largest = greater.iter().copied().fold(median, u32::max);
    Times::in_order(smallest, median, largest)
}

/// The input of a run, block by block.
///
/// Two signals of the same kind are equal, so a device and a host give a kernel
/// the same input.
#[derive(Debug)]
pub struct Signal {
    random: Random,
    noisy_blocks: usize,
}

impl Signal {
    /// Creates the signal from its first block, which is a lead block.
    ///
    /// Noise lasts for the whole run at [`Input::FullScale`], and for the lead
    /// blocks at [`Input::Tail`].
    #[must_use]
    pub fn new(input: Input) -> Self {
        Self {
            random: Random::new(),
            noisy_blocks: match input {
                Input::FullScale => usize::MAX,
                Input::Silence => 0,
                Input::Tail => LEAD_BLOCKS,
            },
        }
    }

    /// Writes the next block over both channels.
    pub fn fill(&mut self, left: &mut [f32; BLOCK_FRAMES], right: &mut [f32; BLOCK_FRAMES]) {
        if self.noisy_blocks == 0 {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        self.noisy_blocks -= 1;
        for sample in left.iter_mut().chain(right) {
            *sample = self.random.sample();
        }
    }
}
