use core::sync::atomic::AtomicU32;
use std::collections::HashSet;

use vave_hal::{
    Facts, HEADER_WORDS, Hardware, Job, Look, RamWord, Refusal, Register, Registers, Reporter,
    Reports, Since,
    simulated::{self, CHIP_BYTES, Command, Extent, FlashPort, HAS_RESET, Variant},
    store_range::{STORE, place_address, window_address},
};
use vave_project::{FlashPlace, PLACE_BYTES};

pub(crate) const MILLISECOND: u32 = 24_000;
pub(crate) const USUAL_STATUS: [u8; 2] = [0x00, 0x02];
pub(crate) const CONTROL: u32 = 0x0020_0301;
const STABLE: u32 = 0x0020_0f01;
const ENTRY: u32 = 0x01c4_0000;
const PARKING: u32 = 0x01c7_ef28;
pub(crate) const AUDIO_BUFFER: u32 = 0x01c1_0000;
const AUDIO_HALF: u32 = 256;
const GATES: u32 = 0x300;
const KEY: u8 = 0x5a;
/// What the bootloader leaves in the control word and in the speed of SPI0.
const SPI: [u32; 2] = [0x20, 9];
const HEADER: [u32; HEADER_WORDS] = [
    0x0200_0120,
    0x3_0000,
    0x83,
    u32::from_le_bytes(*b"app_"),
    u32::from_le_bytes(*b"area"),
    u32::from_le_bytes(*b"_hea"),
    u32::from_le_bytes(*b"d\0\x34\x12"),
];

pub(crate) const FACTS: Facts = Facts {
    identifier: [0xb3, 0x60, 0x14],
    status: USUAL_STATUS,
    control: CONTROL,
    stable_control: STABLE,
    exception_entry: ENTRY,
    parking: PARKING,
};

/// A chip that erases in 20 ms and programs in 3 ms.
///
/// It recovers from a reset as slowly as other chips do.
pub(crate) const VARIANT: Variant = Variant {
    recovery_time: 12 * 24_000,
    ..Variant::new(20 * 24_000, 3 * 24_000)
};

/// What a test finds in the place of a register or of the memory.
#[derive(Clone, Debug)]
pub(crate) struct Settings {
    pub(crate) header: [u32; HEADER_WORDS],
    pub(crate) base: u32,
    pub(crate) copy_control: u32,
    pub(crate) cpu1_control: u32,
    pub(crate) exception_entry: u32,
    /// What the second processor says while it is not held.
    pub(crate) parked: u32,
    pub(crate) audio_control: u32,
    pub(crate) audio_buffer: u32,
    pub(crate) audio_half: u32,
    pub(crate) audio: Vec<u32>,
    pub(crate) cache: u32,
    /// The bits that read wrong in the control word of the controller, and how often after it
    /// has been written.
    pub(crate) wrong_control: (u32, u32),
    pub(crate) processor: u32,
    /// The paths that report, each with the time after which it does so again.
    pub(crate) reporters: Vec<Reporter>,
    /// The time from the opening of the gates to the first report.
    pub(crate) report_delay: u32,
    /// An interrupt writes a sound into the audio buffer just before the gates close.
    pub(crate) plays_before_gates: bool,
    /// The time that passes just before the gates close, without any report.
    pub(crate) delay_before_gates: u32,
    /// The copy of the routine in RAM has a wrong bit.
    pub(crate) has_wrong_routine: bool,
    pub(crate) ignores_plain_range: bool,
    pub(crate) port_d: (u32, u32),
}

/// What a fault makes of an address and its inverse.
pub(crate) type HeldFault = fn(u32, u32) -> (u32, u32);

/// The time after which the watchdog resets the cores.
const WATCHDOG: u64 = 8_000 * 24_000;
const ENABLE: u32 = 1 << 3;
const FINISHED: u32 = 1 << 15;

fn register_at(address: u32) -> Register {
    [
        Register::FLASH_CONTROL,
        Register::PORT_D_OUTPUT,
        Register::SPI_CONTROL,
        Register::SPI_DATA,
    ]
    .into_iter()
    .find(|register| register.address() == address)
    .expect("the driver uses only these registers by their addresses")
}

