//! The bus of the emulated FM-1, with the parts of the chip and the faults that
//! the emulator lacks.

use core::ops::Range;

use fm1_core::{Bus, Cpu, JitMem};
use fm1_soc::{Soc, p33::P33};

use crate::{
    bridge::Bridge,
    clock::{BUS_DIVIDERS, ClockWatch, START_CPU1},
    cpu1::{
        CPU1_CONTROL, CPU1_HOLD, CPU1_RUN, Cpu1, ENTRY_WORD, EXCEPTION_CAUSES, FINISHED_WORK,
        Program, Rules, visible_control,
    },
    hold::{ENABLED_FAULTS, FAULTS_ENABLE, HoldWatch},
    host_reads::{ENDPOINT_ACCESS, HostReads},
    load_watch::{LoadWatch, SeenLoad},
    machine::{FLASH_WINDOW, FLASH_WINDOW_BYTES},
    panel::{MemoryPart, PanelLog, Transfer},
    store_board::StoreBoard,
    unit::{TIMER4_CONTROL, TIMER4_COUNT},
};

pub(crate) const RAM: Range<u32> = 0x01c0_0000..0x01c8_0000;

pub(crate) const FLASH_CONTROL: u32 = 0x4_0200;
const FLASH_CLOCK: u32 = 0x4_0204;
pub(crate) const COPY_CONTROL: u32 = 0x4_1300;
const COPY_TASK: u32 = 0x4_1304;
const COPY_START: u32 = 1 << 1;
const COPY_CLEAR_DONE: u32 = 1 << 6;
const COPY_DONE: u32 = 1 << 7;

const USB_CONTROL_BUFFER: u32 = 0x1_1818;
const USB_MIDI_BUFFER: u32 = 0x1_1820;
const SETUP_BYTES: usize = 8;
const PACKET_BYTES: usize = 4;

pub(crate) const RECORD_ADDRESS: u32 = 0x01c7_f000;
const RECORD: Range<u32> = RECORD_ADDRESS..RECORD_ADDRESS + 20;
const ROM_REQUEST_ADDRESS: u32 = 0x01c7_fd80;
/// The text that makes the ROM enter download mode.
pub(crate) const DOWNLOAD_MODE: &[u8; 16] = b"usb_update_mode\0";

pub(crate) const CORE_RESET: u32 = 0x1_0000;
const RESET_CORES: u32 = 1 << 4;

const USB_CONTROL: u32 = 0x1_1800;
const USB_ENABLE: u32 = 1;
const USB_PADS: u32 = 0x5_1000;
const USB_PULL_UP: u32 = 1 << 6;

pub(crate) const AUDIO_CONTROL: u32 = 0x1_2e00;
const AUDIO_RUN: u32 = 1 << 11;
pub(crate) const AUDIO_MEMORY: u32 = 0x1_2e1c;
/// The words in a half of the buffer, which holds one block with a word for each of the two
/// channels of a frame.
pub(crate) const AUDIO_HALF_WORDS: u32 = 0x1_2e20;

const WATCHDOG_ENABLE: u8 = 1 << 4;
/// The register in the power domain that holds what the expiry of the watchdog
/// does.
pub(crate) const WATCHDOG_MODE: u16 = 0x17;
/// The bit of that register with which the expiry resets nothing.
pub(crate) const EXPIRY_KEEPS_RUNNING: u8 = 1 << 6;
/// How long the watchdog may run in the wrong mode until the image has read the
/// mode back and tried again.
const WRONG_MODE_CYCLES: u64 = 24_000;

const SYSTEM_RESET_CAUSE: u32 = 0x1_00c0;
/// The system reset cause after power-on.
pub(crate) const SYSTEM_POWER_ON: u8 = 1;
/// The system reset cause after a reset of the cores, which the bus shows after
/// every reset.
pub(crate) const SYSTEM_RESET: u8 = 1 << 5;

/// The first interrupt configuration word, which the image clears only after the
/// switch of the clock.
pub(crate) const INTERRUPT_CONFIGURATION: u32 = 0x01ee_f100;
const EXCEPTION_SETTING: u32 = 0xf << 4;

const DISPLAY_CONTROL: u32 = 0x1_1d00;
const TRANSFER_DONE: u32 = 1 << 15;

const ADC_CONTROL: u32 = 0x1_3100;
const ADC_DONE: u32 = 1 << 7;

const PORT_A_OUTPUT: u32 = 0x5_0000;
const PORT_A_INPUT: u32 = 0x5_0004;
pub(crate) const PORT_B_INPUT: u32 = 0x5_0044;
/// The switch in the headphone jack, which a plug pulls to 0.
const JACK_SWITCH: u32 = 1 << 5;
const PORT_A_DIRECTION: u32 = 0x5_0008;
const MATRIX_ENABLE: u32 = 1 << 2;

