//! The bus of the second processor while a program of the image runs on it.

use core::ops::Range;

use fm1_core::{Bus, JitMem};
use fm1_soc::machine::Core1Bus;

use crate::{
    bus::is_in_flash,
    unit::{TIMER4_CONTROL, TIMER4_COUNT},
};

/// Passes everything on except a write outside of the allowed places. It notes the first one of
/// these, and none of them arrives. It shows the count of a stopped TIMER4. Compiled code would write to the RAM without the bus, so
/// it allows none.
pub(crate) struct WatchedBus<'bus, 'soc> {
    bus: &'bus mut Core1Bus<'soc>,
    allowed: &'bus [Range<u32>],
    stopped_count: u32,
    forbidden: Option<u32>,
    has_written: bool,
    /// The words that were read, if somebody asked for them.
    reads: Option<Vec<u32>>,
    flash_read: Option<u32>,
}

impl<'bus, 'soc> WatchedBus<'bus, 'soc> {
    pub(crate) const fn new(
        bus: &'bus mut Core1Bus<'soc>,
        allowed: &'bus [Range<u32>],
        stopped_count: u32,
    ) -> Self {
        Self {
            bus,
            allowed,
            stopped_count,
            forbidden: None,
            has_written: false,
            reads: None,
            flash_read: None,
        }
    }

    /// Notes the address of each word that is read from now on.
    pub(crate) fn note_reads(&mut self) {
        self.reads = Some(Vec::new());
    }

    /// Returns the words that were read, or nothing after a write.
    pub(crate) fn into_silent_reads(self) -> Option<Vec<u32>> {
        if self.has_written {
            None
        } else {
            Some(self.reads.unwrap_or_default())
        }
    }

    /// Returns the last address in flash that was read, apart from the code.
    pub(crate) const fn flash_read(&self) -> Option<u32> {
        self.flash_read
    }

    fn note(&mut self, address: u32) {
        if is_in_flash(address) {
            self.flash_read = Some(address);
        }
        if let Some(reads) = &mut self.reads {
            reads.push(address & !3);
        }
    }

    pub(crate) const fn forbidden_write(&self) -> Option<u32> {
        self.forbidden
    }

    fn allows(&mut self, address: u32) -> bool {
        self.has_written = true;
        let is_allowed = self.allowed.iter().any(|place| place.contains(&address));
        if !is_allowed {
            self.forbidden.get_or_insert(address);
        }
        is_allowed
    }
}

impl Bus for WatchedBus<'_, '_> {
    fn read8(&mut self, address: u32) -> u8 {
        self.note(address);
        self.bus.read8(address)
    }
    fn read16(&mut self, address: u32) -> u16 {
        self.note(address);
        self.bus.read16(address)
    }
    fn read32(&mut self, address: u32) -> u32 {
        self.note(address);
        if address == TIMER4_COUNT && self.bus.read32(TIMER4_CONTROL) == 0 {
            return self.stopped_count;
        }
        self.bus.read32(address)
    }
    fn fetch32(&mut self, address: u32) -> u32 {
        self.bus.fetch32(address)
    }
    fn write8(&mut self, address: u32, value: u8) {
        if self.allows(address) {
            self.bus.write8(address, value);
        }
    }
    fn write16(&mut self, address: u32, value: u16) {
        if self.allows(address) {
            self.bus.write16(address, value);
        }
    }
    fn write32(&mut self, address: u32, value: u32) {
        if self.allows(address) {
            self.bus.write32(address, value);
        }
    }
    fn tick(&mut self) -> bool {
        self.bus.tick()
    }
    fn irq_pending(&self) -> bool {
        self.bus.irq_pending()
    }
    fn jit_mem(&mut self) -> Option<JitMem> {
        None
    }
    fn tick_room(&self) -> u64 {
        self.bus.tick_room()
    }
    fn add_ticks(&mut self, ticks: u64) {
        self.bus.add_ticks(ticks);
    }
    fn hw_lock(&mut self, core: u32, set: bool) -> bool {
        self.has_written = true;
        self.bus.hw_lock(core, set)
    }
    fn spin(&mut self, core: u32, address: u32) {
        self.bus.spin(core, address);
    }
    fn next_tick_due(&self) -> bool {
        self.bus.next_tick_due()
    }
    fn idle(&mut self, core: u32) {
        self.bus.idle(core);
    }
    fn illegal(&mut self, core: u32) -> bool {
        self.bus.illegal(core)
    }
    fn irq_window(&mut self) {
        self.bus.irq_window();
    }
    fn service(&mut self) {
        self.bus.service();
    }
    fn code_writes(&self) -> Option<u64> {
        self.bus.code_writes()
    }
    fn code_mark(&mut self, start: u32, end: u32) {
        self.bus.code_mark(start, end);
    }
    fn fetch_cost(&mut self, address: u32) {
        self.bus.fetch_cost(address);
    }
}