/// A step that does not return to that in front of a command, as after a jump over its reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StepFault {
    /// After so many more commands.
    After(u32),
    Lost,
}

/// What the control register of SPI0 shows wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpiFault {
    /// A byte has always ended.
    Finished,
    /// SPI0 is always off.
    Off,
    /// The transfer with this number, counted from 1, ends at once, but later looks show no end.
    EndsAt(u32),
    NeverEnds,
}

/// A device with a simulated chip, whose time is the count of the crystal.
#[derive(Clone, Debug)]
pub(crate) struct SimulatedDevice {
    pub(crate) settings: Settings,
    pub(crate) port: FlashPort,
    pub(crate) memory: Vec<u8>,
    /// What the cache holds of the store.
    shown: Vec<u8>,
    /// The lines of the application that the cache holds without the descrambling.
    plain_lines: HashSet<u32>,
    time: u64,
    first_time: u32,
    opened: u64,
    control: u32,
    owner: u32,
    descrambling: u8,
    plain: (u32, u32),
    gates: u32,
    pub(crate) log: Vec<Command>,
    pub(crate) has_writer: bool,
    pub(crate) has_reset: bool,
    /// The chip and its memory at the moment of a loss of power. The code goes on for nothing.
    pub(crate) lost: Option<Box<(FlashPort, Vec<u8>, u64)>>,
    pub(crate) resets: u32,
    /// When the routine began to wait for the reset of the cores.
    stops_since: Option<u64>,
    /// The power goes in the erase or program with this number, counted from 1.
    pub(crate) loses_power_in: Option<u32>,
    /// An interrupt reports right after each look at the clock.
    pub(crate) reports_after_clock: bool,
    /// A sound begins before the check of the operation with this number.
    pub(crate) plays_in: Option<u32>,
    /// What a fault puts in the place of the numbers of each erase and program.
    pub(crate) numbers: Option<(u32, u32)>,
    /// The bits that read wrong each time after the controller has been turned on, and how
    /// often.
    pub(crate) wrong_after_write: Option<(u32, u32)>,
    /// The cache works without end once the controller has been turned on so often.
    pub(crate) keeps_cache_busy_after: Option<u32>,
    /// How often the controller has been turned on, and how often it has got its setting.
    pub(crate) window_starts: u32,
    pub(crate) window_settings: u32,
    /// The controller goes off again behind the start with this number.
    pub(crate) loses_window_after: Option<u32>,
    /// The first erase or program with this code stops the counter of the crystal.
    pub(crate) stops_timer_in: Option<u8>,
    /// When the counter of the crystal stopped.
    pub(crate) stopped_at: Option<u64>,
    /// How often a routine has taken an address for its next byte.
    pub(crate) holds: u32,
    /// The number of the time when a fault changes the address, counted from 1, and what it
    /// makes of both copies.
    pub(crate) held_fault: Option<(u32, HeldFault)>,
    /// The number of the time when a fault puts another address in both copies.
    pub(crate) held_address: Option<(u32, u32)>,
    /// The cache keeps every line from the discard with this number on, counted from 0.
    pub(crate) loses_discards_from: Option<u32>,
    pub(crate) discards: u32,
    /// The end of a command after which the step stays as it is.
    pub(crate) step_fault: Option<StepFault>,
    /// The transfer with this number, counted from 1, finds a step that does not fit.
    pub(crate) lost_transfer: Option<u32>,
    pub(crate) transfers: u32,
    pub(crate) spi_fault: Option<SpiFault>,
    /// The end of a command with this number, counted from 1, leaves the chip selected.
    pub(crate) kept_selected: Option<u32>,
    /// The bytes since the chip was selected, or nothing if it is not.
    sent: Option<u32>,
    /// The erases and programs that the chip has begun.
    begun: u32,
    reports: &'static Reports,
}

impl SimulatedDevice {
    pub(crate) fn new() -> Self {
        let mut memory: Vec<u8> = (0..CHIP_BYTES).map(pattern).collect();
        for address in STORE {
            memory[usize::try_from(address).unwrap()] = 0xff;
        }
        let port = FlashPort::new(VARIANT, USUAL_STATUS);
        Self::with(memory, port)
    }