const ACCESS_KEY: u32 = 0x01ee_e240;
pub(crate) const ACCESS_TOGGLE: u32 = 0xe7;
const LOCKED_REGISTERS: Range<u32> = 0x01ee_e248..0x01ee_e400;
const WRITE_LIMIT: u32 = 0x01ee_e348;
const TOP_LIMIT: u32 = 1 << 2;
/// The last address of each of the two windows for code. The register after it holds the first.
const LAST_CODE_ADDRESSES: [u32; 2] = [0x01ee_e380, 0x01ee_e388];

/// The words of a boot record.
pub(crate) type Words = [u32; 5];

/// What becomes of writes to the RAM that keeps its contents over a reset.
///
/// Compiled code writes to RAM without the bus, so the emulator compiles nothing
/// unless every write arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RetainedRam {
    /// They arrive.
    #[default]
    Works,
    /// They arrive only while the write limit of the processor is off.
    ObeysWriteLimit,
    /// Those to the boot record are lost.
    LosesRecord,
}

/// What the ROM and the host would find at a reset.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub(crate) text: [u8; 16],
    /// The watchdog was stopped before the text asked for download mode.
    pub(crate) watchdog_stopped_early: bool,
    pub(crate) record: Words,
    /// The parts of the chip that must be off by then and are not.
    pub(crate) still_on: Vec<&'static str>,
}

/// How far the start of the second processor by the image has come since the last reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Release {
    #[default]
    None,
    /// The board has yet to start it at this address.
    Due {
        entry: u32,
    },
    Done,
}

/// What a program finds at an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Ram,
    Flash,
    Device,
}

impl Place {
    #[inline]
    fn of(address: u32) -> Self {
        if RAM.contains(&address) {
            Self::Ram
        } else if is_in_flash(address) {
            Self::Flash
        } else {
            Self::Device
        }
    }
}

/// What a processor has used.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Used {
    /// Something else than the RAM and the flash. Without it, only the time changes a register.
    pub(crate) devices: bool,
    /// Any address for a write, or a lock.
    pub(crate) writes: bool,
}

impl Used {
    #[inline]
    pub(crate) fn note_read(&mut self, address: u32) -> Place {
        let place = Place::of(address);
        self.devices |= place == Place::Device;
        place
    }

    /// Notes a write, which counts as the use of a device unless it goes to the RAM.
    #[inline]
    pub(crate) fn note_write(&mut self, address: u32) -> Place {
        let place = Place::of(address);
        self.devices |= place != Place::Ram;
        self.writes = true;
        place
    }

    pub(crate) const fn note_lock(&mut self) {
        self.devices = true;
        self.writes = true;
    }
}

/// Defines the methods of a bus that use a device without an address. They note this in
/// `self.used`, and pass everything on to the field with the given name.
macro_rules! note_and_pass_on {
    ($bus:ident) => {
        fn hw_lock(&mut self, core: u32, set: bool) -> bool {
            self.used.note_lock();
            self.$bus.hw_lock(core, set)
        }
        fn spin(&mut self, core: u32, address: u32) {
            self.used.devices = true;
            self.$bus.spin(core, address);
        }
        fn idle(&mut self, core: u32) {
            self.used.devices = true;
            self.$bus.idle(core);
        }
        fn illegal(&mut self, core: u32) -> bool {
            self.used.devices = true;
            self.$bus.illegal(core)
        }
        fn irq_window(&mut self) {
            self.used.devices = true;
            self.$bus.irq_window();
        }
        fn service(&mut self) {
            self.used.devices = true;
            self.$bus.service();
        }
    };
}
pub(crate) use note_and_pass_on;

/// How the count of TIMER4 differs from the one of the emulator, for both processors.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Timer4 {
    /// The count that the timer keeps over a reset, until something starts it again.
    stopped_at: u32,
    /// How far a running timer is ahead of the time that has passed.
    pub(crate) ahead: u32,
}

impl Timer4 {
    /// Returns what a processor reads while the emulator has counted to `count`.
    pub(crate) const fn shows(self, runs: bool, count: u32) -> u32 {
        if runs {
            count.wrapping_add(self.ahead)
        } else {
            self.stopped_at
        }
    }
}

