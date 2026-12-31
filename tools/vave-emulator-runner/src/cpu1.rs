//! The second processor, with programs that the scenarios run on it, and a start by the
//! image.

use core::ops::Range;

use fm1_core::{Bus, Cpu};
use fm1_soc::{Soc, machine::Core1Bus};

use crate::{
    bus::{RECORD_ADDRESS, Timer4, is_in_flash},
    chip_model::ChipTime,
    cpu1_bus::{WatchedBus, forbidden_words},
};

/// The control register, in which one bit holds the processor and another one
/// runs it.
pub(crate) const CPU1_CONTROL: u32 = 0x01ee_e004;
pub(crate) const CPU1_HOLD: u32 = 1 << 1;
pub(crate) const CPU1_RUN: u32 = 1 << 3;
/// A bit of the control register that reads 1 on the chip, whether the processor
/// is held or runs.
const ALWAYS_SET: u32 = 1 << 24;

/// Returns the control register as the chip shows it. The run bit reads 0 in
/// every known read of a chip.
pub(crate) fn visible_control(soc: &mut Soc) -> u32 {
    (soc.read32(CPU1_CONTROL) & !CPU1_RUN) | ALWAYS_SET
}

/// A part of the RAM that is kept over a reset and that no image uses.
const PROGRAM_ADDRESS: u32 = 0x01c7_f800;

/// The word that holds the address at which the ROM starts the processor.
pub(crate) const ENTRY_WORD: u32 = 0x01c7_fff8;
/// The causes of the exceptions of the second processor, of which a write of 1 clears one.
pub(crate) const EXCEPTION_CAUSES: u32 = 0x01ee_f2d4;
/// The vector of exceptions, which both processors share.
pub(crate) const EXCEPTION_VECTOR: u32 = 0x01c7_fe04;
const HIGHEST_PRIORITY: u8 = 7;

/// What the image may do with the second processor, and how the chip treats it where no
/// source settles the behaviour. By default, the image must not start it, a reset holds it,
/// and its faults stay its own.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each rule holds or not, independent of the others"
)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rules {
    /// The image may start the processor, once after each reset.
    pub(crate) image_may_start: bool,
    /// A processor that is not held runs on through a reset.
    pub(crate) runs_through_resets: bool,
    /// A fault of the second processor raises an exception on the first one too.
    pub(crate) faults_reach_cpu0: bool,
    /// The second processor goes on after an instruction that the chip should refuse.
    pub(crate) misses_faults: bool,
    /// The start has no effect.
    pub(crate) never_starts: bool,
    /// The hold reads back, but the processor runs on.
    pub(crate) ignores_hold: bool,
    /// The processor stops when the image restores the windows of the program counter, which
    /// it has opened for the start.
    pub(crate) stops_with_windows: bool,
    /// The processor stops for good after this many instructions.
    pub(crate) stops_after: Option<u64>,
    /// The bootloader holds a processor that ran on through a reset, a little later.
    pub(crate) bootloader_holds: bool,
    /// The pieces of work of the processor may write to the memory of the image whose start value
    /// is zero, which holds the engine, and to the stack of its main loop.
    pub(crate) work_shares_ram: bool,
}

impl Rules {
    /// The firmware starts the processor, which then renders a part of each block.
    pub(crate) const FIRMWARE: Self = Self {
        image_may_start: true,
        runs_through_resets: false,
        faults_reach_cpu0: false,
        misses_faults: false,
        never_starts: false,
        ignores_hold: false,
        stops_with_windows: false,
        stops_after: None,
        bootloader_holds: false,
        work_shares_ram: true,
    };
}

/// The place of the small program, which only raises a counter.
const SMALL_PROGRAM: u32 = 0x01c7_f600;
/// The counter with the time, the control register of TIMER4, and the words about a fault, which every program may write.
const MAILBOX: [Range<u32>; 2] = [0x01c7_f700..0x01c7_f708, 0x01c7_f70c..0x01c7_f720];
/// What the program that waits for work may write besides: its stacks without the guard
/// below them, four words for the first processor, and the checks of its stack pointer.
const WORKER: [Range<u32>; 3] = [
    0x01c7_c100..0x01c7_ef00,
    0x01c7_ef20..0x01c7_ef30,
    0x01ee_f2d0..0x01ee_f2e8,
];
/// The memory of the image whose start value is zero begins here, and it ends below the code of
/// the program that waits for work, which the linker puts first behind it.
const IMAGE_RAM: u32 = 0x01c0_0000;
/// The numbers of the last piece of work that the firmware has handed over and of the last one
/// that the processor has finished.
const REQUESTED_WORK: u32 = 0x01c7_ef00;
pub(crate) const FINISHED_WORK: u32 = 0x01c7_ef24;
const RAM: Range<u32> = IMAGE_RAM..0x01c8_0000;
/// The stack of the main loop, which waits while a piece of work that lies there runs. That of
/// its interrupts lies directly below.
const MAIN_STACK: Range<u32> = 0x01c7_8000..0x01c7_c000;
/// The last address of the first window of the program counter.
const WINDOW_END: u32 = 0x01ee_e380;
/// How long the bootloader needs until it holds the processor.
const BOOTLOADER_INSTRUCTIONS: u32 = 2_000;

