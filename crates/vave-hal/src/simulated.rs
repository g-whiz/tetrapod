//! A model of the flash chip UC25HQ80 and of the bus to it, after the data sheet of the chip.
//!
//! [`FlashPort`] takes the writes and reads of the registers of SPI0 and of the pins, and
//! changes the memory of the chip, which its caller holds. The time comes from the caller too,
//! in any unit. What the sheet leaves open can be chosen in [`Variant`].

use core::sync::atomic::AtomicU32;

use crate::{
    Facts, Job, Look, Refusal, Registers,
    routine::{self, RESET, Request},
    step,
    store_range::STORE,
};

/// The number of bytes of the chip.
pub const CHIP_BYTES: usize = 1 << 20;
/// The code that a simulated routine returns after it has reset the cores.
pub const HAS_RESET: u32 = RESET;
/// The number with which the driver asks its routine for an erase.
pub const ERASE_REQUEST: u32 = Request::Erase as u32;
/// The number with which it asks for a program.
pub const PROGRAM_REQUEST: u32 = Request::Program as u32;

/// The step in front of a command.
pub const COMMAND: u32 = step::COMMAND;
/// Is added to the next step as long as the byte in front of it is on its way.
pub const ON_ITS_WAY: u32 = step::ON_ITS_WAY;

const PAGE: usize = 256;
/// The chip ignores the bits of an address above these.
const LAST_ADDRESS: u32 = 0xf_ffff;
const SECTOR: usize = 4096;

const BUSY: u8 = 1;
const MAY_WRITE: u8 = 1 << 1;
const COMPLEMENT: u8 = 1 << 6;

const ENABLE: u32 = 1 << 3;
const RECEIVES: u32 = 1 << 12;
const CLEAR: u32 = 1 << 14;
const FINISHED: u32 = 1 << 15;
/// The mode and the speed with which the chip understands the bus, without the bits above.
const MODE: u32 = 0x21;
const SPEED: u32 = 3;

/// Fills a part of the flash with numbers that follow no rule, as compressed code looks.
pub fn fill_with_noise(part: &mut [u8]) {
    let mut state = 0x2545_f491_u32;
    for byte in part {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        [*byte, ..] = state.to_le_bytes();
    }
}

/// Fills a part of the flash as an update of other firmware leaves it: each sector begins with
/// the record of a file and holds noise, and 256 bytes before its end lies a request to run the
/// update. Both have right checksums.
pub fn fill_with_an_old_update(part: &mut [u8]) {
    const REQUEST: usize = SECTOR - PAGE;
    fill_with_noise(part);
    let (sectors, _) = part.as_chunks_mut::<SECTOR>();
    for sector in sectors {
        let mut file = [0; 32];
        file[4..8].copy_from_slice(&0x000e_a000_u32.to_le_bytes());
        file[8..12].copy_from_slice(&0x4e01_u32.to_le_bytes());
        file[16..23].copy_from_slice(b"ota.bin");
        let mut request = [0; 80];
        request[2..8].copy_from_slice(&[0x0d, 0x5a, 0x01, 0x5a, 0x41, 0x54]);
        request[8..15].copy_from_slice(b"ota.bin");
        request[72..76].copy_from_slice(&0x000e_a000_u32.to_le_bytes());
        for (start, record) in [(0, &mut file[..]), (REQUEST, &mut request[..])] {
            let crc = crc16(&record[2..]);
            record[..2].copy_from_slice(&crc.to_le_bytes());
            sector[start..][..record.len()].copy_from_slice(record);
        }
    }
}

/// CRC16/XMODEM, which these records use.
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte) << 8, |crc, _| {
            crc << 1 ^ if crc >> 15 == 1 { 0x1021 } else { 0 }
        })
    })
}

/// Runs the reading routine with simulated registers, and returns its code.
pub fn look(registers: &mut impl Registers, look: &mut Look) -> u32 {
    routine::look(registers, look)
}

/// Runs the writing routine with simulated registers and closed gates, and returns its code.
pub fn write(registers: &mut impl Registers, job: &Job<'_>) -> u32 {
    routine::with_closed_gates(registers, |registers| routine::write(registers, job))
}

/// Makes the checks before a write with simulated registers.
///
/// # Errors
///
/// Returns the [`Refusal`] of the first check that failed.
pub fn check_before_write(
    registers: &mut impl Registers,
    facts: &Facts,
    last_feed: &AtomicU32,
) -> Result<(), Refusal> {
    routine::check_before_write(registers, facts, last_feed)
}