/// The bus of the emulator, with what it leaves out.
///
/// The memory-copy unit works as that driver uses it: the task holds a length, a
/// source, a zero, and a destination, and a copy is done at once. The USB unit
/// stores the CRC of a received transfer after its data, and here the copy of a
/// receive buffer gains it.
///
/// Most debug registers take a write only while the access key is open. The
/// emulator ignores the reset of the cores, so the bus notes the first request
/// for one with the state at that moment. It supplies the system reset cause, and
/// the setting of the exception source reads as 0, as on the chip. The emulator also clears the
/// count of TIMER4 at a reset, which the chip keeps.
pub(crate) struct BoardBus {
    pub(crate) soc: Soc,
    pub(crate) bridge: Bridge,
    pub(crate) retained_ram: RetainedRam,
    pub(crate) clock: ClockWatch,
    pub(crate) host_reads: HostReads,
    pub(crate) panel: PanelLog,
    load: LoadWatch,
    /// No conversion of the ADC finishes.
    pub(crate) adc_is_stuck: bool,
    pub(crate) jack: Jack,
    /// No transfer to the display ends after this many of them.
    pub(crate) last_display_transfer: Option<u32>,
    display_transfers: u32,
    audio_memory: Range<u32>,
    /// How many writes of the bit that holds the second processor are still lost.
    pub(crate) lost_holds: u32,
    /// The control register and the clock register of the flash controller, which the emulator
    /// leaves out.
    flash_setting: [u32; 2],
    pub(crate) cpu1_rules: Rules,
    cpu1_release: Release,
    /// The flash of an image that saves projects.
    pub(crate) store: Option<Box<StoreBoard>>,
    hold: HoldWatch,
    received_bytes: usize,
    copy_control: u32,
    copy_task: u32,
    access_is_open: bool,
    core_reset: Option<State>,
    watchdog_stopped_early: bool,
    wrong_mode_since: Option<u64>,
    system_reset_cause: u8,
    /// What TIMER4 shows both processors.
    pub(crate) timer4: Timer4,
    misuse: Option<String>,
    /// The first and the last address of each read of a constant in flash, if wanted.
    pub(crate) flash_reads: Option<Vec<(u32, u32)>>,
    /// What the image has used since somebody cleared this.
    pub(crate) used: Used,
    /// How often the first processor has asked which piece of work the second one has finished.
    pub(crate) questions_for_work: u32,
}

/// What the switch in the headphone jack tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Jack {
    Empty,
    Plugged,
}

/// Returns the 6 bytes at `address`, the first one lowest, which hold one instruction.
pub(crate) fn window(bus: &mut impl Bus, address: u32) -> u64 {
    (0..3).fold(0, |window, place| {
        let half = bus.read16(address + 2 * place);
        window | u64::from(half) << (16 * place)
    })
}

/// Returns whether an address lies in the window through which programs see the flash.
pub(crate) const fn is_in_flash(address: u32) -> bool {
    address >= FLASH_WINDOW && address - FLASH_WINDOW < FLASH_WINDOW_BYTES
}

impl BoardBus {
    /// Notes a read, and returns whether it reaches only the RAM or the flash.
    #[inline]
    fn reads_memory(&mut self, address: u32, bytes: u32) -> bool {
        let place = self.used.note_read(address);
        if place == Place::Flash {
            self.clock.note_read(address);
            if let Some(reads) = &mut self.flash_reads {
                reads.push((address, address + bytes - 1));
            }
        }
        if place == Place::Device {
            self.load.note_read(&self.soc, address);
        }
        place != Place::Device
    }

    /// Notes a write of less than a word, and returns whether it arrives.
    #[inline]
    fn allows_narrow_write(&mut self, address: u32) -> bool {
        if self.used.note_write(address) != Place::Ram {
            self.clock.note_narrow_write(address);
            self.load.note_write(&self.soc, address);
        }
        !self.drops_write(address)
    }

    pub(crate) fn new(mut soc: Soc) -> Self {
        let mut clock = ClockWatch::default();
        clock.reset(&mut soc);
        Self {
            soc,
            clock,
            host_reads: HostReads::default(),
            panel: PanelLog::default(),
            load: LoadWatch::default(),
            adc_is_stuck: false,
            jack: Jack::Empty,
            last_display_transfer: None,
            display_transfers: 0,
            audio_memory: 0..0,
            lost_holds: 0,
            flash_setting: [0x0090_0300, 1],
            cpu1_rules: Rules::default(),
            cpu1_release: Release::default(),
            store: None,
            hold: HoldWatch::default(),
            bridge: Bridge::default(),
            retained_ram: RetainedRam::default(),
            received_bytes: 0,
            copy_control: 0,
            copy_task: 0,
            access_is_open: false,
            core_reset: None,
            watchdog_stopped_early: false,
            wrong_mode_since: None,
            system_reset_cause: SYSTEM_POWER_ON,
            timer4: Timer4::default(),
            misuse: None,
            flash_reads: None,
            used: Used::default(),
            questions_for_work: 0,
        }
    }