    pub(crate) fn with(memory: Vec<u8>, port: FlashPort) -> Self {
        let mut device = Self {
            settings: Settings {
                header: HEADER,
                base: 0x4000,
                copy_control: 0,
                cpu1_control: 1 << 1,
                exception_entry: ENTRY,
                parked: 0,
                audio_control: 1 << 11,
                audio_buffer: AUDIO_BUFFER,
                audio_half: AUDIO_HALF,
                audio: vec![0; 2 * usize::try_from(AUDIO_HALF).unwrap()],
                cache: 1 << 14,
                wrong_control: (0, 0),
                processor: 0,
                reporters: vec![
                    Reporter::MainLoop,
                    Reporter::Audio,
                    Reporter::Usb,
                    Reporter::Watchdog,
                ],
                report_delay: MILLISECOND,
                plays_before_gates: false,
                delay_before_gates: 0,
                has_wrong_routine: false,
                ignores_plain_range: false,
                port_d: (0b1101, 1),
            },
            port,
            memory,
            shown: Vec::new(),
            plain_lines: HashSet::new(),
            time: 0,
            // The count comes round in the middle of a test.
            first_time: u32::MAX - 100 * MILLISECOND,
            opened: 0,
            control: CONTROL,
            owner: 1 << 5 | 0x8000,
            descrambling: 1,
            plain: (0, 0),
            gates: GATES,
            log: Vec::new(),
            has_writer: false,
            has_reset: false,
            lost: None,
            resets: 0,
            stops_since: None,
            loses_power_in: None,
            reports_after_clock: false,
            plays_in: None,
            numbers: None,
            wrong_after_write: None,
            keeps_cache_busy_after: None,
            window_starts: 0,
            window_settings: 0,
            loses_window_after: None,
            stops_timer_in: None,
            stopped_at: None,
            holds: 0,
            held_address: None,
            held_fault: None,
            loses_discards_from: None,
            discards: 0,
            step_fault: None,
            lost_transfer: None,
            transfers: 0,
            spi_fault: None,
            kept_selected: None,
            sent: None,
            begun: 0,
            reports: Box::leak(Box::default()),
        };
        for line in STORE.step_by(32) {
            device.load_line(line);
        }
        for (offset, word) in [0, 4].into_iter().zip(SPI) {
            device.port.write(offset, word, 0, &mut device.memory);
        }
        device.report();
        device
    }

    /// Switches the power off and on, after a part of the operation that the chip makes.
    pub(crate) fn restart(mut self, extent: Extent) -> Self {
        let mut now = self.time;
        if let Some(lost) = self.lost.take() {
            (self.port, self.memory, now) = *lost;
        }
        self.port.cut_power(now, &mut self.memory, extent);
        Self::with(self.memory, self.port)
    }

    /// Resets the cores, which leaves the chip as it is. The bootloader takes longer than the
    /// chip still works.
    pub(crate) fn restart_cores(mut self) -> Self {
        let time = self.time + 3_000 * u64::from(MILLISECOND);
        self.port.settle(time, &mut self.memory);
        self.port.reset_processor();
        let mut device = Self::with(self.memory, self.port);
        device.time = time;
        device.report();
        device
    }

