//! The interface with simple sounds, for the emulator only.
//!
//! The image holds no recovery core and starts no watchdog, so it must never be
//! flashed. It says so on its first screen and writes to the log of the emulator.
//! It renders the audio and draws the screen in the main loop, one strip at a time,
//! while an interrupt scans the panel.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

#[path = "../emulator_log.rs"]
mod emulator_log;
#[path = "../panel_lines.rs"]
mod panel_lines;
#[expect(dead_code, reason = "the prototype shows no battery")]
#[path = "../scanner.rs"]
mod scanner;
mod service;
#[path = "../stop.rs"]
mod stop;
#[path = "../vector.rs"]
mod vector;

use fm1::{
    Board,
    audio::{Block, Refill, RefillInterval, Stream},
    display::Display,
    entry,
};
use static_cell::{ConstStaticCell, StaticCell};
use vave_app::{Input, PanelLights};
use vave_demo::{Memory, Sound};
use vave_ui::{
    Interface, Picture, Session, Shown, Time,
    canvas::{Canvas, Colour, SMALL},
};

use crate::service::handle as handle_service;

entry!(run);

/// The number of frames that the output takes at once.
const FRAMES: usize = 256;
/// The pause after a picture, which leaves the processor idle for most of the time.
const PICTURE_MILLIS: u32 = 40;
/// The time between two looks at the lights.
const LIGHTS_MILLIS: u32 = 40;
const NOTICE: [&str; 6] = [
    "Tetrapod",
    "",
    "EMULATOR ONLY",
    "Never flash this image",
    "",
    "Press any key",
];

static SESSION: ConstStaticCell<Session> = ConstStaticCell::new(Session::new());
static PICTURE: ConstStaticCell<Picture> = ConstStaticCell::new(Picture::new());
static INTERFACE: StaticCell<Interface> = StaticCell::new();
static MEMORY: Memory = Memory::new();
static BLOCK: ConstStaticCell<Block<FRAMES>> = ConstStaticCell::new([[0; 2]; FRAMES]);

fn run(board: Board) -> ! {
    set_up(board).run()
}

/// Returns before the main loop starts, so that its temporary values leave the stack.
#[inline(never)]
fn set_up(board: Board) -> Device {
    vector::enable_exceptions();
    let session = SESSION.take();
    let (sound, filled) = Sound::with_demo(&MEMORY, session);
    if filled.is_err() {
        emulator_log::write_line("vave-prototype: the demo song does not fit");
    }
    let Ok(display) = board.display.init() else {
        emulator_log::write_line("vave-prototype: no display");
        stop::halt();
    };
    service::start(board.timer2, board.panel);
    let Ok(stream) = board.audio.into_stream_with_frames::<FRAMES>() else {
        emulator_log::write_line("vave-prototype: no audio output");
        stop::halt();
    };
    emulator_log::write_line("vave-prototype: started");
    Device {
        session,
        sound,
        interface: INTERFACE.init_with(Interface::new),
        picture: PICTURE.take(),
        block: BLOCK.take(),
        display: Some(display),
        stream,
        shows_notice: true,
        last_picture: None,
        last_input: now(),
        last_lights: now(),
    }
}

struct Device {
    session: &'static mut Session,
    sound: Sound,
    interface: &'static mut Interface,
    picture: &'static mut Picture,
    block: &'static mut Block<FRAMES>,
    /// The display, unless it has failed. Its driver then refuses everything.
    display: Option<Display>,
    stream: Stream<FRAMES>,
    shows_notice: bool,
    /// The end of the last picture, or nothing while one is being drawn.
    last_picture: Option<Time>,
    last_input: Time,
    last_lights: Time,
}

impl Device {
    fn run(&mut self) -> ! {
        loop {
            // The stream takes the block that is already there, so a drawing that
            // takes almost a whole period still delays nothing.
            let mut is_late = false;
            let block = &*self.block;
            let refill = self.stream.try_write_with_interval(|interval| {
                is_late = matches!(interval, RefillInterval::Elapsed(periods) if periods.get() > 1);
                block
            });
            if refill == Refill::WouldBlock {
                let now = now();
                if self.last_input != now {
                    self.last_input = now;
                    self.take_input(now);
                }
                if self.interface.prepare(self.session) {
                    continue;
                }
                if self.picture_is_due() {
                    self.draw_step();
                } else {
                    sleep();
                }
                continue;
            }
            if is_late || refill == Refill::Late {
                emulator_log::write_line("vave-prototype: late audio");
                self.sound.drop_voice();
            }
            self.sound.render(self.session, self.block);
            if self.sound.take_refusal() {
                emulator_log::write_line("vave-prototype: a setting is refused");
            }
        }
    }

    fn picture_is_due(&self) -> bool {
        self.display.is_some()
            && self
                .last_picture
                .is_none_or(|then| now().millis_since(then) >= PICTURE_MILLIS)
    }

    fn take_input(&mut self, now: Time) {
        self.interface.advance(self.session, now);
        while let Some(packet) = scanner::INPUTS.pop() {
            let Some(input) = Input::from_packet(packet) else {
                continue;
            };
            match input {
                Input::Volume(volume) => self.sound.set_volume(volume),
                Input::Event(_) if self.shows_notice => self.shows_notice = false,
                Input::Event(event) => self.interface.handle(event, self.session, now),
                _ => {}
            }
        }
        if now.millis_since(self.last_lights) >= LIGHTS_MILLIS {
            self.last_lights = now;
            scanner::set_lights(PanelLights {
                on: self.interface.lights(self.session, now).by_number(),
                pulsing: [0; 2],
            });
        }
    }

    fn draw_step(&mut self) {
        let Some(display) = &mut self.display else {
            return;
        };
        let now = now();
        let draw = |canvas: &mut Canvas<'_>| {
            if self.shows_notice {
                draw_notice(canvas);
            } else {
                self.interface.draw(canvas, self.session, now);
            }
        };
        let mut is_lost = false;
        let shown = if self.shows_notice {
            Shown::other(0)
        } else {
            self.interface.shown(self.session, now)
        };
        let is_complete = self.picture.draw_next(shown, draw, |region| {
            let (width, height) = (region.width(), Canvas::HEIGHT.unsigned_abs());
            let written =
                display.write_rect_buffered(region.x(), region.y(), width, height, region.bytes());
            is_lost |= written.is_err();
        });
        self.last_picture = is_complete.then_some(now);
        if display.flush().is_err() || is_lost {
            self.display = None;
            emulator_log::write_line("vave-prototype: the display does not answer");
        }
    }
}

fn now() -> Time {
    Time::from_millis(scanner::millis())
}

/// Waits for the next interrupt, of which the timer raises one every 200 us.
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to stop the processor")
)]
fn sleep() {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction only waits, and changes no register and no memory.
    unsafe {
        core::arch::asm!("idle", options(nomem, nostack, preserves_flags));
    }
}

fn draw_notice(canvas: &mut Canvas<'_>) {
    canvas.clear(Colour::new(12, 14, 20));
    for (line, y) in NOTICE.iter().zip((52..).step_by(24)) {
        let x = (240 - SMALL.width(line)) / 2;
        canvas.text(&SMALL, line, (x, y + 8), Colour::new(255, 197, 61));
    }
}