/// Replaces the numbers of the place and of the sector or page in a job, as a fault could.
pub const fn set_numbers(job: &mut Job<'_>, place: u32, number: u32) {
    job.place = place;
    job.number = number;
}

/// How a chip differs from the usual one.
#[expect(
    clippy::exhaustive_structs,
    reason = "a test names the faults that it wants"
)]
#[derive(Clone, Copy, Debug)]
pub struct Variant {
    /// The identifier.
    pub identifier: [u8; 3],
    /// How long an erase takes, or `None` if it never ends.
    pub erase_time: Option<u64>,
    /// How long a program takes, or `None` if it never ends.
    pub program_time: Option<u64>,
    /// How long the chip obeys nothing after the command that resets it.
    pub recovery_time: u64,
    /// Erases and programs take their time and change nothing.
    pub is_worn: bool,
    /// The chip takes no permission to write.
    pub ignores_permission: bool,
    /// From this erase or program on, counted from 1, every byte that is read is this one.
    pub stuck_answer: Option<(u32, u8)>,
    /// What the bus makes of each address.
    pub address_fault: Option<fn(u32) -> u32>,
}

impl Variant {
    /// The chip as its data sheet describes it, with these times.
    #[must_use]
    pub const fn new(erase_time: u64, program_time: u64) -> Self {
        Self {
            identifier: [0xb3, 0x60, 0x14],
            erase_time: Some(erase_time),
            program_time: Some(program_time),
            recovery_time: 0,
            is_worn: false,
            ignores_permission: false,
            stuck_answer: None,
            address_fault: None,
        }
    }
}

/// How much of an operation has happened when it ends early.
#[expect(
    clippy::exhaustive_enums,
    reason = "a test chooses one of them, and a new one needs a new test"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    /// Nothing.
    None,
    /// The first half of the bytes.
    Half,
    /// Everything.
    Full,
}

/// A command that has ended.
#[expect(
    clippy::exhaustive_structs,
    reason = "a test looks at every part of a command"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    /// The first byte.
    pub code: u8,
    /// The number of bytes, with the first one.
    pub bytes: usize,
    /// The address, if the command has one and it was complete.
    pub address: Option<u32>,
    /// Whether the chip has begun an erase or a program.
    pub has_effect: bool,
    /// The status registers before the command.
    pub status: [u8; 2],
}

/// Returns the first command of a log that the driver must not send, with the reason.
///
/// The driver sends only commands that it needs. Each erase and program lies in the store, begins
/// at a sector or a page, and follows a permission and a look at the status. No command may
/// write a status register.
/// With a failing bus, a command may end too early. The driver itself may end a write before
/// its whole address was sent, and then takes the permission back at once.
#[must_use]
pub fn find_misuse(log: &[Command], has_bus_fault: bool) -> Option<(usize, &'static str)> {
    let misuse = |index: usize, command: &Command| {
        let before = |count: usize| {
            let command = index.checked_sub(count).and_then(|index| log.get(index));
            command.map(|command| command.code)
        };
        let has_length =
            |bytes: usize| command.bytes == bytes || has_bus_fault && command.bytes < bytes;
        match command.code {
            0x9f | 0x05 | 0x35 | 0x03 | 0x06 | 0x04 | 0x66 | 0x99 => None,
            0x01 | 0x31 | 0x11 | 0x50 => Some("the driver writes a status register"),
            0x02 | 0x20 => {
                let (bytes, unit) = if command.code == 0x20 {
                    (4, SECTOR)
                } else {
                    (4 + PAGE, PAGE)
                };
                let is_outside = command.address.map_or(command.bytes >= 4, |address| {
                    !STORE.contains(&address)
                        || !usize::try_from(address).is_ok_and(|address| address % unit == 0)
                });
                let after = log.iter().skip(index + 1).find(|after| after.code != 0x05);
                let is_cut_off = command.bytes < 4
                    && !command.has_effect
                    && log.get(index + 1).is_some_and(|next| next.code == 0x04);
                if is_outside {
                    Some("a write reaches outside the store")
                } else if !has_length(bytes) && !is_cut_off {
                    Some("a write has the wrong length")
                } else if [before(2), before(1)] != [Some(0x06), Some(0x05)] {
                    Some("a write does not follow a permission and a look at the status")
                } else if command.status[0] != MAY_WRITE {
                    Some("a write follows another status than the usual one")
                } else if after.is_some_and(|after| !matches!(after.code, 0x04 | 0x66)) {
                    Some("the permission to write stays after a write")
                } else {
                    None
                }
            }
            _ => Some("the driver does not need the command"),
        }
    };
    let mut commands = log.iter().enumerate();
    commands.find_map(|(index, command)| Some((index, misuse(index, command)?)))
}