    /// Forgets what a reset of the chip ends. TIMER4 stands at `timer4_count` from then on.
    pub(crate) fn reset(&mut self, timer4_count: u32) {
        self.timer4 = Timer4 {
            stopped_at: timer4_count,
            ahead: 0,
        };
        (self.copy_control, self.copy_task) = (0, 0);
        self.access_is_open = false;
        self.hold = HoldWatch::default();
        self.cpu1_release = Release::default();
        self.core_reset = None;
        self.wrong_mode_since = None;
        self.system_reset_cause = SYSTEM_RESET;
        self.bridge.close_transfer(&mut self.soc);
        self.host_reads.disconnect();
        self.panel = PanelLog::default();
        self.load = LoadWatch::default();
        self.clock.reset(&mut self.soc);
    }

    /// Returns the state at the first request to reset the cores, once.
    pub(crate) const fn take_core_reset(&mut self) -> Option<State> {
        self.core_reset.take()
    }

    /// Returns what the image did that the chip would not forgive.
    pub(crate) fn misuse(&self) -> Option<String> {
        if self.bridge.was_used_while_busy() {
            return Some("the image used the busy bridge to the power domain".to_owned());
        }
        if self
            .wrong_mode_since
            .is_some_and(|since| self.soc.periph.cycles - since > WRONG_MODE_CYCLES)
        {
            return Some("the watchdog runs, but its expiry would not reset the chip".to_owned());
        }
        self.misuse
            .clone()
            .or_else(|| self.bridge.forbidden_write())
            .or_else(|| self.clock.misuse())
            .or_else(|| self.panel.misuse())
            .or_else(|| self.store.as_ref().and_then(|store| store.misuse()))
    }

    /// Returns whether an instruction has raised an exception, which an access to the RAM can do.
    pub(crate) const fn has_raised_fault(&self) -> bool {
        self.soc.periph.exc_pending || self.soc.dbg_cause != 0
    }

    /// Returns whether something can stop the image or interrupt it although it uses no device and
    /// no event comes due.
    pub(crate) fn may_disturb_soon(&self) -> bool {
        self.is_watching()
            || self.soc.periph.any_pending()
            || self.soc.pc_guard_dirty
            || self.soc.reset_due()
            || self.clock.is_switching()
            || self.wrong_mode_since.is_some()
    }

    /// Returns how busy the image has been, and starts to look for the slowest block anew.
    pub(crate) fn take_load(&mut self) -> SeenLoad {
        let frames = self.soc.read32(AUDIO_HALF_WORDS) / 2;
        self.load.take(&self.soc, frames)
    }

    /// Returns how many bytes and blocks of memory the image has sent to the display.
    pub(crate) const fn display_transfers(&self) -> u32 {
        self.display_transfers
    }

    fn display_is_stuck(&self) -> bool {
        let last = self.last_display_transfer;
        last.is_some_and(|last| self.display_transfers > last)
    }

    /// Returns the largest size of a word in the memory that the audio output plays, or
    /// played before the last reset. Returns `None` if no output has started yet.
    pub(crate) fn loudest_word(&mut self) -> Option<u32> {
        if self.soc.read32(AUDIO_CONTROL) & AUDIO_RUN != 0 {
            let start = self.soc.read32(AUDIO_MEMORY);
            let bytes = 2 * 4 * self.soc.read32(AUDIO_HALF_WORDS);
            self.audio_memory = start..start + bytes;
        }
        let addresses = self.audio_memory.clone().step_by(4);
        let words = addresses.map(|address| self.soc.read32(address));
        words.map(|word| word.cast_signed().unsigned_abs()).max()
    }

    /// Lets the flash controller have another control word and divider from now on, also after
    /// a reset.
    pub(crate) fn set_flash_controller(&mut self, setting: [u32; 2]) {
        self.flash_setting = setting;
        if let Some(store) = &mut self.store {
            store.set_control(setting[0]);
        }
    }

    /// Returns whether the image has turned the flash window off.
    pub(crate) fn is_window_off(&self) -> bool {
        self.store
            .as_ref()
            .is_some_and(|store| store.is_window_off())
    }

    /// Returns whether the image can use the flash chip now.
    pub(crate) fn is_watching(&self) -> bool {
        self.store.as_ref().is_some_and(|store| store.is_watching())
    }

    /// Lets the board of the flash chip check the next instruction, and returns whether it watched
    /// the image before.
    #[inline]
    pub(crate) fn check_for_store(&mut self, cpu: &Cpu) -> bool {
        self.store.as_mut().is_some_and(|store| {
            let is_watching = store.is_watching();
            store.check_instruction(&mut self.soc, cpu);
            is_watching
        })
    }

    /// Reads what the board of the flash chip answers. This counts as the use of a device, and so
    /// does each access while that board watches the image.
    #[inline]
    fn read_store(&mut self, address: u32, bytes: u32) -> Option<u32> {
        let store = self.store.as_mut()?;
        store.pass_time(&mut self.soc, address);
        let answer = store.read(address, bytes);
        self.used.devices |= answer.is_some() || store.is_watching();
        answer
    }

