#[cfg(not(feature = "measurement"))]
#[path = "app/no_timing.rs"]
mod timing;
#[cfg(feature = "measurement")]
mod timing;

use core::{fmt, mem};

use static_cell::StaticCell;
use vave_demo::{Memory, Sound};
use vave_recovery::LoadReport;
use vave_ui::{Control, Event, Interface, Picture, Region, Session, Time, canvas::Canvas};

use crate::{
    Input, PanelLights,
    clock::Clock,
    load::{Fault, LoadMeter},
};
use timing::SongTimer;

/// The number of frames that [`App::render`] fills.
pub const BLOCK_FRAMES: usize = 256;

/// The height of each [`Region`] in pixels.
pub const REGION_HEIGHT: u16 = Canvas::HEIGHT.unsigned_abs();

/// A block of audio, with samples of 24 bits for the left and the right channel.
pub type Block = [[i32; 2]; BLOCK_FRAMES];

/// The number of the key that starts the scene.
const DEMO_SCENE_KEY: u8 = 15;
/// The pause after a picture.
const PICTURE_MILLIS: u32 = 40;

/// Everything that an [`App`] keeps outside of the stack.
///
/// A program holds it in a static and lends it to one [`App`].
pub struct Storage {
    session: StaticCell<Session>,
    picture: StaticCell<Picture>,
    interface: StaticCell<Interface>,
    sounds: Memory,
}

impl fmt::Debug for Storage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Storage").finish_non_exhaustive()
    }
}

impl Storage {
    /// Creates the storage.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            session: StaticCell::new(),
            picture: StaticCell::new(),
            interface: StaticCell::new(),
            sounds: Memory::new(),
        }
    }
}

impl Default for Storage {
    fn default() -> Self {
        Self::new()
    }
}