#[derive(Clone, Copy, Debug)]
enum Operation {
    Erase(usize),
    Program(usize),
}

/// The bus with the flash chip.
#[derive(Clone, Debug)]
pub struct FlashPort {
    /// The behaviour of the chip.
    variant: Variant,
    control: u32,
    speed: u32,
    data: u32,
    /// The number of bytes that the bus still finishes, if it fails.
    good_bytes: Option<u32>,
    is_selected: bool,
    /// The bits of a byte that the chip has got, and their number.
    bits: u8,
    bit_count: u8,
    code: u8,
    bytes: usize,
    address: u32,
    page: [u8; PAGE],
    status: [u8; 2],
    stored_status: [u8; 2],
    is_reset_enabled: bool,
    /// When the present operation ends. `None` stands for never.
    busy_until: Option<u64>,
    /// When the chip obeys again after the command that resets it.
    recovers_until: u64,
    operation: Option<Operation>,
    operations: u32,
}

impl FlashPort {
    /// Creates a chip with these stored status registers.
    #[must_use]
    pub const fn new(variant: Variant, stored_status: [u8; 2]) -> Self {
        Self {
            variant,
            control: 0,
            speed: 0,
            data: 0,
            good_bytes: None,
            is_selected: false,
            bits: 0,
            bit_count: 0,
            code: 0,
            bytes: 0,
            address: 0,
            page: [0xff; PAGE],
            status: stored_status,
            stored_status,
            is_reset_enabled: false,
            busy_until: Some(0),
            recovers_until: 0,
            operation: None,
            operations: 0,
        }
    }

    /// Changes the behaviour of the chip.
    pub const fn set_variant(&mut self, variant: Variant) {
        self.variant = variant;
    }

    /// Lets the bus fail after this many more bytes.
    pub const fn fail_after(&mut self, bytes: Option<u32>) {
        self.good_bytes = bytes;
    }

    /// Returns whether the bus changes addresses, so that the chip takes another one than the
    /// driver has sent.
    #[must_use]
    pub const fn has_address_fault(&self) -> bool {
        self.variant.address_fault.is_some()
    }

    /// Returns whether the bus finishes no further byte.
    #[must_use]
    pub const fn has_failed(&self) -> bool {
        matches!(self.good_bytes, Some(0))
    }

    /// Returns the status registers.
    #[must_use]
    pub const fn status(&self) -> [u8; 2] {
        self.status
    }

    /// Returns the status registers that hold after a loss of power.
    #[must_use]
    pub const fn stored_status(&self) -> [u8; 2] {
        self.stored_status
    }

    /// Sets the status registers until the next loss of power.
    pub const fn set_status(&mut self, status: [u8; 2]) {
        self.status = status;
    }

    /// Returns whether the chip erases or programs.
    #[must_use]
    pub const fn is_busy(&self, now: u64) -> bool {
        match self.busy_until {
            Some(end) => now < end,
            None => true,
        }
    }

    /// Returns whether the chip still recovers from the command that resets it.
    #[must_use]
    pub const fn is_recovering(&self, now: u64) -> bool {
        now < self.recovers_until
    }

    /// Returns the number of erases and programs that the chip has begun.
    #[must_use]
    pub const fn operations(&self) -> u32 {
        self.operations
    }

    /// Ends the present operation after a part of it.
    fn end(&mut self, memory: &mut [u8], extent: Extent) {
        let extent = if self.variant.is_worn {
            Extent::None
        } else {
            extent
        };
        let part = |bytes: usize| match extent {
            Extent::None => 0,
            Extent::Half => bytes / 2,
            Extent::Full => bytes,
        };
        match self.operation.take() {
            Some(Operation::Erase(start)) => {
                for byte in memory.iter_mut().skip(start).take(part(SECTOR)) {
                    *byte = 0xff;
                }
            }
            Some(Operation::Program(start)) => {
                let cells = memory.iter_mut().skip(start).take(part(PAGE));
                for (cell, byte) in cells.zip(self.page) {
                    *cell &= byte;
                }
            }
            None => {}
        }
        self.busy_until = Some(0);
        self.status[0] &= !MAY_WRITE;
    }

    /// Lets the chip finish what is due by the time `now`.
    pub fn settle(&mut self, now: u64, memory: &mut [u8]) {
        if self.operation.is_some() && !self.is_busy(now) {
            self.end(memory, Extent::Full);
        }
    }