/// What the second processor does. No program ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    /// It loops and touches nothing.
    Idles,
    /// It writes over the boot record again and again.
    OverwritesRecord,
    /// It takes the hardware lock that both processors share, and keeps it.
    KeepsLock,
    /// It runs an instruction that the chip refuses.
    Faults,
}

impl Program {
    /// The programs that go on for ever.
    pub(crate) const RUNNING: [Self; 3] = [Self::Idles, Self::OverwritesRecord, Self::KeepsLock];

    /// The machine code, which finds the address of the boot record in `r0` and
    /// the word to write in `r1`:
    ///
    /// - [`Idles`](Self::Idles): `1: goto 1b`
    /// - [`OverwritesRecord`](Self::OverwritesRecord): `1: [r0+0] = r1`, the same
    ///   for the offsets 4, 8, 12, and 16, and `goto 1b`
    /// - [`KeepsLock`](Self::KeepsLock): `lockset` and `1: goto 1b`
    /// - [`Faults`](Self::Faults): a word that raises the exception for an illegal
    ///   instruction, and `1: goto 1b`
    const fn code(self) -> &'static [u8] {
        match self {
            Self::Idles => &[0xf7, 0x9f],
            Self::OverwritesRecord => &[
                0x81, 0x60, 0x81, 0x61, 0x81, 0x62, 0x81, 0x63, 0x81, 0x64, 0xf7, 0x9a,
            ],
            Self::KeepsLock => &[0x41, 0x00, 0xf7, 0x9f],
            Self::Faults => &[0x00, 0xe8, 0x01, 0x1e, 0xf7, 0x9f],
        }
    }
}

/// Everything in the processor that decides what it does next.
type State = ([u32; 6], [u32; 16], Vec<(u32, u32, u32)>);

/// The second processor after its start.
pub(crate) struct Cpu1 {
    cpu: Cpu,
    /// Where it may write, or nothing for a [`Program`], which may write anywhere.
    allowed: Option<Vec<Range<u32>>>,
    /// The flags with which the program that waits for work may run compiled. Its two numbers of
    /// the work then tell when it only waits.
    flags: Option<Box<[u8]>>,
    /// The instructions that it has run.
    ran: u64,
    has_stopped: bool,
    /// The words of RAM and their values, while the processor repeats a loop that only reads
    /// them. Until one of them changes, running the loop changes nothing.
    waits_for: Option<Vec<(u32, u32)>>,
    /// The state after the last jump back, and the words that were read since, while the
    /// processor writes nothing.
    round: Option<(State, Vec<(u32, u32)>)>,
    /// The instructions that it has run more than the first processor.
    ahead: u32,
    /// What TIMER4 shows, which the board sets before each turn.
    pub(crate) timer4: Timer4,
    /// Whether it may not use the flash in its next turn, which the board sets.
    pub(crate) watches_flash: bool,
    /// The last address in flash that it has read in the present run, if it may not use it.
    flash_read: Option<u32>,
}

impl Cpu1 {
    /// The word that [`Program::OverwritesRecord`] writes.
    pub(crate) const WORD: u32 = 0x5a5a_5a5a;

    /// Releases the processor, which begins with `program`.
    pub(crate) fn start(soc: &mut Soc, program: Program) -> Self {
        for (address, byte) in (PROGRAM_ADDRESS..).zip(program.code()) {
            soc.write8(address, *byte);
        }
        let mut cpu1 = Self {
            allowed: None,
            flags: None,
            ..Self::at(soc, PROGRAM_ADDRESS, Rules::default())
        };
        cpu1.cpu.jit_on = false;
        cpu1.cpu.regs[0] = RECORD_ADDRESS;
        cpu1.cpu.regs[1] = Self::WORD;
        soc.write32(CPU1_CONTROL, 0);
        cpu1
    }

    /// Returns the processor as the ROM hands it to the code of the image at `entry`, which may
    /// write only to the places that its task needs.
    pub(crate) fn at(soc: &mut Soc, entry: u32, rules: Rules) -> Self {
        let mut cpu = Cpu::new(entry);
        cpu.core_id = 1;
        soc.cpu1_running = true;
        let mut allowed = MAILBOX.to_vec();
        if entry != SMALL_PROGRAM {
            allowed.extend(WORKER);
        }
        if rules.work_shares_ram {
            allowed.extend([IMAGE_RAM..entry, MAIN_STACK]);
        }
        let flags =
            (entry != SMALL_PROGRAM).then(|| forbidden_words(RAM.start, soc.ram.len(), &allowed));
        cpu.jit_on = flags.is_some();
        Self {
            cpu,
            allowed: Some(allowed),
            flags,
            ran: 0,
            has_stopped: false,
            waits_for: None,
            round: None,
            ahead: 0,
            timer4: Timer4::default(),
            watches_flash: false,
            flash_read: None,
        }
    }