    /// Returns whether the board of the flash chip has taken a write. It also counts as the use of
    /// a device if that board watches the image from then on, which a write to the RAM can cause.
    #[inline]
    fn write_store(&mut self, address: u32, value: u32) -> bool {
        let Some(store) = &mut self.store else {
            return false;
        };
        let is_taken = store.write(&mut self.soc, address, value);
        self.used.devices |= is_taken || store.is_watching();
        self.used.writes |= is_taken;
        is_taken
    }

    fn watchdog_runs(&self) -> bool {
        self.soc.p33.reg(P33::WDT_CON, false) & WATCHDOG_ENABLE != 0
    }

    pub(crate) fn state(&mut self) -> State {
        let cpu1 = self.read32(CPU1_CONTROL);
        let parts = [
            ("the watchdog", self.watchdog_runs()),
            (
                "USB",
                self.soc.read32(USB_PADS) & USB_PULL_UP != 0
                    || self.soc.read32(USB_CONTROL) & USB_ENABLE != 0,
            ),
            (
                "the audio output",
                self.soc.read32(AUDIO_CONTROL) & AUDIO_RUN != 0,
            ),
            ("the second processor", cpu1 & CPU1_HOLD == 0),
            ("the write limit", self.soc.read32(WRITE_LIMIT) != 0),
        ];
        State {
            text: self.rom_request(),
            watchdog_stopped_early: self.watchdog_stopped_early,
            record: self.record(),
            still_on: parts
                .into_iter()
                .filter_map(|(part, is_on)| is_on.then_some(part))
                .collect(),
        }
    }

    fn rom_request(&mut self) -> [u8; 16] {
        let text =
            [0, 4, 8, 12].map(|offset| self.soc.read32(ROM_REQUEST_ADDRESS + offset).to_le_bytes());
        let mut bytes = [0; 16];
        bytes.copy_from_slice(text.as_flattened());
        bytes
    }

    pub(crate) fn record(&mut self) -> Words {
        [0, 4, 8, 12, 16].map(|offset| self.soc.read32(RECORD_ADDRESS + offset))
    }

    pub(crate) fn set_record(&mut self, words: Words) {
        for (address, word) in RECORD.step_by(4).zip(words) {
            self.soc.write32(address, word);
        }
    }

    /// Protects the top of RAM, as firmware that guards its vectors does.
    pub(crate) fn set_write_limit(&mut self) {
        self.soc.write32(WRITE_LIMIT, TOP_LIMIT);
    }

    /// Lets the processor run code only from the flash. The clock switch runs from RAM, so an
    /// image can go on only if this comes after it.
    pub(crate) fn close_code_windows(&mut self) {
        for last in LAST_CODE_ADDRESSES {
            self.soc.write32(last + 4, FLASH_WINDOW);
            self.soc
                .write32(last, FLASH_WINDOW + FLASH_WINDOW_BYTES - 1);
        }
    }

    /// Starts the second processor. Its start leaves the debug registers locked, as
    /// the ROM may, and some faults enabled.
    pub(crate) fn start_cpu1(&mut self, program: Program) -> Cpu1 {
        self.access_is_open = false;
        self.soc.write32(FAULTS_ENABLE, ENABLED_FAULTS);
        Cpu1::start(&mut self.soc, program)
    }

    /// Returns where the second processor begins, once after each start by the image.
    pub(crate) const fn take_cpu1_start(&mut self) -> Option<u32> {
        let Release::Due { entry } = self.cpu1_release else {
            return None;
        };
        self.cpu1_release = Release::Done;
        Some(entry)
    }

    /// Returns the flash chip with its bus.
    pub(crate) fn store_board(&mut self) -> Result<&mut StoreBoard, String> {
        let store = self.store.as_deref_mut();
        store.ok_or_else(|| "the build does not look at the flash chip".to_owned())
    }

    /// Lets the image start the second processor. Time then passes evenly also while the first
    /// one waits for it, which the emulator would otherwise shorten.
    pub(crate) fn expect_second_core(&mut self) {
        self.cpu1_rules = Rules::FIRMWARE;
        self.soc.periph.skip_idle = false;
        if let Some(store) = &mut self.store {
            store.keep_time();
        }
    }

    /// Returns whether the image has started the second processor since the last reset and held
    /// it just now, as it does before download mode. An image that has held it earlier finds
    /// nothing to hold then.
    pub(crate) fn has_just_held_worker(&self) -> bool {
        /// Longer than the way from the hold to the request.
        const JUST_NOW_MS: u64 = 60;
        self.cpu1_release == Release::Done && self.hold.has_begun_within(&self.soc, JUST_NOW_MS)
    }

    /// Returns whether a write only opens or closes the gate for the start of the second
    /// processor, and the image may start it.
    fn is_start_gate(&mut self, address: u32, value: u32) -> bool {
        self.cpu1_rules.image_may_start
            && address == BUS_DIVIDERS
            && !self.clock.is_switching()
            && value ^ self.soc.read32(address) == START_CPU1
    }

