//! The emulated FM-1.

use core::ops::Range;

use fm1_core::{Bus as _, Cpu};
use fm1_soc::{
    Soc,
    machine::{Machine, Options, cpu0_between},
};

use vave_hal::{Facts, simulated::FlashPort};

use crate::{
    block::names_feature,
    bus::{BoardBus, State, is_in_flash},
    chip_model::ChipTime,
    cost::Meter,
    cpu1::{Cpu1, Program},
    machine::{ENTRY_OFFSET, FLASH_WINDOW},
    special,
    store_board::{KEY, StoreBoard, Use, VARIANT, chip, size_of_image},
    unit::TIMER4_COUNT,
};

const ERASED: u8 = 0xff;
/// Where the window starts in the flash chip.
pub(crate) const APPLICATION_START: usize = 0x4000;
/// How far the first processor may run ahead of the second one.
const INSTRUCTIONS_PER_TURN: u32 = 128;
/// The same while the second processor only waits, so that it notices new work up to
/// 4 us late at the full speed of 240 MHz, and later by the factor of the pace.
const INSTRUCTIONS_PER_WAITING_TURN: u32 = 1_024;
/// `1: goto 1b`, at which a processor does nothing until an interrupt comes.
const JUMP_TO_ITSELF: u16 = 0x9ff7;
/// The part of a second that passes at most while a processor stands at such a jump, before
/// [`Board::run`] returns.
const LONGEST_SKIPS_PER_S: u64 = 10_000;
/// The stack of the code that runs outside interrupts.
const MAIN_STACK: Stack = Stack {
    name: "main stack",
    place: 0x01c7_8000..0x01c7_c000,
};
/// The stack of the interrupts, which an image names in the register `ssp`.
const INTERRUPT_STACK: Stack = Stack {
    name: "stack of the interrupts",
    place: 0x01c7_7000..0x01c7_8000,
};
/// The part of each stack that an image must leave unused.
const STACK_RESERVE: u32 = 0x400;
/// What fills both stacks before an image starts.
const UNUSED: u32 = 0xa5a5_a5a5;

/// The place that an image must give to one of its two stacks.
struct Stack {
    name: &'static str,
    place: Range<u32>,
}

impl Stack {
    const fn reserve(&self) -> Range<u32> {
        self.place.start..self.place.start + STACK_RESERVE
    }

    fn overflow(&self) -> String {
        let Self { name, .. } = self;
        format!("the {name} has fewer than {STACK_RESERVE} bytes left")
    }

    fn check_pointer(&self, pointer: u32) -> Result<(), String> {
        let Self { name, place } = self;
        if pointer > place.end {
            Err(format!(
                "the stack pointer {pointer:#010x} lies above the {name}"
            ))
        } else if pointer < self.reserve().end {
            Err(self.overflow())
        } else {
            Ok(())
        }
    }
}

/// The two stack pointers that an image finds.
#[derive(Clone, Copy, Debug)]
struct StackPointers {
    main: u32,
    interrupts: u32,
}

impl StackPointers {
    const fn of(cpu: &Cpu) -> Self {
        Self {
            main: cpu.sp,
            interrupts: cpu.ssp,
        }
    }

    /// Returns whether the image has named the stack of its interrupts, which it does
    /// before it names the main stack.
    ///
    /// # Errors
    ///
    /// Returns a description of a place that is neither the one that the image found
    /// nor the one that the checks know.
    fn are_replaced(self, cpu: &Cpu) -> Result<bool, String> {
        let end = INTERRUPT_STACK.place.end;
        if cpu.ssp == end {
            Ok(true)
        } else if cpu.ssp == self.interrupts {
            Ok(false)
        } else {
            Err(format!(
                "the {} starts at {:#010x}, and the checks know only one that starts at {end:#010x}",
                INTERRUPT_STACK.name, cpu.ssp
            ))
        }
    }

    /// Checks the stack pointer that is in use.
    fn check(self, cpu: &Cpu) -> Result<(), String> {
        if !self.are_replaced(cpu)? || cpu.user && cpu.sp == self.main {
            return Ok(());
        }
        let stack = if cpu.user {
            MAIN_STACK
        } else {
            INTERRUPT_STACK
        };
        stack.check_pointer(cpu.sp)
    }
}

/// Why [`Board::run`] returned.
#[derive(Clone, Debug)]
pub(crate) enum Stop {
    /// The instructions are used up.
    Budget,
    /// The first processor waited, and some time passed without its instructions.
    Waited,
    /// The image has asked for a reset of the cores. The board carries no such reset out.
    CoreReset {
        /// What the ROM would find.
        state: State,
        /// Whether an interrupt could still have come before the reset.
        interrupts_enabled: bool,
    },
    /// The chip is about to reset. [`Board::reset`] carries the reset out.
    ResetDue,
}

