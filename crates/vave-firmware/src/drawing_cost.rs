//! Draws each screen of the interface while the demo plays, for the emulator only.
//!
//! The lines in the log tell the host where each step of a picture begins and ends,
//! so that it can add up the cycles between them.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod emulator_log;
mod stop;

/// This image never sets up the panel, so it has no lights for [`stop`] to switch off.
mod panel_lines {
    pub(crate) const fn blank() {}
}

use core::hint::black_box;

use fm1::{Board, entry};
use static_cell::ConstStaticCell;
use vave_demo::{Frame, Memory, Sound};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, ClipId, ClipIndex, ClipSettings, ClipStep, Edit, Note, NoteLength,
    NoteNumber, Pitch, StepCount, StepLength, TrackIndex,
};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Picture, Session, Time};

use crate::emulator_log::write_line;

entry!(run);

const FRAMES: usize = 256;
/// The pictures of a screen after the first one, which shows everything anew.
const LATER_PICTURES: u32 = 3;
/// The blocks between two pictures, which last 46 ms.
const BLOCKS_BETWEEN: u32 = 8;
/// The blocks of two bars at 165 BPM, after which a launched scene plays.
const BLOCKS_OF_LAUNCH: u32 = 502;

const SCENES: [&str; 4] = [
    "part scene 1",
    "part scene 2",
    "part scene 3",
    "part scene 4",
];
/// The white key of the first clip of each track, and the names of its editor,
/// of the editor with a held key, and of a look at its lights.
const EDITORS: [(u8, [&str; 3]); 4] = [
    (
        0,
        [
            "screen drum steps",
            "screen drum steps, step held",
            "screen drum steps, lights",
        ],
    ),
    (
        4,
        [
            "screen break steps",
            "screen break steps, step held",
            "screen break steps, lights",
        ],
    ),
    (
        8,
        [
            "screen bass steps",
            "screen bass steps, note held",
            "screen bass steps, lights",
        ],
    ),
    (
        12,
        [
            "screen pad steps",
            "screen pad steps, note held",
            "screen pad steps, lights",
        ],
    ),
];
const INSTRUMENTS: [(u8, &str); 4] = [
    (0, "screen drums"),
    (4, "screen chops"),
    (8, "screen bass"),
    (12, "screen pads"),
];

static SESSION: ConstStaticCell<Session> = ConstStaticCell::new(Session::new());
static PICTURE: ConstStaticCell<Picture> = ConstStaticCell::new(Picture::new());
static OUTPUT: ConstStaticCell<BlockOutput> = ConstStaticCell::new(BlockOutput::new());
static MEMORY: Memory = Memory::new();
static BLOCK: ConstStaticCell<[Frame; FRAMES]> = ConstStaticCell::new([[0; 2]; FRAMES]);

struct Device {
    session: &'static mut Session,
    picture: &'static mut Picture,
    block: &'static mut [Frame; FRAMES],
    output: &'static mut BlockOutput,
    sound: Sound,
    interface: Interface,
    blocks: u32,
}

fn run(_: Board) -> ! {
    let session = SESSION.take();
    let (sound, filled) = Sound::with_demo(&MEMORY, session);
    if filled.is_err() {
        write_line("the demo does not fit");
        stop::halt_masked();
    }
    let mut device = Device {
        session,
        picture: PICTURE.take(),
        block: BLOCK.take(),
        output: OUTPUT.take(),
        sound,
        interface: Interface::new(),
        blocks: 0,
    };
    device.show_screens();
    write_line("end");
    stop::halt_masked()
}

impl Device {
    fn show_screens(&mut self) {
        let home = Control::Button(Button::Home);
        for (key, scene) in (6..).zip(SCENES) {
            self.tap(home);
            self.tap(black(key));
            self.play(BLOCKS_OF_LAUNCH);
            write_line(scene);
            self.show_performance();
            self.show_editors(key - 6);
        }
        for (key, name) in INSTRUMENTS {
            self.open(key);
            self.tap(Control::Button(Button::Seq));
            self.read_waveforms();
            self.measure(name);
        }
        self.show_chop();
        self.tap(home);
        self.tap(home);
        if self.fill_clips(1).is_none() {
            write_line("the notes do not fit");
            return;
        }
        self.tap(black(6));
        self.play(BLOCKS_OF_LAUNCH);
        write_line("part full clips");
        self.show_performance();
        self.show_editors(0);
        self.tap(home);
        if self.fill_clips(64).is_none() {
            write_line("the notes do not fit");
            return;
        }
        write_line("part long notes");
        self.measure("screen overview");
        self.show_editors(0);
    }

    fn show_chop(&mut self) {
        self.open(4);
        self.tap(Control::Button(Button::Seq));
        self.press(white(2));
        self.tap(Control::Button(Button::Edit));
        self.release(white(2));
        self.read_waveforms();
        self.measure("screen chop");
        self.measure_scrolling();
        self.measure_reading();
    }

    fn show_performance(&mut self) {
        self.tap(Control::Button(Button::Home));
        self.measure("screen overview");
        self.measure_idle_events();
        self.tap(black(1));
        self.measure("screen mixer");
    }

    fn show_editors(&mut self, clip: u8) {
        for (key, [steps, held, lights]) in EDITORS {
            self.open(key + clip);
            for _ in 0..self.played_page(key / 4) {
                if key < 8 {
                    self.tap(Control::Button(Button::OctaveUp));
                } else {
                    let turn = Event::Turn(Knob::Select, 16);
                    self.interface.handle(turn, self.session, self.now());
                }
            }
            self.measure(steps);
            self.press(white(0));
            self.interface
                .handle(Event::Turn(Knob::One, 1), self.session, self.now());
            self.measure(held);
            self.release(white(0));
            self.measure_lights(lights);
        }
    }

