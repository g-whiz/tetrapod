//! The emulated FM-1.

use fm1_core::{Bus as _, Cpu};
use fm1_soc::{
    Soc,
    machine::{Machine, Options, cpu0_between},
};

use crate::{
    bus::{BoardBus, State},
    cost::Meter,
    machine::{ENTRY_OFFSET, FLASH_WINDOW},
};

const ERASED: u8 = 0xff;

/// Why [`Board::run`] returned.
#[derive(Clone, Debug)]
pub(crate) enum Stop {
    /// The instructions are used up.
    Budget,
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

/// An emulated FM-1 with one device image.
pub(crate) struct Board {
    cpu: Cpu,
    bus: BoardBus,
    ticked: bool,
    steps_singly: bool,
    flash: Vec<u8>,
}

impl Board {
    /// Creates a board that has just been switched on, with `image` in its flash
    /// window and a processor clock of `mhz`.
    pub(crate) fn power_on(image: &[u8], mhz: u32) -> Self {
        let mut window = vec![ERASED; usize::from(ENTRY_OFFSET)];
        window.extend_from_slice(image);
        let options = Options {
            jit: true,
            mhz: mhz.into(),
            ..Options::default()
        };
        let entry = FLASH_WINDOW + u32::from(ENTRY_OFFSET);
        let Machine { cpu, mut soc, .. } = Machine::from_image(window, entry, &options);
        soc.take_boot(&cpu);
        Self {
            cpu,
            flash: soc.flash.mem.clone(),
            bus: BoardBus::new(soc),
            ticked: false,
            steps_singly: false,
        }
    }

    pub(crate) const fn soc(&self) -> &Soc {
        &self.bus.soc
    }

    pub(crate) const fn bus(&mut self) -> &mut BoardBus {
        &mut self.bus
    }

    /// Returns whether the image has erased or programmed flash.
    pub(crate) fn flash_has_changed(&self) -> bool {
        self.soc().flash.revision != 0 || self.soc().flash.mem != self.flash
    }

    /// Runs `instructions` instructions, or fewer when a reset comes due.
    ///
    /// # Errors
    ///
    /// Returns a description of what the processor could not do, or of the
    /// guard that it tripped.
    pub(crate) fn run(&mut self, instructions: u32) -> Result<Stop, String> {
        let Self {
            cpu,
            bus,
            ticked,
            steps_singly,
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
            if bus.clock.processor_is_halted() {
                let passed = bus.soc.tick_room().clamp(1, left.into());
                bus.soc.add_ticks(passed);
                left = left.saturating_sub(u32::try_from(passed).unwrap_or(u32::MAX));
                continue;
            }
            cpu0_between(cpu, &mut bus.soc);
            bus.clock.check_instruction(&mut bus.soc, cpu);
            let fault = |error, pc: u32, bus: &BoardBus| {
                let fault = format!("{error:?} at pc {pc:#010x}");
                match bus.misuse() {
                    Some(misuse) => format!("{misuse}, then {fault}"),
                    None => fault,
                }
            };
            let (mut ran, due) = if *steps_singly || bus.clock.is_switching() {
                (0, false)
            } else {
                cpu.run_fast(bus, left)
                    .map_err(|error| fault(error, cpu.pc, bus))?
            };
            *ticked = due;
            if ran == 0 {
                cpu.step(bus).map_err(|error| fault(error, cpu.pc, bus))?;
                ran = 1;
            }
            left = left.saturating_sub(ran);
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
            if bus.soc.cpu1_release {
                return Err("the image started the second processor".to_owned());
            }
        }
        Ok(Stop::Budget)
    }

    /// Runs one instruction and adds its cost to `meter`.
    ///
    /// # Errors
    ///
    /// Returns a description as [`run`](Self::run) does, or for a reset.
    pub(crate) fn step(&mut self, meter: &mut Meter) -> Result<(), String> {
        let address = self.cpu.pc;
        self.steps_singly = true;
        let stop = self.run(1);
        self.steps_singly = false;
        match stop? {
            Stop::Budget => meter.add(address, self.cpu.pc, || {
                (0..3).fold(0, |window, place| {
                    let half = self.bus.read16(address + 2 * place);
                    window | u64::from(half) << (16 * place)
                })
            }),
            Stop::CoreReset { .. } | Stop::ResetDue => Err("the image reset the chip".to_owned()),
        }
    }

    /// Carries out the reset that is due. RAM keeps its contents.
    pub(crate) fn reset(&mut self) {
        self.bus.soc.chip_reset(&mut self.cpu);
        self.bus.reset();
        self.ticked = false;
    }
}