    /// Returns whether a write of the control register is a start that the image may make.
    fn is_release(&mut self, value: u32) -> bool {
        self.cpu1_rules.image_may_start && value & CPU1_HOLD == 0 && Cpu1::is_held(&mut self.soc)
    }

    /// Returns whether a write of the control register is a hold that has no effect.
    fn loses_hold(&mut self, value: u32) -> bool {
        self.lost_holds > 0 && value & CPU1_HOLD != 0 && !Cpu1::is_held(&mut self.soc)
    }

    /// Judges the start of the second processor by the image.
    fn release_cpu1(&mut self, value: u32) {
        let missing = if self.cpu1_release != Release::None {
            Some("a second time after one reset")
        } else if self.soc.read32(BUS_DIVIDERS) & START_CPU1 == 0 {
            Some("without bit 3 of 0x10008")
        } else if (self.soc.read32(CPU1_CONTROL) | value) & CPU1_RUN == 0 {
            Some("without its run bit")
        } else {
            None
        };
        self.cpu1_release = if let Some(missing) = missing {
            self.misuse
                .get_or_insert_with(|| format!("the image started the second processor {missing}"));
            Release::Done
        } else {
            Release::Due {
                entry: self.soc.read32(ENTRY_WORD),
            }
        };
        self.hold = HoldWatch::default();
        self.soc.write32(CPU1_CONTROL, value);
    }

    /// Notes a write that belongs to a hold of the second processor.
    fn watch_hold(&mut self, address: u32, value: u32) {
        let judged = match address {
            ACCESS_KEY => self.hold.toggle_access(self.access_is_open, value),
            CPU1_CONTROL if value & CPU1_RUN == 0 => self.hold.write_control(&mut self.soc, value),
            _ => self
                .hold
                .write_debug(&self.soc, self.access_is_open, address, value),
        };
        if let Err(misuse) = judged {
            self.misuse.get_or_insert(misuse);
        }
    }

    /// Sets the pins of the key matrix so that no key would read as pressed.
    pub(crate) fn disable_matrix(&mut self) {
        self.soc.write32(PORT_A_OUTPUT, MATRIX_ENABLE);
        self.soc.write32(PORT_A_DIRECTION, MATRIX_ENABLE);
    }

    /// Makes the expiry of the watchdog raise an exception and not a reset.
    pub(crate) fn set_expiry_keeps_running(&mut self) {
        self.set_power_register(WATCHDOG_MODE, EXPIRY_KEEPS_RUNNING);
    }

    /// Sets a register of the power domain, below 0x100, as other code or the
    /// hardware does.
    pub(crate) fn set_power_register(&mut self, register: u16, value: u8) {
        for (address, value) in [
            (P33::CON, 0x01),
            (P33::DAT, 0x00),
            (P33::CON, 0x11),
            (P33::DAT, register.into()),
            (P33::CON, 0x11),
            (P33::DAT, value.into()),
            (P33::CON, 0x11),
            (P33::CON, 0x00),
        ] {
            self.soc.write32(address, value);
        }
    }

    fn matrix_is_enabled(&mut self) -> bool {
        (self.soc.read32(PORT_A_OUTPUT) | self.soc.read32(PORT_A_DIRECTION)) & MATRIX_ENABLE == 0
    }

    fn drops_write(&mut self, address: u32) -> bool {
        match self.retained_ram {
            RetainedRam::Works => false,
            RetainedRam::LosesRecord => RECORD.contains(&address),
            RetainedRam::ObeysWriteLimit => {
                (RECORD_ADDRESS..RAM.end).contains(&address) && self.soc.read32(WRITE_LIMIT) != 0
            }
        }
    }

    /// Lets the peripherals catch up, and notes the length of the MIDI transfer
    /// that arrives meanwhile.
    pub(crate) fn advance(&mut self) {
        let waiting = self.soc.usb.midi_pending();
        self.soc.advance(0);
        let packets = waiting.saturating_sub(self.soc.usb.midi_pending());
        if packets > 0 {
            self.received_bytes = packets * PACKET_BYTES;
        }
    }

    fn copy(&mut self) {
        let [length, source, _, target] =
            [0, 4, 8, 12].map(|offset| self.soc.read32(self.copy_task + offset));
        let mut data: Vec<u8> = (0..length)
            .map(|offset| self.soc.read8(source + offset))
            .collect();
        let received = if source == self.soc.read32(USB_CONTROL_BUFFER) {
            Some(SETUP_BYTES)
        } else if source == self.soc.read32(USB_MIDI_BUFFER) {
            Some(self.received_bytes)
        } else {
            None
        };
        if let Some((payload, [low, high, ..])) =
            received.and_then(|bytes| data.split_at_mut_checked(bytes))
        {
            [*low, *high] = usb_crc(payload).to_le_bytes();
        }
        for (address, byte) in (target..).zip(data) {
            self.soc.write8(address, byte);
        }
    }