/// Copies the start value from a constant, because no stack of the device can hold it.
#[inline(never)]
fn session(cell: &'static StaticCell<Session>) -> &'static mut Session {
    cell.init_with(|| const { Session::new() })
}

/// Returns before the next part is set up, so that its temporary copy leaves the stack.
#[inline(never)]
fn picture(cell: &'static StaticCell<Picture>) -> &'static mut Picture {
    cell.init_with(Picture::new)
}

#[inline(never)]
fn interface(cell: &'static StaticCell<Interface>) -> &'static mut Interface {
    cell.init_with(Interface::new)
}

/// What the firmware last told of the supply.
#[expect(dead_code, reason = "the interface does not show the battery yet")]
#[derive(Clone, Copy, Debug, Default)]
struct Battery {
    count: Option<u16>,
    is_host_connected: bool,
}

/// The instrument, which starts with its demo song and does not play yet.
///
/// # Examples
///
/// ```
/// use vave_app::{App, BLOCK_FRAMES, Input, PacketKind, Storage, Time};
///
/// static STORAGE: Storage = Storage::new();
/// let mut app = App::new(&STORAGE, || 0);
/// let press_play = [PacketKind::Press as u8, 39, 0, 0];
/// if let Some(input) = Input::from_packet(press_play) {
///     app.take(input, Time::from_millis(1));
/// }
/// let mut block = [[1; 2]; BLOCK_FRAMES];
/// app.render(&mut block);
/// assert_ne!(block, [[1; 2]; BLOCK_FRAMES]);
/// ```
#[derive(Debug)]
pub struct App {
    session: &'static mut Session,
    picture: &'static mut Picture,
    interface: &'static mut Interface,
    sound: Sound,
    /// The end of the last picture, or nothing while one is being drawn.
    last_picture: Option<Time>,
    /// Whether the last step prepared a waveform.
    has_prepared: bool,
    load: LoadMeter,
    clock: Clock,
    has_refused: bool,
    battery: Battery,
    plays_demo: bool,
    /// What replaces the instrument once the host has asked for it.
    measurement: Option<SongTimer>,
}

impl App {
    /// Creates the instrument with its demo song. It computes the breaks of the sampler,
    /// which takes longer than a block of audio, so the caller creates it first.
    ///
    /// `cycles` returns the ticks of the 24 MHz crystal, which wrap around. The instrument
    /// times its own parts with it.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `storage`.
    #[must_use]
    pub fn new(storage: &'static Storage, cycles: fn() -> u32) -> Self {
        let session = session(&storage.session);
        let (mut sound, filled) = Sound::with_demo(&storage.sounds, session);
        let mut load = LoadMeter::default();
        if filled.is_err() || sound.take_refusal() {
            load.add_fault(Fault::Demo);
        }
        Self {
            has_refused: false,
            battery: Battery::default(),
            session,
            picture: picture(&storage.picture),
            interface: interface(&storage.interface),
            sound,
            last_picture: None,
            has_prepared: false,
            load,
            clock: Clock::new(cycles),
            plays_demo: false,
            measurement: None,
        }
    }

    /// Returns whether the whole demo song fits and has all of its sounds and breaks. What
    /// is missing stays silent otherwise, and each [`LoadReport`] tells it.
    #[must_use]
    pub const fn has_whole_demo(&self) -> bool {
        !self.load.has_fault(Fault::Demo)
    }

    /// Returns whether an instrument has refused a setting in a block since the last call. Each
    /// later [`LoadReport`] tells it too.
    pub const fn take_refusal(&mut self) -> bool {
        mem::replace(&mut self.has_refused, false)
    }

    /// Takes the last count of the battery, if there is one, and whether a USB host has a
    /// connection. Nothing shows them yet.
    pub const fn set_battery(&mut self, count: Option<u16>, is_host_connected: bool) {
        self.battery = Battery {
            count,
            is_host_connected,
        };
    }

    /// Starts a scene of the demo song, as its key on the first screen does.
    ///
    /// With the feature `measurement`, the second call replaces the instrument for good with a
    /// measurement: it plays silence, takes no input, and times the songs of `vave-kernels`
    /// with the real engine, and small pieces of work. It draws only what gives some of these
    /// a transfer to the display beside them. Only one instrument of a program can measure.
    /// Another one plays on, and so does every one without the feature.
    pub fn play_demo(&mut self, now: Time) {
        if self.measurement.is_some() {
            return;
        }
        if self.plays_demo {
            self.measurement = SongTimer::start(&mut self.sound, self.clock);
            if self.measurement.is_some() {
                self.picture.forget();
            }
            return;
        }
        self.plays_demo = true;
        if let Some(key) = Control::from_number(DEMO_SCENE_KEY) {
            for event in [Event::Press(key), Event::Release(key)] {
                self.interface.handle(event, self.session, now);
            }
        }
    }

    /// Replaces `block` with the next one, and moves the song on.
    ///
    /// It is safe to call in the audio path.
    pub fn render(&mut self, block: &mut Block) {
        if self.measurement.is_some() {
            *block = [[0; 2]; BLOCK_FRAMES];
        } else {
            self.sound.render(self.session, block);
            if self.sound.take_refusal() {
                self.has_refused = true;
                self.load.add_fault(Fault::Setting);
            }
        }
    }

    /// Notes how long a block took to render, in ticks of the 24 MHz crystal.
    pub fn note_block(&mut self, ticks: u32) {
        self.load.add_block(ticks);
    }

    /// Makes the next blocks cheaper, because one came too late.
    ///
    /// It is safe to call in the audio path.
    pub fn give_way(&mut self) {
        self.load.add_late_block();
        self.sound.drop_voice();
    }

    /// Obeys an input.
    pub fn take(&mut self, input: Input, now: Time) {
        if self.measurement.is_some() {
            return;
        }
        let start = self.clock.now();
        match input {
            Input::Event(event) => self.interface.handle(event, self.session, now),
            Input::Volume(volume) => self.sound.set_volume(volume),
        }
        self.load.add_input(self.clock.since(start));
    }

    /// Lets the time pass for what the interface does by itself. The caller calls it
    /// about once a millisecond.
    ///
    /// While it measures, a call takes as long as a block of the slowest song or its
    /// preparation.
    pub fn advance(&mut self, now: Time) {
        if let Some(measurement) = &mut self.measurement {
            measurement.step();
        } else {
            self.interface.advance(self.session, now);
        }
        self.load.advance(now);
    }

    /// Returns the lights of the panel. No light of the interface pulses yet.
    #[must_use]
    pub fn lights(&self, now: Time) -> PanelLights {
        if self.measurement.is_some() {
            return PanelLights::default();
        }
        PanelLights {
            on: self.interface.lights(self.session, now).by_number(),
            pulsing: [0; 2],
        }
    }

    /// Prepares the next part of a waveform, or draws the next part of the picture when it
    /// is due, and passes each region that changed to `show`. Returns whether it has done
    /// any work.
    ///
    /// While a picture is due, both take turns, so that waveforms that change all the time
    /// cannot keep the display from changing.
    ///
    /// While the instrument measures, it only draws when a case needs a transfer, and runs
    /// this case after the first region of the picture.
    pub fn draw_next(&mut self, now: Time, mut show: impl FnMut(Region<'_>)) -> bool {
        if let Some(measurement) = &self.measurement {
            if !measurement.needs_transfer() {
                return false;
            }
            let mut has_shown = false;
            self.draw_step(now, |region| {
                show(region);
                has_shown = true;
            });
            if has_shown {
                self.picture.forget();
                self.time_beside_transfer();
            }
            return true;
        }
        let is_due = self
            .last_picture
            .is_none_or(|last| now.millis_since(last) >= PICTURE_MILLIS);
        let start = self.clock.now();
        let may_prepare = !(is_due && self.has_prepared);
        self.has_prepared = may_prepare && self.interface.prepare(self.session);
        if !self.has_prepared {
            if !is_due {
                return false;
            }
            self.draw_step(now, show);
        }
        self.load.add_drawing(self.clock.since(start));
        true
    }

    fn time_beside_transfer(&mut self) {
        if let Some(measurement) = &mut self.measurement {
            measurement.step_beside_transfer();
        }
    }

    fn draw_step(&mut self, now: Time, show: impl FnMut(Region<'_>)) {
        let shown = self.interface.shown(self.session, now);
        let draw = |canvas: &mut Canvas<'_>| {
            self.interface.draw(canvas, self.session, now);
        };
        if self.picture.draw_next(shown, draw, show) {
            self.load.add_picture();
            self.last_picture = Some(now);
        } else {
            self.last_picture = None;
        }
    }

    /// Returns how busy the main loop is, and starts to look for the slowest block anew.
    /// The caller fills in whether the display works. While the instrument measures, the
    /// next report of the measurement is in the values, the blocks, and both times.
    pub fn take_load(&mut self) -> LoadReport {
        let report = self.load.take_report();
        match &mut self.measurement {
            Some(measurement) => measurement.take_report(report),
            None => report,
        }
    }
}
