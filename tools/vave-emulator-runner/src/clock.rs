//! The clock registers as the bootloader leaves them, and the watch over the
//! code that changes them.

use core::ops::Range;

use fm1_core::{Bus as _, Cpu};
use fm1_soc::Soc;

use crate::{
    bridge::Bridge,
    bus::INTERRUPT_CONFIGURATION,
    machine::{FLASH_WINDOW, FLASH_WINDOW_BYTES},
    unit::TIMER4_CONTROL,
};

pub(crate) const BUS_DIVIDERS: u32 = 0x1_0008;
pub(crate) const CLOCK_PATH: u32 = 0x1_000c;
const USB_CLOCK: u32 = 0x1_0010;
pub(crate) const CLOCK_SOURCE: u32 = 0x1_0014;
pub(crate) const MAIN_PLL_CONTROL: u32 = 0x1_19a0;
pub(crate) const MAIN_PLL_MULTIPLIER: u32 = 0x1_19a4;
pub(crate) const SECOND_PLL_CONTROL: u32 = 0x1_19a8;
pub(crate) const SECOND_PLL_MULTIPLIER: u32 = 0x1_19ac;
const ANALOG_CONTROL: u32 = 0x1_1900;
/// The registers of the flash controller and of SPI0, which reach the flash. No image writes to
/// them.
const FLASH_REGISTERS: [Range<u32>; 2] = [0x4_0200..0x4_0400, 0x1_1c00..0x1_1d00];

const USE_PLL: u32 = 1 << 8;
const SOURCE_FIELD: u32 = 0xff;
/// The bits of the other registers that a source names. The image must ignore
/// the rest and keep them.
const DIVIDER_FIELDS: u32 = 0x0003_0700;
pub(crate) const START_CPU1: u32 = 1 << 3;
const PATH_FIELDS: u32 = 0x1c2;
const SECOND_CONTROL_FIELDS: u32 = 0x0fc0_07ff;
const SECOND_MULTIPLIER_FIELDS: u32 = 0x07f7_ffff;
const AUDIO_SOURCE_FIELD: u32 = 0xf << 8;
const USB_SOURCE_FIELD: u32 = 0x3;
const ANALOG_OFF: u32 = 1 << 14;

/// The bus judges this register itself.
const CORE_RESET: u32 = 0x1_0000;
const SYSTEM_REGISTERS: Range<u32> = 0x1_0000..0x1_0020;
const ANALOG_REGISTERS: Range<u32> = 0x1_1900..0x1_1a00;

pub(crate) const RAM: Range<u32> = 0x01c0_0000..0x01c7_c000;
const FLASH: Range<u32> = FLASH_WINDOW..FLASH_WINDOW + FLASH_WINDOW_BYTES;

const CSYNC: u16 = 0x0020;

/// The writes of the switch.
pub(crate) const SWITCH_WRITES: usize = 5;
/// The time that the clock has to settle after its path changes.
const SETTLING_US: u64 = 20;
/// The switch follows a reset within this time, also when REC was tapped.
const BEFORE_SWITCH_MS: u64 = 1_500;
/// A switch that takes longer than this has stopped.
const SWITCH_MS: u64 = 20;

/// The seven registers that set the clock, in the order of their addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClockRegisters([(u32, u32); 7]);

impl ClockRegisters {
    /// What the V15 bootloader leaves, for 360 MHz. The upper bits of the source
    /// register belong to other clocks, and the image must keep them.
    pub(crate) const V15: Self = Self([
        (BUS_DIVIDERS, 0x0001_0200),
        (CLOCK_PATH, 0x1c1),
        (CLOCK_SOURCE, 0x0150_0006),
        (MAIN_PLL_CONTROL, 0x4540_0203),
        (MAIN_PLL_MULTIPLIER, 0x3f50_3026),
        (SECOND_PLL_CONTROL, 0x0940_022b),
        (SECOND_PLL_MULTIPLIER, 0x0750_310c),
    ]);

    /// What the V16 bootloader leaves, for 320 MHz.
    pub(crate) const V16: Self = Self::V15
        .with(CLOCK_SOURCE, 0x0150_0002)
        .with(SECOND_PLL_CONTROL, 0)
        .with(SECOND_PLL_MULTIPLIER, 0);