    pub(crate) fn reports(&self) -> &'static Reports {
        self.reports
    }

    pub(crate) const fn stop_timer(&mut self) {
        self.stopped_at = Some(self.time);
    }

    fn now(&self) -> u32 {
        let time = self.stopped_at.unwrap_or(self.time);
        let time = u32::try_from(time & u64::from(u32::MAX)).unwrap();
        self.first_time.wrapping_add(time)
    }

    pub(crate) fn pass(&mut self, ticks: u32) {
        self.time += u64::from(ticks);
        if self.gates & GATES == GATES
            && self.time - self.opened >= u64::from(self.settings.report_delay)
        {
            self.report();
        }
    }

    fn report(&self) {
        for reporter in &self.settings.reporters {
            self.reports.note(*reporter, self.now());
        }
    }

    fn load_line(&mut self, flash: u32) {
        let window = window_address(flash);
        let is_plain = self.descrambling & 2 != 0
            && (self.plain.0..=self.plain.1).contains(&window)
            && !self.settings.ignores_plain_range;
        if flash < STORE.start {
            if is_plain {
                self.plain_lines.insert(flash);
            } else {
                self.plain_lines.remove(&flash);
            }
            return;
        }
        let key = if is_plain { 0 } else { KEY };
        let start = usize::try_from(flash).unwrap();
        let place = usize::try_from(flash - STORE.start).unwrap();
        self.shown.resize(self.shown.len().max(place + 32), 0);
        for (shown, byte) in self.shown[place..]
            .iter_mut()
            .zip(&self.memory[start..][..32])
        {
            *shown = byte ^ key;
        }
    }

    /// Returns whether everything outside the store holds what it held at first.
    pub(crate) fn is_untouched_outside(&self) -> bool {
        (0..CHIP_BYTES)
            .filter(|address| !STORE.contains(&u32::try_from(*address).unwrap()))
            .all(|address| self.memory[address] == pattern(address))
    }

    pub(crate) fn has_window(&self) -> bool {
        (self.control ^ CONTROL) & STABLE == 0
    }

    /// Gives SPI0 a byte if the step that was `taken` is `HERE`.
    fn send_step<const HERE: u32>(
        &mut self,
        step: &mut u32,
        taken: u32,
        byte: u32,
        next: u32,
    ) -> bool {
        if self.loses_step() || taken != HERE {
            return false;
        }
        self.sent = self.sent.map(|sent| sent + 1);
        Registers::write(self, Register::SPI_DATA, byte);
        *step = next.wrapping_add(simulated::ON_ITS_WAY);
        true
    }

    /// Counts a transfer, and returns whether a fault takes its step away.
    fn loses_step(&mut self) -> bool {
        self.transfers += 1;
        self.lost_transfer == Some(self.transfers)
    }

    fn run(&mut self, run: impl FnOnce(&mut Self) -> u32) -> u32 {
        assert!(!self.has_reset, "the device goes on after a reset");
        let gates = self.gates;
        let port_d = self.settings.port_d;
        let code = run(self);
        assert_eq!(self.has_reset, code == HAS_RESET);
        if !self.has_reset {
            assert_eq!(self.gates, gates, "the gates stay closed");
            assert_eq!(self.owner, 1 << 5 | 0x8000);
            assert_eq!(self.settings.port_d, port_d);
            assert_eq!([0, 4].map(|offset| self.port.read(offset)), SPI);
            assert!(
                self.plain_lines.is_empty(),
                "code in flash would be scrambled"
            );
        }
        code
    }
}

fn pattern(address: usize) -> u8 {
    let [.., high] = u32::try_from(address)
        .unwrap()
        .wrapping_mul(0x9e37_79b1)
        .to_le_bytes();
    high
}

impl Registers for SimulatedDevice {
    fn read(&mut self, register: Register) -> u32 {
        // The code then waits for seconds.
        let ticks = if self.port.has_failed() { 1_000 } else { 1 };
        self.pass(ticks);
        match register {
            Register::TIMER4_COUNT => self.now(),
            Register::FLASH_CONTROL => {
                let (bits, times) = self.settings.wrong_control;
                if times > 0 && self.control != 0 {
                    self.settings.wrong_control.1 -= 1;
                    return self.control ^ bits;
                }
                self.control
            }
            Register::FLASH_BASE => self.settings.base,
            Register::COPY_CONTROL => self.settings.copy_control,
            Register::PORT_D_OUTPUT => self.settings.port_d.0,
            Register::PORT_D_DIRECTION => self.settings.port_d.1,
            Register::PIN_OWNER => self.owner,
            Register::CORE_RESET => 0x100,
            Register::SPI_CONTROL => {
                let mut word = self.port.read(0);
                match self.spi_fault {
                    Some(SpiFault::Finished) => word |= FINISHED,
                    Some(SpiFault::Off) => word &= !ENABLE,
                    Some(SpiFault::EndsAt(number))
                        if number == self.transfers && self.sent.is_some() =>
                    {
                        word |= FINISHED;
                        self.spi_fault = Some(SpiFault::NeverEnds);
                    }
                    Some(SpiFault::NeverEnds) if self.sent.is_some() => word &= !FINISHED,
                    Some(SpiFault::EndsAt(_) | SpiFault::NeverEnds) | None => {}
                }
                word
            }
            Register::SPI_SPEED | Register::SPI_DATA => {
                let offset = register.address() - Register::SPI_CONTROL.address();
                self.port.read(offset)
            }
            Register::AUDIO_CONTROL => self.settings.audio_control,
            Register::AUDIO_BUFFER => self.settings.audio_buffer,
            Register::AUDIO_HALF => self.settings.audio_half,
            Register::EXCEPTION_ENTRY => self.settings.exception_entry,
            Register::CPU1_CONTROL => self.settings.cpu1_control,
            Register::CACHE => self.settings.cache,
            _ => panic!("the driver reads {register:?}"),
        }
    }