    fn write_bridge(&mut self, address: u32, value: u32) {
        let ran = self.watchdog_runs();
        self.bridge.write(&mut self.soc, address, value);
        if ran && !self.watchdog_runs() {
            self.watchdog_stopped_early = self.rom_request() != *DOWNLOAD_MODE;
        }
        let mode = self.soc.p33.reg(WATCHDOG_MODE, false);
        self.wrong_mode_since = (self.watchdog_runs() && mode & EXPIRY_KEEPS_RUNNING != 0)
            .then(|| self.wrong_mode_since.unwrap_or(self.soc.periph.cycles));
    }

    /// Notes a request to reset the cores. The chip carries it out at once. Here the image goes on
    /// until the watchdog expires, and may repeat the request.
    fn write_core_reset(&mut self, value: u32) {
        let store = self.store.as_ref();
        let is_waiting = store.is_some_and(|store| store.lets_second_processor_wait());
        if let Err(misuse) = self.hold.expect_end(is_waiting) {
            self.misuse.get_or_insert(misuse);
        }
        let changed = value ^ self.soc.read32(CORE_RESET);
        if changed == RESET_CORES {
            self.core_reset = Some(self.state());
            let now = self.soc.periph.cycles;
            if let Some(store) = &mut self.store {
                store.note_core_reset(now);
            }
        } else if changed != 0 || value & RESET_CORES == 0 {
            self.misuse = Some(format!(
                "the image changed the bits {changed:#x} of the core reset register"
            ));
        }
        self.soc.write32(CORE_RESET, value);
    }

    fn watch_panel(&mut self, address: u32, value: u32) {
        let soc = &mut self.soc;
        let Some(transfer) = PanelLog::transfer(address, value, |register| soc.read32(register))
        else {
            return;
        };
        self.display_transfers += 1;
        let cycle = soc.periph.cycles;
        let mut read = |part: MemoryPart| -> Vec<u8> {
            (part.start..part.start + part.bytes)
                .map(|address| soc.read8(address))
                .collect()
        };
        let (is_data, bytes) = match transfer {
            Transfer::Command(command) => (false, vec![command]),
            Transfer::Data(byte) => (true, vec![byte]),
            Transfer::CommandMemory(part) => (false, read(part)),
            Transfer::DataMemory(part) => (true, read(part)),
        };
        if is_data {
            self.load.note_data(&self.soc, &bytes);
            self.panel.data(bytes.into_iter(), cycle);
        } else {
            for command in bytes {
                self.load.note_command(command);
                self.panel.command(command, cycle);
            }
        }
    }

    fn write_copy_unit(&mut self, address: u32, value: u32) {
        if address == COPY_TASK {
            self.copy_task = value;
            return;
        }
        if address != COPY_CONTROL {
            return;
        }
        let done = self.copy_control & COPY_DONE & !(value << 1);
        self.copy_control = (value & !(COPY_CLEAR_DONE | COPY_DONE)) | done;
        if value & COPY_START != 0 {
            self.copy();
            self.copy_control |= COPY_DONE;
        }
    }

    fn read_register(&mut self, address: u32) -> u32 {
        match address {
            ADC_CONTROL if self.adc_is_stuck => self.soc.read32(address) & !ADC_DONE,
            DISPLAY_CONTROL => {
                let is_stuck = self.display_is_stuck();
                let value = self.soc.read32(address) & if is_stuck { !TRANSFER_DONE } else { !0 };
                self.load.note_display(value & TRANSFER_DONE != 0);
                value
            }
            ENDPOINT_ACCESS => self.host_reads.read(&mut self.soc),
            COPY_CONTROL => self.copy_control,
            COPY_TASK => self.copy_task,
            ACCESS_KEY => self.access_is_open.into(),
            SYSTEM_RESET_CAUSE => self.system_reset_cause.into(),
            TIMER4_COUNT => {
                let runs = self.soc.periph.read(TIMER4_CONTROL) != Some(0);
                self.timer4.shows(runs, self.soc.read32(address))
            }
            FLASH_CONTROL => self.flash_setting[0],
            FLASH_CLOCK => self.flash_setting[1],
            INTERRUPT_CONFIGURATION => self.soc.read32(address) & !EXCEPTION_SETTING,
            CPU1_CONTROL => {
                self.hold.note_read(&mut self.soc, self.access_is_open);
                visible_control(&mut self.soc)
            }
            PORT_B_INPUT => match self.jack {
                Jack::Empty => self.soc.read32(address) | JACK_SWITCH,
                Jack::Plugged => self.soc.read32(address) & !JACK_SWITCH,
            },
            PORT_A_INPUT if !self.matrix_is_enabled() => {
                self.misuse =
                    Some("the image read a row of the key matrix, which is not enabled".to_owned());
                self.soc.read32(address)
            }
            _ if Bridge::covers(address) => self.bridge.read(&mut self.soc, address),
            _ => self.soc.read32(address),
        }
    }

