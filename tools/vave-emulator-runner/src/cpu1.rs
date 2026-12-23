//! The second processor, with programs that the scenarios run on it.

use fm1_core::{Bus as _, Cpu};
use fm1_soc::{Soc, machine::run_cpu1};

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

/// What the second processor does. No program ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    /// It loops and touches nothing.
    Idles,
    /// It writes over the boot record again and again.
    OverwritesRecord,
    /// It takes the hardware lock that both processors share, and keeps it.
    KeepsLock,
}

impl Program {
    pub(crate) const ALL: [Self; 3] = [Self::Idles, Self::OverwritesRecord, Self::KeepsLock];

    /// The machine code, which finds the address of the boot record in `r0` and
    /// the word to write in `r1`:
    ///
    /// - [`Idles`](Self::Idles): `1: goto 1b`
    /// - [`OverwritesRecord`](Self::OverwritesRecord): `1: [r0+0] = r1`, the same
    ///   for the offsets 4, 8, 12, and 16, and `goto 1b`
    /// - [`KeepsLock`](Self::KeepsLock): `lockset` and `1: goto 1b`
    const fn code(self) -> &'static [u8] {
        match self {
            Self::Idles => &[0xf7, 0x9f],
            Self::OverwritesRecord => &[
                0x81, 0x60, 0x81, 0x61, 0x81, 0x62, 0x81, 0x63, 0x81, 0x64, 0xf7, 0x9a,
            ],
            Self::KeepsLock => &[0x41, 0x00, 0xf7, 0x9f],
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
        let mut cpu = Cpu::new(PROGRAM_ADDRESS);
        cpu.core_id = 1;
        cpu.regs[0] = RECORD_ADDRESS;
        cpu.regs[1] = Self::WORD;
        soc.cpu1_running = true;
        soc.write32(CPU1_CONTROL, 0);
        Self(cpu)
    }

    /// Runs as many instructions as the first processor has run, unless the
    /// hold bit is set.
    pub(crate) fn run(&mut self, soc: &mut Soc, instructions: u32) -> Result<(), String> {
        if soc.read32(CPU1_CONTROL) & CPU1_HOLD == 0 {
            run_cpu1(&mut self.0, soc, instructions.into(), None)?;
        }
        Ok(())
    }
}