/// The state of the processor at the first instruction of a routine.
pub(crate) struct Call {
    entry: u32,
    /// The arguments come first.
    pub(crate) registers: [u32; 16],
    stack: u32,
    back: u32,
}

/// An emulated FM-1 with one device image.
pub(crate) struct Board {
    cpu: Cpu,
    cpu1: Option<Cpu1>,
    bus: BoardBus,
    ticked: bool,
    steps_singly: bool,
    /// How many cycles each instruction of the first processor takes, apart from the switch of
    /// the clock. More than one gives a slower processor beside a crystal of the same speed.
    pub(crate) pace: u32,
    /// Whether the second processor runs in a time of its own and not beside each instruction.
    paces_cpu1: bool,
    /// The address of the last single step.
    stepped: Option<u32>,
    /// Where the second processor was at each step during the last [`step_in_time`](Self::step_in_time).
    second_places: Vec<u32>,
    found: StackPointers,
    flash: Vec<u8>,
}

impl Board {
    /// Creates a board that has just been switched on, with `image` in its flash
    /// window and a processor clock of `mhz`.
    pub(crate) fn power_on(image: &[u8], mhz: u32) -> Self {
        let saves = names_feature(image, "store");
        if saves || names_feature(image, "store-read") {
            let facts = Facts::fm1(0);
            let port = FlashPort::new(VARIANT, facts.status);
            let memory = chip(image, size_of_image(image));
            let use_of_chip = if saves {
                Use::SavesProjects
            } else if names_feature(image, "store-sector") {
                Use::WritesSector
            } else {
                Use::ReadsAtStart
            };
            let store = StoreBoard::new(facts, use_of_chip, port, memory);
            return Self::power_on_with_store(image, mhz, store);
        }
        Self::power_on_with_header(&[ERASED; ENTRY_OFFSET as usize], image, mhz)
    }

    /// Creates a board as [`power_on`](Self::power_on) does, with other bytes than erased ones
    /// before the image.
    fn power_on_with_header(header: &[u8; ENTRY_OFFSET as usize], image: &[u8], mhz: u32) -> Self {
        let mut window = header.to_vec();
        window.extend_from_slice(image);
        let options = Options {
            jit: true,
            mhz: mhz.into(),
            ..Options::default()
        };
        let entry = FLASH_WINDOW + u32::from(ENTRY_OFFSET);
        let Machine { cpu, mut soc, .. } = Machine::from_image(window, entry, &options);
        soc.take_boot(&cpu);
        for address in (INTERRUPT_STACK.place.start..MAIN_STACK.place.end).step_by(4) {
            soc.write32(address, UNUSED);
        }
        Self {
            found: StackPointers::of(&cpu),
            cpu,
            cpu1: None,
            flash: soc.flash.mem.clone(),
            bus: BoardBus::new(soc),
            ticked: false,
            steps_singly: false,
            pace: 1,
            paces_cpu1: false,
            stepped: None,
            second_places: Vec::new(),
        }
    }

    /// Creates a board whose flash chip the image may write. The window shows the header
    /// and the image from `store`.
    pub(crate) fn power_on_with_store(image: &[u8], mhz: u32, mut store: StoreBoard) -> Self {
        let mut header = [ERASED; ENTRY_OFFSET as usize];
        for (byte, stored) in header.iter_mut().zip(&store.memory[APPLICATION_START..]) {
            *byte = *stored ^ KEY;
        }
        let mut board = Self::power_on_with_header(&header, image, mhz);
        store.set_up(&mut board.bus.soc);
        board.bus.store = Some(Box::new(store));
        board
    }

    pub(crate) const fn cpu(&mut self) -> &mut Cpu {
        &mut self.cpu
    }

    pub(crate) const fn soc(&self) -> &Soc {
        &self.bus.soc
    }

    pub(crate) const fn bus(&mut self) -> &mut BoardBus {
        &mut self.bus
    }

    /// Starts the second processor, as an image would.
    pub(crate) fn start_cpu1(&mut self, program: Program) {
        self.cpu1 = Some(self.bus.start_cpu1(program));
    }

    /// Sends the second processor to its exception entry. Returns `false` if none runs.
    pub(crate) fn crash_cpu1(&mut self) -> bool {
        let Self { cpu1, bus, .. } = self;
        cpu1.as_mut().is_some_and(|cpu1| cpu1.crash(&mut bus.soc))
    }