    /// Returns whether the processor repeated a loop without an effect when it last ran.
    pub(crate) const fn waits(&self) -> bool {
        self.waits_for.is_some()
    }

    /// Returns the address of the next instruction.
    pub(crate) const fn place(&self) -> u32 {
        self.cpu.pc
    }

    /// Lets the bootloader hold a processor that ran on through a reset, after a while.
    ///
    /// # Errors
    ///
    /// Returns a description as [`run`](Self::run) does.
    pub(crate) fn hold_in_bootloader(&mut self, soc: &mut Soc, rules: Rules) -> Result<(), String> {
        self.run(soc, BOOTLOADER_INSTRUCTIONS, rules)?;
        soc.write32(CPU1_CONTROL, CPU1_HOLD);
        Ok(())
    }

    /// Lets the processor run on after a reset, which the emulator ends with a held one.
    pub(crate) fn run_on(soc: &mut Soc) {
        soc.cpu1_running = true;
        soc.write32(CPU1_CONTROL, 0);
    }

    /// Returns whether a piece of work of the firmware is under way.
    pub(crate) fn is_at_work(soc: &mut Soc) -> bool {
        soc.read32(REQUESTED_WORK) != soc.read32(FINISHED_WORK)
    }

    pub(crate) fn is_held(soc: &mut Soc) -> bool {
        soc.read32(CPU1_CONTROL) & CPU1_HOLD != 0
    }

    /// Runs as many instructions as the first processor has run, unless the
    /// hold bit is set. The program of the image that waits for work may run compiled, and what
    /// it then writes to its own places goes unnoticed. Each other write reaches the bus.
    ///
    /// # Errors
    ///
    /// Returns a description of what the processor could not do, or of a write to a place
    /// that its program has no business with.
    pub(crate) fn run(
        &mut self,
        soc: &mut Soc,
        instructions: u32,
        rules: Rules,
    ) -> Result<(), String> {
        self.flash_read = None;
        if self.is_at_rest(soc, instructions, rules) {
            return Ok(());
        }
        let mut left = instructions.saturating_sub(self.ahead);
        self.ahead = self.ahead.saturating_sub(instructions);
        if left == 0 {
            return Ok(());
        }
        let mut is_silent = true;
        while left > 0
            && (rules.ignores_hold || !Self::is_held(soc))
            && !soc.reset_due()
            && !soc.cpu1_idle
        {
            let (ran, reads) = self.turn(soc, left, rules, false)?;
            is_silent &= reads.is_some();
            left = left.saturating_sub(ran);
            if core::mem::take(&mut soc.periph.core1_polls) || soc.waits[1].take().is_some() {
                break;
            }
        }
        let may_wait = is_silent && (self.flags.is_none() || !Self::is_at_work(soc));
        if left == 0 && may_wait && self.allowed.is_some() && !Self::is_held(soc) {
            self.find_wait(soc, rules)?;
        }
        Ok(())
    }

    /// Goes on at the exception entry, unless the processor is held or does not run.
    pub(crate) fn crash(&mut self, soc: &mut Soc) -> bool {
        if self.has_stopped || Self::is_held(soc) {
            return false;
        }
        self.cpu.pc = soc.read32(EXCEPTION_VECTOR);
        self.waits_for = None;
        self.round = None;
        true
    }

    /// Describes what the processor needs from the flash at the end of a [`run`](Self::run),
    /// unless it is held.
    pub(crate) fn use_of_flash(&self, soc: &mut Soc) -> Option<String> {
        if Self::is_held(soc) {
            return None;
        }
        let place = self.cpu.pc;
        if is_in_flash(place) {
            return Some(format!(
                "the second processor runs {place:#010x} while the flash window is off"
            ));
        }
        self.flash_read.map(|address| {
            format!("the second processor reads {address:#010x} while the flash window is off")
        })
    }

    /// Runs while the first processor only waits, for up to `cycles`, and returns how many of them
    /// pass. A processor that works does not have to run all of them, because nothing depends on
    /// its speed then. It gets a turn after each half of the way to the next event, so that it
    /// also runs right before a reset.
    ///
    /// # Errors
    ///
    /// Returns a description as [`run`](Self::run) does.
    pub(crate) fn run_or_rest(
        &mut self,
        soc: &mut Soc,
        cycles: u64,
        rules: Rules,
    ) -> Result<u64, String> {
        /// Enough for a few rounds of each program.
        const TURN: u32 = 128;
        let instructions = u32::try_from(cycles).unwrap_or(u32::MAX);
        if self.is_at_rest(soc, instructions, rules) {
            return Ok(cycles);
        }
        self.run(soc, instructions.min(TURN), rules)?;
        Ok(cycles.div_ceil(2))
    }

