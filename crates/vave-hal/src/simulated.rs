//! A model of the flash chip UC25HQ80 and of the bus to it, after the data sheet of the chip.
//!
//! [`FlashPort`] takes the writes and reads of the registers of SPI0 and of the pins, and
//! changes the memory of the chip, which its caller holds. The time comes from the caller too,
//! in any unit. What the sheet leaves open can be chosen in [`Variant`].

use core::sync::atomic::AtomicU32;

use crate::{
    Facts, Job, Look, Refusal, Registers,
    routine::{self, RESET},
    store_range::STORE,
};

/// The number of bytes of the chip.
pub const CHIP_BYTES: usize = 1 << 20;
/// The code that a simulated routine returns after it has reset the cores.
pub const HAS_RESET: u32 = RESET;

const PAGE: usize = 256;
const SECTOR: usize = 4096;

const BUSY: u8 = 1;
const MAY_WRITE: u8 = 1 << 1;
const QUAD: u8 = 1 << 1;
const COMPLEMENT: u8 = 1 << 6;

const ENABLE: u32 = 1 << 3;
const RECEIVES: u32 = 1 << 12;
const CLEAR: u32 = 1 << 14;
const FINISHED: u32 = 1 << 15;

/// Runs the reading routine with simulated registers, and returns its code.
pub fn look(registers: &mut impl Registers, look: &mut Look) -> u32 {
    routine::look(registers, look)
}

/// Runs the writing routine with simulated registers, and returns its code.
pub fn write(registers: &mut impl Registers, job: &Job<'_>) -> u32 {
    routine::write(registers, job)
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
    clippy::struct_excessive_bools,
    reason = "a test names the faults that it wants, and they are independent"
)]
#[derive(Clone, Copy, Debug)]
pub struct Variant {
    /// The identifier.
    pub identifier: [u8; 3],
    /// How long an erase takes, or `None` if it never ends.
    pub erase_time: Option<u64>,
    /// How long a program or a write of the status takes, or `None` if it never ends.
    pub program_time: Option<u64>,
    /// A write of the first status register with one byte clears the bit for four lines.
    pub loses_quad: bool,
    /// The bit for four lines does not come back with a reset of the chip.
    pub keeps_quad_lost: bool,
    /// The permission to write stays after the command that ends it.
    pub keeps_permission: bool,
    /// A write of the status has no effect.
    pub ignores_status: bool,
    /// The protection is lost after this many erases and programs.
    pub protected_operations: Option<u32>,
}