    /// Returns whether the flash of the emulator has changed, which the store board stands in
    /// for.
    pub(crate) fn emulator_flash_has_changed(&self) -> bool {
        self.soc().flash.revision != 0 || self.soc().flash.mem != self.flash
    }

    /// Returns whether the image has erased or programmed flash that it may not.
    pub(crate) fn flash_has_changed(&self) -> bool {
        self.emulator_flash_has_changed()
            || self
                .bus
                .store
                .as_ref()
                .is_some_and(|store| store.has_changed())
    }

    /// Runs `instructions` instructions, or fewer when a reset comes due or the first processor
    /// waits, and then
    /// checks that the image has left the reserve of both stacks unused.
    ///
    /// # Errors
    ///
    /// Returns a description of what the processor could not do, of the guard
    /// that it tripped, or of the stack that is almost full.
    pub(crate) fn run(&mut self, instructions: u32) -> Result<Stop, String> {
        let stop = self.advance(instructions)?;
        self.check_reserves()?;
        Ok(stop)
    }

    /// Runs like [`run`](Self::run) and checks only the stack pointer, whenever the
    /// processor comes back from compiled code and after each single step.
    fn advance(&mut self, instructions: u32) -> Result<Stop, String> {
        let Self {
            cpu,
            cpu1,
            bus,
            ticked,
            steps_singly,
            pace,
            paces_cpu1,
            stepped,
            found,
            ..
        } = self;
        let mut left = instructions;
        while left > 0 {
            if core::mem::take(ticked) || bus.soc.tick() {
                bus.advance();
            }
            if bus.soc.reset_due() {
                return Ok(Stop::ResetDue);
            }
            if !*steps_singly && Self::waits_for_time(cpu, bus) {
                let longest = bus.soc.periph.hz / LONGEST_SKIPS_PER_S;
                let mut passed = bus.soc.tick_room().clamp(1, longest);
                if let Some(cpu1) = Self::beside(cpu1, bus) {
                    passed = cpu1.run_or_rest(&mut bus.soc, passed, bus.cpu1_rules)?;
                }
                bus.soc.add_ticks(passed);
                return bus.misuse().map_or(Ok(Stop::Waited), Err);
            }
            cpu0_between(cpu, &mut bus.soc);
            bus.clock.check_instruction(&mut bus.soc, cpu);
            let is_watching = bus.is_watching();
            if let Some(store) = &mut bus.store {
                store.check_instruction(&mut bus.soc, cpu);
            }
            let fault = |error, pc: u32, bus: &BoardBus| {
                let fault = format!("{error:?} at pc {pc:#010x}");
                match bus.misuse() {
                    Some(misuse) => format!("{misuse}, then {fault}"),
                    None => fault,
                }
            };
            let (mut ran, due) = if *steps_singly || bus.clock.is_switching() || is_watching {
                (0, false)
            } else {
                let turn = match cpu1 {
                    Some(cpu1) if cpu1.waits() => left.min(INSTRUCTIONS_PER_WAITING_TURN),
                    Some(_) => left.min(INSTRUCTIONS_PER_TURN),
                    None => left,
                };
                cpu.run_fast(bus, turn).unwrap_or((0, false))
            };
            *ticked = due;
            if ran == 0 {
                *stepped = Some(cpu.pc);
                if let Err(error) = cpu.step(bus) {
                    let [low, high] = [0, 2].map(|place| bus.read16(cpu.pc + place));
                    if !special::execute(cpu, u32::from(high) << 16 | u32::from(low)) {
                        return Err(fault(error, cpu.pc, bus));
                    }
                }
                ran = 1;
            }
            left = left.saturating_sub(ran);
            if *pace > 1 && bus.clock.is_measured() {
                let more = u64::from(ran) * u64::from(*pace - 1);
                bus.soc.add_ticks(more.min(bus.soc.tick_room()));
            }
            found.check(cpu)?;
            if let Some(misuse) = bus.misuse() {
                return Err(misuse);
            }
            if let Some(state) = bus.take_core_reset() {
                return Ok(Stop::CoreReset {
                    state,
                    interrupts_enabled: cpu.ie,
                });
            }
            if core::mem::take(&mut cpu.pc_trip) {
                return Err("the processor left the code of the image".to_owned());
            }
            if bus.soc.dbg_cause != 0 {
                return Err(format!("a guard tripped, cause {:#x}", bus.soc.dbg_cause));
            }
            if core::mem::take(&mut bus.soc.cpu1_release) && !bus.cpu1_rules.image_may_start {
                return Err("the image started the second processor".to_owned());
            }
            if let Some(entry) = bus.take_cpu1_start()
                && !bus.cpu1_rules.never_starts
            {
                *cpu1 = Some(Cpu1::at(&mut bus.soc, entry, bus.cpu1_rules));
            }
            if !*paces_cpu1 {
                Self::run_beside(cpu1, bus, ran)?;
            }
        }
        Ok(Stop::Budget)
    }

