mod output;
mod pause;
mod silence;
#[cfg(not(feature = "measurement"))]
#[path = "app/no_timing.rs"]
mod timing;
#[cfg(feature = "measurement")]
mod timing;

use core::{fmt, mem};

use static_cell::{ConstStaticCell, StaticCell};
#[cfg(not(feature = "measurement"))]
use vave_demo::SpectrumMemory;
use vave_demo::{Breaks, ComputedBreaks, Keeper, Memory, Sound, TRACKS};
use vave_engine::Cores;
use vave_engine::Track;
use vave_project::ProjectFlash;
use vave_recovery::LoadReport;
use vave_ui::{
    Control, Event, Interface, Picture, ProjectRequest, Region, Schedule, Session, Time, Turn,
    canvas::Canvas,
};

use crate::{
    Input, PanelLights,
    clock::Clock,
    cores::{Inner, Job},
    load::{Fault, LoadMeter},
};
use output::Output;
pub use pause::Pause;
use pause::draw_step;
use silence::Silence;
use timing::SongTimer;
#[cfg(feature = "measurement")]
use timing::{Demo, SplitTimer};

/// The number of frames that [`App::render`] fills.
pub const BLOCK_FRAMES: usize = 256;

/// The height of each [`Region`] in pixels.
pub const REGION_HEIGHT: u16 = Canvas::HEIGHT.unsigned_abs();

/// A block of audio, with samples of 24 bits for the left and the right channel.
pub type Block = [[i32; 2]; BLOCK_FRAMES];

/// The recordings of the sampler, which stay in the flash. The firmware puts this static into
/// a segment of its own by its name.
#[cfg(not(feature = "measurement"))]
static BREAKS: [u8; include_bytes!("../../../assets/breaks/breaks.bin").len()] =
    *include_bytes!("../../../assets/breaks/breaks.bin");

/// The number of the key that starts the scene.
const DEMO_SCENE_KEY: u8 = 15;

/// Everything that an [`App`] keeps outside of the stack.
///
/// A program holds it in a static and lends it to one [`App`].
pub struct Storage {
    session: ConstStaticCell<Session>,
    picture: StaticCell<Picture>,
    interface: StaticCell<Interface>,
    sounds: Memory,
    #[cfg(not(feature = "measurement"))]
    spectrum: SpectrumMemory,
    #[cfg(feature = "measurement")]
    breaks: ComputedBreaks,
}

impl fmt::Debug for Storage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Storage").finish_non_exhaustive()
    }
}

impl Storage {
    /// Creates the storage. A static with it takes the whole size of a session and of the
    /// tracks in an image.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a constant or a static holds the value without a copy on the stack"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self::with(Session::new(), [const { Track::new() }; TRACKS])
    }

    /// Creates the storage with these values in the place of the session and of the tracks, for a program that wants
    /// a static of zeros, which takes no room in its image.
    ///
    /// The [`App`] makes them new before it reads them, so the values have no other effect.
    #[must_use]
    pub const fn with(session: Session, tracks: [Track; TRACKS]) -> Self {
        Self {
            session: ConstStaticCell::new(session),
            picture: StaticCell::new(),
            interface: StaticCell::new(),
            sounds: Memory::with(tracks),
            #[cfg(not(feature = "measurement"))]
            spectrum: SpectrumMemory::new(),
            #[cfg(feature = "measurement")]
            breaks: ComputedBreaks::new(),
        }
    }
}

impl Default for Storage {
    fn default() -> Self {
        Self::new()
    }
}