    fn write(&mut self, register: Register, value: u32) {
        assert_eq!(self.gates & GATES, 0, "the gates are open");
        self.pass(1);
        match register {
            Register::FLASH_CONTROL => {
                assert!(
                    value == 0 || !self.port.is_busy(self.time),
                    "the chip works"
                );
                let was_off = core::mem::replace(&mut self.control, value) == 0;
                self.window_settings += u32::from(value != 0);
                self.window_starts += u32::from(value != 0 && was_off);
                if self.keeps_cache_busy_after == Some(self.window_starts) {
                    self.settings.cache = 0;
                }
                if let Some(wrong) = self.wrong_after_write
                    && value != 0
                    && was_off
                {
                    self.settings.wrong_control = wrong;
                }
            }
            Register::PORT_D_OUTPUT => {
                let value = match &mut self.kept_selected {
                    Some(0) => value & !1,
                    Some(ends) => {
                        *ends -= value & 1;
                        value & !u32::from(*ends == 0)
                    }
                    None => value,
                };
                self.settings.port_d.0 = value;
                let is_selected = (value | self.settings.port_d.1) & 1 == 0;
                assert!(!is_selected || self.control == 0, "the window is on");
                let is_step_lost = self.step_fault == Some(StepFault::Lost);
                assert!(!is_selected || !is_step_lost, "the step is wrong");
                self.sent = is_selected.then_some(self.sent.unwrap_or(0));
                let command = self.port.select(is_selected, self.time, &mut self.memory);
                self.log.extend(command);
                let has_begun = command.is_some_and(|command| command.has_effect);
                if has_begun && self.stops_timer_in == command.map(|command| command.code) {
                    self.stopped_at = Some(self.time);
                }
                self.begun += u32::from(has_begun);
                if has_begun && self.loses_power_in == Some(self.begun) {
                    let state = (self.port.clone(), self.memory.clone(), self.time);
                    self.lost = Some(Box::new(state));
                }
            }
            Register::PORT_D_DIRECTION => {
                self.settings.port_d.1 = value;
                if self.loses_window_after == Some(self.window_starts) {
                    self.control = 0;
                }
            }
            Register::PIN_OWNER => self.owner = value,
            Register::CORE_RESET => {
                assert_eq!(value, 0x110);
                assert!(!self.port.is_recovering(self.time), "the chip recovers");
                self.has_reset = true;
            }
            Register::SPI_CONTROL | Register::SPI_SPEED | Register::SPI_DATA => {
                if register == Register::SPI_DATA {
                    assert_eq!(self.control, 0, "the window is on");
                    assert_eq!(self.owner & 1 << 5, 0, "the controller has the pins");
                    self.pass(14);
                }
                let offset = register.address() - Register::SPI_CONTROL.address();
                self.port.write(offset, value, self.time, &mut self.memory);
            }
            Register::PLAIN_FIRST => self.plain.0 = value,
            Register::PLAIN_LAST => self.plain.1 = value,
            _ => panic!("the driver writes {register:?}"),
        }
    }

