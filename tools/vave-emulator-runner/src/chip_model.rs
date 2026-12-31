//! A model of the time that the chip needs.

use crate::{
    cache::{Cache, CacheShape},
    cost::ChipMeter,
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

/// The time of one processor, and what it did last.
#[derive(Default)]
pub(crate) struct CoreTime {
    pub(crate) meter: ChipMeter,
    /// The line of the last instruction, and the constants that were missing last.
    last: [Option<u32>; 2],
    /// Whether the last instruction belonged to an interrupt.
    was_interrupted: bool,
    /// The time of the instructions so far, by the meter.
    counted: u64,
    /// The part of an emulated cycle that has not passed yet, in shares of [`UNITS`].
    rest: i64,
}

/// The caches, which both processors share.
struct Caches {
    model: ChipModel,
    code: Cache,
    data: Option<Cache>,
}

/// What both processors did in a while, in emulated cycles.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Work {
    pub(crate) passed: u64,
    /// The time in which the first processor waited for the end of a piece of work.
    pub(crate) waited: u64,
    /// The time in which the second processor worked.
    pub(crate) second: u64,
    /// The longest piece of work of the second processor.
    pub(crate) longest: u64,
}

/// The state of a [`ChipModel`] while an image runs.
pub(crate) struct ChipTime {
    pub(crate) first: CoreTime,
    pub(crate) second: CoreTime,
    caches: Caches,
    /// How far the second processor is behind the first one, in emulated cycles.
    behind: i64,
    work: Work,
    /// The time of the present piece of work so far.
    piece: u64,
    is_waiting: bool,
}

impl ChipTime {
    pub(crate) fn new(model: ChipModel) -> Self {
        Self {
            first: CoreTime::default(),
            second: CoreTime::default(),
            caches: Caches {
                model,
                code: Cache::new(model.code),
                data: model.data.map(Cache::new),
            },
            behind: 0,
            work: Work::default(),
            piece: 0,
            is_waiting: false,
        }
    }

    /// Returns the emulated cycles that pass after an instruction of the first processor, as
    /// [`CoreTime::pass`] does.
    pub(crate) fn pass(
        &mut self,
        code: Option<(u32, u32)>,
        data: impl IntoIterator<Item = (u32, u32)>,
        is_interrupted: bool,
    ) -> u64 {
        let Self { first, caches, .. } = self;
        first.pass(caches, code, data, is_interrupted)
    }

    /// Lets the second processor take the time of an instruction, which includes the cycle that
    /// the emulator counts itself.
    pub(crate) fn pass_on_second(
        &mut self,
        code: Option<(u32, u32)>,
        data: impl IntoIterator<Item = (u32, u32)>,
    ) {
        let Self { second, caches, .. } = self;
        let passed = 1 + second.pass(caches, code, data, false);
        self.behind = self.behind.saturating_sub_unsigned(passed);
        self.piece += passed;
    }

    /// Lets the time of the first processor pass for the second one.
    pub(crate) const fn follow(&mut self, passed: u64) {
        self.work.passed += passed;
        self.behind = self.behind.saturating_add_unsigned(passed);
        if self.is_waiting {
            self.work.waited += passed;
        }
    }

    /// Lets the time of the first processor pass while the second one rests without work, after
    /// both had the same time.
    pub(crate) const fn follow_at_rest(&mut self, passed: u64) {
        self.work.passed += passed;
    }

    /// Returns whether both processors have the same time.
    pub(crate) const fn is_level(&self) -> bool {
        self.behind == 0
    }

    pub(crate) const fn is_behind(&self) -> bool {
        self.behind > 0
    }

    /// Lets the second processor rest until the first one goes on.
    pub(crate) const fn rest(&mut self) {
        self.behind = 0;
    }

    /// Notes whether a piece of work is under way, and whether the first processor has just
    /// asked for its end.
    pub(crate) fn note_work(&mut self, is_under_way: bool, asks: bool) {
        self.is_waiting = is_under_way && (self.is_waiting || asks);
        if !is_under_way {
            self.work.second += self.piece;
            self.work.longest = self.work.longest.max(self.piece);
            self.piece = 0;
        }
    }

    /// Returns the work since the last call.
    pub(crate) fn take_work(&mut self) -> Work {
        core::mem::take(&mut self.work)
    }
}

