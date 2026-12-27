//! The scan of the panel in the service interrupt, and what it exchanges with the main
//! loop.

use core::sync::atomic::{AtomicU32, Ordering};

use fm1::{
    panel::{Controls, Play},
    time::{Alarm, Timers, cycles},
};
use vave_app::{Dimmer, PacketKind, PanelLights, pulse_brightness};
use vave_panel::{COLUMNS, Changes, Inputs, Lights, SWITCHES, Shift};
use vave_recovery::PacketQueue;

use crate::panel_lines::{self, Channel};

const TICKS_PER_MS: u32 = Timers::CRYSTAL_HZ / 1000;
/// The time from one column to the next, which gives each of them 455 looks a second.
const COLUMN_TICKS: u32 = Timers::CRYSTAL_HZ / 5000;
/// The time in which the rows settle after the lights go out, before they are read.
const SETTLING_TICKS: u32 = Timers::CRYSTAL_HZ / 100_000;
/// The time in which a conversion of MASTER has to end.
const CONVERSION_TICKS: u32 = 10 * TICKS_PER_MS;
const BATTERY_TICKS: u32 = 100 * TICKS_PER_MS;
const NO_COUNT: u32 = u32::MAX;

pub(crate) const INPUT_PACKETS: usize = 64;

/// What the user does, as a kind and up to two bytes. The numbers of the keys, buttons, and
/// knobs are those of `vave-panel`.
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

/// The buttons ENV, LFO, and GLO, whose light stays at one brightness, to find the dimmest
/// one without flicker. The first one is dimmer than any pulse and repeats as slowly as the
/// slowest pattern.
#[cfg(feature = "recovery-test")]
const STEADY_LIGHTS: [(usize, u16); 3] = [
    (31, Dimmer::FULL / 7),
    (32, Dimmer::FULL / 4),
    (34, Dimmer::FULL / 7 * 2),
];

/// The numbers of the switches in the order in which the changes of a sweep are reported.
/// The buttons come first, because one can change what a key does.
const BUTTONS_FIRST: u32 = 27;

