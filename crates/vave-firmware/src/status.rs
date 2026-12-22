//! The status message, with which the image tells the host its clock, the
//! battery count, the supply flags, and how long it has run.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use fm1::{
    panel::{Controls, Leds, Play},
    power::{Power, SupplyStatus},
    time::{Timers, cycles},
};
use vave_recovery::{MESSAGE_BYTES, MESSAGE_HEADER};

use crate::clock::{Clock, TIMED_ADDITIONS};

/// The length of an answer, with its first and last byte.
pub(crate) const STATUS_BYTES: usize = 16;

/// The answer that waits for the service interrupt.
pub(crate) static ANSWER: Outbox = Outbox::new();

const REQUEST: u8 = 0x03;
const REPLY: u8 = 0x04;
const VERSION: u8 = 1;

const SCAN_TICKS: u32 = Timers::CRYSTAL_HZ / 1000;
const SUPPLY_TICKS: u32 = Timers::CRYSTAL_HZ / 2;

const FOURTEEN_BITS: u32 = (1 << 14) - 1;
const TWENTY_ONE_BITS: u32 = (1 << 21) - 1;
const NO_READING: [u8; 2] = [0x7f; 2];

/// Holds one answer between the main loop, which only puts, and the interrupt on
/// the same processor, which only takes.
#[derive(Debug)]
pub(crate) struct Outbox {
    words: [AtomicU32; STATUS_BYTES / 4],
    full: AtomicBool,
}

impl Outbox {
    const fn new() -> Self {
        Self {
            words: [const { AtomicU32::new(0) }; STATUS_BYTES / 4],
            full: AtomicBool::new(false),
        }
    }

    /// Stores the answer, or drops it when another one still waits, because the
    /// interrupt may send that one while this runs.
    fn put(&self, answer: [u8; STATUS_BYTES]) {
        if self.full.load(Ordering::Acquire) {
            return;
        }
        let (words, _) = answer.as_chunks::<4>();
        for (slot, word) in self.words.iter().zip(words) {
            slot.store(u32::from_le_bytes(*word), Ordering::Relaxed);
        }
        self.full.store(true, Ordering::Release);
    }

    /// Returns the answer that waits, which stays until [`clear`](Self::clear).
    pub(crate) fn peek(&self) -> Option<[u8; STATUS_BYTES]> {
        self.full.load(Ordering::Acquire).then(|| {
            let mut answer = [0; STATUS_BYTES];
            let (places, _) = answer.as_chunks_mut::<4>();
            for (place, word) in places.iter_mut().zip(&self.words) {
                *place = word.load(Ordering::Relaxed).to_le_bytes();
            }
            answer
        })
    }

    pub(crate) fn clear(&self) {
        self.full.store(false, Ordering::Release);
    }
}

/// Collects the values in the main loop and answers the requests of the host.
#[derive(Debug)]
pub(crate) struct Status {
    clock: Clock,
    controls: Controls,
    power: Option<Power>,
    battery: Option<u16>,
    supply: Option<SupplyStatus>,
    last_scan: u32,
    last_supply: u32,
    last_second: u32,
    seconds: u32,
}

impl Status {
    pub(crate) fn new(clock: Clock, panel: Play, power: Option<Power>) -> Self {
        let mut controls = panel.into_controls();
        controls.enable_battery();
        let now = cycles();
        Self {
            clock,
            controls,
            power,
            battery: None,
            supply: None,
            last_scan: now,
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
        if now.wrapping_sub(self.last_scan) >= SCAN_TICKS {
            self.last_scan = now;
            if let Some(scan) = self.controls.scan(&Leds::default()) {
                self.battery = scan.battery_raw();
            }
        }
        if now.wrapping_sub(self.last_supply) >= SUPPLY_TICKS {
            self.last_supply = now;
            self.supply = self
                .power
                .as_mut()
                .and_then(|power| power.supply_status().ok());
        }
    }

    /// Answers a message of the host when it is a request.
    pub(crate) fn take(&self, message: [u8; MESSAGE_BYTES]) {
        if is_request(message) {
            ANSWER.put(self.answer());
        }
    }

    fn answer(&self) -> [u8; STATUS_BYTES] {
        let [start, manufacturer, v, b] = MESSAGE_HEADER;
        let [_, _, clock_high, clock_low] = seven_bits(self.tenths_of_mhz());
        let [battery_high, battery_low] = self.battery.map_or(NO_READING, |count| {
            let [_, _, high, low] = seven_bits(count.into());
            [high, low]
        });
        let [_, seconds_high, seconds_middle, seconds_low] =
            seven_bits(self.seconds.min(TWENTY_ONE_BITS));
        [
            start,
            manufacturer,
            v,
            b,
            REPLY,
            VERSION,
            if self.clock.switched { 1 } else { 2 },
            clock_high,
            clock_low,
            battery_high,
            battery_low,
            self.supply.map_or(0, supply_bits),
            seconds_high,
            seconds_middle,
            seconds_low,
            0xf7,
        ]
    }

    fn tenths_of_mhz(&self) -> u32 {
        const TICKS_PER_TENTH: u32 = Timers::CRYSTAL_HZ / 100_000;
        let ticks = self.clock.ticks;
        ((TIMED_ADDITIONS * TICKS_PER_TENTH + ticks / 2) / ticks).min(FOURTEEN_BITS)
    }
}

fn is_request(message: [u8; MESSAGE_BYTES]) -> bool {
    message.strip_prefix(&MESSAGE_HEADER) == Some(&[REQUEST, 0xf7])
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