    /// Takes the power away, after a part of the present operation, and gives it back.
    pub fn cut_power(&mut self, now: u64, memory: &mut [u8], extent: Extent) {
        self.settle(now, memory);
        self.end(memory, extent);
        *self = Self::new(self.variant, self.stored_status);
    }

    /// Resets the processor and SPI0. The chip keeps its power and goes on.
    pub const fn reset_processor(&mut self) {
        (self.control, self.speed, self.data) = (0, 0, 0);
        self.is_selected = false;
        self.good_bytes = None;
    }

    /// Gives the chip the first `count` bits of a byte, whatever the settings of SPI0 are.
    pub fn shift_in(&mut self, byte: u8, count: u8, now: u64, memory: &mut [u8]) {
        for place in 0..count.min(8) {
            self.bits = self.bits << 1 | byte << place >> 7;
            self.bit_count += 1;
            if self.bit_count == 8 {
                self.bit_count = 0;
                self.take_byte(self.bits, now, memory);
            }
        }
    }

    fn take_byte(&mut self, byte: u8, now: u64, memory: &mut [u8]) {
        self.settle(now, memory);
        let (control, speed) = (self.control, self.speed);
        (self.control, self.speed) = (MODE, SPEED);
        let received = self.exchange(byte, now, memory);
        let has_answer = control & RECEIVES != 0;
        self.data = if has_answer { received } else { byte }.into();
        (self.control, self.speed) = (control, speed);
    }

    /// Shows the end of a byte.
    pub const fn show_end(&mut self) {
        self.control |= FINISHED;
    }

    /// Returns the first byte of the present command and how many the chip has, or nothing if
    /// the chip is not selected.
    #[must_use]
    pub const fn received(&self) -> Option<(u8, usize)> {
        if self.is_selected {
            Some((self.code, self.bytes))
        } else {
            None
        }
    }

    /// Returns when the present operation ends, or nothing if it never does.
    #[must_use]
    pub const fn ready_at(&self) -> Option<u64> {
        self.busy_until
    }

    /// Selects the chip or ends its command, and returns the command that has ended. The chip
    /// ignores a command that ends in the middle of a byte.
    pub fn select(&mut self, is_selected: bool, now: u64, memory: &mut [u8]) -> Option<Command> {
        self.settle(now, memory);
        if core::mem::replace(&mut self.is_selected, is_selected) == is_selected {
            return None;
        }
        if is_selected {
            (self.code, self.bytes, self.address) = (0, 0, 0);
            if self.operation.is_none() {
                self.page = [0xff; PAGE];
            }
        }
        let is_cut_off = core::mem::take(&mut self.bit_count) != 0;
        if is_selected || self.bytes == 0 || is_cut_off {
            return None;
        }
        let status = self.first_status(now);
        let status = [status, self.status[1]];
        let has_effect = self.finish(now, memory);
        let has_address = matches!(self.code, 0x02 | 0x03 | 0x20) && self.bytes >= 4;
        Some(Command {
            code: self.code,
            bytes: self.bytes,
            address: has_address.then_some(self.address),
            has_effect,
            status,
        })
    }

    const fn first_status(&self, now: u64) -> u8 {
        self.status[0] | if self.is_busy(now) { BUSY } else { 0 }
    }

    /// Returns whether the protection bits cover a flash address.
    #[must_use]
    pub const fn protects(&self, address: u32) -> bool {
        let [first, second] = self.status;
        let bits = (first >> 2) & 0b1_1111;
        let (is_small, is_low, size) = (bits & 0b1_0000 != 0, bits & 0b1000 != 0, bits & 0b111);
        let bytes: u32 = match (is_small, size) {
            (_, 0) => 0,
            (false, 1..=4) => 0x8000 << size,
            (true, 1..=3) => 0x800 << size,
            (true, 4 | 5) => 0x8000,
            _ => 0x10_0000,
        };
        let is_covered = if is_low {
            address < bytes
        } else {
            address >= 0x10_0000 - bytes
        };
        is_covered != (second & COMPLEMENT != 0)
    }

