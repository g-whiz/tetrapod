//! The scan of the panel in the service interrupt, and what it exchanges with the main
//! loop.

use core::sync::atomic::{AtomicU32, Ordering};

use fm1::{
    panel::{Button, Controls, Encoder, Event, Leds, PianoKey, Play, PlayLedState, Switch},
    time::{Timers, cycles},
};
use vave_app::PacketKind;
use vave_recovery::PacketQueue;

const TICKS_PER_MS: u32 = Timers::CRYSTAL_HZ / 1000;
/// The reads of a running counter in which it must change. It counts every 13 cycles.
const COUNTER_READS: u32 = 64;
const NO_COUNT: u32 = u32::MAX;

pub(crate) const INPUT_PACKETS: usize = 64;

/// What the user does, as a kind and up to two bytes. The number of a key is its place in
/// the keyboard, that of a button is 27 and its place in [`Button::ALL`], and that of a
/// knob is its place in [`Encoder::ALL`].
pub(crate) static INPUTS: PacketQueue<INPUT_PACKETS> = PacketQueue::new();
/// The lights that are on, with one bit for each key and button in the order of their
/// numbers.
static LIGHTS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static MILLIS: AtomicU32 = AtomicU32::new(0);
static BATTERY: AtomicU32 = AtomicU32::new(NO_COUNT);

/// Returns the milliseconds since the scans started.
pub(crate) fn millis() -> u32 {
    MILLIS.load(Ordering::Relaxed)
}

/// Returns the last count of the battery.
pub(crate) fn battery() -> Option<u16> {
    u16::try_from(BATTERY.load(Ordering::Relaxed)).ok()
}

/// Switches the lights on whose bits are set, and the others off.
pub(crate) fn set_lights(words: [u32; 2]) {
    for (light, word) in LIGHTS.iter().zip(words) {
        light.store(word, Ordering::Relaxed);
    }
}

/// Reads the panel one column at a time.
#[derive(Debug)]
pub(crate) struct Scanner {
    controls: Controls,
    leds: Leds,
    /// What `leds` shows, or nothing at the start.
    lights: Option<[u32; 2]>,
    last_millisecond: u32,
    /// The keys and buttons whose release waits for room in the queue, one bit each.
    releases: u64,
    /// The position of MASTER that waits for room.
    volume: Option<[u8; 4]>,
}

impl Scanner {
    pub(crate) fn new(panel: Play) -> Self {
        let mut controls = panel.into_controls();
        controls.enable_battery();
        Self {
            controls,
            leds: Leds::default(),
            lights: None,
            last_millisecond: cycles(),
            releases: 0,
            volume: None,
        }
    }

    /// Reads the next column, and counts the time. Does nothing while the counter of the
    /// crystal stands still, because the driver would wait for it without an end, and the
    /// recovery core would not run any more.
    pub(crate) fn scan(&mut self) {
        let start = cycles();
        if (0..COUNTER_READS).all(|_| cycles() == start) {
            return;
        }
        while cycles().wrapping_sub(self.last_millisecond) >= TICKS_PER_MS {
            self.last_millisecond = self.last_millisecond.wrapping_add(TICKS_PER_MS);
            // Adding in one step would take the lock that both processors share, and a second
            // processor that has crashed can hold it for good.
            MILLIS.store(millis().wrapping_add(1), Ordering::Relaxed);
        }
        if let Some(scan) = self.controls.scan(&self.leds) {
            let count = scan.battery_raw().map_or(NO_COUNT, u32::from);
            BATTERY.store(count, Ordering::Relaxed);
            for event in scan.events() {
                self.report(event);
            }
        }
        self.send_waiting();
        self.show_lights();
    }

    /// Puts an event into the queue. A press or a turn that finds it full is lost. A lost
    /// release would leave a key held for good, so a release waits, and so does the last
    /// position of MASTER.
    fn report(&mut self, event: Event) {
        match event {
            Event::Pressed(switch) => {
                // A press must not overtake the release before it.
                if self.releases == 0
                    && let Some(number) = number(switch)
                {
                    INPUTS.push([PacketKind::Press as u8, number, 0, 0]);
                }
            }
            Event::Released(switch) => {
                if let Some(number) = number(switch) {
                    self.releases |= 1 << number;
                    self.send_waiting();
                }
            }
            Event::Turned { encoder, detents } => {
                let mut knobs = (0..).zip(Encoder::ALL);
                if let Some((number, _)) = knobs.find(|(_, other)| *other == encoder) {
                    INPUTS.push([PacketKind::Turn as u8, number, detents.cast_unsigned(), 0]);
                }
            }
            Event::MasterChanged(level) => {
                if let Some(level) = level {
                    let [high, low] = level.raw().to_be_bytes();
                    self.volume = Some([PacketKind::Volume as u8, high, low, 0]);
                }
            }
        }
    }

    fn send_waiting(&mut self) {
        while self.releases != 0 {
            let [number, ..] = self.releases.trailing_zeros().to_le_bytes();
            if !INPUTS.push([PacketKind::Release as u8, number, 0, 0]) {
                return;
            }
            self.releases &= self.releases - 1;
        }
        if self.volume.is_some_and(|packet| INPUTS.push(packet)) {
            self.volume = None;
        }
    }

    fn show_lights(&mut self) {
        let words = LIGHTS.each_ref().map(|word| word.load(Ordering::Relaxed));
        if self.lights == Some(words) {
            return;
        }
        self.lights = Some(words);
        let [low, high] = words.map(u64::from);
        let lights = low | high << 32;
        let is_on = |number: u8| lights >> number & 1 != 0;
        for key in PianoKey::all() {
            self.leds.set(key, is_on(key.index()));
        }
        for (number, button) in (PianoKey::COUNT..).zip(Button::ALL) {
            match (button, is_on(number)) {
                (Button::Play, true) => self.leds.set_play(PlayLedState::Green),
                (Button::Play, false) => self.leds.set_play(PlayLedState::Red),
                (_, is_on) => self.leds.set(button, is_on),
            }
        }
    }
}

fn number(switch: Switch) -> Option<u8> {
    match switch {
        Switch::Piano(key) => Some(key.index()),
        Switch::Button(button) => {
            let mut buttons = (PianoKey::COUNT..).zip(Button::ALL);
            buttons
                .find(|(_, other)| *other == button)
                .map(|(number, _)| number)
        }
    }
}