    /// Returns whether the processor does nothing new while the first one runs `instructions`.
    fn is_at_rest(&mut self, soc: &mut Soc, instructions: u32, rules: Rules) -> bool {
        self.has_stopped |= rules.stops_with_windows && soc.read32(WINDOW_END) != u32::MAX
            || rules.stops_after.is_some_and(|count| self.ran >= count);
        if self.has_stopped {
            return true;
        }
        if let Some(words) = &self.waits_for {
            if words
                .iter()
                .all(|(address, value)| soc.read32(*address) == *value)
            {
                if rules.ignores_hold || !Self::is_held(soc) {
                    self.ran += u64::from(instructions);
                }
                return true;
            }
            self.waits_for = None;
        }
        false
    }

    /// Runs one instruction in the time that it takes by a model, or lets the processor rest if
    /// it is held or waits.
    ///
    /// # Errors
    ///
    /// Returns a description as [`run`](Self::run) does, or of an instruction whose cost no
    /// source gives.
    pub(crate) fn step_in_time(
        &mut self,
        soc: &mut Soc,
        rules: Rules,
        time: &mut ChipTime,
    ) -> Result<(), String> {
        let is_held = !rules.ignores_hold && Self::is_held(soc);
        if self.is_at_rest(soc, 0, rules) || is_held || soc.reset_due() || soc.cpu1_idle {
            time.rest();
            return Ok(());
        }
        let address = self.cpu.pc;
        let (ran, reads) = self.turn(soc, 1, rules, true)?;
        if ran != 1 {
            return Err(format!(
                "the second processor ran {ran} instructions at once at {address:#010x}"
            ));
        }
        soc.periph.core1_polls = false;
        soc.waits[1] = None;
        time.second.meter.add(address, self.cpu.pc, || {
            (0..3).fold(0, |window, place| {
                let half = soc.read16(address + 2 * place);
                window | u64::from(half) << (16 * place)
            })
        })?;
        let constants: Vec<_> = reads
            .iter()
            .flatten()
            .filter(|address| is_in_flash(**address))
            .map(|address| (*address, address + 3))
            .collect();
        let code = is_in_flash(address).then_some((address, time.second.meter.end() - 1));
        time.pass_on_second(code, &constants);
        self.note_round(soc, address, reads);
        Ok(())
    }

    /// Finds out whether the instruction at `address`, which has read these words, ends a round
    /// of a loop that changes nothing.
    fn note_round(&mut self, soc: &mut Soc, address: u32, reads: Option<Vec<u32>>) {
        let Some(reads) = reads.filter(|reads| reads.iter().all(|word| RAM.contains(word))) else {
            self.round = None;
            return;
        };
        if let Some((_, words)) = &mut self.round {
            words.extend(reads.into_iter().map(|word| (word, soc.read32(word))));
        }
        if self.cpu.pc <= address {
            let state = self.state();
            match self.round.take() {
                Some((before, words)) if before == state => self.waits_for = Some(words),
                _ => self.round = Some((state, Vec::new())),
            }
        }
    }

    /// Runs at least one instruction and takes the exception that the last one raises. Also
    /// returns the words that were read if `notes_reads` is set, or nothing after a write or an
    /// exception.
    fn turn(
        &mut self,
        soc: &mut Soc,
        left: u32,
        rules: Rules,
        notes_reads: bool,
    ) -> Result<(u32, Option<Vec<u32>>), String> {
        let causes = core::mem::take(&mut soc.emu_cause);
        let was_pending = soc.periph.exc_pending;
        let mut bus = Core1Bus {
            soc,
            budget: u64::from(left) + 1,
            until: None,
            spent: 0,
        };
        let (ran, reads) = self.advance(&mut bus, left, notes_reads)?;
        self.ran += u64::from(ran);
        let raised = core::mem::replace(&mut soc.emu_cause, causes);
        if raised == 0 {
            return Ok((ran, reads));
        }
        if rules.misses_faults || !rules.faults_reach_cpu0 {
            soc.periph.exc_pending = was_pending;
        }
        if !rules.misses_faults {
            self.fault(soc, raised)?;
        }
        Ok((ran, None))
    }

    /// Runs a few more instructions, until the processor comes back to a state from before
    /// without a write, or has written something. The next turns are shorter by as many.
    fn find_wait(&mut self, soc: &mut Soc, rules: Rules) -> Result<(), String> {
        /// Two rounds of the longest loop, in instructions, because a round is known only from
        /// its first jump back on.
        const LONGEST: u32 = 64;
        self.round = None;
        for _ in 0..LONGEST {
            let address = self.cpu.pc;
            let (ran, reads) = self.turn(soc, 1, rules, true)?;
            self.ahead += ran;
            let is_silent = reads.is_some();
            self.note_round(soc, address, reads);
            if !is_silent || self.waits_for.is_some() {
                break;
            }
        }
        Ok(())
    }