    /// Runs the second processor for as many instructions as the first one has just run. It may
    /// not use the flash while the window is off.
    fn run_beside(cpu1: &mut Option<Cpu1>, bus: &mut BoardBus, ran: u32) -> Result<(), String> {
        let is_window_off = bus.is_window_off();
        let Some(cpu1) = Self::beside(cpu1, bus) else {
            return Ok(());
        };
        cpu1.watches_flash = is_window_off;
        cpu1.run(&mut bus.soc, ran, bus.cpu1_rules)?;
        let use_of_flash = is_window_off.then(|| cpu1.use_of_flash(&mut bus.soc));
        use_of_flash.flatten().map_or(Ok(()), Err)
    }

    /// Returns the second processor for its next turn, in which it sees TIMER4 as the first one
    /// does.
    fn beside<'a>(cpu1: &'a mut Option<Cpu1>, bus: &BoardBus) -> Option<&'a mut Cpu1> {
        let cpu1 = cpu1.as_mut()?;
        cpu1.timer4 = bus.timer4;
        Some(cpu1)
    }

    /// Returns whether the first processor changes nothing until the next event of the chip,
    /// because it has stopped or stands at a jump to itself with no interrupt to take. While the
    /// flash window is off, it never counts as waiting, because each step of the second processor
    /// is checked then.
    fn waits_for_time(cpu: &Cpu, bus: &mut BoardBus) -> bool {
        if bus.clock.processor_is_halted() || bus.clock.is_switching() {
            return bus.clock.processor_is_halted();
        }
        !(bus.is_window_off() || cpu.ie && bus.soc.irq_pending())
            && cpu.pair_pending.is_none()
            && cpu.pred_skips.is_empty()
            && cpu.rep_end == 0
            && cpu.hold_irq == 0
            && bus.soc.read16(cpu.pc) == JUMP_TO_ITSELF
    }

    /// Finds a write to a reserve that no check of the stack pointer has seen.
    pub(crate) fn check_reserves(&mut self) -> Result<(), String> {
        if !self.found.are_replaced(&self.cpu)? {
            return Ok(());
        }
        for stack in [MAIN_STACK, INTERRUPT_STACK] {
            let is_unused = |address| self.bus.soc.read32(address) == UNUSED;
            if !stack.reserve().step_by(4).all(is_unused) {
                return Err(stack.overflow());
            }
        }
        Ok(())
    }

    /// Returns how many bytes of the main stack and of the stack of the interrupts the image
    /// has written so far.
    pub(crate) fn used_stacks(&mut self) -> [u32; 2] {
        [MAIN_STACK, INTERRUPT_STACK].map(|stack| {
            let mut words = stack.place.clone().step_by(4);
            let deepest = words.find(|address| self.bus.soc.read32(*address) != UNUSED);
            deepest.map_or(0, |address| stack.place.end - address)
        })
    }

    /// Runs one instruction, checks the stack pointer, and adds the cost of the
    /// instruction to `meter`. An interrupt that comes first makes it the one at the start
    /// of the handler.
    ///
    /// # Errors
    ///
    /// Returns a description as [`run`](Self::run) does, or for a reset.
    pub(crate) fn step(&mut self, meter: &mut Meter) -> Result<(), String> {
        self.stepped = None;
        self.steps_singly = true;
        let stop = self.advance(1);
        self.steps_singly = false;
        self.meter_step(stop?, meter)
    }

    /// Adds the cost of the last single step to `meter`.
    fn meter_step(&mut self, stop: Stop, meter: &mut Meter) -> Result<(), String> {
        match (stop, self.stepped) {
            (Stop::Waited, _) | (Stop::Budget, None) => Ok(()),
            (Stop::Budget, Some(address)) => meter.add(address, self.cpu.pc, || {
                (0..3).fold(0, |window, place| {
                    let half = self.bus.read16(address + 2 * place);
                    window | u64::from(half) << (16 * place)
                })
            }),
            (Stop::CoreReset { .. } | Stop::ResetDue, _) => {
                Err("the image reset the chip".to_owned())
            }
        }
    }

    /// Returns the call of a routine whose first instruction comes next.
    pub(crate) fn this_call(&self) -> Call {
        Call {
            entry: self.cpu.pc,
            registers: self.cpu.regs,
            stack: self.cpu.sp,
            back: self.cpu.rets,
        }
    }

    /// Runs a routine from its first instruction to its end, and returns its result.
    pub(crate) fn call(&mut self, call: &Call) -> Result<u32, String> {
        self.cpu.pc = call.entry;
        self.cpu.regs = call.registers;
        self.cpu.sp = call.stack;
        self.cpu.rets = call.back;
        while self.cpu.pc != call.back {
            self.next_instruction()?;
        }
        self.check_reserves()?;
        Ok(self.cpu.regs[0])
    }

    /// Runs one instruction while the runner watches a store. It checks only the stack pointer,
    /// so the caller checks the reserves of the stacks at the end.
    pub(crate) fn next_instruction(&mut self) -> Result<(), String> {
        match self.advance(1)? {
            Stop::Budget => Ok(()),
            stop => Err(format!("the routine ends with {stop:?}")),
        }
    }

    /// Runs one instruction like [`step`](Self::step), and lets the time pass that it takes
    /// by the model `time`.
    ///
    /// # Errors
    ///
    /// Returns a description as [`step`](Self::step) does.
    pub(crate) fn step_in_time(&mut self, time: &mut ChipTime) -> Result<(), String> {
        let before = self.bus.soc.periph.cycles;
        self.bus.flash_reads.get_or_insert_default().clear();
        self.bus.questions_for_work = 0;
        self.stepped = None;
        self.second_places.clear();
        self.steps_singly = true;
        self.paces_cpu1 = true;
        let stop = self.advance(1);
        self.steps_singly = false;
        self.paces_cpu1 = false;
        let is_interrupted = !self.cpu.user;
        let reads = self.bus.flash_reads.take().unwrap_or_default();
        self.meter_step(stop?, &mut time.first.meter)?;
        if let Some(address) = self.stepped {
            let in_flash = is_in_flash(address).then_some((address, time.first.meter.end() - 1));
            let passed = time.pass(in_flash, &reads, is_interrupted);
            self.bus.soc.add_ticks(passed);
        }
        self.bus.flash_reads = Some(reads);
        let passed = self.bus.soc.periph.cycles - before;
        self.follow_with_cpu1(time, passed)
    }

    fn follow_with_cpu1(&mut self, time: &mut ChipTime, passed: u64) -> Result<(), String> {
        let Self {
            cpu1,
            bus,
            second_places,
            ..
        } = self;
        let Some(cpu1) = Self::beside(cpu1, bus) else {
            return Ok(());
        };
        time.note_work(Cpu1::is_at_work(&mut bus.soc), bus.questions_for_work > 0);
        time.follow(passed);
        while time.is_behind() {
            second_places.push(cpu1.place());
            cpu1.step_in_time(&mut bus.soc, bus.cpu1_rules, time)?;
        }
        Ok(())
    }

    /// Returns the address of the last instruction that ran alone, and whether it belonged to
    /// an interrupt.
    pub(crate) fn last_step(&self) -> Option<(u32, bool)> {
        Some((self.stepped?, !self.cpu.user))
    }

    /// Returns where the second processor was at each step that it took beside the last
    /// instruction of the first one.
    pub(crate) fn second_places(&self) -> &[u32] {
        &self.second_places
    }

    /// Returns the pointer of the main stack, or `None` during an interrupt, which has a
    /// stack of its own.
    pub(crate) fn main_stack_pointer(&self) -> Option<u32> {
        self.cpu.user.then_some(self.cpu.sp)
    }

    /// Carries out the reset that is due. RAM keeps its contents, and TIMER4 stops and keeps its
    /// count. The second processor is held again, unless the rules let it run on.
    ///
    /// # Errors
    ///
    /// Returns a description of what a second processor that runs on could not do.
    pub(crate) fn reset(&mut self) -> Result<(), String> {
        let runs_on = self.bus.cpu1_rules.runs_through_resets && !Cpu1::is_held(&mut self.bus.soc);
        let count = self.bus.read32(TIMER4_COUNT);
        self.bus.soc.chip_reset(&mut self.cpu);
        self.bus.reset(count);
        let BoardBus { soc, store, .. } = &mut self.bus;
        if let Some(store) = store {
            store.reset(soc);
        }
        if runs_on {
            Cpu1::run_on(&mut self.bus.soc);
            let rules = self.bus.cpu1_rules;
            if rules.bootloader_holds
                && let Some(cpu1) = Self::beside(&mut self.cpu1, &self.bus)
            {
                cpu1.hold_in_bootloader(&mut self.bus.soc, rules)?;
            }
        } else {
            self.cpu1 = None;
        }
        self.ticked = false;
        Ok(())
    }
}