    pub(crate) const fn with(self, address: u32, value: u32) -> Self {
        let Self(mut registers) = self;
        let mut index = 0;
        while index < registers.len() {
            if registers[index].0 == address {
                registers[index].1 = value;
            }
            index += 1;
        }
        Self(registers)
    }

    /// Changes the bits `bits` of one register.
    pub(crate) fn with_changed_bits(self, address: u32, bits: u32) -> Self {
        Self(self.0.map(|(place, value)| {
            let changed = if place == address {
                value ^ bits
            } else {
                value
            };
            (place, changed)
        }))
    }

    /// Returns the states that differ from this one in one bit that a source
    /// names.
    pub(crate) fn with_each_named_bit_changed(self) -> impl Iterator<Item = Self> {
        [
            (BUS_DIVIDERS, DIVIDER_FIELDS),
            (CLOCK_PATH, PATH_FIELDS),
            (CLOCK_SOURCE, SOURCE_FIELD),
            (MAIN_PLL_CONTROL, u32::MAX),
            (MAIN_PLL_MULTIPLIER, u32::MAX),
            (SECOND_PLL_CONTROL, SECOND_CONTROL_FIELDS),
            (SECOND_PLL_MULTIPLIER, SECOND_MULTIPLIER_FIELDS),
        ]
        .into_iter()
        .flat_map(move |(address, fields)| {
            (0..u32::BITS)
                .map(|bit| 1 << bit)
                .filter(move |bit| fields & bit != 0)
                .map(move |bit| self.with_changed_bits(address, bit))
        })
    }

    /// Changes every bit that no source names, except the one that starts the
    /// second processor.
    pub(crate) fn with_other_reserved_bits(self) -> Self {
        [
            (BUS_DIVIDERS, DIVIDER_FIELDS | START_CPU1),
            (CLOCK_PATH, PATH_FIELDS),
            (CLOCK_SOURCE, SOURCE_FIELD | AUDIO_SOURCE_FIELD),
            (SECOND_PLL_CONTROL, SECOND_CONTROL_FIELDS),
            (SECOND_PLL_MULTIPLIER, SECOND_MULTIPLIER_FIELDS),
        ]
        .into_iter()
        .fold(self, |registers, (address, fields)| {
            registers.with_changed_bits(address, !fields)
        })
    }

    pub(crate) fn values(self) -> [u32; 7] {
        self.0.map(|(_, value)| value)
    }

    pub(crate) fn apply(self, soc: &mut Soc) {
        for (address, value) in self.0 {
            soc.write32(address, value);
        }
    }

    pub(crate) fn read(soc: &mut Soc) -> Self {
        Self(
            Self::V15
                .0
                .map(|(address, _)| (address, soc.read32(address))),
        )
    }
}

/// What goes wrong at one write of each switch, right after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disturbance {
    /// The counter of the crystal stops for good.
    StopsTimer4,
    /// The processor stops for good.
    StopsProcessor,
    /// The bus dividers change.
    ChangesDividers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// The image has not come to the end of the switch.
    #[default]
    Before,
    /// The switch began in this cycle.
    Switching { since: u64 },
    /// The switch is over, or it has stopped.
    After,
    /// The image has set up its interrupts, which it does only after it has measured its clock.
    Measured,
}

/// Follows the clock registers in every scenario.
#[derive(Debug)]
pub(crate) struct ClockWatch {
    /// The registers at power-on and after each reset.
    pub(crate) at_reset: ClockRegisters,
    /// The write of each switch that has no effect, counted from 0.
    pub(crate) lost_write: Option<usize>,
    /// What goes wrong, and at which write of each switch, counted from 0.
    pub(crate) disturbance: Option<(usize, Disturbance)>,
    processor_halted: bool,
    phase: Phase,
    /// Whether the emulator skips waiting loops outside the switch.
    skips_waits: bool,
    writes: usize,
    last_write: u64,
    synchronized: bool,
    started: u64,
    misuse: Option<String>,
}