    /// Carries out a command that ends, and returns whether it changes the chip.
    fn finish(&mut self, now: u64, memory: &mut [u8]) -> bool {
        let is_reset_enabled = core::mem::take(&mut self.is_reset_enabled);
        if self.code == 0x66 && self.bytes == 1 {
            self.is_reset_enabled = true;
            return false;
        }
        if self.code == 0x99 && self.bytes == 1 && is_reset_enabled {
            self.end(memory, Extent::Half);
            self.status = self.stored_status;
            self.recovers_until = now + self.variant.recovery_time;
            self.busy_until = Some(self.recovers_until);
            return false;
        }
        if self.is_busy(now) {
            return false;
        }
        let may_write = self.status[0] & MAY_WRITE != 0;
        let start = usize::try_from(self.address).unwrap_or(usize::MAX) % CHIP_BYTES;
        let lasts = |time: Option<u64>| time.map(|time| now + time);
        match self.code {
            0x06 if self.bytes == 1 && !self.variant.ignores_permission => {
                self.status[0] |= MAY_WRITE;
            }
            0x04 if self.bytes == 1 => self.status[0] &= !MAY_WRITE,
            0x20 if self.bytes == 4 && may_write && !self.protects(self.address & LAST_ADDRESS) => {
                self.operation = Some(Operation::Erase(start & !(SECTOR - 1)));
                self.busy_until = lasts(self.variant.erase_time);
                self.operations += 1;
                return true;
            }
            0x02 if self.bytes > 4 && may_write && !self.protects(self.address & LAST_ADDRESS) => {
                self.operation = Some(Operation::Program(start & !(PAGE - 1)));
                self.busy_until = lasts(self.variant.program_time);
                self.operations += 1;
                return true;
            }
            _ => {}
        }
        false
    }

    /// Exchanges a byte with the chip.
    fn exchange(&mut self, sent: u8, now: u64, memory: &[u8]) -> u8 {
        let answer = self.answer(sent, now, memory);
        self.stuck_answer().unwrap_or(answer)
    }

    /// Returns the byte that every read gives, if the chip has that fault by now.
    #[must_use]
    pub const fn stuck_answer(&self) -> Option<u8> {
        match self.variant.stuck_answer {
            Some((operation, byte)) if self.operations >= operation => Some(byte),
            _ => None,
        }
    }

    fn answer(&mut self, sent: u8, now: u64, memory: &[u8]) -> u8 {
        let mode = self.control & !(ENABLE | RECEIVES | CLEAR | FINISHED);
        if !self.is_selected || (mode, self.speed) != (MODE, SPEED) {
            return 0xff;
        }
        let index = self.bytes;
        self.bytes += 1;
        if index == 0 {
            self.code = sent;
            return 0xff;
        }
        match self.code {
            0x05 => self.first_status(now),
            _ if self.is_busy(now) => 0xff,
            0x35 => self.status[1],
            0x9f => self
                .variant
                .identifier
                .get(index - 1)
                .map_or(0xff, |byte| *byte),
            0x02 | 0x03 | 0x20 if index < 4 => {
                self.address = self.address << 8 | u32::from(sent);
                if index == 3
                    && let Some(fault) = self.variant.address_fault
                {
                    self.address = fault(self.address);
                }
                0xff
            }
            0x03 => {
                let start = usize::try_from(self.address).unwrap_or(0);
                memory
                    .get((start + index - 4) % CHIP_BYTES)
                    .copied()
                    .unwrap_or(0xff)
            }
            0x02 => {
                // More bytes than fit begin again at the start of the page.
                let start = self.address.to_le_bytes()[0];
                let place = (usize::from(start) + index - 4) % PAGE;
                if let Some(byte) = self.page.get_mut(place) {
                    *byte = sent;
                }
                0xff
            }
            _ => 0xff,
        }
    }

    /// Reads a register of SPI0 by its distance from the first one.
    #[must_use]
    pub const fn read(&self, offset: u32) -> u32 {
        match offset {
            0 => self.control,
            4 => self.speed,
            8 => self.data,
            _ => 0,
        }
    }

    /// Writes a register of SPI0 by its distance from the first one.
    pub fn write(&mut self, offset: u32, value: u32, now: u64, memory: &mut [u8]) {
        self.settle(now, memory);
        match offset {
            0 => {
                let finished = if value & CLEAR == 0 {
                    self.control & FINISHED
                } else {
                    0
                };
                self.control = value & !(CLEAR | FINISHED) | finished;
            }
            4 => self.speed = value,
            8 => {
                match &mut self.good_bytes {
                    Some(0) => return,
                    Some(bytes) => *bytes -= 1,
                    None => {}
                }
                if self.control & ENABLE == 0 {
                    return;
                }
                let [sent, ..] = value.to_le_bytes();
                let received = self.exchange(sent, now, memory);
                self.data = if self.control & RECEIVES == 0 {
                    value & 0xff
                } else {
                    received.into()
                };
                self.control |= FINISHED;
            }
            _ => {}
        }
    }
}
