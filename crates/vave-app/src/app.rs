use core::fmt;

use static_cell::StaticCell;
use vave_demo::{Memory, Sound};
use vave_recovery::LoadReport;
use vave_ui::{Control, Event, Interface, Picture, Region, Session, Time, canvas::Canvas};

use crate::{Input, clock::Clock, load::LoadMeter};

/// The number of frames that [`App::render`] fills.
pub const BLOCK_FRAMES: usize = 256;

/// The height of each [`Region`] in pixels.
pub const REGION_HEIGHT: u16 = Canvas::HEIGHT.unsigned_abs();

/// A block of audio, with samples of 24 bits for the left and the right channel.
pub type Block = [[i32; 2]; BLOCK_FRAMES];

/// The number of the key that starts the scene.
const DEMO_SCENE_KEY: u8 = 15;
/// The command that asks for the number of blocks.
const COUNT_BLOCKS: u8 = 0x40;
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
    load: LoadMeter,
    clock: Clock,
    has_whole_demo: bool,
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
        let (sound, filled) = Sound::with_demo(&storage.sounds, session);
        Self {
            has_whole_demo: filled.is_ok(),
            session,
            picture: picture(&storage.picture),
            interface: interface(&storage.interface),
            sound,
            last_picture: None,
            load: LoadMeter::default(),
            clock: Clock::new(cycles),
        }
    }

    /// Returns whether the whole demo song fits. The rest of it is empty otherwise.
    #[must_use]
    pub const fn has_whole_demo(&self) -> bool {
        self.has_whole_demo
    }

    /// Starts a scene of the demo song, as its key on the first screen does.
    pub fn play_demo(&mut self, now: Time) {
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
        self.sound.render(self.session, block);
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
        let start = self.clock.now();
        match input {
            Input::Event(event) => self.interface.handle(event, self.session, now),
            Input::Volume(volume) => self.sound.set_volume(volume),
        }
        self.load.add_input(self.clock.since(start));
    }

    /// Obeys a command that the firmware does not know, from 0x40 to 0x5f, and returns
    /// the content of an answer. Only the low 7 bits of each byte reach the host, and the
    /// answer is lost while another one waits.
    ///
    /// The command 0x40 returns itself and the blocks since the start, in 4 bytes of 7 bits
    /// with the highest first. Nothing obeys the others yet.
    pub fn take_message(&mut self, command: u8) -> Option<[u8; APP_ANSWER_CONTENT]> {
        (command == COUNT_BLOCKS).then(|| {
            let mut content = [0; APP_ANSWER_CONTENT];
            let blocks = self.load.blocks();
            let count = [21, 14, 7, 0].map(|shift| (blocks >> shift).to_le_bytes()[0] & 0x7f);
            for (place, byte) in content.iter_mut().zip([command].into_iter().chain(count)) {
                *place = byte;
            }
            content
        })
    }

    /// Lets the time pass for what the interface does by itself. The caller calls it
    /// about once a millisecond.
    pub fn advance(&mut self, now: Time) {
        self.interface.advance(self.session, now);
        self.load.advance(now);
    }

    /// Returns which lights are on, in the form of [`Lights::by_number`](vave_ui::Lights::by_number).
    #[must_use]
    pub fn lights(&self, now: Time) -> [u32; 2] {
        self.interface.lights(self.session, now).by_number()
    }

    /// Draws the next part of the picture when it is due, and passes each region that
    /// changed to `show`. Returns whether it has done any work.
    pub fn draw_next(&mut self, now: Time, show: impl FnMut(Region<'_>)) -> bool {
        if let Some(last) = self.last_picture
            && now.millis_since(last) < PICTURE_MILLIS
        {
            return false;
        }
        let start = self.clock.now();
        if !self.interface.prepare(self.session) {
            self.draw_step(now, show);
        }
        self.load.add_drawing(self.clock.since(start));
        true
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
    /// The caller fills in whether the display works.
    pub const fn take_load(&mut self) -> LoadReport {
        self.load.take_report()
    }
}
