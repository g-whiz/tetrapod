//! A model of the time that the chip needs.

use crate::{
    cache::{Cache, CacheShape},
    cost::Meter,
};

/// The clock of the chip and that of the emulator, in MHz.
const CHIP_MHZ: i64 = 320;
const EMULATED_MHZ: i64 = 240;
const TENTHS: i64 = 10;

/// What the emulator leaves out: the caches, and what a missing line costs.
#[expect(
    clippy::exhaustive_structs,
    reason = "a program describes a chip by all of these fields"
)]
#[derive(Clone, Copy, Debug)]
pub struct ChipModel {
    /// The cache for the instructions.
    pub code: CacheShape,
    /// The cache for the constants that instructions read, or `None` if it is the same one.
    pub data: Option<CacheShape>,
    /// The cycles in which a missing line of instructions, and one of constants, arrives.
    pub miss_cycles: [u32; 2],
}

/// The state of a [`ChipModel`] while an image runs.
pub(crate) struct ChipTime {
    pub(crate) meter: Meter,
    code: Cache,
    data: Option<Cache>,
    miss_cycles: [u32; 2],
    /// The time of the instructions so far, by the meter.
    counted: u64,
    /// The part of an emulated cycle that has not passed yet, in units of `CHIP_MHZ * TENTHS`.
    rest: i64,
}

impl ChipTime {
    pub(crate) fn new(model: ChipModel) -> Self {
        Self {
            meter: Meter::default(),
            code: Cache::new(model.code),
            data: model.data.map(Cache::new),
            miss_cycles: model.miss_cycles,
            counted: 0,
            rest: 0,
        }
    }

    /// Returns the emulated cycles that pass after an instruction, beyond the one that the
    /// emulator counts itself.
    ///
    /// The instruction lies at `code` in flash, if it does, and it reads the constants at
    /// the addresses `data` there.
    pub(crate) fn pass(&mut self, code: Option<(u32, u32)>, data: &[(u32, u32)]) -> u64 {
        let mut missing = [0; 2];
        if let Some((first, last)) = code {
            missing[0] = self.code.access(first, last);
        }
        for (first, last) in data {
            let cache = self.data.as_mut().unwrap_or(&mut self.code);
            missing[1] += cache.access(*first, *last);
        }
        let [code_misses, data_misses] = missing;
        let misses = code_misses * self.miss_cycles[0] + data_misses * self.miss_cycles[1];
        let now = self.meter.calibrated_tenths();
        let tenths = i64::try_from(now - self.counted).unwrap_or(0) + i64::from(misses) * TENTHS;
        self.counted = now;
        self.rest += tenths * EMULATED_MHZ - CHIP_MHZ * TENTHS;
        let passed = (self.rest / (CHIP_MHZ * TENTHS)).max(0);
        self.rest -= passed * CHIP_MHZ * TENTHS;
        u64::try_from(passed).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::{ChipModel, ChipTime};

    #[test]
    fn a_missing_line_lets_three_emulated_cycles_pass_for_four_of_the_chip() {
        let shape = "4:1:64:lru".parse().unwrap();
        let mut time = ChipTime::new(ChipModel {
            code: shape,
            data: Some(shape),
            miss_cycles: [400, 800],
        });
        assert_eq!(time.pass(Some((0, 3)), &[]), 299);
        assert_eq!(time.pass(Some((4, 5)), &[(0, 3)]), 599);
        assert_eq!(time.pass(Some((62, 65)), &[(0, 3)]), 299);
    }

    #[test]
    fn a_shared_cache_holds_code_and_constants() {
        let mut time = ChipTime::new(ChipModel {
            code: "4:1:64:lru".parse().unwrap(),
            data: None,
            miss_cycles: [400, 400],
        });
        assert_eq!(time.pass(Some((0, 3)), &[(0, 3)]), 299);
        assert_eq!(time.pass(Some((0, 3)), &[(4096, 4099)]), 299);
        assert_eq!(time.pass(Some((0, 3)), &[]), 299);
    }
}