impl Default for ClockWatch {
    fn default() -> Self {
        Self {
            at_reset: ClockRegisters::V15,
            lost_write: None,
            disturbance: None,
            processor_halted: false,
            phase: Phase::Before,
            skips_waits: false,
            writes: 0,
            last_write: 0,
            synchronized: true,
            started: 0,
            misuse: None,
        }
    }
}

impl ClockWatch {
    /// Starts to watch a new start of the image.
    pub(crate) fn reset(&mut self, soc: &mut Soc) {
        self.at_reset.apply(soc);
        self.end(soc);
        self.phase = Phase::Before;
        self.writes = 0;
        self.processor_halted = false;
        self.synchronized = true;
        self.started = soc.periph.cycles;
    }

    /// Returns how many writes of the switch the image has made since the last
    /// reset.
    pub(crate) const fn writes(&self) -> usize {
        self.writes
    }

    pub(crate) fn misuse(&self) -> Option<String> {
        self.misuse.clone()
    }

    /// Returns whether the processor has to run one instruction at a time.
    pub(crate) const fn is_switching(&self) -> bool {
        matches!(self.phase, Phase::Switching { .. })
    }

    /// Returns whether the switch may still begin, so that no code may run
    /// compiled, which would go on after a write.
    pub(crate) fn may_switch(&self, soc: &Soc) -> bool {
        self.phase == Phase::Before
            && soc.periph.cycles - self.started < soc.periph.hz / 1000 * BEFORE_SWITCH_MS
    }

    /// Returns whether the image has measured the speed of its clock since the last reset, so
    /// that another speed no longer stops it.
    pub(crate) const fn is_measured(&self) -> bool {
        matches!(self.phase, Phase::Measured)
    }

    /// Stops the processor until the next reset.
    pub(crate) const fn halt_processor(&mut self) {
        self.processor_halted = true;
    }

    pub(crate) const fn processor_is_halted(&self) -> bool {
        self.processor_halted
    }

    /// Makes the emulator run each pass of a waiting loop, because it would skip up
    /// to 20 us at a time and hide a wait that is too short.
    fn begin(&mut self, soc: &mut Soc) {
        self.skips_waits = soc.periph.skip_idle;
        soc.periph.skip_idle = false;
        self.phase = Phase::Switching {
            since: soc.periph.cycles,
        };
    }

    fn end(&mut self, soc: &mut Soc) {
        if self.is_switching() {
            soc.periph.skip_idle = self.skips_waits;
        }
        self.phase = Phase::After;
    }

    /// Checks the next instruction of a switch.
    pub(crate) fn check_instruction(&mut self, soc: &mut Soc, cpu: &Cpu) {
        let Phase::Switching { since } = self.phase else {
            return;
        };
        if soc.periph.cycles - since > soc.periph.hz / 1000 * SWITCH_MS {
            self.end(soc);
            return;
        }
        if self.writes == SWITCH_WRITES && self.synchronized {
            self.end(soc);
            return;
        }
        if !RAM.contains(&cpu.pc) {
            self.report(format!(
                "the clock switch runs at {:#010x}, outside RAM",
                cpu.pc
            ));
        } else if cpu.ie {
            self.report("interrupts are enabled during the clock switch".to_owned());
        } else {
            self.synchronized |= soc.read16(cpu.pc) == CSYNC;
        }
    }

    /// Notes a read of the image.
    pub(crate) fn note_read(&mut self, address: u32) {
        if self.is_switching() && FLASH.contains(&address) {
            self.report(format!("the clock switch reads flash at {address:#010x}"));
        }
    }

    fn report(&mut self, misuse: String) {
        self.misuse.get_or_insert(misuse);
    }

