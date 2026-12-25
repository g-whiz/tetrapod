//! The status message, with which the image tells the host its clock, the battery
//! count, the supply flags, how long it has run, and how busy it is.

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use fm1::{
    power::{Power, SupplyStatus},
    time::{Timers, cycles},
};
use vave_recovery::{
    LoadReport, MESSAGE_BYTES, MESSAGE_HEADER, STATUS_ANSWER, STATUS_BYTES, STATUS_MESSAGE,
    STATUS_VERSION,
};

use crate::{
    clock::{Clock, TIMED_ADDITIONS},
    scanner,
};

/// The answer that waits for the service interrupt.
pub(crate) static ANSWER: Outbox = Outbox::new();

const SUPPLY_TICKS: u32 = Timers::CRYSTAL_HZ / 2;

const FOURTEEN_BITS: u32 = (1 << 14) - 1;
const TWENTY_ONE_BITS: u32 = (1 << 21) - 1;
const NO_READING: [u8; 2] = [0x7f; 2];

/// The longest answer that goes through the [`Outbox`].
pub(crate) const LONGEST_ANSWER: usize = STATUS_BYTES;

/// Holds one answer between the main loop, which only puts, and the interrupt on
/// the same processor, which only takes.
#[derive(Debug)]
pub(crate) struct Outbox {
    words: [AtomicU32; LONGEST_ANSWER / 4],
    /// The length of the answer that waits, or 0.
    length: AtomicUsize,
}

impl Outbox {
    const fn new() -> Self {
        Self {
            words: [const { AtomicU32::new(0) }; LONGEST_ANSWER / 4],
            length: AtomicUsize::new(0),
        }
    }

    fn is_full(&self) -> bool {
        self.length.load(Ordering::Acquire) != 0
    }

    /// Stores the answer, or drops it when another one still waits, because the
    /// interrupt may send that one while this runs.
    pub(crate) fn put<const BYTES: usize>(&self, answer: [u8; BYTES]) {
        const { assert!(BYTES > 0 && BYTES <= LONGEST_ANSWER && BYTES.is_multiple_of(4)) };
        if self.is_full() {
            return;
        }
        let (words, _) = answer.as_chunks::<4>();
        for (slot, word) in self.words.iter().zip(words) {
            slot.store(u32::from_le_bytes(*word), Ordering::Relaxed);
        }
        self.length.store(BYTES, Ordering::Release);
    }

    /// Returns the answer that waits, which stays until [`clear`](Self::clear).
    /// Only its first bytes belong to it, as many as the number tells.
    pub(crate) fn peek(&self) -> Option<([u8; LONGEST_ANSWER], usize)> {
        let length = self.length.load(Ordering::Acquire);
        (length != 0).then(|| {
            let mut answer = [0; LONGEST_ANSWER];
            let (places, _) = answer.as_chunks_mut::<4>();
            for (place, word) in places.iter_mut().zip(&self.words) {
                *place = word.load(Ordering::Relaxed).to_le_bytes();
            }
            (answer, length)
        })
    }

    pub(crate) fn clear(&self) {
        self.length.store(0, Ordering::Release);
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
}

impl Status {
    pub(crate) fn new(clock: Clock, power: Option<Power>) -> Self {
        let now = cycles();
        Self {
            clock,
            power,
            supply: None,
            last_supply: now.wrapping_sub(SUPPLY_TICKS),
            last_second: now,
            seconds: 0,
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

    /// Answers a message of the host when it is a request and no other answer waits.
    pub(crate) fn take(&self, message: [u8; MESSAGE_BYTES], load: impl FnOnce() -> LoadReport) {
        if message == STATUS_MESSAGE && !ANSWER.is_full() {
            ANSWER.put(self.answer(load()));
        }
    }

    fn answer(&self, load: LoadReport) -> [u8; STATUS_BYTES] {
        let [start, manufacturer, v, b] = MESSAGE_HEADER;
        let [_, _, clock_high, clock_low] = seven_bits(self.tenths_of_mhz());
        let [battery_high, battery_low] = scanner::battery().map_or(NO_READING, |count| {
            let [_, _, high, low] = seven_bits(count.into());
            [high, low]
        });
        let [_, seconds_high, seconds_middle, seconds_low] =
            seven_bits(self.seconds.min(TWENTY_ONE_BITS));
        let head = [
            start,
            manufacturer,
            v,
            b,
            STATUS_ANSWER,
            STATUS_VERSION,
            if self.clock.switched { 1 } else { 2 },
            clock_high,
            clock_low,
            battery_high,
            battery_low,
            self.supply.map_or(0, supply_bits),
            seconds_high,
            seconds_middle,
            seconds_low,
        ];
        const { assert!(STATUS_BYTES == 15 + LoadReport::BYTES + 1) };
        let mut answer = [0xf7; STATUS_BYTES];
        let content = head.into_iter().chain(load.to_bytes());
        for (place, byte) in answer.iter_mut().zip(content) {
            *place = byte;
        }
        answer
    }

    fn tenths_of_mhz(&self) -> u32 {
        const TICKS_PER_TENTH: u32 = Timers::CRYSTAL_HZ / 100_000;
        let ticks = self.clock.ticks;
        ((TIMED_ADDITIONS * TICKS_PER_TENTH + ticks / 2) / ticks).min(FOURTEEN_BITS)
    }
}

/// Splits a number of up to 28 bits, high bits first.
fn seven_bits(number: u32) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (number >> shift).to_le_bytes()[0] & 0x7f)
}

fn supply_bits(supply: SupplyStatus) -> u8 {
    1 << 6
        | u8::from(supply.charge_full) << 2
        | u8::from(supply.charger_enabled) << 1
        | u8::from(supply.external_power)
}