    /// Returns everything in the processor that decides what it does next.
    fn state(&self) -> State {
        let Cpu {
            pc,
            regs,
            sp,
            rets,
            flags,
            rep_end,
            rep_count,
            ..
        } = self.cpu;
        (
            [pc, sp, rets, flags, rep_end, rep_count],
            regs,
            self.cpu.pred_skips.clone(),
        )
    }

    /// Runs at least one instruction, and stops after one that raises an exception. Also
    /// returns the words that were read if `notes_reads` is set and nothing was written.
    fn advance(
        &mut self,
        bus: &mut Core1Bus<'_>,
        left: u32,
        notes_reads: bool,
    ) -> Result<(u32, Option<Vec<u32>>), String> {
        let Self {
            cpu,
            allowed,
            flags,
            timer4,
            watches_flash,
            flash_read,
            ..
        } = self;
        let Some(allowed) = allowed else {
            return Ok((Self::advance_on(cpu, bus, left)?, None));
        };
        let mut watched = WatchedBus::new(bus, allowed, *timer4);
        if notes_reads {
            watched.note_reads();
        } else if !*watches_flash && let Some(flags) = flags {
            watched.allow_compiled_code(flags);
        }
        let ran = Self::advance_on(cpu, &mut watched, left)?;
        *flash_read = watched.flash_read().or(*flash_read);
        if let Some(address) = watched.forbidden_write() {
            return Err(format!(
                "the second processor wrote to {address:#010x} before pc {:#010x}, which its program must not touch",
                cpu.pc
            ));
        }
        Ok((ran, watched.into_silent_reads()))
    }

    fn advance_on(cpu: &mut Cpu, bus: &mut impl Bus, left: u32) -> Result<u32, String> {
        let ran = match cpu.run_fast(bus, left) {
            Ok((0, _)) => cpu.step(bus).map(|()| 1),
            Ok((ran, _)) => Ok(ran),
            Err(error) => Err(error),
        };
        ran.map_err(|error| format!("the second processor: {error:?} at pc {:#010x}", cpu.pc))
    }

