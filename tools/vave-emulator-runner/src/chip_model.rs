//! A model of the time that the chip needs.

use crate::{
    cache::{Cache, CacheShape},
    cost::Meter,
};

/// The clock of the chip and that of the emulator, in MHz.
const CHIP_MHZ: i64 = 320;
const EMULATED_MHZ: u64 = 240;
const TENTHS: u64 = 10;
/// An emulated cycle in tenths of a cycle of the chip and shares of [`EMULATED_MHZ`].
const UNITS: i64 = CHIP_MHZ * 10;

/// The first byte of the lines that stand for the other code of an interrupt. No image
/// reaches this far.
const INTERRUPT_CODE: u32 = 0x03c0_0000;

/// The cycles in which a missing line arrives.
#[expect(
    clippy::exhaustive_structs,
    reason = "a program describes a chip by all of these fields"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissCycles {
    /// For a line that does not lie behind the one before it.
    pub apart: u32,
    /// For the line behind the one before it.
    pub in_order: u32,
}

/// What an interrupt takes beyond the instructions that the emulator runs in it.
#[expect(
    clippy::exhaustive_structs,
    reason = "a program describes a chip by all of these fields"
)]
#[derive(Clone, Copy, Debug)]
pub struct InterruptModel {
    /// The time of its instructions in tenths of what they cost elsewhere.
    pub tenths: u32,
    /// The lines of code that it uses besides those that the emulator sees.
    pub lines: u32,
}

/// What the emulator leaves out: the caches, what a missing line costs, and a part of the
/// interrupts.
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
    /// What a missing line of instructions costs.
    pub code_miss: MissCycles,
    /// What a missing line of constants costs.
    pub data_miss: MissCycles,
    /// What an interrupt takes besides.
    pub interrupt: InterruptModel,
}

/// The state of a [`ChipModel`] while an image runs.
pub(crate) struct ChipTime {
    pub(crate) meter: Meter,
    model: ChipModel,
    code: Cache,
    data: Option<Cache>,
    /// The line of the last instruction, and the constants that were missing last.
    last: [Option<u32>; 2],
    /// Whether the last instruction belonged to an interrupt.
    was_interrupted: bool,
    /// The time of the instructions so far, by the meter.
    counted: u64,
    /// The part of an emulated cycle that has not passed yet, in shares of [`UNITS`].
    rest: i64,
}

impl ChipTime {
    pub(crate) fn new(model: ChipModel) -> Self {
        Self {
            meter: Meter::default(),
            model,
            code: Cache::new(model.code),
            data: model.data.map(Cache::new),
            last: [None; 2],
            was_interrupted: false,
            counted: 0,
            rest: 0,
        }
    }

    /// Returns the emulated cycles that pass after an instruction, beyond the one that the
    /// emulator counts itself.
    ///
    /// The instruction lies at `code` in flash, if it does, and it reads the constants at
    /// the addresses `data` there.
    pub(crate) fn pass(
        &mut self,
        code: Option<(u32, u32)>,
        data: &[(u32, u32)],
        is_interrupted: bool,
    ) -> u64 {
        let mut cycles = 0;
        if is_interrupted && !self.was_interrupted {
            cycles += self.begin_interrupt();
        }
        self.was_interrupted = is_interrupted;
        if let Some((first, last)) = code {
            cycles += self.use_code(first, last);
        }
        for (first, last) in data {
            cycles += self.use_constants(*first, *last);
        }
        let now = self.meter.chip_tenths();
        let mut tenths = now - self.counted;
        self.counted = now;
        if is_interrupted {
            tenths = tenths * u64::from(self.model.interrupt.tenths) / TENTHS;
        }
        let tenths = tenths + u64::from(cycles) * TENTHS;
        self.rest += i64::try_from(tenths * EMULATED_MHZ).unwrap_or(0);
        self.rest -= UNITS;
        let passed = (self.rest / UNITS).max(0);
        self.rest -= passed * UNITS;
        u64::try_from(passed).unwrap_or(0)
    }

    fn begin_interrupt(&mut self) -> u32 {
        let lines = self.code.lines(INTERRUPT_CODE, u32::MAX);
        let count = usize::try_from(self.model.interrupt.lines).unwrap_or(usize::MAX);
        let missing = lines.take(count).filter(|line| !self.code.finds(*line));
        let missing = u32::try_from(missing.count()).unwrap_or(u32::MAX);
        missing * self.model.code_miss.in_order
    }

