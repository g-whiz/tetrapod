//! The interface with the sound engine on one core, for the emulator only.
//!
//! The image holds no recovery core and starts no watchdog, so it must never be
//! flashed. It says so on its first screen and writes to the log of the emulator.
//! It renders the audio and draws the screen in the main loop, one strip at a time,
//! while an interrupt scans the panel.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

#[path = "../emulator_log.rs"]
mod emulator_log;
#[cfg(target_os = "none")]
#[path = "../exception_entry.rs"]
mod exception_entry;
#[path = "../panel_lines.rs"]
mod panel_lines;
#[path = "../scanner.rs"]
mod scanner;
mod service;
#[path = "../stop.rs"]
mod stop;
#[path = "../vector.rs"]
mod vector;
#[cfg_attr(
    feature = "store",
    expect(dead_code, reason = "this image keeps no projects in the flash")
)]
#[path = "../zeros.rs"]
mod zeros;

#[cfg(target_os = "none")]
#[path = "../no_recovery.rs"]
mod recovery;

use fm1::{
    Board,
    audio::{Refill, RefillInterval, Stream},
    display::{Display, Error},
    entry,
    time::cycles,
};
use static_cell::ConstStaticCell;
use vave_app::{
    App, BLOCK_FRAMES, Block, Input, Keeper, KeeperMemory, OneCore, REGION_HEIGHT, RamFlash,
    Region, Storage, Time,
};
use vave_demo::ComputedBreaks;
use vave_ui::{
    Picture, Shown,
    canvas::{Canvas, Colour, SMALL},
};

use crate::service::handle as handle_service;

entry!(run);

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

static STORAGE: Storage = Storage::with(zeros::SESSION, [zeros::TRACK; _]);
static BREAKS: ComputedBreaks = ComputedBreaks::new();
static NOTICE_PICTURE: ConstStaticCell<Picture> = ConstStaticCell::new(Picture::new());
static FLASH: ConstStaticCell<RamFlash> = ConstStaticCell::new(RamFlash::new());
static KEEPER: ConstStaticCell<KeeperMemory> = ConstStaticCell::new(KeeperMemory::new());
static BLOCK: ConstStaticCell<Block> = ConstStaticCell::new([[0; 2]; BLOCK_FRAMES]);

fn run(board: Board) -> ! {
    set_up(board).run()
}

/// Returns before the main loop starts, so that its temporary values leave the stack.
#[inline(never)]
fn set_up(board: Board) -> Device {
    vector::enable_exceptions();
    let mut app = App::with_computed_breaks(&STORAGE, &BREAKS, cycles);
    app.set_stereo(true);
    let mut projects = Keeper::new(FLASH.take(), KEEPER.take());
    if !app.offer_projects(&mut projects) {
        emulator_log::write_line("vave-prototype: the demo song is not saved");
    }
    if !app.has_whole_demo() {
        emulator_log::write_line("vave-prototype: the demo song does not fit");
    }
    let Ok(display) = board.display.init() else {
        emulator_log::write_line("vave-prototype: no display");
        stop::halt();
    };
    service::start(board.timer2, board.panel);
    let Ok(stream) = board.audio.into_stream_with_frames() else {
        emulator_log::write_line("vave-prototype: no audio output");
        stop::halt();
    };
    emulator_log::write_line("vave-prototype: started");
    Device {
        app,
        projects,
        block: BLOCK.take(),
        display: Some(display),
        stream,
        notice: Some(NOTICE_PICTURE.take()),
        last_advance: now(),
        last_lights: now(),
        has_paused: false,
    }
}

struct Device {
    app: App,
    projects: Keeper<'static, &'static mut RamFlash>,
    block: &'static mut Block,
    /// The display, unless it has failed. Its driver then refuses everything.
    display: Option<Display>,
    stream: Stream<BLOCK_FRAMES>,
    /// What draws the notice, until a control is touched.
    notice: Option<&'static mut Picture>,
    last_advance: Time,
    last_lights: Time,
    /// Whether a request for a project has kept the silent output waiting.
    has_paused: bool,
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
                self.take_inputs();
                self.has_paused |= self.app.serve_projects(&mut self.projects, |_| ());
                if !self.draw() {
                    sleep();
                }
                continue;
            }
            let has_paused = core::mem::take(&mut self.has_paused);
            if (is_late || refill == Refill::Late) && !has_paused {
                emulator_log::write_line("vave-prototype: late audio");
                self.app.give_way();
            }
            self.app.render(self.block, &mut OneCore);
            if self.app.take_refusal() {
                emulator_log::write_line("vave-prototype: a setting is refused");
            }
        }
    }

    /// Obeys the panel once a millisecond. The first control only closes the notice.
    fn take_inputs(&mut self) {
        let now = now();
        if self.last_advance == now {
            return;
        }
        self.last_advance = now;
        // This image has no USB, so no host is ever connected.
        self.app.set_battery(scanner::battery(), false);
        self.app.advance(now);
        while let Some(packet) = scanner::INPUTS.pop() {
            match Input::from_packet(packet) {
                Some(Input::Event(_)) if self.notice.is_some() => self.notice = None,
                Some(input) => self.take_input(input, now),
                None => {}
            }
        }
        if now.millis_since(self.last_lights) >= LIGHTS_MILLIS {
            self.last_lights = now;
            scanner::set_lights(self.app.lights(now));
        }
    }

    /// Stays a function of its own, because the self-test of the checks replaces it.
    #[inline(never)]
    fn take_input(&mut self, input: Input, now: Time) {
        self.app.take(input, now);
    }

    /// Draws the next part of the notice or of the picture. Returns whether there was
    /// anything to do.
    fn draw(&mut self) -> bool {
        let Some(display) = &mut self.display else {
            return false;
        };
        let mut result = Ok(());
        let show = |region: Region<'_>| result = send(display, &region);
        let has_drawn = match &mut self.notice {
            Some(picture) => !picture.draw_next(Shown::other(0), draw_notice, show),
            None => self.app.draw_next(now(), show),
        };
        if result.is_err() || !has_drawn && display.flush().is_err() {
            self.display = None;
            emulator_log::write_line("vave-prototype: the display does not answer");
        }
        has_drawn
    }
}

fn send(display: &mut Display, region: &Region<'_>) -> Result<(), Error> {
    let (x, y, width) = (region.x(), region.y(), region.width());
    display.write_rect_buffered(x, y, width, REGION_HEIGHT, region.bytes())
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