    fn descrambling(&mut self) -> u8 {
        self.descrambling
    }

    fn set_descrambling(&mut self, value: u8) {
        self.descrambling = value;
    }

    fn read_ram(&mut self, word: RamWord) -> u32 {
        if word.address() == PARKING {
            return self.settings.parked;
        }
        let index = usize::try_from((word.address() - AUDIO_BUFFER) / 4).unwrap();
        self.settings.audio.get(index).copied().unwrap_or(0)
    }

    fn read_window(&mut self, flash: u32) -> u8 {
        assert_ne!(self.control, 0, "the window is off");
        let is_plain = self.plain_lines.contains(&(flash & !31));
        let key = if is_plain { 0 } else { KEY };
        self.memory[usize::try_from(flash).unwrap()] ^ key
    }

    fn sync(&mut self) {}

    fn hold(&mut self, address: u32, inverse: u32) -> (u32, u32) {
        self.holds += 1;
        if let Some((hold, address)) = self.held_address
            && hold == self.holds
        {
            return (address, !address);
        }
        match self.held_fault {
            Some((hold, fault)) if hold == self.holds => fault(address, inverse),
            _ => (address, inverse),
        }
    }

    fn hold_all(&mut self, [address, inverse, byte, step]: [u32; 4]) -> [u32; 4] {
        let (address, inverse) = self.hold(address, inverse);
        [address, inverse, byte, step]
    }

    fn send_held(&mut self, byte: u32) {
        Registers::write(self, Register::SPI_DATA, byte);
    }

    fn load(&mut self, word: &u32) -> u32 {
        *word
    }

    fn store(&mut self, word: &mut u32, value: u32) {
        *word = value;
    }

    fn sector(&mut self, address: u32) -> u32 {
        address >> 12
    }

    fn is_step<const HERE: u32>(&mut self, step: &u32) -> bool {
        *step == HERE
    }

    fn move_step(&mut self, step: &mut u32, distance: u32) {
        *step = step.wrapping_add(distance);
    }

    fn send_any<const HERE: u32>(&mut self, step: &mut u32, byte: u32) -> bool {
        let taken = self.take_step(step);
        self.send_step::<HERE>(step, taken, byte, HERE)
    }

    fn send<const HERE: u32, const NEXT: u32, const VALUE: u8>(&mut self, step: &mut u32) -> bool {
        let taken = self.take_step(step);
        self.send_step::<HERE>(step, taken, VALUE.into(), NEXT)
    }

    fn take_step(&mut self, step: &u32) -> u32 {
        let control = Registers::read(self, Register::SPI_CONTROL);
        if control & (ENABLE | FINISHED) == ENABLE {
            *step
        } else {
            0
        }
    }

    fn send_held_counted<const HERE: u32, const NEXT: u32>(
        &mut self,
        step: &mut u32,
        taken: u32,
        before: u32,
        byte: u32,
    ) -> bool {
        let taken = taken.wrapping_sub(before);
        self.send_step::<HERE>(step, taken, byte, NEXT.wrapping_add(byte))
    }

    fn finish_step(&mut self, step: &mut u32) {
        let control = Registers::read(self, Register::SPI_CONTROL);
        let missing = !control & FINISHED;
        *step = step.wrapping_sub(simulated::ON_ITS_WAY + missing);
    }

    fn forget_byte<const HERE: u32>(&mut self, step: &mut u32) {
        *step = (step.wrapping_sub(HERE) >> 8).wrapping_add(HERE);
    }

    fn end_command<const HERE: u32, const NEXT: u32>(&mut self, step: &mut u32) {
        if *step != HERE || self.settings.port_d.0 & 1 == 0 {
            return;
        }
        self.step_fault = match self.step_fault {
            Some(StepFault::After(1)) => Some(StepFault::Lost),
            Some(StepFault::After(ends)) => Some(StepFault::After(ends - 1)),
            Some(StepFault::Lost) | None => None,
        };
        if self.step_fault != Some(StepFault::Lost) {
            *step = NEXT;
        }
    }