impl Variant {
    /// The chip as its data sheet describes it, with these times.
    #[must_use]
    pub const fn new(erase_time: u64, program_time: u64) -> Self {
        Self {
            identifier: [0xb3, 0x60, 0x14],
            erase_time: Some(erase_time),
            program_time: Some(program_time),
            loses_quad: false,
            keeps_quad_lost: false,
            keeps_permission: false,
            ignores_status: false,
            protected_operations: None,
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
    /// The first byte after the code.
    pub value: u8,
    /// Whether the chip has begun an erase, a program, or a write of the status.
    pub has_effect: bool,
    /// The status registers before the command.
    pub status: [u8; 2],
}

/// Returns the first command of a log that the driver must not send, with the reason.
///
/// The driver sends only commands that it needs. Each erase and program lies in the store, begins
/// at a sector or a page, and follows a permission and a look at the protection of the boot area.
/// With a failing bus, a command may end too early.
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
            0x01 if !has_length(2) => Some("a write of the status has the wrong length"),
            0x01 if before(1) != Some(0x50) || command.status[0] & 3 != 0 => {
                Some("a write of the status could be permanent")
            }
            0x9f | 0x05 | 0x35 | 0x03 | 0x06 | 0x04 | 0x66 | 0x99 | 0x50 | 0x01 => None,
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
                if is_outside {
                    Some("a write reaches outside the store")
                } else if !has_length(bytes) {
                    Some("a write has the wrong length")
                } else if [before(2), before(1)] != [Some(0x06), Some(0x05)] {
                    Some("a write does not follow a permission and a look at the status")
                } else if command.status[0] != 0x6e {
                    Some("the boot area is not protected during a write")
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
    code: u8,
    bytes: usize,
    address: u32,
    value: u8,
    page: [u8; PAGE],
    status: [u8; 2],
    stored_status: [u8; 2],
    /// The status that holds when the present write of it ends.
    next_status: Option<[u8; 2]>,
    permits_volatile: bool,
    is_reset_enabled: bool,
    /// When the present operation ends. `None` stands for never.
    busy_until: Option<u64>,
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
            code: 0,
            bytes: 0,
            address: 0,
            value: 0,
            page: [0xff; PAGE],
            status: stored_status,
            stored_status,
            next_status: None,
            permits_volatile: false,
            is_reset_enabled: false,
            busy_until: Some(0),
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

    /// Returns the number of erases and programs that the chip has begun.
    #[must_use]
    pub const fn operations(&self) -> u32 {
        self.operations
    }

    /// Ends the present operation after a part of it.
    fn end(&mut self, memory: &mut [u8], extent: Extent) {
        if let Some(status) = self.next_status.take()
            && extent == Extent::Full
        {
            self.status = status;
        }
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
        if (self.operation.is_some() || self.next_status.is_some()) && !self.is_busy(now) {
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

    /// Selects the chip or ends its command, and returns the command that has ended.
    pub fn select(&mut self, is_selected: bool, now: u64, memory: &mut [u8]) -> Option<Command> {
        self.settle(now, memory);
        let was_selected = core::mem::replace(&mut self.is_selected, is_selected);
        if is_selected && !was_selected {
            (self.code, self.bytes, self.address, self.value) = (0, 0, 0, 0);
            if self.operation.is_none() {
                self.page = [0xff; PAGE];
            }
        }
        if is_selected || !was_selected || self.bytes == 0 {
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
            value: self.value,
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
        let permits_volatile = core::mem::take(&mut self.permits_volatile);
        let is_reset_enabled = core::mem::take(&mut self.is_reset_enabled);
        if self.code == 0x66 && self.bytes == 1 {
            self.is_reset_enabled = true;
            return false;
        }
        if self.code == 0x99 && self.bytes == 1 && is_reset_enabled {
            self.end(memory, Extent::Half);
            let quad = self.status[1] & QUAD;
            self.status = self.stored_status;
            if self.variant.keeps_quad_lost && quad == 0 {
                self.status[1] &= !QUAD;
            }
            self.busy_until = Some(now);
            return false;
        }
        if self.is_busy(now) {
            return false;
        }
        let may_write = self.status[0] & MAY_WRITE != 0;
        let start = usize::try_from(self.address).unwrap_or(usize::MAX) % CHIP_BYTES;
        let lasts = |time: Option<u64>| time.map(|time| now + time);
        match self.code {
            0x06 if self.bytes == 1 => self.status[0] |= MAY_WRITE,
            0x04 if self.bytes == 1 && !self.variant.keeps_permission => {
                self.status[0] &= !MAY_WRITE;
            }
            0x50 if self.bytes == 1 => self.permits_volatile = true,
            0x01 if self.bytes == 2 && (may_write || permits_volatile) => {
                let usual = self.status[1];
                let second = if self.variant.loses_quad {
                    usual & !QUAD
                } else {
                    usual
                };
                let next = [self.value & !(BUSY | MAY_WRITE), second];
                if !self.variant.ignores_status {
                    self.next_status = Some(next);
                    if may_write {
                        self.stored_status = next;
                    }
                }
                self.busy_until = lasts(self.variant.program_time);
                return true;
            }
            0x20 if self.bytes == 4 && may_write && !self.protects(self.address) => {
                self.operation = Some(Operation::Erase(start & !(SECTOR - 1)));
                self.busy_until = lasts(self.variant.erase_time);
                self.count();
                return true;
            }
            0x02 if self.bytes > 4 && may_write && !self.protects(self.address) => {
                self.operation = Some(Operation::Program(start & !(PAGE - 1)));
                self.busy_until = lasts(self.variant.program_time);
                self.count();
                return true;
            }
            _ => {}
        }
        false
    }

    const fn count(&mut self) {
        self.operations += 1;
        if let Some(limit) = self.variant.protected_operations
            && self.operations >= limit
        {
            self.status[0] = self.stored_status[0] | MAY_WRITE;
        }
    }

    /// Exchanges a byte with the chip.
    fn exchange(&mut self, sent: u8, now: u64, memory: &[u8]) -> u8 {
        if !self.is_selected {
            return 0xff;
        }
        let index = self.bytes;
        self.bytes += 1;
        match index {
            0 => {
                self.code = sent;
                return 0xff;
            }
            1 => self.value = sent,
            _ => {}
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