    /// Takes the exception with these causes. The processor takes it even with its interrupts
    /// off, because no source says that the chip would not.
    fn fault(&mut self, soc: &mut Soc, causes: u32) -> Result<(), String> {
        let cpu = &mut self.cpu;
        let handler = soc.read32(EXCEPTION_VECTOR);
        if handler == 0 {
            return Err(format!(
                "the second processor faulted at pc {:#010x}, before the image set the vector of exceptions",
                cpu.pc
            ));
        }
        let old = soc.read32(EXCEPTION_CAUSES);
        soc.write32(EXCEPTION_CAUSES, old | causes);
        cpu.interrupt(handler, HIGHEST_PRIORITY);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use fm1_core::Bus as _;
    use fm1_soc::Soc;

    use super::{
        CPU1_CONTROL, CPU1_HOLD, CPU1_RUN, Cpu1, ENTRY_WORD, EXCEPTION_CAUSES, EXCEPTION_VECTOR,
        PROGRAM_ADDRESS, Program, Rules, SMALL_PROGRAM,
    };
    use crate::{
        board::Board,
        bus::{ACCESS_TOGGLE, BoardBus, INTERRUPT_CONFIGURATION},
        chip_model::{ChipModel, ChipTime, InterruptModel, MissCycles},
        clock::{BUS_DIVIDERS, START_CPU1},
        machine::{ENTRY_OFFSET, FLASH_WINDOW, NOMINAL_MHZ},
    };

    const RAM_BYTES: usize = 512 * 1024;
    const DIVIDERS: u32 = 0x0001_0200;
    const RELEASED: u32 = 1 << 24;
    const HELD: u32 = RELEASED | CPU1_HOLD;
    const MARK_ADDRESS: u32 = 0x01c7_f700;
    const MARK: u32 = 0x4d41_524b;
    const ENDLESS_LOOP: [u8; 2] = [0xf7, 0x9f];
    /// The bytes of one [`store`].
    const STORE_BYTES: u32 = 14;

    const MAY_START: Rules = Rules {
        image_may_start: true,
        ..NO_RULES
    };
    const NO_RULES: Rules = Rules {
        image_may_start: false,
        runs_through_resets: false,
        faults_reach_cpu0: false,
        misses_faults: false,
        never_starts: false,
        ignores_hold: false,
        stops_with_windows: false,
        stops_after: None,
        bootloader_holds: false,
        work_shares_ram: false,
    };

    /// `r0 = address; r1 = value; [r0+0] = r1`
    fn store(address: u32, value: u32) -> Vec<u8> {
        [
            &[0xc0, 0xff][..],
            &address.to_le_bytes(),
            &[0xc1, 0xff],
            &value.to_le_bytes(),
            &[0x81, 0x60],
        ]
        .concat()
    }

    /// The writes with which an image starts the processor at `entry`.
    const fn start_writes(entry: u32) -> [(u32, u32); 5] {
        [
            (ENTRY_WORD, entry),
            (BUS_DIVIDERS, DIVIDERS | START_CPU1),
            (CPU1_CONTROL, HELD | CPU1_RUN),
            (CPU1_CONTROL, RELEASED),
            (BUS_DIVIDERS, DIVIDERS),
        ]
    }

    /// Runs an image that starts the second processor, which stores a mark, and returns what
    /// it finds at the place of the mark.
    fn run_image(rules: Rules) -> Result<u32, String> {
        let worker = FLASH_WINDOW + u32::from(ENTRY_OFFSET) + 5 * STORE_BYTES + 2;
        let mut image: Vec<u8> = start_writes(worker)
            .into_iter()
            .flat_map(|(address, value)| store(address, value))
            .collect();
        image.extend(ENDLESS_LOOP);
        image.extend(store(MARK_ADDRESS, MARK));
        image.extend(ENDLESS_LOOP);
        let mut board = Board::power_on(&image, NOMINAL_MHZ);
        board.bus().cpu1_rules = rules;
        while board.soc().periph.ms() < 1 {
            board.run(1_000)?;
        }
        Ok(board.bus().soc.read32(MARK_ADDRESS))
    }

    #[test]
    fn an_image_starts_the_second_processor_only_with_permission() {
        assert_eq!(run_image(MAY_START), Ok(MARK));
        let error = run_image(Rules::default()).unwrap_err();
        assert!(
            error.contains("clock or power register") || error.contains("started the second"),
            "{error}"
        );
    }

    fn bus() -> BoardBus {
        let mut bus = BoardBus::new(Soc::new(RAM_BYTES, Vec::new()));
        bus.soc.periph.hz = 320_000_000;
        bus.cpu1_rules = MAY_START;
        bus
    }

    fn write(bus: &mut BoardBus, writes: &[(u32, u32)]) {
        for (address, value) in writes {
            bus.write32(*address, *value);
        }
    }

    /// Holds the processor as the recovery core does.
    fn hold(bus: &mut BoardBus) {
        const FAULTS_CLEAR: u32 = 0x01ee_e248;
        const FAULTS_ENABLE: u32 = 0x01ee_e340;
        bus.read32(CPU1_CONTROL);
        write(
            bus,
            &[
                (0x01ee_e240, ACCESS_TOGGLE),
                (FAULTS_ENABLE, 0),
                (CPU1_CONTROL, HELD),
                (CPU1_CONTROL, HELD),
            ],
        );
        bus.soc.periph.cycles += bus.soc.periph.hz / 1_000;
        write(
            bus,
            &[
                (FAULTS_CLEAR, 0x003f_0030),
                (FAULTS_ENABLE, 0),
                (0x01ee_e240, ACCESS_TOGGLE),
            ],
        );
    }

    /// `1: r2 = [r1+0]` and `if (r2 == 0) goto 1b`.
    const WAIT: [u8; 4] = [0x12, 0x60, 0x72, 0x5e];

    const FLAG: u32 = MARK_ADDRESS + 4;
    const SHARING: Rules = Rules {
        work_shares_ram: true,
        ..NO_RULES
    };

    /// The program is `r1 = FLAG`, [`WAIT`], [`store`], and [`ENDLESS_LOOP`].
    fn waiting() -> (Soc, Cpu1) {
        let mut soc = Soc::new(RAM_BYTES, Vec::new());
        let program = [
            &[0xc1, 0xff][..],
            &FLAG.to_le_bytes(),
            &WAIT,
            &store(MARK_ADDRESS, MARK),
            &ENDLESS_LOOP,
        ]
        .concat();
        for (place, byte) in (PROGRAM_ADDRESS..).zip(program) {
            soc.write8(place, byte);
        }
        soc.write32(FLAG, 0);
        soc.write32(CPU1_CONTROL, 0);
        let cpu1 = Cpu1::at(&mut soc, PROGRAM_ADDRESS, SHARING);
        (soc, cpu1)
    }

    #[test]
    fn a_wait_takes_no_time_of_its_own() {
        let shape = "32:8:64:lru".parse().unwrap();
        let miss = MissCycles {
            apart: 746,
            in_order: 484,
        };
        let mut time = ChipTime::new(ChipModel {
            code: shape,
            data: None,
            code_miss: miss,
            data_miss: miss,
            interrupt: InterruptModel {
                tenths: 10,
                lines: 0,
            },
        });
        let (mut soc, mut cpu1) = waiting();
        let mut run = |soc: &mut Soc| {
            time.follow(1_000);
            let mut steps = 0;
            while time.is_behind() {
                cpu1.step_in_time(soc, SHARING, &mut time).unwrap();
                steps += 1;
            }
            steps
        };
        assert!(run(&mut soc) < 20);
        assert_eq!(run(&mut soc), 1);
        assert_eq!(soc.read32(MARK_ADDRESS), 0);
        soc.write32(FLAG, 1);
        run(&mut soc);
        assert_eq!(soc.read32(MARK_ADDRESS), MARK);
    }

    #[test]
    fn a_wait_ends_when_the_word_that_it_reads_changes() {
        let rules = SHARING;
        let (mut soc, mut cpu1) = waiting();
        cpu1.run(&mut soc, 100, rules).unwrap();
        assert_eq!(cpu1.waits_for.as_deref(), Some(&[(FLAG, 0)][..]));
        let ran = cpu1.ran;
        cpu1.run(&mut soc, 1_000, rules).unwrap();
        assert_eq!(cpu1.ran, ran + 1_000);
        assert_eq!(soc.read32(MARK_ADDRESS), 0);
        soc.write32(FLAG, 1);
        cpu1.run(&mut soc, 100, rules).unwrap();
        assert_eq!(soc.read32(MARK_ADDRESS), MARK);
    }

    #[test]
    fn a_second_start_after_one_reset_is_a_fault() {
        let mut bus = bus();
        write(&mut bus, &start_writes(FLASH_WINDOW));
        assert_eq!(bus.take_cpu1_start(), Some(FLASH_WINDOW));
        hold(&mut bus);
        assert_eq!(bus.misuse(), None);
        write(&mut bus, &start_writes(FLASH_WINDOW));
        assert_eq!(bus.take_cpu1_start(), None);
        let misuse = bus.misuse().unwrap();
        assert!(misuse.contains("a second time"), "{misuse}");
    }

    #[test]
    fn a_start_needs_the_gate_and_the_run_bit() {
        for (left_out, reason) in [(1, "bit 3 of 0x10008"), (2, "run bit")] {
            let mut bus = bus();
            let mut writes = start_writes(FLASH_WINDOW).to_vec();
            writes.remove(left_out);
            write(&mut bus, &writes);
            assert_eq!(bus.take_cpu1_start(), None);
            let misuse = bus.misuse().unwrap();
            assert!(misuse.contains(reason), "{misuse}");
        }
    }

    /// Lets the second processor run into an illegal instruction, whose handler lies in
    /// RAM, and returns whether the first processor has an exception to take.
    fn fault(faults_reach_cpu0: bool) -> bool {
        const HANDLER: u32 = 0x01c0_0100;
        const AFTER_FAULT: u32 = MARK_ADDRESS + 4;
        let mut soc = Soc::new(RAM_BYTES, Vec::new());
        for (address, byte) in
            (HANDLER..).zip([store(MARK_ADDRESS, MARK), ENDLESS_LOOP.into()].concat())
        {
            soc.write8(address, byte);
        }
        soc.write32(EXCEPTION_VECTOR, HANDLER);
        soc.write32(INTERRUPT_CONFIGURATION, 0xf0);
        let mut cpu1 = Cpu1::start(&mut soc, Program::Faults);
        for (address, byte) in (PROGRAM_ADDRESS + 4..).zip(store(AFTER_FAULT, MARK)) {
            soc.write8(address, byte);
        }
        let rules = Rules {
            faults_reach_cpu0,
            ..Rules::default()
        };
        cpu1.run(&mut soc, 100, rules).unwrap();
        assert_eq!(soc.read32(MARK_ADDRESS), MARK);
        assert_eq!(soc.read32(AFTER_FAULT), 0);
        assert_eq!(soc.read32(EXCEPTION_CAUSES), 2);
        assert_eq!(soc.emu_cause, 0);
        soc.periph.exc_pending
    }

    #[test]
    fn a_fault_reaches_the_first_processor_only_when_it_should() {
        assert!(!fault(false));
        assert!(fault(true));
    }

    #[test]
    fn a_fault_without_a_vector_is_reported() {
        let mut soc = Soc::new(RAM_BYTES, Vec::new());
        let mut cpu1 = Cpu1::start(&mut soc, Program::Faults);
        let error = cpu1.run(&mut soc, 100, Rules::default()).unwrap_err();
        assert!(error.contains("vector of exceptions"), "{error}");
    }

    /// Lets a program of the image at `entry` store one word, and returns the error.
    fn store_from(entry: u32, rules: Rules, address: u32) -> Option<String> {
        let mut soc = Soc::new(RAM_BYTES, Vec::new());
        for (place, byte) in (entry..).zip([store(address, MARK), ENDLESS_LOOP.into()].concat()) {
            soc.write8(place, byte);
        }
        soc.write32(CPU1_CONTROL, 0);
        let mut cpu1 = Cpu1::at(&mut soc, entry, rules);
        cpu1.run(&mut soc, 100, rules).err()
    }

    /// The flash controller, SPI0, the clock, the power domain, the reset of the cores, the
    /// control of the processor, the debug registers, the interrupts of the first processor, the
    /// stack of its interrupts, the records, the vectors, and the request for the ROM.
    const FORBIDDEN: [u32; 27] = [
        0x0004_0200,
        0x0004_0204,
        0x0004_03fc,
        0x0001_1c00,
        0x0001_1cfc,
        0x0001_19a0,
        0x0001_000c,
        0x0001_0008,
        0x0001_0000,
        0x0005_1000,
        0x0001_1200,
        0x0001_0800,
        CPU1_CONTROL,
        0x01ee_e240,
        0x01ee_e344,
        0x01ee_e380,
        INTERRUPT_CONFIGURATION,
        0x01c7_7000,
        0x01c7_7ffc,
        0x01c7_c000,
        0x01c7_f000,
        0x01c7_f0e0,
        0x01c7_f600,
        0x01c7_fd80,
        0x01c7_fe04,
        0x01c7_fff8,
        0x0200_0000,
    ];

    #[test]
    fn a_program_of_the_image_writes_only_to_its_own_places() {
        const WORKER: u32 = 0x01c5_0000;
        let sharing = Rules {
            work_shares_ram: true,
            ..Rules::default()
        };
        let own = [0x01c7_f700, 0x01c7_f704, 0x01c7_f710, 0x01c7_f71c];
        let of_worker = [0x01c7_c100, 0x01c7_eefc, 0x01c7_ef20, 0x01ee_f2d8];
        for address in own {
            assert_eq!(store_from(SMALL_PROGRAM, Rules::default(), address), None);
            assert_eq!(store_from(WORKER, Rules::default(), address), None);
        }
        for address in of_worker {
            assert_eq!(store_from(WORKER, Rules::default(), address), None);
            assert!(store_from(SMALL_PROGRAM, Rules::default(), address).is_some());
        }
        for address in [0x01c0_0800, WORKER - 4, 0x01c7_8000, 0x01c7_bffc] {
            assert_eq!(store_from(WORKER, sharing, address), None);
            assert!(store_from(WORKER, Rules::default(), address).is_some());
        }
        for address in [WORKER, WORKER + 0x1000] {
            assert!(store_from(WORKER, sharing, address).is_some());
        }
        for address in FORBIDDEN {
            for (entry, rules) in [(SMALL_PROGRAM, Rules::default()), (WORKER, sharing)] {
                let error = store_from(entry, rules, address).unwrap();
                assert!(error.contains(&format!("{address:#010x}")), "{error}");
            }
        }
    }

    #[test]
    fn a_loop_that_runs_compiled_writes_only_to_its_own_places() {
        const WORKER: u32 = 0x01c5_0000;
        const END: u32 = 0x01c7_c000;
        /// `1: [r1++=4] = r0` and `goto 1b`
        const FILL: [u8; 4] = [0x90, 0x05, 0xf7, 0x9e];
        let mut soc = Soc::new(RAM_BYTES, Vec::new());
        for (place, byte) in (WORKER..).zip(FILL) {
            soc.write8(place, byte);
        }
        soc.write32(CPU1_CONTROL, 0);
        let mut cpu1 = Cpu1::at(&mut soc, WORKER, SHARING);
        cpu1.cpu.profile = true;
        cpu1.cpu.regs[..2].copy_from_slice(&[MARK, END - 0x1000]);
        let error = cpu1.run(&mut soc, 10_000, SHARING).unwrap_err();
        assert!(error.contains("0x01c7c000"), "{error}");
        assert!(cpu1.cpu.jit_insns > 0, "the loop ran only step by step");
        assert_eq!([END - 4, END].map(|word| soc.read32(word)), [MARK, 0]);
    }

    #[test]
    fn a_loop_that_could_run_compiled_shows_what_it_reads_in_flash() {
        const WORKER: u32 = 0x01c5_0000;
        /// `1: r2 = [r1+0]` and `goto 1b`
        const READ: [u8; 4] = [0x12, 0x60, 0xf7, 0x9e];
        for watches_flash in [false, true] {
            let mut soc = Soc::new(RAM_BYTES, vec![0; 0x1000]);
            for (place, byte) in (WORKER..).zip(READ) {
                soc.write8(place, byte);
            }
            soc.write32(CPU1_CONTROL, 0);
            let mut cpu1 = Cpu1::at(&mut soc, WORKER, SHARING);
            cpu1.cpu.profile = true;
            cpu1.cpu.regs[1] = FLASH_WINDOW + 0x40;
            cpu1.watches_flash = watches_flash;
            cpu1.run(&mut soc, 10_000, SHARING).unwrap();
            assert_eq!(cpu1.cpu.jit_insns == 0, watches_flash);
            if watches_flash {
                let found = cpu1.use_of_flash(&mut soc).unwrap();
                assert!(found.contains("0x02000040"), "{found}");
            }
        }
    }

    #[test]
    fn a_program_stops_when_its_rule_says_so() {
        let rules = Rules {
            stops_after: Some(0),
            ..Rules::default()
        };
        assert_eq!(store_from(SMALL_PROGRAM, rules, 0x0004_0200), None);
    }
}