impl CoreTime {
    /// Returns the emulated cycles that pass after an instruction, beyond the one that the
    /// emulator counts itself.
    ///
    /// The instruction lies at `code` in flash, if it does, and it reads the constants at
    /// the addresses `data` there.
    fn pass(
        &mut self,
        caches: &mut Caches,
        code: Option<(u32, u32)>,
        data: impl IntoIterator<Item = (u32, u32)>,
        is_interrupted: bool,
    ) -> u64 {
        let mut cycles = 0;
        if is_interrupted && !self.was_interrupted {
            cycles += caches.begin_interrupt();
        }
        self.was_interrupted = is_interrupted;
        let [last_code, last_data] = &mut self.last;
        if let Some((first, last)) = code {
            cycles += caches.use_code(first, last, last_code);
        }
        for (first, last) in data {
            cycles += caches.use_constants(first, last, last_data);
        }
        let now = self.meter.tenths();
        let mut tenths = now - self.counted;
        self.counted = now;
        if is_interrupted {
            tenths = tenths * u64::from(caches.model.interrupt.tenths) / TENTHS;
        }
        let tenths = tenths + u64::from(cycles) * TENTHS;
        self.rest += i64::try_from(tenths * EMULATED_MHZ).unwrap_or(0);
        self.rest -= UNITS;
        let passed = (self.rest / UNITS).max(0);
        self.rest -= passed * UNITS;
        u64::try_from(passed).unwrap_or(0)
    }
}

impl Caches {
    fn begin_interrupt(&mut self) -> u32 {
        let lines = self.code.lines(INTERRUPT_CODE, u32::MAX);
        let count = usize::try_from(self.model.interrupt.lines).unwrap_or(usize::MAX);
        let missing = lines.take(count).filter(|line| !self.code.finds(*line));
        let missing = u32::try_from(missing.count()).unwrap_or(u32::MAX);
        missing * self.model.code_miss.in_order
    }

    fn use_code(&mut self, first: u32, last: u32, last_line: &mut Option<u32>) -> u32 {
        let mut cycles = 0;
        for line in self.code.lines(first, last) {
            let is_in_order = last_line.is_some_and(|last| line == last + 1);
            if !self.code.finds(line) {
                cycles += self.model.code_miss.of(is_in_order);
            }
            *last_line = Some(line);
        }
        cycles
    }

    fn use_constants(&mut self, first: u32, last: u32, last_missing: &mut Option<u32>) -> u32 {
        let cache = self.data.as_mut().unwrap_or(&mut self.code);
        let mut cycles = 0;
        for line in cache.lines(first, last) {
            if !cache.finds(line) {
                let is_in_order = last_missing.is_some_and(|last| line == last + 1);
                cycles += self.model.data_miss.of(is_in_order);
                *last_missing = Some(line);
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
        assert_eq!(time.pass(Some((0, 3)), [], false), 299);
        assert_eq!(time.pass(Some((4, 5)), [(0, 3)], false), 599);
        assert_eq!(time.pass(Some((62, 65)), [(0, 3)], false), 299);
    }

    #[test]
    fn a_shared_cache_holds_code_and_constants() {
        let mut time = with(None, PLAIN);
        assert_eq!(time.pass(Some((0, 3)), [(0, 3)], false), 299);
        assert_eq!(time.pass(Some((0, 3)), [(4096, 4099)], false), 599);
        assert_eq!(time.pass(Some((0, 3)), [], false), 299);
    }

    #[test]
    fn a_line_behind_the_last_one_has_its_own_cost() {
        let mut time = with(Some("4:1:64:lru"), PLAIN);
        time.caches.model.code_miss.in_order = 40;
        time.caches.model.data_miss.in_order = 80;
        assert_eq!(time.pass(Some((0, 3)), [(0, 3)], false), 899);
        assert_eq!(time.pass(Some((64, 67)), [(64, 67)], false), 89);
        assert_eq!(time.pass(Some((256, 259)), [(256, 259)], false), 899);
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
                time.first.meter.add(0x100, 0x102, || OPERATION).unwrap();
            }
            let expected = u64::from(RUNS) * tenths * 3 / 40 - 1;
            assert_eq!(time.pass(None, [], is_interrupted), expected);
        }
    }

    #[test]
    fn a_line_that_one_processor_has_loaded_is_there_for_the_other_one() {
        let mut time = with(None, PLAIN);
        assert_eq!(time.pass(Some((0, 3)), [], false), 299);
        time.follow(300);
        time.pass_on_second(Some((0, 3)), []);
        assert_eq!(time.behind, 299);
        time.pass_on_second(Some((64, 67)), []);
        assert!(!time.is_behind(), "{}", time.behind);
        time.note_work(false, false);
        assert_eq!(time.take_work().second, 300);
    }

    #[test]
    fn only_a_question_during_a_piece_of_work_begins_a_wait() {
        let mut time = with(None, PLAIN);
        for (is_under_way, asks) in [(false, true), (true, false), (true, true), (true, false)] {
            time.note_work(is_under_way, asks);
            time.follow(10);
        }
        time.note_work(false, true);
        time.follow(10);
        let work = time.take_work();
        assert_eq!([work.passed, work.waited], [50, 20]);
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
        assert_eq!(time.pass(Some((256, 259)), [], false), 299);
        assert_eq!(time.pass(Some((256, 259)), [], true), 899);
        assert_eq!(time.pass(Some((256, 259)), [], true), 0);
        assert_eq!(time.pass(Some((256, 259)), [], false), 0);
        assert_eq!(time.pass(Some((256, 259)), [], true), 0);
        assert_eq!(time.pass(Some((0, 3)), [], false), 296);
    }
}