#[inline(never)]
fn session(cell: &'static ConstStaticCell<Session>) -> &'static mut Session {
    let session = cell.take();
    session.start_anew();
    session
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

/// The instrument, which starts with its demo song and does not play yet.
///
/// # Examples
///
/// ```
/// use vave_app::{App, BLOCK_FRAMES, Input, OneCore, PacketKind, Storage, Time};
///
/// static STORAGE: Storage = Storage::new();
/// let mut app = App::new(&STORAGE, || 0);
/// let press_play = [PacketKind::Press as u8, 39, 0, 0];
/// if let Some(input) = Input::from_packet(press_play) {
///     app.take(input, Time::from_millis(1));
/// }
/// let mut block = [[1; 2]; BLOCK_FRAMES];
/// app.render(&mut block, &mut OneCore);
/// assert_ne!(block, [[1; 2]; BLOCK_FRAMES]);
/// ```
#[derive(Debug)]
pub struct App {
    session: &'static mut Session,
    picture: &'static mut Picture,
    interface: &'static mut Interface,
    /// Nothing once a measurement has taken the engine.
    sound: Option<Sound>,
    output: Output,
    silence: Silence,
    schedule: Schedule,
    last_step: Step,
    load: LoadMeter,
    clock: Clock,
    has_refused: bool,
    plays_demo: bool,
    /// What replaces the instrument once the host has asked for it.
    measurement: Option<SongTimer>,
    /// The same for the measurement of both processors.
    #[cfg(feature = "measurement")]
    split: Option<Split>,
}

/// What the last step of the drawing did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// It prepared a part of a waveform.
    Prepared,
    /// It started a transfer to the display.
    Sent,
    Other,
}

/// The parts of the measurement of both processors, one after the other.
#[cfg(feature = "measurement")]
#[derive(Debug)]
enum Split {
    Demo(Demo),
    Songs(SplitTimer),
    /// The songs could not begin, which does not happen. It counts as a wrong block, so that
    /// nobody takes the times for good.
    Failed,
}

/// How far the measurement of both processors is.
#[cfg(feature = "measurement")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BothCores {
    /// The instrument does not measure both processors.
    Off,
    /// The next step may need the second processor.
    Runs,
    /// No other step needs the second processor.
    Ended {
        /// The blocks that both processors rendered in another way than one.
        wrong_blocks: u32,
    },
}

impl App {
    /// Creates the instrument with its demo song, whose sampler plays the recordings of the
    /// firmware. With the feature `measurement`, which leaves no room for them, it computes
    /// breaks as [`with_computed_breaks`](Self::with_computed_breaks) does, and the page of an
    /// equalizer shows no spectrum.
    ///
    /// This takes longer than a block of audio, so the caller creates the instrument first.
    ///
    /// `cycles` returns the ticks of the 24 MHz crystal, which wrap around. With the feature
    /// `load-report`, the instrument times its own parts with it.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `storage`.
    #[must_use]
    pub fn new(storage: &'static Storage, cycles: fn() -> u32) -> Self {
        #[cfg(feature = "measurement")]
        let breaks = Breaks::Computed(&storage.breaks);
        #[cfg(not(feature = "measurement"))]
        let breaks = Breaks::Recorded(&BREAKS);
        Self::with(storage, breaks, cycles)
    }

    /// Creates the instrument like [`new`](Self::new), with breaks that are computed into
    /// `breaks`. A program that uses only this function holds no recordings.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `storage` or `breaks`.
    #[must_use]
    pub fn with_computed_breaks(
        storage: &'static Storage,
        breaks: &'static ComputedBreaks,
        cycles: fn() -> u32,
    ) -> Self {
        Self::with(storage, Breaks::Computed(breaks), cycles)
    }

    fn with(storage: &'static Storage, breaks: Breaks, cycles: fn() -> u32) -> Self {
        let session = session(&storage.session);
        let (mut sound, filled) = Sound::with_demo(&storage.sounds, breaks, session);
        #[cfg(not(feature = "measurement"))]
        sound.show_spectrum(&storage.spectrum);
        let mut load = LoadMeter::default();
        if filled.is_err() || sound.take_refusal() {
            load.add_fault(Fault::Demo);
        }
        Self {
            has_refused: false,
            session,
            picture: picture(&storage.picture),
            interface: interface(&storage.interface),
            sound: Some(sound),
            output: Output::new(),
            silence: Silence::new(),
            schedule: Schedule::new(),
            last_step: Step::Other,
            load,
            clock: Clock::new(cycles),
            plays_demo: false,
            measurement: None,
            #[cfg(feature = "measurement")]
            split: None,
        }
    }

