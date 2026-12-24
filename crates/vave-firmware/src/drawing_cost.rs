//! Draws each screen of the interface while the demo plays, for the emulator only.
//!
//! The lines in the log tell the host where each step of a picture begins and ends,
//! so that it can add up the cycles between them.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod emulator_log;
mod stop;

use fm1::{Board, entry};
use static_cell::ConstStaticCell;
use vave_demo::{Frame, Memory, Sound};
use vave_seq::TrackIndex;
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Picture, Session, Time};

use crate::emulator_log::write_line;

entry!(run);

const FRAMES: usize = 256;
/// The pictures of a screen after the first one, which shows everything anew.
const LATER_PICTURES: u32 = 3;
/// The blocks between two pictures, which last 46 ms.
const BLOCKS_BETWEEN: u32 = 8;

static SESSION: ConstStaticCell<Session> = ConstStaticCell::new(Session::new());
static PICTURE: ConstStaticCell<Picture> = ConstStaticCell::new(Picture::new());
static MEMORY: Memory = Memory::new();
static BLOCK: ConstStaticCell<[Frame; FRAMES]> = ConstStaticCell::new([[0; 2]; FRAMES]);

struct Device {
    session: &'static mut Session,
    picture: &'static mut Picture,
    block: &'static mut [Frame; FRAMES],
    sound: Sound,
    interface: Interface,
    blocks: u32,
}

fn run(_: Board) -> ! {
    let mut device = Device {
        session: SESSION.take(),
        picture: PICTURE.take(),
        block: BLOCK.take(),
        sound: Sound::new(&MEMORY),
        interface: Interface::new(),
        blocks: 0,
    };
    device.session.set_breaks(device.sound.breaks());
    if vave_ui::fill_with_demo(device.session).is_err() {
        write_line("the demo does not fit");
        stop::halt_masked();
    }
    device.show_screens();
    write_line("end");
    stop::halt_masked()
}

impl Device {
    fn show_screens(&mut self) {
        let edit = Control::Button(Button::Edit);
        let home = Control::Button(Button::Home);
        let instrument = Control::Button(Button::Seq);
        let next_page = Control::Button(Button::OctaveUp);

        self.tap(black(6));
        self.play(100);
        self.measure("screen overview");
        self.tap(black(1));
        self.measure("screen mixer");
        for (key, steps, held, track) in [
            (
                0,
                "screen drum steps",
                "screen drum steps, step held",
                "screen drums",
            ),
            (
                4,
                "screen break steps",
                "screen break steps, step held",
                "screen chops",
            ),
            (
                8,
                "screen bass steps",
                "screen bass steps, note held",
                "screen bass",
            ),
            (
                12,
                "screen pad steps",
                "screen pad steps, note held",
                "screen pads",
            ),
        ] {
            self.tap(home);
            self.press(white(key));
            self.tap(edit);
            self.release(white(key));
            for _ in 0..self.played_page(key / 4) {
                if key < 8 {
                    self.tap(next_page);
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
            self.tap(instrument);
            self.read_waveforms();
            self.measure(track);
        }
        self.tap(home);
        self.turn(Knob::Select, -2);
        self.tap(edit);
        self.press(white(2));
        self.tap(edit);
        self.release(white(2));
        self.read_waveforms();
        self.measure("screen chop");
        self.measure_scrolling();
        self.measure_reading();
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

    fn measure(&mut self, name: &str) {
        write_line(name);
        self.picture.forget();
        for _ in 0..=LATER_PICTURES {
            self.measure_picture();
            self.play(BLOCKS_BETWEEN);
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

    fn play(&mut self, blocks: u32) {
        for _ in 0..blocks {
            self.sound.render(self.session, self.block);
            self.blocks += 1;
        }
        self.interface.advance(self.session, self.now());
    }

    /// Returns the page of 16 steps that plays on a track, so that the measured editor
    /// shows the moving column.
    fn played_page(&self, track: u8) -> u8 {
        let track = TrackIndex::all().nth(track.into());
        let position = track.and_then(|track| self.session.status().track(track).position());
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