    fn write_register(&mut self, address: u32, value: u32) {
        if self.is_start_gate(address, value) {
            self.soc.write32(address, value);
            return;
        }
        if address == CPU1_CONTROL && self.is_release(value) {
            self.release_cpu1(value);
            return;
        }
        if !self.clock.takes_effect(&mut self.soc, address, value) {
            return;
        }
        self.watch_hold(address, value);
        self.watch_panel(address, value);
        match address {
            ENDPOINT_ACCESS => self.host_reads.write(&mut self.soc, value),
            COPY_CONTROL | COPY_TASK => self.write_copy_unit(address, value),
            ACCESS_KEY => self.access_is_open ^= value == ACCESS_TOGGLE,
            CPU1_CONTROL if self.loses_hold(value) => self.lost_holds -= 1,
            CORE_RESET => self.write_core_reset(value),
            EXCEPTION_CAUSES => {
                let causes = self.soc.read32(address);
                self.soc.write32(address, causes & !value);
            }
            _ if Bridge::covers(address) => self.write_bridge(address, value),
            _ if LOCKED_REGISTERS.contains(&address) && !self.access_is_open => {}
            _ if self.drops_write(address) => {}
            _ => self.soc.write32(address, value),
        }
    }
}

fn usb_crc(data: &[u8]) -> u16 {
    !data.iter().fold(0xffff, |crc, &byte| {
        (0..8).fold(crc ^ u16::from(byte), |crc, _| {
            (crc >> 1) ^ if crc & 1 == 1 { 0xa001 } else { 0 }
        })
    })
}

impl Bus for BoardBus {
    #[inline]
    fn read8(&mut self, address: u32) -> u8 {
        if let Some(value) = self.read_store(address, 1) {
            return value.to_le_bytes()[0];
        }
        self.reads_memory(address, 1);
        self.soc.read8(address)
    }
    #[inline]
    fn read16(&mut self, address: u32) -> u16 {
        if let Some(value) = self.read_store(address, 2) {
            let [low, high, ..] = value.to_le_bytes();
            return u16::from_le_bytes([low, high]);
        }
        self.reads_memory(address, 2);
        self.soc.read16(address)
    }
    #[inline]
    fn read32(&mut self, address: u32) -> u32 {
        if let Some(value) = self.read_store(address, 4) {
            return value;
        }
        if self.reads_memory(address, 4) {
            self.questions_for_work += u32::from(address == FINISHED_WORK);
            return self.soc.read32(address);
        }
        self.read_register(address)
    }
    #[inline]
    fn fetch32(&mut self, address: u32) -> u32 {
        self.soc.fetch32(address)
    }
    #[inline]
    fn write8(&mut self, address: u32, value: u8) {
        if !StoreBoard::takes_words_only(address) && self.write_store(address, value.into()) {
            return;
        }
        if self.allows_narrow_write(address) {
            self.soc.write8(address, value);
        }
    }
    #[inline]
    fn write16(&mut self, address: u32, value: u16) {
        if self.allows_narrow_write(address) {
            self.soc.write16(address, value);
        }
    }
    #[inline]
    fn write32(&mut self, address: u32, value: u32) {
        if self.write_store(address, value) {
            return;
        }
        if self.used.note_write(address) != Place::Ram {
            self.write_register(address, value);
        } else if !self.drops_write(address) {
            self.soc.write32(address, value);
        }
    }
    fn tick(&mut self) -> bool {
        self.soc.tick() || self.clock.is_switching()
    }
    fn irq_pending(&self) -> bool {
        self.soc.irq_pending()
    }
    fn jit_mem(&mut self) -> Option<JitMem> {
        if self.retained_ram == RetainedRam::Works
            && !self.is_watching()
            && !self.clock.may_switch(&self.soc)
        {
            self.soc.jit_mem()
        } else {
            None
        }
    }
    fn tick_room(&self) -> u64 {
        self.soc.tick_room()
    }
    fn add_ticks(&mut self, ticks: u64) {
        self.soc.add_ticks(ticks);
    }
    note_and_pass_on!(soc);
    fn next_tick_due(&self) -> bool {
        self.soc.next_tick_due()
    }
    fn code_writes(&self) -> Option<u64> {
        self.soc.code_writes()
    }
    fn code_mark(&mut self, low: u32, high: u32) {
        self.soc.code_mark(low, high);
    }
    fn fetch_cost(&mut self, address: u32) {
        self.soc.fetch_cost(address);
    }
}