    fn use_code(&mut self, first: u32, last: u32) -> u32 {
        let mut cycles = 0;
        for line in self.code.lines(first, last) {
            let is_in_order = self.last[0].is_some_and(|last| line == last + 1);
            if !self.code.finds(line) {
                cycles += self.model.code_miss.of(is_in_order);
            }
            self.last[0] = Some(line);
        }
        cycles
    }

    fn use_constants(&mut self, first: u32, last: u32) -> u32 {
        let cache = self.data.as_mut().unwrap_or(&mut self.code);
        let mut cycles = 0;
        for line in cache.lines(first, last) {
            if !cache.finds(line) {
                let is_in_order = self.last[1].is_some_and(|last| line == last + 1);
                cycles += self.model.data_miss.of(is_in_order);
                self.last[1] = Some(line);
            }
        }
        cycles
    }
}

impl MissCycles {
    const fn of(self, is_in_order: bool) -> u32 {
        if is_in_order {
            self.in_order
        } else {
            self.apart
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ChipModel, ChipTime, InterruptModel, MissCycles};

    const PLAIN: InterruptModel = InterruptModel {
        tenths: 10,
        lines: 0,
    };

    fn always(cycles: u32) -> MissCycles {
        MissCycles {
            apart: cycles,
            in_order: cycles,
        }
    }

    fn with(data: Option<&str>, interrupt: InterruptModel) -> ChipTime {
        ChipTime::new(ChipModel {
            code: "4:1:64:lru".parse().unwrap(),
            data: data.map(|shape| shape.parse().unwrap()),
            code_miss: always(400),
            data_miss: always(800),
            interrupt,
        })
    }

    #[test]
    fn a_missing_line_lets_three_emulated_cycles_pass_for_four_of_the_chip() {
        let mut time = with(Some("4:1:64:lru"), PLAIN);
        assert_eq!(time.pass(Some((0, 3)), &[], false), 299);
        assert_eq!(time.pass(Some((4, 5)), &[(0, 3)], false), 599);
        assert_eq!(time.pass(Some((62, 65)), &[(0, 3)], false), 299);
    }

    #[test]
    fn a_shared_cache_holds_code_and_constants() {
        let mut time = with(None, PLAIN);
        assert_eq!(time.pass(Some((0, 3)), &[(0, 3)], false), 299);
        assert_eq!(time.pass(Some((0, 3)), &[(4096, 4099)], false), 599);
        assert_eq!(time.pass(Some((0, 3)), &[], false), 299);
    }

    #[test]
    fn a_line_behind_the_last_one_has_its_own_cost() {
        let mut time = with(Some("4:1:64:lru"), PLAIN);
        time.model.code_miss.in_order = 40;
        time.model.data_miss.in_order = 80;
        assert_eq!(time.pass(Some((0, 3)), &[(0, 3)], false), 899);
        assert_eq!(time.pass(Some((64, 67)), &[(64, 67)], false), 89);
        assert_eq!(time.pass(Some((256, 259)), &[(256, 259)], false), 899);
    }

    #[test]
    fn only_the_instructions_of_an_interrupt_take_longer() {
        /// `r3 ^= r6`, which takes a cycle.
        const OPERATION: u64 = 0x196b;
        const RUNS: u32 = 400;
        let interrupt = InterruptModel {
            tenths: 20,
            lines: 0,
        };
        let mut time = with(None, interrupt);
        for (is_interrupted, tenths) in [(false, 10), (true, 20), (false, 10)] {
            for _ in 0..RUNS {
                time.meter.add(0x100, 0x102, || OPERATION).unwrap();
            }
            let expected = u64::from(RUNS) * tenths * 3 / 40 - 1;
            assert_eq!(time.pass(None, &[], is_interrupted), expected);
        }
    }

    #[test]
    fn an_interrupt_uses_more_lines_once() {
        let mut time = with(
            None,
            InterruptModel {
                tenths: 10,
                lines: 3,
            },
        );
        assert_eq!(time.pass(Some((256, 259)), &[], false), 299);
        assert_eq!(time.pass(Some((256, 259)), &[], true), 899);
        assert_eq!(time.pass(Some((256, 259)), &[], true), 0);
        assert_eq!(time.pass(Some((256, 259)), &[], false), 0);
        assert_eq!(time.pass(Some((256, 259)), &[], true), 0);
        assert_eq!(time.pass(Some((0, 3)), &[], false), 296);
    }
}
