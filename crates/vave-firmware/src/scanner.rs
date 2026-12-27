//! The scan of the panel in the service interrupt, and what it exchanges with the main
//! loop.

use core::sync::atomic::{AtomicU32, Ordering};

use fm1::{
    panel::{Button, Controls, Encoder, Event, Leds, PianoKey, Play, PlayLedState, Switch},
    time::{Timers, cycles},
};
use vave_app::{Dimmer, PacketKind, PanelLights, pulse_brightness};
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
/// The lights that pulse, in the same order.
static PULSING_LIGHTS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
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

/// Shows these lights from the next sweep on, and switches the others off.
pub(crate) fn set_lights(lights: PanelLights) {
    for (statics, words) in [(&LIGHTS, lights.on), (&PULSING_LIGHTS, lights.pulsing)] {
        for (light, word) in statics.iter().zip(words) {
            light.store(word, Ordering::Relaxed);
        }
    }
}

fn load(words: &[AtomicU32; 2]) -> [u32; 2] {
    words.each_ref().map(|word| word.load(Ordering::Relaxed))
}

/// Buttons whose light stays at one brightness, to find the dimmest one without flicker.
/// The first one is dimmer than any pulse and repeats as slowly as the slowest pattern.
#[cfg(feature = "recovery-test")]
const STEADY_LIGHTS: [(Button, u16); 3] = [
    (Button::Env, Dimmer::FULL / 7),
    (Button::Lfo, Dimmer::FULL / 4),
    (Button::Glo, Dimmer::FULL / 7 * 2),
];

/// Reads the panel one column at a time.
#[derive(Debug)]
pub(crate) struct Scanner {
    controls: Controls,
    /// What a sweep shows while the pulsing lights are dark, and while they are lit.
    leds: [Leds; 2],
    /// What takes the place of `leds` at the end of the sweep.
    next_leds: Option<[Leds; 2]>,
    /// The newest lights that were turned into `Leds`, or nothing at the start.
    lights: Option<PanelLights>,
    dimmer: Dimmer,
    is_pulse_lit: bool,
    #[cfg(feature = "recovery-test")]
    steady_dimmers: [Dimmer; STEADY_LIGHTS.len()],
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
            leds: [Leds::default(); 2],
            next_leds: None,
            lights: None,
            dimmer: Dimmer::default(),
            is_pulse_lit: false,
            #[cfg(feature = "recovery-test")]
            steady_dimmers: [Dimmer::default(); STEADY_LIGHTS.len()],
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
        let leds = &self.leds[usize::from(self.is_pulse_lit)];
        if let Some(scan) = self.controls.scan(leds) {
            let count = scan.battery_raw().map_or(NO_COUNT, u32::from);
            BATTERY.store(count, Ordering::Relaxed);
            for event in scan.events() {
                self.report(event);
            }
            self.start_sweep();
        } else {
            self.prepare_leds();
        }
        self.send_waiting();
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

    /// Turns new lights into `Leds`. This is left out at the end of a sweep, whose scan
    /// takes longest.
    fn prepare_leds(&mut self) {
        let lights = PanelLights {
            on: load(&LIGHTS),
            pulsing: load(&PULSING_LIGHTS),
        };
        if self.lights != Some(lights) {
            self.lights = Some(lights);
            self.next_leds = Some(leds(lights));
        }
    }

    /// Decides what the next sweep shows. Within a sweep nothing changes, so every column
    /// gets the same number of lit sweeps.
    fn start_sweep(&mut self) {
        if let Some(leds) = self.next_leds.take() {
            self.leds = leds;
        }
        self.is_pulse_lit = self.dimmer.is_lit(pulse_brightness(millis()));
        #[cfg(feature = "recovery-test")]
        for (dimmer, (button, brightness)) in self.steady_dimmers.iter_mut().zip(STEADY_LIGHTS) {
            self.leds[usize::from(self.is_pulse_lit)].set(button, dimmer.is_lit(brightness));
        }
    }
}

/// Returns what a sweep shows while the pulsing lights are dark, and while they are lit.
fn leds(lights: PanelLights) -> [Leds; 2] {
    let [on, pulsing] = [lights.on, lights.pulsing].map(|words| {
        let [low, high] = words.map(u64::from);
        low | high << 32
    });
    let is_set = |lights: u64, number: u8| lights >> number & 1 != 0;
    let mut dark = Leds::default();
    for (number, switch) in switches().filter(|(number, _)| !is_set(pulsing, *number)) {
        show(&mut dark, switch, is_set(on, number));
    }
    let mut lit = dark;
    for (_, switch) in switches().filter(|(number, _)| is_set(pulsing, *number)) {
        show(&mut lit, switch, true);
    }
    [dark, lit]
}

fn show(leds: &mut Leds, switch: Switch, is_on: bool) {
    match (switch, is_on) {
        (Switch::Button(Button::Play), true) => leds.set_play(PlayLedState::Green),
        (Switch::Button(Button::Play), false) => leds.set_play(PlayLedState::Red),
        _ => leds.set(switch, is_on),
    }
}

/// Returns every key and button with its number.
fn switches() -> impl Iterator<Item = (u8, Switch)> {
    let buttons = Button::ALL.into_iter().map(Switch::Button);
    (0..).zip(PianoKey::all().map(Switch::Piano).chain(buttons))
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