/// Reads the panel one column at a time.
#[derive(Debug)]
pub(crate) struct Scanner {
    /// The owner of the pins and the converter. It has set them up, and this program does
    /// the rest itself, because its scan waits for the rows inside the interrupt.
    _controls: Controls,
    /// The selected column.
    column: usize,
    /// Whether the lights are off for the next look at the rows.
    is_settling: bool,
    rows: [u8; COLUMNS],
    inputs: Inputs,
    converter: Converter,
    /// What a sweep shows while the pulsing lights are dark, and while they are lit.
    leds: [Lights; 2],
    /// What takes the place of `leds` at the end of the sweep.
    next_leds: Option<[Lights; 2]>,
    /// The newest lights that were turned into `Lights`, or nothing at the start.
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
    /// Takes over the panel, whose first column is selected and dark, and sets `alarm` to
    /// the first call of [`Self::run`].
    pub(crate) fn new(panel: Play, alarm: &mut Alarm) -> Self {
        let mut controls = panel.into_controls();
        controls.enable_battery();
        alarm.arm_after(COLUMN_TICKS);
        Self {
            _controls: controls,
            column: 0,
            is_settling: false,
            rows: [0; COLUMNS],
            inputs: Inputs::default(),
            converter: Converter::new(),
            leds: [Lights::default(); 2],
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

    /// Does what is due in an interrupt of `alarm`, sets the alarm again, which also
    /// acknowledges the interrupt, and returns whether a column was read.
    ///
    /// Each column takes two interrupts. The first one switches its lights off. The second
    /// one comes once the rows have settled, reads them, and lights the next column. Nothing
    /// waits in between, so a stopped timer cannot hold up the recovery core here.
    pub(crate) fn run(&mut self, alarm: &mut Alarm) -> bool {
        self.is_settling = !self.is_settling;
        if self.is_settling {
            panel_lines::blank();
            alarm.arm_after(SETTLING_TICKS);
            return false;
        }
        alarm.arm_after(COLUMN_TICKS - SETTLING_TICKS);
        self.scan();
        true
    }

    /// Reads the rows of the column, goes on to the next one, and counts the time.
    fn scan(&mut self) {
        let rows = panel_lines::closed_rows();
        if let Some(place) = self.rows.get_mut(self.column) {
            *place = rows;
        }
        self.column += 1;
        let is_sweep_over = self.column == COLUMNS;
        if is_sweep_over {
            self.column = 0;
        }
        let [column, ..] = self.column.to_le_bytes();
        panel_lines::select(Shift::into_column(column));
        let leds = &self.leds[usize::from(self.is_pulse_lit)];
        panel_lines::light(leds.rows(self.column));

        while cycles().wrapping_sub(self.last_millisecond) >= TICKS_PER_MS {
            self.last_millisecond = self.last_millisecond.wrapping_add(TICKS_PER_MS);
            // Adding in one step would take the lock that both processors share, and a second
            // processor that has crashed can hold it for good.
            MILLIS.store(millis().wrapping_add(1), Ordering::Relaxed);
        }
        self.converter.finish_battery();
        if is_sweep_over {
            let changes = self.inputs.sweep(&self.rows);
            self.report(&changes);
            if let Some(level) = self.converter.poll_master() {
                let [high, low] = level.to_be_bytes();
                self.volume = Some([PacketKind::Volume as u8, high, low, 0]);
            }
            self.start_sweep();
        } else {
            self.prepare_leds();
        }
        self.send_waiting();
    }

    /// Puts what changed into the queue. A press or a turn that finds it full is lost. A lost
    /// release would leave a key held for good, so a release waits, and so does the last
    /// position of MASTER.
    fn report(&mut self, changes: &Changes) {
        let mut waiting = changes.pressed | changes.released;
        while waiting != 0 {
            let buttons = waiting >> BUTTONS_FIRST << BUTTONS_FIRST;
            let next = if buttons == 0 { waiting } else { buttons };
            let bit = next.isolate_lowest_one();
            waiting &= !bit;
            if changes.released & bit != 0 {
                self.releases |= bit;
                self.send_waiting();
            } else if self.releases == 0 {
                // A press must not overtake the release before it.
                let [number, ..] = bit.trailing_zeros().to_le_bytes();
                INPUTS.push([PacketKind::Press as u8, number, 0, 0]);
            }
        }
        for (number, detents) in (0..).zip(changes.turns) {
            if detents != 0 {
                INPUTS.push([PacketKind::Turn as u8, number, detents.cast_unsigned(), 0]);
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
fn leds(lights: PanelLights) -> [Lights; 2] {
    let [on, pulsing] = [lights.on, lights.pulsing].map(|words| {
        let [low, high] = words.map(u64::from);
        low | high << 32
    });
    let is_set = |lights: u64, number: usize| lights >> number & 1 != 0;
    let mut dark = Lights::default();
    for number in (0..SWITCHES).filter(|number| !is_set(pulsing, *number)) {
        dark.set(number, is_set(on, number));
    }
    let mut lit = dark;
    for number in (0..SWITCHES).filter(|number| is_set(pulsing, *number)) {
        lit.set(number, true);
    }
    [dark, lit]
}

/// Reads MASTER once in a sweep, and the battery ten times a second in the time of a column.
#[derive(Debug)]
struct Converter {
    /// The last position of MASTER, or nothing before the first one and after a failure.
    master: Option<u16>,
    master_started: u32,
    battery_started: u32,
    reads_battery: bool,
}

impl Converter {
    /// Goes on with a conversion of MASTER that is under way.
    fn new() -> Self {
        Self {
            master: None,
            master_started: cycles(),
            battery_started: cycles().wrapping_sub(BATTERY_TICKS),
            reads_battery: false,
        }
    }

    /// Takes the battery count if a conversion was started for it, and goes on with MASTER.
    fn finish_battery(&mut self) {
        if self.reads_battery {
            let count = panel_lines::conversion().map_or(NO_COUNT, u32::from);
            BATTERY.store(count, Ordering::Relaxed);
            self.reads_battery = false;
            self.start_master(cycles());
        }
    }

    fn start_master(&mut self, now: u32) {
        panel_lines::start_conversion(Channel::Master);
        self.master_started = now;
    }

    /// Returns the position of MASTER if it has changed.
    fn poll_master(&mut self) -> Option<u16> {
        let now = cycles();
        let master = panel_lines::conversion();
        if master.is_none() && now.wrapping_sub(self.master_started) < CONVERSION_TICKS {
            return None;
        }
        let has_changed = master != self.master;
        self.master = master;
        if now.wrapping_sub(self.battery_started) >= BATTERY_TICKS {
            self.battery_started = now;
            self.reads_battery = true;
            panel_lines::start_conversion(Channel::Battery);
        } else {
            self.start_master(now);
        }
        master.filter(|_| has_changed)
    }
}