    fn begin_steps(&mut self, step: &mut u32) {
        let is_on = Registers::read(self, Register::FLASH_CONTROL) & 1;
        *step = simulated::COMMAND - 1 + is_on;
    }

    fn reset_after<const TICKS: u32>(&mut self, since: &Since) -> bool {
        let now = Registers::read(self, Register::TIMER4_COUNT);
        let first = *self.stops_since.get_or_insert(self.time);
        if self.time - first >= WATCHDOG {
            self.has_reset = true;
            self.resets += 1;
        } else if since.count == !since.inverse && now.wrapping_sub(since.count) >= TICKS {
            Registers::write(self, Register::CORE_RESET, 0x110);
            self.resets += 1;
        } else {
            self.pass(MILLISECOND);
        }
        self.has_reset
    }

    fn read_at<const ADDRESS: u32>(&mut self) -> u32 {
        Registers::read(self, register_at(ADDRESS))
    }

    fn write_at<const ADDRESS: u32>(&mut self, word: u32) {
        Registers::write(self, register_at(ADDRESS), word);
    }

    fn hide_window(&mut self) {
        Registers::write(self, Register::FLASH_CONTROL, 0);
    }

    fn show_window<const HERE: u32>(&mut self, step: &u32, setting: u32) {
        if *step == HERE {
            Registers::write(self, Register::FLASH_CONTROL, setting);
        }
    }

    fn close_gates(&mut self) -> u32 {
        if self.settings.plays_before_gates {
            self.settings.audio[300] = 1;
        }
        self.time += u64::from(self.settings.delay_before_gates);
        core::mem::replace(&mut self.gates, 0)
    }

    fn restore_gates_with_window(&mut self, setting: u32) {
        assert_ne!(
            self.control & 1,
            0,
            "the interrupts come back without the window"
        );
        self.restore_gates(setting);
    }

    fn restore_gates(&mut self, setting: u32) {
        self.gates = setting;
        self.opened = self.time;
    }

    fn processor(&mut self) -> u32 {
        self.settings.processor
    }

    fn discard(&mut self, line: u32) {
        assert_eq!(line % 32, 0);
        self.discards += 1;
        if self
            .loses_discards_from
            .is_some_and(|first| self.discards > first)
        {
            return;
        }
        self.load_line(line + STORE.start - window_address(STORE.start));
    }

    fn await_reset(&mut self) {
        assert!(self.has_reset);
        self.resets += 1;
    }
}

impl Hardware for SimulatedDevice {
    fn ticks(&mut self) -> u32 {
        let ticks = self.read(Register::TIMER4_COUNT);
        if self.reports_after_clock {
            self.time += 1;
            self.report();
        }
        ticks
    }

    fn check_before_write(&mut self, facts: &Facts, last_feed: &AtomicU32) -> Result<(), Refusal> {
        if let Some(left) = &mut self.plays_in {
            *left -= 1;
            if *left == 0 {
                self.plays_in = None;
                self.settings.audio[0] = 1;
            }
        }
        simulated::check_before_write(self, facts, last_feed)
    }

    fn look(&mut self, look: &mut Look) -> u32 {
        self.run(|device| simulated::look(device, look))
    }

    fn load_writer(&mut self) {
        self.has_writer = true;
    }

    fn has_writer(&mut self) -> bool {
        self.has_writer && !self.settings.has_wrong_routine
    }

    fn write(&mut self, job: &mut Job<'_>) -> u32 {
        assert!(self.has_writer);
        if let Some((place, number)) = self.numbers {
            simulated::set_numbers(job, place, number);
        }
        self.run(|device| simulated::write(device, job))
    }

    fn remove_writer(&mut self) {
        self.has_writer = false;
    }

    fn application_header(&mut self) -> [u32; HEADER_WORDS] {
        self.settings.header
    }

    fn window(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let start = usize::try_from(place_address(place) - STORE.start).unwrap();
        self.shown[start..].first_chunk().unwrap()
    }

    fn discard(&mut self, place: FlashPlace) {
        let start = window_address(place_address(place));
        for line in (start..).step_by(32).take(PLACE_BYTES / 32) {
            Registers::discard(self, line);
        }
    }
}
