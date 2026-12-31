//! The status message, with which the image tells the host its clock, the battery
//! count, the supply flags, how long it has run, and how busy it is.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use fm1::{
    power::{Power, SupplyStatus},
    time::{Timers, cycles},
};
use vave_recovery::{
    CodeWindows, LoadReport, MESSAGE_BYTES, STATUS_BYTES, STATUS_MESSAGE, StatusReport,
    SupplyFlags, status_answer,
};

#[cfg(feature = "recovery-test")]
use vave_recovery::SECOND_CORE_MESSAGES;

use crate::{
    clock::{Clock, TIMED_ADDITIONS},
    retained, scanner,
};

/// The answer that waits for the service interrupt.
pub(crate) static ANSWER: Outbox = Outbox::new();

const SUPPLY_TICKS: u32 = Timers::CRYSTAL_HZ / 2;

/// Holds one answer between the main loop, which only puts, and the interrupt on
/// the same processor, which only takes.
#[derive(Debug)]
pub(crate) struct Outbox {
    words: [AtomicU32; STATUS_BYTES / 4],
    is_full: AtomicBool,
}

impl Outbox {
    const fn new() -> Self {
        const { assert!(STATUS_BYTES.is_multiple_of(4)) };
        Self {
            words: [const { AtomicU32::new(0) }; STATUS_BYTES / 4],
            is_full: AtomicBool::new(false),
        }
    }

    fn is_full(&self) -> bool {
        self.is_full.load(Ordering::Acquire)
    }

    /// Stores the answer. The outbox is empty, because the interrupt may send a waiting
    /// answer while this runs.
    fn put(&self, answer: [u8; STATUS_BYTES]) {
        let (words, _) = answer.as_chunks::<4>();
        for (slot, word) in self.words.iter().zip(words) {
            slot.store(u32::from_le_bytes(*word), Ordering::Relaxed);
        }
        self.is_full.store(true, Ordering::Release);
    }

    /// Returns the answer that waits, which stays until [`clear`](Self::clear).
    pub(crate) fn peek(&self) -> Option<[u8; STATUS_BYTES]> {
        self.is_full().then(|| {
            let mut answer = [0; STATUS_BYTES];
            let (places, _) = answer.as_chunks_mut::<4>();
            for (place, word) in places.iter_mut().zip(&self.words) {
                *place = word.load(Ordering::Relaxed).to_le_bytes();
            }
            answer
        })
    }

    pub(crate) fn clear(&self) {
        self.is_full.store(false, Ordering::Release);
    }
}

/// Collects the values in the main loop and answers the requests of the host.
#[derive(Debug)]
pub(crate) struct Status {
    clock: Clock,
    power: Option<Power>,
    supply: Option<SupplyStatus>,
    last_supply: u32,
    last_second: u32,
    seconds: u32,
    /// Where the processor may run code, if that leaves out the code in RAM.
    refused: Option<CodeWindows>,
}

impl Status {
    pub(crate) fn new(clock: Clock, power: Option<Power>, refused: Option<CodeWindows>) -> Self {
        let now = cycles();
        Self {
            clock,
            power,
            supply: None,
            last_supply: now.wrapping_sub(SUPPLY_TICKS),
            last_second: now,
            seconds: 0,
            refused,
        }
    }

    /// Reads the values that are due. The main loop calls it in each pass, and
    /// at least every two minutes, before the counter of the crystal wraps.
    pub(crate) fn update(&mut self) {
        let now = cycles();
        while now.wrapping_sub(self.last_second) >= Timers::CRYSTAL_HZ {
            self.last_second = self.last_second.wrapping_add(Timers::CRYSTAL_HZ);
            self.seconds += 1;
        }
        if now.wrapping_sub(self.last_supply) >= SUPPLY_TICKS {
            self.last_supply = now;
            self.supply = self
                .power
                .as_mut()
                .and_then(|power| power.supply_status().ok());
        }
    }

    /// Answers a message of the host when it is a request and no other answer waits. Without
    /// the code in RAM, no instrument gives the values of the load, so they hold the windows.
    pub(crate) fn take(&self, message: [u8; MESSAGE_BYTES], load: impl FnOnce() -> LoadReport) {
        if message == STATUS_MESSAGE && !ANSWER.is_full() {
            let mut load = load();
            if let Some(CodeWindows { windows, .. }) = self.refused {
                let [[first, last], [second_first, second_last]] = windows;
                load.values = [first, last, second_first, second_last];
            }
            ANSWER.put(status_answer(self.report(), load));
        }
    }

    /// Answers a request for one half of what the test of the second processor has shown.
    #[cfg(feature = "recovery-test")]
    pub(crate) fn take_second_core(message: [u8; MESSAGE_BYTES]) {
        let half = SECOND_CORE_MESSAGES
            .iter()
            .position(|request| *request == message);
        if let Some(half) = half
            && !ANSWER.is_full()
        {
            ANSWER.put(crate::second_core::answer().to_message(half == 1));
        }
    }

    /// Answers a request for what the look at the flash chip has found.
    #[cfg(any(feature = "store-read", feature = "store"))]
    pub(crate) fn take_flash(message: [u8; MESSAGE_BYTES]) {
        if message == vave_recovery::FLASH_MESSAGE && !ANSWER.is_full() {
            ANSWER.put(crate::flash_store::answer());
        }
    }

    /// Answers a request for how far the write of the sector has come.
    #[cfg(feature = "store-sector")]
    pub(crate) fn take_sector(
        message: [u8; MESSAGE_BYTES],
        sector: &crate::flash_sector::SectorWriter,
    ) {
        if message == vave_recovery::SECTOR_MESSAGE && !ANSWER.is_full() {
            ANSWER.put(sector.answer());
        }
    }

    fn report(&self) -> StatusReport {
        StatusReport {
            has_switched_clock: self.clock.switched,
            clock_tenths_of_mhz: self.tenths_of_mhz(),
            battery: scanner::battery(),
            supply: self.supply.map(|supply| SupplyFlags {
                external_power: supply.external_power,
                charger_enabled: supply.charger_enabled,
                charge_full: supply.charge_full,
            }),
            is_test_build: cfg!(feature = "recovery-test"),
            has_refused_ram_code: self.refused.is_some(),
            has_failed_hold: retained::boot_record().is_some_and(|record| record.hold().has_failed),
            uptime_s: self.seconds,
        }
    }

    fn tenths_of_mhz(&self) -> u16 {
        const TICKS_PER_TENTH: u32 = Timers::CRYSTAL_HZ / 100_000;
        let ticks = self.clock.ticks;
        u16::try_from((TIMED_ADDITIONS * TICKS_PER_TENTH + ticks / 2) / ticks).unwrap_or(u16::MAX)
    }
}