    /// Judges a write of the image, and returns whether it arrives.
    pub(crate) fn takes_effect(&mut self, soc: &mut Soc, address: u32, value: u32) -> bool {
        if address == INTERRUPT_CONFIGURATION && !self.is_switching() {
            self.phase = Phase::Measured;
        }
        if !Self::is_logged(address) {
            return true;
        }
        let old = soc.read32(address);
        if address == CORE_RESET
            || matches!(self.phase, Phase::After | Phase::Measured)
                && Self::is_allowed(address, old, value)
        {
            return true;
        }
        let expected = [
            (CLOCK_PATH, old & !USE_PLL),
            (CLOCK_SOURCE, (old & !SOURCE_FIELD) | 0x02),
            (CLOCK_PATH, old | USE_PLL),
            (SECOND_PLL_CONTROL, old & !SECOND_CONTROL_FIELDS),
            (SECOND_PLL_MULTIPLIER, old & !SECOND_MULTIPLIER_FIELDS),
        ];
        let now = soc.periph.cycles;
        let index = self.writes;
        if expected.get(index) != Some(&(address, value)) || !self.may_begin_or_go_on(soc) {
            self.report(format!(
                "the image wrote {value:#010x} to the clock or power register {address:#07x}, which held {old:#010x}"
            ));
            return true;
        }
        if !self.synchronized {
            self.report(format!("no csync before write {index} of the clock switch"));
        }
        if matches!(index, 1 | 3) && now - self.last_write < soc.periph.hz / 1_000_000 * SETTLING_US
        {
            self.report(format!("no wait before write {index} of the clock switch"));
        }
        if index == 0 {
            self.begin(soc);
        }
        if let Some((at, disturbance)) = self.disturbance
            && at == index
        {
            match disturbance {
                Disturbance::StopsTimer4 => soc.write32(TIMER4_CONTROL, 0),
                Disturbance::StopsProcessor => self.processor_halted = true,
                Disturbance::ChangesDividers => {
                    let dividers = soc.read32(BUS_DIVIDERS);
                    soc.write32(BUS_DIVIDERS, dividers ^ 1 << 8);
                }
            }
        }
        self.writes += 1;
        self.last_write = now;
        self.synchronized = false;
        self.lost_write != Some(index)
    }

    fn may_begin_or_go_on(&self, soc: &Soc) -> bool {
        if self.writes == 0 {
            self.may_switch(soc)
        } else {
            self.is_switching()
        }
    }

    fn is_logged(address: u32) -> bool {
        SYSTEM_REGISTERS.contains(&address)
            || ANALOG_REGISTERS.contains(&address)
            || FLASH_REGISTERS
                .iter()
                .any(|registers| registers.contains(&address))
    }

    /// Returns whether the board support crate may make this write, which it does
    /// only after the switch.
    fn is_allowed(address: u32, old: u32, value: u32) -> bool {
        let clears = |bits: u32| old & !bits == value & !bits && value & bits == 0;
        match address {
            CLOCK_SOURCE => clears(AUDIO_SOURCE_FIELD),
            USB_CLOCK => clears(USB_SOURCE_FIELD),
            ANALOG_CONTROL => clears(ANALOG_OFF),
            _ => false,
        }
    }

    /// Judges a write of less than a word.
    pub(crate) fn note_narrow_write(&mut self, address: u32) {
        if Self::is_logged(address & !3) || Bridge::covers(address & !3) {
            self.report(format!(
                "the image wrote a part of the register {address:#07x}"
            ));
        }
    }
}

/// Judges the write of `value` to the register `register` of the power domain,
/// which holds `old`.
pub(crate) const fn may_write_power(register: u16, old: u8, value: u8) -> bool {
    const LINEAR: u8 = 1 << 2;
    const SWITCHING: u8 = 1 << 3;
    const OSCILLATOR: u8 = 1 << 7;
    match register {
        0x00 => {
            value == old | LINEAR
                || value == old | SWITCHING
                || (value == old & !LINEAR && old & SWITCHING != 0)
                || value == old | OSCILLATOR
        }
        0x01 => value == 0x20,
        0x02 => value == old | 1 << 6,
        0x05 => value == (old & 0xc0) | 4,
        0x06 => old & 0x07 < 7 && value == old + 1,
        0x07 => value == 0xa5,
        0x08 => value == 0x96,
        0x09 => old & 0x0f < 15 && value == old + 1,
        0x16 => value == old & 0xc0,
        0x17 => value == old & !(1 << 6),
        0x74 => value == 0xc0,
        0x80 => value == 0 || value == 0x4d || value == old | 1 << 4 || value == old | 1 << 6,
        0xa0 => value == old | 1 << 4,
        _ => false,
    }
}
