use vave_kernels::load::Stage;

/// The number of words of [`StageTimes`].
pub const STAGE_WORDS: usize = 1 + 2 * Stage::COUNT;

/// What the stages of a load took, each by its number.
#[expect(
    clippy::exhaustive_structs,
    reason = "a report shows every field, and the layout has a version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageTimes {
    /// The number of the slowest block, counted from 0.
    pub slowest_block: u32,
    /// The cycles of each stage in that block.
    pub in_slowest_block: [u32; Stage::COUNT],
    /// The cycles of each stage in all blocks together.
    pub sums: [u32; Stage::COUNT],
}

impl StageTimes {
    /// Returns the words of the times.
    #[must_use]
    pub fn words(&self) -> [u32; STAGE_WORDS] {
        let mut words = [self.slowest_block; STAGE_WORDS];
        let values = self.in_slowest_block.into_iter().chain(self.sums);
        for (word, value) in words[1..].iter_mut().zip(values) {
            *word = value;
        }
        words
    }

    pub(crate) fn from_words(words: &[u32; STAGE_WORDS]) -> Self {
        let mut times = Self {
            slowest_block: words[0],
            ..Self::default()
        };
        let fields = times.in_slowest_block.iter_mut().chain(&mut times.sums);
        for (field, word) in fields.zip(&words[1..]) {
            *field = *word;
        }
        times
    }
}

/// Adds up the stages of each block, and keeps those of the slowest one.
///
/// ```
/// use vave_kernels::load::Stage;
/// use vave_ram_timing::StageRecorder;
///
/// let mut recorder = StageRecorder::new();
/// for cycles in [10, 30, 20] {
///     recorder.add(Stage::Eq, cycles);
///     recorder.end_block();
/// }
/// assert_eq!(recorder.times().slowest_block, 1);
/// assert_eq!(recorder.times().sums[Stage::Eq as usize], 60);
/// ```
#[derive(Clone, Debug, Default)]
pub struct StageRecorder {
    times: StageTimes,
    block: [u32; Stage::COUNT],
    blocks: u32,
}

impl StageRecorder {
    /// Creates a recorder without a block.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            times: StageTimes {
                slowest_block: 0,
                in_slowest_block: [0; Stage::COUNT],
                sums: [0; Stage::COUNT],
            },
            block: [0; Stage::COUNT],
            blocks: 0,
        }
    }

    /// Adds `cycles` to a stage of the current block. A block can hold a stage more
    /// than once.
    pub fn add(&mut self, stage: Stage, cycles: u32) {
        if let Some(sum) = self.block.get_mut(stage as usize) {
            *sum = sum.wrapping_add(cycles);
        }
    }

    /// Ends the current block.
    pub fn end_block(&mut self) {
        let block = core::mem::take(&mut self.block);
        for (sum, cycles) in self.times.sums.iter_mut().zip(block) {
            *sum = sum.wrapping_add(cycles);
        }
        let total = |stages: [u32; Stage::COUNT]| stages.into_iter().fold(0, u32::wrapping_add);
        if self.blocks == 0 || total(block) > total(self.times.in_slowest_block) {
            self.times.slowest_block = self.blocks;
            self.times.in_slowest_block = block;
        }
        self.blocks += 1;
    }

    /// Returns the times of all blocks that have ended.
    #[must_use]
    pub const fn times(&self) -> StageTimes {
        self.times
    }
}