    /// Notes what the start has found, which the caller chooses. It is the fourth value of every
    /// report outside of a measurement.
    pub const fn note_start(&mut self, found: u32) {
        self.load.note_start(found);
    }

    fn is_measuring(&self) -> bool {
        #[cfg(feature = "measurement")]
        if self.split.is_some() {
            return true;
        }
        self.measurement.is_some()
    }

    /// Replaces the instrument for good with a measurement of both processors beside each
    /// other, which plays silence, takes no input, and draws nothing. Returns whether it has
    /// begun. Only one instrument of a program can measure.
    #[cfg(feature = "measurement")]
    pub fn begin_split(&mut self) -> bool {
        if self.is_measuring() {
            return false;
        }
        let Some(demo) = Demo::start(self.clock) else {
            return false;
        };
        self.press_demo_scene(Time::from_millis(0));
        self.split = Some(Split::Demo(demo));
        true
    }

    /// Takes the next step of the measurement of both processors, of which the longest one
    /// plays a block. The caller calls it in each pass of its main loop.
    ///
    /// Once it returns [`BothCores::Ended`], the caller holds the second processor, and
    /// further calls time the first one alone.
    #[cfg(feature = "measurement")]
    pub fn step_split(&mut self, cores: &mut impl for<'a, 'b> Cores<Job<'a, 'b>>) -> BothCores {
        match &mut self.split {
            None => BothCores::Off,
            Some(Split::Songs(songs)) => songs.step(self.session, &mut Inner(cores)),
            Some(Split::Failed) => BothCores::Ended { wrong_blocks: 1 },
            Some(Split::Demo(demo)) => {
                let goes_on = self
                    .sound
                    .as_mut()
                    .is_some_and(|sound| demo.step(sound, self.session, &mut Inner(cores)));
                if !goes_on {
                    let songs = demo.finish(&mut self.sound);
                    self.split = Some(songs.map_or(Split::Failed, Split::Songs));
                }
                BothCores::Runs
            }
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
    /// connection.
    pub fn set_battery(&mut self, count: Option<u16>, is_host_connected: bool) {
        self.interface.set_battery(count, is_host_connected);
    }

    /// Sets the count of the battery below which the caller refuses to write a project.
    pub fn set_write_limit(&mut self, count: u16) {
        self.interface.set_write_limit(count);
    }

    /// Saves the song as the first of the `projects`, whose flash is erased. The interface
    /// offers them from then on. Returns whether the song could be saved.
    pub fn offer_projects<F: ProjectFlash>(&mut self, projects: &mut Keeper<'_, F>) -> bool {
        self.interface.set_asks_to_save(true);
        let saved = projects.offer_as_first(self.interface, self.session);
        saved.is_ok()
    }

    /// Lets the user choose one of the saved `projects`, or starts with an empty one if there
    /// is none. The demo song goes. A load of every project comes before the first picture.
    pub fn choose_project<F: ProjectFlash>(&mut self, projects: &mut Keeper<'_, F>) {
        self.session.open_empty();
        projects.offer(self.interface);
    }

    /// Saves, opens, copies, and deletes the projects as the interface asks for it, with the
    /// song stopped. A caller that has offered `projects` calls this between two blocks.
    /// Returns whether it did anything, which takes longer than a block.
    ///
    /// Nothing happens before [`App::due_request`] returns a request.
    ///
    /// `between` runs after each step of a write, for what cannot wait for its end. It passes
    /// the [`Pause`] what the panel tells, and lets it draw.
    pub fn serve_projects<F: ProjectFlash>(
        &mut self,
        projects: &mut Keeper<'_, F>,
        mut between: impl FnMut(&mut Pause<'_>),
    ) -> bool {
        if self.due_request().is_none() {
            return false;
        }
        let (picture, schedule) = (&mut *self.picture, &mut self.schedule);
        projects.serve(self.interface, self.session, |interface, session| {
            between(&mut Pause {
                interface,
                session,
                picture,
                schedule,
            });
        });
        true
    }

    /// Returns the request for a project that [`App::serve_projects`] would carry out now.
    ///
    /// The output fades out first, so there is none until [`App::render`] has given some
    /// silent blocks. The caller has passed on all but the last of them by then, so an output
    /// that repeats its two buffers is silent.
    #[must_use]
    pub fn due_request(&self) -> Option<ProjectRequest> {
        let request = self.interface.project_request();
        request.filter(|_| self.silence.is_reached())
    }

    /// Shows for a second that projects cannot be saved until the next start.
    pub const fn show_missing_storage(&mut self) {
        self.interface.show_failure();
    }

    /// Ends the present request for a project as failed, when the caller cannot carry it out.
    pub fn refuse_request<F: ProjectFlash>(&mut self, projects: &mut Keeper<'_, F>) {
        projects.refuse(self.interface, self.session);
    }

    /// Starts a scene of the demo song, as its key on the first screen does.
    ///
    /// With the feature `measurement`, the second call replaces the instrument for good with a
    /// measurement: it plays silence, takes no input, and times the songs of `vave-kernels`
    /// with the sound engine, and small pieces of work. It draws only what gives some of these
    /// a transfer to the display beside them. Only one instrument of a program can measure.
    /// Another one plays on, and so does every one without the feature.
    pub fn play_demo(&mut self, now: Time) {
        if self.is_measuring() {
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
        self.press_demo_scene(now);
    }

    fn press_demo_scene(&mut self, now: Time) {
        if let Some(key) = Control::from_number(DEMO_SCENE_KEY) {
            for event in [Event::Press(key), Event::Release(key)] {
                self.interface.handle(event, self.session, now);
            }
        }
    }

    /// Replaces `block` with the next one, which both processors render, and moves the song on.
    ///
    /// Once the second processor is lost, the tracks that it had borrowed stay silent, and so may
    /// others that the first one cannot render in time. The overview marks them, and each later
    /// [`LoadReport`] tells the loss.
    ///
    /// It is safe to call in the audio path.
    pub fn render(&mut self, block: &mut Block, cores: &mut impl for<'a, 'b> Cores<Job<'a, 'b>>) {
        let is_measuring = self.is_measuring();
        let Some(sound) = self.sound.as_mut().filter(|_| !is_measuring) else {
            *block = [[0; 2]; BLOCK_FRAMES];
            return;
        };
        sound.render_on(&mut Inner(cores), self.session, block);
        if sound.take_refusal() {
            self.has_refused = true;
            self.load.add_fault(Fault::Setting);
        }
        if sound.is_alone() && !self.load.has_fault(Fault::Processor) {
            self.load.add_fault(Fault::Processor);
            for track in sound.lost_tracks() {
                self.interface.set_lost(track);
            }
        }
        self.output.apply(block);
        let is_waiting = self.interface.project_request().is_some();
        self.silence.apply(block, is_waiting);
    }

    /// Chooses what [`App::render`] writes: the left and the right channel, or half their sum
    /// in both, which is the choice at the start. The built-in speaker plays only the left
    /// channel, so without headphones it needs the sum. A block fades from one to the other.
    pub const fn set_stereo(&mut self, is_stereo: bool) {
        self.output.set_stereo(is_stereo);
    }

    /// Takes the raw state of the switch in the headphone jack, once a millisecond, and
    /// chooses the output by it as [`App::set_stereo`] does.
    ///
    /// The switch bounces, so the output is stereo only after a plug has been in for 250 ms
    /// without a break. It is mono as soon as the switch tells that no plug is in.
    pub fn set_headphones(&mut self, is_inserted: bool, now: Time) {
        self.output.set_headphones(is_inserted, now);
    }

    /// Notes how long a block took to render, in ticks of the 24 MHz crystal.
    #[cfg(feature = "load-report")]
    pub fn note_block(&mut self, ticks: u32) {
        self.load.add_block(ticks);
    }

    /// Makes the next blocks cheaper, because one came too late.
    ///
    /// It is safe to call in the audio path.
    pub fn give_way(&mut self) {
        self.load.add_late_block();
        let is_measuring = self.is_measuring();
        if let Some(sound) = self.sound.as_mut().filter(|_| !is_measuring) {
            sound.drop_voice();
        }
    }

    /// Obeys an input.
    pub fn take(&mut self, input: Input, now: Time) {
        if self.is_measuring() {
            return;
        }
        let start = self.clock.now();
        match input {
            Input::Event(event) => self.interface.handle(event, self.session, now),
            Input::Volume(volume) => {
                if let Some(sound) = &mut self.sound {
                    sound.set_volume(volume);
                }
            }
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
            measurement.step(self.session);
        } else if !self.is_measuring() {
            self.interface.advance(self.session, now);
        }
        self.load.advance(now);
    }

    /// Returns the lights of the panel. The interface switches its slow pulses on and off, so none
    /// of them has the brightness of a pulse yet.
    #[must_use]
    pub fn lights(&self, now: Time) -> Option<PanelLights> {
        (!self.is_measuring()).then(|| pause::lights(self.interface, self.session, now))
    }

    /// Prepares the next part of a waveform, or draws the next part of the picture when it
    /// is due, and passes each region that changed to `show`. Returns whether it has done
    /// any work.
    ///
    /// While there is something to draw, both take turns, so that waveforms that change all the
    /// time cannot keep the display from changing. Decoration that moves by itself is drawn before
    /// each picture. The spectrum of a page is computed in the steps after a transfer has started,
    /// which the display needs anyway, and while there is nothing to draw.
    ///
    /// While the instrument measures, it only draws when a case needs a transfer, and runs
    /// this case after the first region of the picture.
    pub fn draw_next(&mut self, now: Time, mut show: impl FnMut(Region<'_>)) -> bool {
        if let Some(measurement) = &self.measurement {
            if !measurement.needs_transfer() {
                return false;
            }
            let mut has_shown = false;
            let shown = self.interface.shown(self.session, now);
            let draw = |canvas: &mut Canvas<'_>| {
                self.interface.draw(canvas, self.session, now);
            };
            self.picture.draw_next(shown, draw, |region| {
                show(region);
                has_shown = true;
            });
            if has_shown {
                self.picture.forget();
                self.time_beside_transfer();
            }
            return true;
        }
        if self.is_measuring() {
            return false;
        }
        let turn = self.schedule.turn(now);
        let start = self.clock.now();
        let last_step = mem::replace(&mut self.last_step, Step::Other);
        if (last_step == Step::Sent || turn == Turn::Nothing)
            && let Some(sound) = &mut self.sound
            && sound.step_spectrum(self.session)
        {
            self.load.add_drawing(self.clock.since(start));
            return true;
        }
        let may_prepare = turn == Turn::Nothing || last_step != Step::Prepared;
        if may_prepare && self.interface.prepare(self.session) {
            self.last_step = Step::Prepared;
        } else {
            if turn == Turn::Nothing {
                return false;
            }
            if self.schedule.begins_picture(now) {
                self.session.sample_values();
            }
            let parts = (&mut *self.picture, &mut self.schedule);
            let show = |region: Region<'_>| {
                self.last_step = Step::Sent;
                show(region);
            };
            if draw_step(self.interface, self.session, parts, now, show) {
                self.load.add_picture();
            }
        }
        self.load.add_drawing(self.clock.since(start));
        true
    }

    fn time_beside_transfer(&mut self) {
        if let Some(measurement) = &mut self.measurement {
            measurement.step_beside_transfer();
        }
    }

    /// Returns how busy the main loop is, as far as the features of the build measure it, and
    /// starts to look for the slowest block anew.
    /// The caller fills in whether the display works. While the instrument measures, the
    /// next report of the measurement is in the values, the blocks, and both times.
    pub fn take_load(&mut self) -> LoadReport {
        let report = self.load.take_report();
        #[cfg(feature = "measurement")]
        if let Some(Split::Songs(split)) = &mut self.split {
            return split.take_report(report);
        }
        match &mut self.measurement {
            Some(measurement) => measurement.take_report(report),
            None => report,
        }
    }
}
