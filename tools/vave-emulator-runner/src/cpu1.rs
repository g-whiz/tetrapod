//! The second processor, with programs that the scenarios run on it, and a start by the
//! image.

use fm1_core::{Bus as _, Cpu};
use fm1_soc::{Soc, machine::Core1Bus};

use crate::bus::RECORD_ADDRESS;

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
const EXCEPTION_VECTOR: u32 = 0x01c7_fe04;
const HIGHEST_PRIORITY: u8 = 7;

/// What the image may do with the second processor, and how the chip treats it where no
/// source settles the behaviour. By default, the image must not start it, a reset holds it,
/// and its faults stay its own.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rules {
    /// The image may start the processor, once after each reset.
    pub(crate) image_may_start: bool,
    /// A processor that is not held runs on through a reset.
    pub(crate) runs_through_resets: bool,
    /// A fault of the second processor raises an exception on the first one too.
    pub(crate) faults_reach_cpu0: bool,
}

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

/// The second processor after its start.
pub(crate) struct Cpu1(Cpu);

impl Cpu1 {
    /// The word that [`Program::OverwritesRecord`] writes.
    pub(crate) const WORD: u32 = 0x5a5a_5a5a;

    /// Releases the processor, which begins with `program`.
    pub(crate) fn start(soc: &mut Soc, program: Program) -> Self {
        for (address, byte) in (PROGRAM_ADDRESS..).zip(program.code()) {
            soc.write8(address, *byte);
        }
        let mut cpu1 = Self::at(soc, PROGRAM_ADDRESS);
        cpu1.0.regs[0] = RECORD_ADDRESS;
        cpu1.0.regs[1] = Self::WORD;
        soc.write32(CPU1_CONTROL, 0);
        cpu1
    }

    /// Returns the processor as the ROM hands it to the code at `entry`.
    pub(crate) fn at(soc: &mut Soc, entry: u32) -> Self {
        let mut cpu = Cpu::new(entry);
        cpu.core_id = 1;
        soc.cpu1_running = true;
        Self(cpu)
    }

    /// Lets the processor run on after a reset, which the emulator ends with a held one.
    pub(crate) fn run_on(soc: &mut Soc) {
        soc.cpu1_running = true;
        soc.write32(CPU1_CONTROL, 0);
    }

    pub(crate) fn is_held(soc: &mut Soc) -> bool {
        soc.read32(CPU1_CONTROL) & CPU1_HOLD != 0
    }

    /// Runs as many instructions as the first processor has run, unless the
    /// hold bit is set.
    pub(crate) fn run(
        &mut self,
        soc: &mut Soc,
        instructions: u32,
        rules: Rules,
    ) -> Result<(), String> {
        let mut left = instructions;
        while left > 0 && !Self::is_held(soc) && !soc.reset_due() && !soc.cpu1_idle {
            let causes = core::mem::take(&mut soc.emu_cause);
            let was_pending = soc.periph.exc_pending;
            let mut bus = Core1Bus {
                soc,
                budget: u64::from(left) + 1,
                until: None,
                spent: 0,
            };
            let ran = self.advance(&mut bus, left)?;
            left = left.saturating_sub(ran);
            let raised = core::mem::replace(&mut soc.emu_cause, causes);
            if raised != 0 {
                if !rules.faults_reach_cpu0 {
                    soc.periph.exc_pending = was_pending;
                }
                self.fault(soc, raised)?;
            }
            if core::mem::take(&mut soc.periph.core1_polls) || soc.waits[1].take().is_some() {
                break;
            }
        }
        Ok(())
    }

    /// Runs at least one instruction, and stops after one that raises an exception.
    fn advance(&mut self, bus: &mut Core1Bus<'_>, left: u32) -> Result<u32, String> {
        let Self(cpu) = self;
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
        let Self(cpu) = self;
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
        PROGRAM_ADDRESS, Program, Rules,
    };
    use crate::{
        board::Board,
        bus::{ACCESS_TOGGLE, BoardBus, INTERRUPT_CONFIGURATION},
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
        runs_through_resets: false,
        faults_reach_cpu0: false,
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
        board.run(1_000)?;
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
}
