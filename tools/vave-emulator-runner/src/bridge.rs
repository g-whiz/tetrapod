//! The serial bridge to the power domain, with the waiting time and the faults
//! that the emulator leaves out.

use fm1_core::Bus as _;
use fm1_soc::{Soc, p33::P33};

use crate::clock::may_write_power;

const SELECT: u32 = 1;
const BUSY: u32 = 1 << 1;
const START: u32 = 1 << 4;
const RTC: u32 = 1 << 8;

const READ: u8 = 1 << 7;
const FEED: u8 = 1 << 6;
const CHIP_RESET: u8 = 1 << 4;
const RTC_REGISTERS: u16 = 0x400;
const SUPPLY: u16 = 0xa1;

/// How often the bridge reads busy after each byte.
const BUSY_READS: u32 = 2;

/// Passes accesses on to the bridge of the emulator, which finishes each byte at
/// once and never fails.
#[derive(Debug, Default)]
pub(crate) struct Bridge {
    /// The bridge stays busy for good.
    pub(crate) stuck: bool,
    /// The number of register writes that still have no effect.
    pub(crate) lost_writes: u32,
    /// The register and the value of the one write that has no effect when it
    /// comes next.
    pub(crate) lost_write: Option<(u16, u8)>,
    /// The bit that resets the chip has no effect.
    pub(crate) ignores_reset: bool,
    /// The number of times that the watchdog was fed.
    pub(crate) feeds: u32,
    /// The cycle of each of these feeds.
    pub(crate) fed_at: Vec<u64>,
    /// The number of times that the image read the flag of the 5 V supply.
    pub(crate) supply_reads: u32,
    used_while_busy: bool,
    forbidden_write: Option<String>,
    busy_reads: u32,
    position: u8,
    command: u8,
    address: u16,
}

impl Bridge {
    pub(crate) const fn covers(address: u32) -> bool {
        matches!(address, P33::CON | P33::DAT)
    }

    /// Returns whether the image used the bridge before it was ready.
    pub(crate) const fn was_used_while_busy(&self) -> bool {
        self.used_while_busy
    }

    /// Returns a description of the first write that no source allows.
    pub(crate) fn forbidden_write(&self) -> Option<String> {
        self.forbidden_write.clone()
    }

    /// Leaves the bridge as code does that sent the first byte of a transfer to
    /// the registers of the real-time clock and then stopped.
    pub(crate) fn open_transfer(&mut self, soc: &mut Soc, busy_reads: u32) {
        self.write(soc, P33::DAT, READ.into());
        self.write(soc, P33::CON, SELECT | RTC | START);
        self.busy_reads = busy_reads;
    }

    pub(crate) fn close_transfer(&mut self, soc: &mut Soc) {
        self.busy_reads = 0;
        self.write(soc, P33::CON, 0);
    }

    pub(crate) fn is_selected(soc: &mut Soc) -> bool {
        soc.read32(P33::CON) & SELECT != 0
    }

    pub(crate) fn read(&mut self, soc: &mut Soc, address: u32) -> u32 {
        let value = soc.read32(address);
        if address == P33::DAT {
            self.used_while_busy |= self.busy_reads > 0;
            return value;
        }
        let busy = self.stuck || self.busy_reads > 0;
        self.busy_reads = self.busy_reads.saturating_sub(1);
        if busy { value | BUSY } else { value }
    }

    pub(crate) fn write(&mut self, soc: &mut Soc, address: u32, value: u32) {
        self.used_while_busy |= self.busy_reads > 0;
        if address == P33::DAT {
            soc.write32(address, value);
            return;
        }
        if value & SELECT == 0 {
            self.position = 0;
        }
        let starts = value & (SELECT | START) == SELECT | START && !self.stuck;
        if starts && self.takes_effect(soc, value) {
            soc.write32(address, value);
        } else {
            soc.write32(address, value & !START);
        }
        if starts {
            self.busy_reads = BUSY_READS;
        }
    }

    /// Checks the last byte of a write against the writes that the image may make.
    fn judge(&mut self, soc: &Soc, byte: u8) {
        let real_time_clock = self.address & RTC_REGISTERS != 0;
        let old = soc.p33.reg(self.address & !RTC_REGISTERS, real_time_clock);
        let value = match self.command >> 5 & 3 {
            0 => byte,
            1 => old | byte,
            2 => old & byte,
            _ => old ^ byte,
        };
        if real_time_clock || !may_write_power(self.address, old, value) {
            self.forbidden_write.get_or_insert(format!(
                "the image wrote {value:#04x} to register {:#x} of the power domain, which held {old:#04x}",
                self.address
            ));
        }
    }

    /// Follows the transfer by one byte, and returns whether that byte arrives.
    fn takes_effect(&mut self, soc: &mut Soc, control: u32) -> bool {
        let [byte, ..] = soc.read32(P33::DAT).to_le_bytes();
        let position = self.position;
        self.position = position.saturating_add(1);
        match position {
            0 => {
                self.command = byte;
                let bank = if control & RTC == 0 { 0 } else { RTC_REGISTERS };
                self.address = u16::from(byte & 3) << 8 | bank;
                return true;
            }
            1 => {
                self.address |= u16::from(byte);
                return true;
            }
            2 if self.command & READ == 0 => {}
            2 => {
                self.supply_reads += u32::from(self.address == SUPPLY);
                return true;
            }
            _ => return true,
        }
        self.judge(soc, byte);
        if self.address == P33::PR_PWR && byte & CHIP_RESET != 0 && self.ignores_reset {
            return false;
        }
        if self.lost_write == Some((self.address, byte)) {
            self.lost_write = None;
            return false;
        }
        if self.lost_writes > 0 {
            self.lost_writes -= 1;
            return false;
        }
        if self.address == P33::WDT_CON && byte & FEED != 0 {
            self.feeds += 1;
            self.fed_at.push(soc.periph.cycles);
        }
        true
    }
}
