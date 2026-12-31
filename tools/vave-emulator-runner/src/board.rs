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
    bus::{BoardBus, RAM, State, is_in_flash, window},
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
pub(crate) const STACK_RESERVE: u32 = 0x400;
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

/// Checks that no guard has tripped, and that the image has not started the second processor
/// against the rules.
fn check_guards(cpu: &mut Cpu, bus: &mut BoardBus) -> Result<(), String> {
    if core::mem::take(&mut cpu.pc_trip) {
        return Err("the processor left the code of the image".to_owned());
    }
    if bus.soc.dbg_cause != 0 {
        return Err(format!("a guard tripped, cause {:#x}", bus.soc.dbg_cause));
    }
    if core::mem::take(&mut bus.soc.cpu1_release) && !bus.cpu1_rules.image_may_start {
        return Err("the image started the second processor".to_owned());
    }
    Ok(())
}

/// How the board runs an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// In compiled blocks, with the second processor beside the first one.
    Blocks,
    /// One instruction at a time, with the second processor beside the first one.
    Single,
    /// One instruction at a time, while the second processor has a time of its own.
    Apart,
}

/// What is known of the second processor until a register changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Second {
    Unknown,
    /// Nothing holds it.
    Runs,
    /// Nothing holds it, and it waits without work until the RAM changes.
    Waits,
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
    mode: Mode,
    /// How many cycles each instruction of the first processor takes, apart from the switch of
    /// the clock. More than one gives a slower processor beside a crystal of the same speed.
    pub(crate) pace: u32,
    /// Nothing but the time can stop the image or interrupt it before it uses a device, which
    /// saves most checks after a single step.
    is_undisturbed: bool,
    second: Second,
    /// The number of writes to the marked words of the RAM when the reserves of both stacks were
    /// last found unused. The emulator marks code in this way, and counts these writes.
    unused_at: Option<u64>,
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
            mode: Mode::Blocks,
            pace: 1,
            is_undisturbed: false,
            second: Second::Unknown,
            unused_at: None,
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

    /// Returns whether the emulated time has come to `ms`, without the division of a clock that
    /// is read after every instruction.
    pub(crate) const fn has_reached(&self, ms: u64) -> bool {
        let periph = &self.bus.soc.periph;
        periph.cycles * 1000 >= ms * periph.hz
    }

    pub(crate) const fn bus(&mut self) -> &mut BoardBus {
        self.is_undisturbed = false;
        self.second = Second::Unknown;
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
            mode,
            pace,
            is_undisturbed,
            second,
            stepped,
            found,
            ..
        } = self;
        let is_alone = *mode == Mode::Apart || *mode == Mode::Single && cpu1.is_none();
        *is_undisturbed &= is_alone;
        let mut left = instructions;
        while left > 0 {
            if core::mem::take(ticked) || bus.soc.tick() {
                bus.advance();
                *is_undisturbed = false;
                *second = Second::Unknown;
            }
            let was_undisturbed = *is_undisturbed && !bus.has_raised_fault();
            if was_undisturbed {
                bus.soc.periph.in_isr = !cpu.irq_levels.is_empty();
            } else {
                if bus.soc.reset_due() {
                    return Ok(Stop::ResetDue);
                }
                if *mode == Mode::Blocks && Self::waits_for_time(cpu, bus) {
                    return Self::let_time_pass(cpu1, bus);
                }
                cpu0_between(cpu, &mut bus.soc);
                bus.clock.check_instruction(&mut bus.soc, cpu);
            }
            let is_watching = bus.check_for_store(cpu);
            let fault = |error, pc: u32, bus: &BoardBus| {
                let fault = format!("{error:?} at pc {pc:#010x}");
                match bus.misuse() {
                    Some(misuse) => format!("{misuse}, then {fault}"),
                    None => fault,
                }
            };
            let must_step = *mode != Mode::Blocks || is_watching;
            let (mut ran, due) = if must_step || bus.clock.is_switching() {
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
            if was_undisturbed && !bus.used.devices && !bus.has_raised_fault() {
                continue;
            }
            if let Some(misuse) = bus.misuse() {
                return Err(misuse);
            }
            if let Some(state) = bus.take_core_reset() {
                return Ok(Stop::CoreReset {
                    state,
                    interrupts_enabled: cpu.ie,
                });
            }
            check_guards(cpu, bus)?;
            if let Some(entry) = bus.take_cpu1_start()
                && !bus.cpu1_rules.never_starts
            {
                *cpu1 = Some(Cpu1::at(&mut bus.soc, entry, bus.cpu1_rules));
            }
            if *mode != Mode::Apart {
                Self::run_beside(cpu1, bus, ran)?;
            }
            if core::mem::take(&mut bus.used.devices) {
                *second = Second::Unknown;
            }
            *is_undisturbed = is_alone && !bus.may_disturb_soon();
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

    /// Lets some time pass while the first processor waits.
    fn let_time_pass(cpu1: &mut Option<Cpu1>, bus: &mut BoardBus) -> Result<Stop, String> {
        let longest = bus.soc.periph.hz / LONGEST_SKIPS_PER_S;
        let mut passed = bus.soc.tick_room().clamp(1, longest);
        if let Some(cpu1) = Self::beside(cpu1, bus) {
            passed = cpu1.run_or_rest(&mut bus.soc, passed, bus.cpu1_rules)?;
        }
        bus.soc.add_ticks(passed);
        bus.misuse().map_or(Ok(Stop::Waited), Err)
    }

    /// Finds a write to a reserve that no check of the stack pointer has seen.
    pub(crate) fn check_reserves(&mut self) -> Result<(), String> {
        if !self.found.are_replaced(&self.cpu)? {
            return Ok(());
        }
        let ram = &mut self.bus.soc.ram;
        if self.unused_at == Some(ram.code_writes) {
            return Ok(());
        }
        for stack in [MAIN_STACK, INTERRUPT_STACK] {
            let Range { start, end } = stack.reserve();
            ram.mark_code(start - RAM.start, end - RAM.start);
            let mut words = (start..end).step_by(4);
            if words.any(|address| ram.read32(address - RAM.start) != UNUSED) {
                return Err(stack.overflow());
            }
        }
        self.unused_at = Some(ram.code_writes);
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
        self.mode = Mode::Single;
        let stop = self.advance(1);
        self.mode = Mode::Blocks;
        if let Some(address) = self.address_of_step(&stop?)? {
            meter.add(address, self.cpu.pc, || window(&mut self.bus, address))?;
        }
        Ok(())
    }

    /// Returns where the last single step ran an instruction, if it ran one.
    fn address_of_step(&self, stop: &Stop) -> Result<Option<u32>, String> {
        match stop {
            Stop::Budget | Stop::Waited => Ok(self.stepped),
            Stop::CoreReset { .. } | Stop::ResetDue => Err("the image reset the chip".to_owned()),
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
        self.mode = Mode::Apart;
        let stop = self.advance(1);
        self.mode = Mode::Blocks;
        let is_interrupted = !self.cpu.user;
        let reads = self.bus.flash_reads.take().unwrap_or_default();
        if let Some(address) = self.address_of_step(&stop?)? {
            let meter = &mut time.first.meter;
            meter.add(address, self.cpu.pc, || window(&mut self.bus, address))?;
            let in_flash = is_in_flash(address).then_some((address, time.first.meter.end() - 1));
            let passed = time.pass(in_flash, reads.iter().copied(), is_interrupted);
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
            is_undisturbed,
            second,
            ..
        } = self;
        let Some(cpu1) = Self::beside(cpu1, bus) else {
            return Ok(());
        };
        let has_written = core::mem::take(&mut bus.used.writes);
        if *second == Second::Waits && !has_written {
            if passed > 0 {
                second_places.push(cpu1.place());
            }
            time.follow_at_rest(passed);
            return Ok(());
        }
        let is_at_work = Cpu1::is_at_work(&mut bus.soc);
        let was_waiting = cpu1.waits();
        time.note_work(is_at_work, bus.questions_for_work > 0);
        time.follow(passed);
        let mut may_run = *second != Second::Unknown;
        while time.is_behind() {
            second_places.push(cpu1.place());
            may_run = cpu1.step_in_time(&mut bus.soc, bus.cpu1_rules, time, may_run)?;
        }
        may_run &= !core::mem::take(&mut cpu1.has_used_devices);
        *is_undisturbed &= may_run;
        let waits = !is_at_work && was_waiting && cpu1.waits() && time.is_level();
        *second = match (may_run, waits) {
            (false, _) => Second::Unknown,
            (true, false) => Second::Runs,
            (true, true) => Second::Waits,
        };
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
        self.is_undisturbed = false;
        self.second = Second::Unknown;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use core::hash::Hasher as _;
    use std::hash::DefaultHasher;

    use fm1_core::Bus as _;
    use fm1_soc::p33::P33;

    use vave_hal::{Facts, simulated::FlashPort, store_range::STORE};

    use super::{Board, Mode, Second};
    use crate::{
        bus::{ACCESS_TOGGLE, FLASH_CONTROL, INTERRUPT_CONFIGURATION},
        cost::Meter,
        cpu1::{CPU1_CONTROL, EXCEPTION_VECTOR, FINISHED_WORK, REQUESTED_WORK, Rules},
        image_code::{DIVIDERS, ENDLESS_LOOP, HELD, chip_time, constant, start_writes, store},
        machine::{ENTRY_OFFSET, FLASH_WINDOW, NOMINAL_MHZ},
        store_board::{PORT_D_OUTPUT, StoreBoard, Use, VARIANT, chip, size_of_image},
        unit::{TIMER4_CONTROL, TIMER4_COUNT},
    };

    /// `r6 = r4`
    const MOVE: [u8; 2] = [0x46, 0x16];
    /// `if (--r5 != 0) goto -6`, over one instruction of 2 bytes.
    const REPEAT: [u8; 4] = [0x05, 0xea, 0xfd, 0xff];
    const FAULTS_ENABLE: u32 = 0x01ee_e340;
    const CORE_RESET: u32 = 0x1_0000;
    /// The bit of the register `icfg` without which no interrupt comes.
    const ALL_PRIORITIES: u32 = 1 << 8;

    fn moves(count: usize) -> Vec<u8> {
        MOVE.repeat(count)
    }

    fn address_after(code: &[u8]) -> u32 {
        FLASH_WINDOW + u32::from(ENTRY_OFFSET) + u32::try_from(code.len()).unwrap()
    }

    /// What can be seen of a run: the address and the end of each step, and the first fault.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Trace {
        steps: Vec<(Option<u32>, u64)>,
        fault: Option<String>,
    }

    /// Runs an image one instruction at a time, and asks the chip for everything before each one
    /// if `checks_all` is set.
    fn trace(image: &[u8], steps: usize, checks_all: bool) -> Trace {
        let mut board = Board::power_on(image, NOMINAL_MHZ);
        board.bus.soc.strict_align = true;
        board.cpu.sreg_store[0] = ALL_PRIORITIES;
        let mut meter = Meter::default();
        let mut trace = Trace::default();
        while trace.steps.len() < steps && trace.fault.is_none() {
            if checks_all {
                board.bus();
            }
            trace.fault = board.step(&mut meter).err();
            trace.steps.push((board.stepped, board.soc().periph.cycles));
        }
        trace
    }

    /// Returns the trace of an image, which has to be the same with every check.
    fn same_trace(image: &[u8], steps: usize) -> Trace {
        let found = trace(image, steps, false);
        assert_eq!(found, trace(image, steps, true));
        found
    }

    #[test]
    fn whoever_changes_the_chip_from_outside_ends_what_is_known() {
        let mut board = Board::power_on(&moves(100), NOMINAL_MHZ);
        let mut meter = Meter::default();
        let changes: [fn(&mut Board); 2] = [
            |board| {
                board.bus();
            },
            |board| board.reset().unwrap(),
        ];
        for change in changes {
            for _ in 0..5 {
                board.step(&mut meter).unwrap();
            }
            assert!(board.is_undisturbed);
            board.second = Second::Runs;
            change(&mut board);
            assert!(!board.is_undisturbed);
            assert_eq!(board.second, Second::Unknown);
        }
    }

    #[test]
    fn whatever_can_stop_or_interrupt_an_image_soon_disturbs_it() {
        let changes: [fn(&mut Board); 5] = [
            |board| board.bus.soc.periph.exc_pending = true,
            |board| board.bus.soc.periph.ilat = 1,
            |board| board.bus.soc.pc_guard_dirty = true,
            |board| board.bus.set_power_register(P33::PR_PWR, 1 << 4),
            |board| board.bus.write32(0x1_000c, 0xc1),
        ];
        let is_disturbed_after = |change: fn(&mut Board)| {
            let mut board = Board::power_on(&moves(100), NOMINAL_MHZ);
            board.step(&mut Meter::default()).unwrap();
            assert!(board.is_undisturbed);
            change(&mut board);
            board.bus.may_disturb_soon()
        };
        assert!(!is_disturbed_after(|_| ()));
        for (number, change) in changes.into_iter().enumerate() {
            assert!(is_disturbed_after(change), "{number}");
        }
    }

    #[test]
    fn the_cause_of_a_fault_and_the_end_of_an_interrupt_are_seen_between_quiet_steps() {
        let mut board = Board::power_on(&moves(100), NOMINAL_MHZ);
        let mut meter = Meter::default();
        board.step(&mut meter).unwrap();
        assert!(board.is_undisturbed);
        board.bus.soc.periph.in_isr = true;
        board.step(&mut meter).unwrap();
        assert!(!board.soc().periph.in_isr);
        assert!(board.is_undisturbed);
        board.bus.soc.dbg_cause = 1;
        let fault = board.step(&mut meter).unwrap_err();
        assert!(fault.contains("a guard tripped"), "{fault}");
    }

    #[test]
    fn a_time_is_reached_when_the_clock_shows_it() {
        let mut board = Board::power_on(&ENDLESS_LOOP, NOMINAL_MHZ);
        let ms = u64::from(NOMINAL_MHZ) * 1_000;
        for cycles in [ms - 1, ms, 2 * ms - 1, 2 * ms, 2 * ms + 1] {
            board.bus.soc.periph.cycles = cycles;
            for limit in 0..4 {
                let is_reached = board.soc().periph.ms() >= limit;
                assert_eq!(board.has_reached(limit), is_reached, "{cycles} {limit}");
            }
        }
    }

    #[test]
    fn a_timer_4_that_stands_after_a_reset_shows_its_old_count() {
        let mut board = Board::power_on(&ENDLESS_LOOP, NOMINAL_MHZ);
        board.bus.soc.periph.skip_idle = false;
        board.bus.write32(TIMER4_CONTROL, 0);
        board.bus.write32(TIMER4_CONTROL, 1);
        board.bus.soc.periph.cycles += 1_000;
        let count = board.bus.read32(TIMER4_COUNT);
        assert_eq!(count, 100);
        board.reset().unwrap();
        board.bus.soc.write32(TIMER4_CONTROL, 0);
        board.bus.soc.periph.cycles += 1_000;
        assert_eq!(board.bus.read32(TIMER4_COUNT), count);
        board.bus.write32(TIMER4_CONTROL, 1);
        board.bus.soc.periph.cycles += 500;
        assert_eq!(board.bus.read32(TIMER4_COUNT), 50);
    }

    #[test]
    fn a_fault_after_undisturbed_steps_is_found_at_once() {
        let trip_guard = [
            store(0x01ee_e240, ACCESS_TOGGLE),
            store(FAULTS_ENABLE, 1 << 5),
            moves(20),
            store(0, 1),
        ];
        let forbidden_write = [moves(20), store(0x1_0008, DIVIDERS ^ 1)];
        let reset = [moves(20), store(CORE_RESET, 1 << 4)];
        for (code, expected) in [
            (trip_guard.concat(), "a guard tripped"),
            (forbidden_write.concat(), "clock or power register"),
            (reset.concat(), "reset the chip"),
        ] {
            let steps = 200;
            let trace = same_trace(&[&code[..], &moves(steps)].concat(), steps);
            let fault = trace.fault.unwrap();
            assert!(fault.contains(expected), "{fault}");
            let last = address_after(&code) - 2;
            assert_eq!(trace.steps.last().unwrap().0, Some(last), "{fault}");
        }
    }

    #[test]
    fn a_reset_of_the_chip_after_undisturbed_steps_is_found_at_once() {
        const CONTROL: u32 = 0x1_3e08;
        const DATA: u32 = 0x1_3e0c;
        /// `r2 = [r0+0]`
        const READ_BACK: [u8; 2] = [0x02, 0x60];
        let mut code = [store(INTERRUPT_CONFIGURATION, 0), store(CONTROL, 1)].concat();
        for byte in [0, 0xa0, 0x10] {
            code.extend(store(DATA, byte));
            code.extend(moves(5));
            code.extend(store(CONTROL, 0x11));
            code.extend(READ_BACK.repeat(3));
        }
        let trace = same_trace(&[&code[..], &moves(200)].concat(), 200);
        assert_eq!(trace.fault.as_deref(), Some("the image reset the chip"));
        assert_eq!(trace.steps.last().unwrap().0, None);
        assert!(trace.steps.len() < 60, "{}", trace.steps.len());
    }

    /// `sti`
    const UNMASK: [u8; 2] = [0x61, 0x00];
    /// `rti`
    const RETURN: [u8; 2] = [0x81, 0x00];
    const TIMER2_CONTROL: u32 = 0x1_0600;
    const TIMER2_PERIOD: u32 = 0x1_0608;
    const VECTORS: u32 = 0x01c7_fe00;

    /// An image whose TIMER2 interrupts it again and again, for the first time while the
    /// interrupts are masked. Also returns where it allows them, and its handler.
    fn interrupted() -> (Vec<u8>, u32, u32) {
        /// `cli`
        const MASK: [u8; 2] = [0x60, 0x00];
        /// `1: r2 = [r3+0]`, [`MOVE`], and `goto 1b`
        const POLL: [u8; 6] = [0x32, 0x60, 0x46, 0x16, 0xf7, 0x9d];
        let handler = [
            store(TIMER2_CONTROL, 1 | 1 << 14),
            moves(3),
            RETURN.to_vec(),
        ]
        .concat();
        let entry = address_after(&ENDLESS_LOOP);
        let jump = 0x80 | u8::try_from(handler.len() / 2).unwrap();
        let before = [
            vec![0x04, jump],
            handler,
            MASK.to_vec(),
            store(VECTORS + 4 * 6, entry),
            store(TIMER4_CONTROL, 1),
            store(TIMER2_PERIOD, 200),
            store(TIMER2_CONTROL, 1),
            store(INTERRUPT_CONFIGURATION, 0b0011 << 24),
            constant(3, TIMER4_COUNT),
            constant(5, 3_000),
            moves(1),
            REPEAT.to_vec(),
        ]
        .concat();
        let unmasked = address_after(&before);
        let image = [&before[..], &UNMASK, &POLL].concat();
        (image, unmasked, entry)
    }

    #[test]
    fn an_interrupt_comes_as_soon_as_it_may() {
        let (image, unmasked, handler) = interrupted();
        let trace = same_trace(&image, 20_000);
        assert_eq!(trace.fault, None);
        let places: Vec<u32> = trace.steps.iter().filter_map(|(place, _)| *place).collect();
        let allowed = places.iter().position(|place| *place == unmasked).unwrap();
        assert_eq!(places[allowed + 1], handler);
        let interrupts = places.iter().filter(|place| **place == handler).count();
        assert!(interrupts > 3, "{interrupts}");
    }

    #[test]
    fn an_exception_that_an_access_to_the_ram_raises_comes_at_once() {
        /// `r2 = [r0+0]`
        const READ: [u8; 2] = [0x02, 0x60];
        let handler = address_after(&[0; 2]);
        let code = [
            vec![0x04, 0x81],
            RETURN.to_vec(),
            store(VECTORS + 4, handler),
            store(INTERRUPT_CONFIGURATION, 0xf0),
            UNMASK.to_vec(),
            constant(0, 0x01c0_0001),
            moves(20),
            READ.to_vec(),
        ]
        .concat();
        let trace = same_trace(&[&code[..], &moves(50)].concat(), 40);
        let raised = trace
            .steps
            .iter()
            .position(|(place, _)| *place == Some(address_after(&code) - 2));
        assert_eq!(trace.steps[raised.unwrap() + 1].0, Some(handler));
    }

    /// The commands of an erase, as the driver sends them from RAM, between two parts in which it
    /// uses no device.
    fn erase() -> Vec<u8> {
        const SPI: u32 = 0x1_1c00;
        let send = |bytes: &[u8]| {
            let sent = bytes.iter().flat_map(|byte| {
                [
                    store(SPI, 1 << 14 | 1 << 3 | 0x21),
                    store(SPI + 8, u32::from(*byte)),
                ]
            });
            let sent = sent.collect::<Vec<_>>().concat();
            [
                store(PORT_D_OUTPUT, 0b1100),
                sent,
                store(PORT_D_OUTPUT, 0b1101),
            ]
            .concat()
        };
        let [low, middle, high, _] = STORE.start.to_le_bytes();
        [
            store(FLASH_CONTROL, 0),
            store(SPI + 4, 3),
            moves(5),
            send(&[0x06]),
            moves(5),
            send(&[0x20, high, middle, low]),
            moves(5),
        ]
        .concat()
    }

    #[test]
    fn a_use_of_the_flash_chip_ends_what_is_known() {
        /// `r2 = [r0+0]`
        const READ: [u8; 2] = [0x02, 0x60];
        /// `flushinv [r0]`
        const DISCARD: [u8; 2] = [0x30, 0x02];
        const ROUTINE: u32 = 0x01c5_0000;
        let set_exception_entry = store(EXCEPTION_VECTOR, ROUTINE);
        let look_at_second = [constant(0, CPU1_CONTROL), READ.to_vec()].concat();
        for begin in [set_exception_entry, look_at_second] {
            let discard = [constant(0, 0), DISCARD.to_vec()].concat();
            for work in [Vec::new(), erase()] {
                let erases = !work.is_empty();
                let routine = [&moves(10)[..], &begin, &moves(5), &work, &discard].concat();
                let run = |checks_all: bool| {
                    let facts = Facts::fm1(0);
                    let port = FlashPort::new(VARIANT, facts.status);
                    let image = [ENDLESS_LOOP; 2].concat();
                    let memory = chip(&image, size_of_image(&image));
                    let mut chip = StoreBoard::new(facts, Use::SavesProjects, port, memory);
                    chip.allow_writes();
                    chip.cut_in = Some(1);
                    let mut board = Board::power_on_with_store(&image, NOMINAL_MHZ, chip);
                    for (place, byte) in (ROUTINE..).zip(&routine) {
                        board.bus().soc.write8(place, *byte);
                    }
                    board.cpu.pc = ROUTINE;
                    board.mode = Mode::Single;
                    let mut quiet_steps = 0;
                    let fault = loop {
                        if checks_all {
                            board.bus();
                        }
                        quiet_steps += u32::from(board.is_undisturbed);
                        if let Err(fault) = board.advance(1) {
                            break fault;
                        }
                    };
                    assert_eq!(quiet_steps > 5, !checks_all, "{quiet_steps}");
                    let place = board.stepped;
                    let store = board.bus().store.as_mut().unwrap();
                    let cut = store.cut.take().map(|(_, memory, cycle)| {
                        let mut hasher = DefaultHasher::new();
                        hasher.write(&memory);
                        (hasher.finish(), cycle)
                    });
                    assert_eq!(cut.is_some(), erases);
                    (fault, place, store.begun_at.clone(), cut)
                };
                let found = run(false);
                assert!(
                    found.0.contains("discards the line 0x00000000"),
                    "{}",
                    found.0
                );
                let last = ROUTINE + u32::try_from(routine.len()).unwrap() - 2;
                assert_eq!(found.1, Some(last));
                assert_eq!(found, run(true));
            }
        }
    }

    /// The code of the second processor lies here, outside its cache.
    const WORKER: u32 = 0x01c5_0000;
    const FLAG: u32 = 0x01c7_f704;
    const SHARING: Rules = Rules {
        image_may_start: true,
        work_shares_ram: true,
        runs_through_resets: false,
        faults_reach_cpu0: false,
        misses_faults: false,
        never_starts: false,
        ignores_hold: false,
        stops_with_windows: false,
        stops_after: None,
        bootloader_holds: false,
    };

    #[test]
    fn compiled_code_of_the_second_processor_does_not_hide_a_write_to_the_reserve() {
        /// `ssp = 0x01c78000; sp = 0x01c7c000`
        const STACKS: [u8; 12] = [
            0xed, 0xff, 0x00, 0x80, 0xc7, 0x01, 0xee, 0xff, 0x00, 0xc0, 0xc7, 0x01,
        ];
        /// `1: [r0+0] = r1; r0 += r3; if (--r5 != 0) goto 1b; 2: goto 2b`
        const FILL_DOWN: [u8; 10] = [0x81, 0x60, 0x30, 0x18, 0x05, 0xea, 0xfc, 0xff, 0xf7, 0x9f];
        const FIRST: u32 = 0x01c7_b000;
        let fill_down_to = |last: u32| {
            let start = start_writes(WORKER).map(|(address, value)| store(address, value));
            let image = [&STACKS[..], &start.concat(), &moves(8), &[0xf7, 0x97]].concat();
            let mut board = Board::power_on(&image, NOMINAL_MHZ);
            board.bus().cpu1_rules = SHARING;
            let constants = [
                (0, FIRST),
                (3, 4_u32.wrapping_neg()),
                (5, (FIRST - last) / 4 + 1),
            ];
            let constants = constants.map(|(register, value)| constant(register, value));
            let worker = [constants.concat(), FILL_DOWN.to_vec()].concat();
            for (place, byte) in (WORKER..).zip(worker) {
                board.bus().soc.write8(place, byte);
            }
            let result = (0..40).try_for_each(|_| board.run(1_000).map(|_| ()));
            (result, board.bus().soc.read32(last))
        };
        assert_eq!(fill_down_to(0x01c7_8400), (Ok(()), 0));
        for last in [0x01c7_83fc, 0x01c7_83f8, 0x01c7_83f4] {
            let fault = fill_down_to(last).0.unwrap_err();
            assert!(fault.contains("the main stack has fewer"), "{fault}");
        }
    }

    /// The first processor lets the second one start, hands it a piece of work, asks for its end,
    /// wakes the other later with a flag, and holds it at the end.
    ///
    /// The second one waits for the flag, reads a device, and then tells the end of the
    /// work for ever.
    /// Its first instruction behind the wait starts while the first processor waits for a line
    /// of code.
    struct Pair {
        image: Vec<u8>,
        worker: Vec<u8>,
        /// Where the second processor reads the device.
        device: u32,
        /// The last instruction of the first one before the other is held.
        held: u32,
    }

    fn pair() -> Pair {
        /// `1: r2 = [r3+0]` and `if (r2 == 0) goto 1b`
        const WAIT: [u8; 4] = [0x32, 0x60, 0x72, 0x5e];
        /// `r2 = [r4+0]`
        const READ_DEVICE: [u8; 2] = [0x42, 0x60];
        /// `1: [r3+0] = r5` and `goto 1b`
        const WRITE: [u8; 4] = [0xb5, 0x60, 0xf7, 0x9e];
        let wait = [constant(3, FLAG), constant(4, TIMER4_COUNT), WAIT.to_vec()].concat();
        let end = [constant(3, FINISHED_WORK), constant(5, 1), WRITE.to_vec()].concat();
        let work = [&READ_DEVICE[..], &moves(40), &end].concat();
        let start = start_writes(WORKER).map(|(address, value)| store(address, value));
        let mut wake = [
            store(TIMER4_CONTROL, 1),
            start.concat(),
            moves(400),
            store(REQUESTED_WORK, 1),
            constant(0, FINISHED_WORK),
            vec![0x02, 0x60],
            moves(100),
        ]
        .concat();
        let flag = store(FLAG, 1);
        while !(address_after(&wake) + u32::try_from(flag.len()).unwrap()).is_multiple_of(64) {
            wake.extend(MOVE);
        }
        let hold = [
            vec![0xc0, 0xff],
            CPU1_CONTROL.to_le_bytes().to_vec(),
            vec![0x02, 0x60],
            store(0x01ee_e240, ACCESS_TOGGLE),
            store(FAULTS_ENABLE, 0),
            store(CPU1_CONTROL, HELD),
        ];
        let before = [wake, flag, moves(400), hold.concat()].concat();
        Pair {
            held: address_after(&before) - 2,
            device: WORKER + u32::try_from(wait.len()).unwrap(),
            image: [before, moves(400)].concat(),
            worker: [wait, work].concat(),
        }
    }

    /// What can be seen of both processors: the address and the end of each step of the first
    /// one, and where the second one was meanwhile.
    type PairStep = (Option<u32>, u64, Vec<u32>);

    /// Runs a [`Pair`] in the time of a chip, until some steps after the hold. It asks the chip
    /// for everything before each step if `checks_all` is set.
    fn trace_pair(pair: &Pair, checks_all: bool) -> (Vec<PairStep>, String) {
        let mut board = Board::power_on(&pair.image, NOMINAL_MHZ);
        board.bus().cpu1_rules = SHARING;
        for (place, byte) in (WORKER..).zip(&pair.worker) {
            board.bus().soc.write8(place, *byte);
        }
        let mut time = chip_time("32:8:64:lru");
        let mut trace = Vec::new();
        let mut held = None;
        while held.is_none_or(|held| trace.len() < held + 100) {
            assert!(
                trace.len() < 5_000,
                "the first processor never holds the other"
            );
            if checks_all {
                board.bus();
            }
            board.step_in_time(&mut time).unwrap();
            if board.second_places.contains(&pair.device) {
                assert!(!board.is_undisturbed);
            }
            let cycles = board.soc().periph.cycles;
            trace.push((board.stepped, cycles, board.second_places.clone()));
            if board.stepped == Some(pair.held) {
                held = Some(trace.len());
            }
        }
        (trace, format!("{:?}", time.take_work()))
    }

    #[test]
    fn both_processors_do_the_same_when_their_registers_are_asked_less_often() {
        let pair = pair();
        let (trace, work) = trace_pair(&pair, false);
        assert_eq!((trace.clone(), work), trace_pair(&pair, true));
        let find = |found: &dyn Fn(&PairStep) -> bool| trace.iter().position(found).unwrap();
        let worked = find(&|(_, _, second)| second.contains(&pair.device));
        assert_ne!(trace[worked].2.last(), Some(&pair.device));
        let held = find(&|(first, ..)| *first == Some(pair.held));
        assert!(worked < held);
        let mut rest = trace[held + 1..].iter().flat_map(|(_, _, second)| second);
        let place = rest.next().unwrap();
        assert!(rest.all(|other| other == place));
    }
}