    fn turn(&mut self, knob: Knob, detents: i8) {
        let event = Event::Turn(knob, detents);
        self.interface.handle(event, self.session, self.now());
    }

    fn read_waveforms(&mut self) {
        while self.interface.prepare(self.session) {}
    }

    /// Scrolls the waveform before each picture, so that nearly all of it moves.
    fn measure_scrolling(&mut self) {
        write_line("screen chop, scrolling");
        for detents in [0, 3, 3, -4] {
            self.turn(Knob::Four, detents);
            self.read_waveforms();
            self.measure_picture();
        }
    }

    /// Reads blocks of samples for a new view of a whole break, one in each step.
    fn measure_reading(&mut self) {
        write_line("screen reading 505 samples");
        self.turn(Knob::Three, -20);
        write_line("picture");
        let mut is_reading = true;
        while is_reading {
            write_line("start");
            is_reading = self.interface.prepare(self.session);
            write_line("drawn");
        }
    }

    /// Opens the step editor of the clip with this white key.
    fn open(&mut self, key: u8) {
        self.tap(Control::Button(Button::Home));
        self.press(white(key));
        self.tap(Control::Button(Button::Edit));
        self.release(white(key));
    }

    /// Replaces the song by one with full first clips. All notes start on the first page,
    /// last `steps` steps, and are in rows that the editors show together.
    fn fill_clips(&mut self, steps: u8) -> Option<()> {
        let length = NoteLength::new(240 * u16::from(steps)).ok()?;
        let steps = StepCount::new(steps.max(16)).ok()?;
        let settings = ClipSettings::new(steps, StepLength::Sixteenth);
        self.session.edit(&Edit::Reset).ok()?;
        for (track, lowest) in TrackIndex::all().zip([0, 0, 29, 53]) {
            let clip = ClipId::new(track, ClipIndex::new(0).ok()?);
            self.session.edit(&Edit::Settings(clip, settings)).ok()?;
            for step in 0..16 {
                for row in 0..8 {
                    let number = Pitch::Note(NoteNumber::new(lowest + row).ok()?);
                    let note = Note::new(ClipStep::new(step).ok()?, length, number);
                    self.session.edit(&Edit::Note(clip, note)).ok()?;
                }
            }
        }
        Some(())
    }

    fn measure(&mut self, name: &str) {
        write_line(name);
        self.picture.forget();
        for _ in 0..=LATER_PICTURES {
            self.measure_picture();
            self.play(BLOCKS_BETWEEN);
        }
    }

    /// Measures pictures that follow an event without an effect, while nothing moves.
    fn measure_idle_events(&mut self) {
        write_line("screen overview, idle event");
        for _ in 0..2 {
            self.release(Some(Control::Button(Button::Save)));
            self.measure_picture();
        }
    }

    /// Measures looks at the lights as steps of a picture, because the main loop calls each of
    /// them between two blocks of audio too.
    fn measure_lights(&self, name: &str) {
        write_line(name);
        for _ in 0..2 {
            write_line("picture");
            write_line("start");
            black_box(self.interface.lights(self.session, self.now()));
            write_line("drawn");
        }
    }

    fn measure_picture(&mut self) {
        write_line("picture");
        let now = self.now();
        let mut is_complete = false;
        while !is_complete {
            let mut tiles = 0;
            write_line("start");
            is_complete = self.picture.draw_next(
                self.interface.shown(self.session, now),
                |canvas| self.interface.draw(canvas, self.session, now),
                |region| tiles += region.width() / 30,
            );
            write_line("drawn");
            (0..tiles).for_each(|_| write_line("tile"));
        }
    }

    /// Moves the song on. Only the last block sounds, which is enough for the meters and
    /// saves the emulator most of its work.
    fn play(&mut self, blocks: u32) {
        for _ in 1..blocks {
            for _ in 0..FRAMES / usize::from(BLOCK_FRAMES) {
                self.session.next_block(self.sound.patches(), self.output);
            }
        }
        self.sound.render(self.session, self.block);
        self.blocks += blocks;
        self.interface.advance(self.session, self.now());
    }

    /// Returns the page of 16 steps that plays on a track, so that the measured editor
    /// shows the moving column.
    fn played_page(&self, track: u8) -> u8 {
        let track = TrackIndex::all().nth(track.into());
        let status = self.session.status(self.sound.patches());
        let position = track.and_then(|track| status.track(track).position());
        position.map_or(0, |position| position.step().number() / 16)
    }

    fn now(&self) -> Time {
        Time::from_millis(self.blocks * 1_000 / 172)
    }

    fn press(&mut self, control: Option<Control>) {
        if let Some(control) = control {
            let now = self.now();
            self.interface
                .handle(Event::Press(control), self.session, now);
        }
    }

    fn release(&mut self, control: Option<Control>) {
        if let Some(control) = control {
            let now = self.now();
            self.interface
                .handle(Event::Release(control), self.session, now);
        }
    }

    fn tap(&mut self, control: impl Into<Option<Control>>) {
        let control = control.into();
        self.press(control);
        self.play(4);
        self.release(control);
    }
}

fn white(number: u8) -> Option<Control> {
    Key::white(number).map(Control::Key)
}

fn black(number: u8) -> Option<Control> {
    Key::black(number).map(Control::Key)
}
