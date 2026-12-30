//! Saves, deletes, and loads the projects of the instrument between two blocks.
//!
//! The song is stopped and the output is silent then. For a write, the second processor waits
//! in RAM, and each erase or page masks the interrupts. Between two of them, the output gets
//! silent blocks, the panel is read, and the picture goes on.

use core::{
    cell::Cell,
    mem,
    sync::atomic::{AtomicU32, Ordering},
};

use fm1::{
    audio::{Refill, Stream},
    display::Display,
    time::cycles,
};
use static_cell::{ConstStaticCell, StaticCell};
use vave_app::{App, BLOCK_FRAMES, Block, Input, Keeper, KeeperMemory, Pause, Time};
use vave_hal::{Device, Refusal, StoreFlash};
use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, ProjectFlash, SectorIndex,
};
use vave_recovery::Path;

use crate::{
    end_step,
    flash_store::{self, BATTERY_LIMIT, PAUSE_TICKS, in_the_dark},
    now, recovery, scanner,
    second_core::Player,
    send,
};

/// Zeros take no room in the flash, where an empty project would take 16.7 KB. The start-up code
/// writes them before anything else runs.
static MEMORY: ConstStaticCell<KeeperMemory> = ConstStaticCell::new(ZEROS);
#[expect(unsafe_code, reason = "Rust has no safe form of a value of zeros")]
// SAFETY: The compiler checks the value of a constant, and refuses one with a field that zeros do
// not fit.
const ZEROS: KeeperMemory = unsafe { mem::zeroed() };
/// When the last operation ended, or when the flash was opened.
static LAST_END: AtomicU32 = AtomicU32::new(0);

/// The audio output during a write, which the flash and the pause after a step both fill.
static OUTPUT: StaticCell<Cell<Option<Stream<BLOCK_FRAMES>>>> = StaticCell::new();
static SILENCE: ConstStaticCell<Block> = ConstStaticCell::new([[0; 2]; BLOCK_FRAMES]);

/// The flash, which works with interrupts masked and all lights off. It waits before each
/// operation, because a step of the store can hold two of them.
struct DarkFlash {
    flash: StoreFlash<Device>,
    output: Output,
}

/// The audio output while it is silent.
#[derive(Clone, Copy)]
struct Output {
    stream: &'static Cell<Option<Stream<BLOCK_FRAMES>>>,
    silence: &'static Block,
}

impl ProjectFlash for DarkFlash {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        self.flash.bytes(place)
    }

    fn refresh(&mut self, place: FlashPlace) {
        self.flash.refresh(place);
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        self.output.rest(|| ());
        self.flash.wait()?;
        let result = in_the_dark(|| self.flash.erase_now(place, sector));
        note_end();
        result
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        self.output.rest(|| ());
        self.flash.wait()?;
        let result = in_the_dark(|| self.flash.program_now(place, page, bytes));
        note_end();
        result
    }
}

fn note_end() {
    LAST_END.store(cycles(), Ordering::Relaxed);
}

/// The projects in the flash.
pub(crate) struct Projects(Keeper<'static, DarkFlash>);

impl Projects {
    /// Lets the user choose a saved project, or starts with an empty one. If the driver has found
    /// a fault, the demo song stays, a sign shows for a second, and nothing can be saved.
    #[inline(never)]
    pub(crate) fn offer(flash: StoreFlash<Device>, app: &mut App) -> Option<Self> {
        if flash.fault().is_some() {
            app.show_missing_storage();
            return None;
        }
        let output = Output {
            stream: OUTPUT.init(Cell::new(None)),
            silence: SILENCE.take(),
        };
        let memory = MEMORY.take();
        memory.clear();
        app.set_write_limit(BATTERY_LIMIT);
        let mut keeper = Keeper::new(DarkFlash { flash, output }, memory);
        app.choose_project(&mut keeper);
        Some(Self(keeper))
    }

    /// Carries out what the interface asks for once the output is silent. Returns whether it did
    /// anything, which takes longer than a block. `stream` is empty only during the call.
    #[inline(never)]
    pub(crate) fn serve(
        &mut self,
        app: &mut App,
        player: &mut Player,
        stream: &mut Option<Stream<BLOCK_FRAMES>>,
        display: &mut Option<Display>,
    ) -> bool {
        let Some(request) = app.due_request() else {
            return false;
        };
        if !request.writes() {
            app.serve_projects(&mut self.0, |_| ());
            return true;
        }
        let output = self.0.flash_mut().output;
        output.stream.set(stream.take());
        player.park();
        if let Err(refusal) = self.open() {
            flash_store::note_refusal(Some(refusal));
            app.refuse_request(&mut self.0);
        } else {
            let mut volume = None;
            let mut last = now();
            app.serve_projects(&mut self.0, |pause| {
                output.rest(|| {
                    go_on(pause, display, &mut last, &mut volume);
                });
            });
            if let Some(volume) = volume {
                app.take(volume, now());
            }
            flash_store::note_refusal(self.0.flash_mut().flash.last_refusal());
        }
        self.0.flash_mut().flash.close();
        *stream = output.stream.take();
        player.resume();
        true
    }

    fn open(&mut self) -> Result<(), Refusal> {
        if scanner::battery().is_none_or(|count| count < BATTERY_LIMIT) {
            return Err(Refusal::Battery);
        }
        let result = self.0.flash_mut().flash.open();
        note_end();
        result
    }
}

impl Output {
    /// Waits until the driver accepts the next operation. The output gets silent blocks, because
    /// the driver looks at its buffers and at the reports of every path. `work` runs again and
    /// again, and takes no longer than a block.
    fn rest(self, mut work: impl FnMut()) {
        let Some(mut stream) = self.stream.take() else {
            return;
        };
        while cycles().wrapping_sub(LAST_END.load(Ordering::Relaxed)) < PAUSE_TICKS {
            recovery::report(Path::MainLoop);
            if stream.try_write_with_interval(|_| self.silence) == Refill::WouldBlock {
                work();
            } else {
                recovery::report(Path::Audio);
            }
        }
        self.stream.set(Some(stream));
    }
}

/// Takes what the panel tells once a millisecond, and draws.
fn go_on(
    pause: &mut Pause<'_>,
    display: &mut Option<Display>,
    last: &mut Time,
    volume: &mut Option<Input>,
) {
    let now = now();
    if *last != now {
        *last = now;
        pause.advance(now);
        for _ in 0..scanner::INPUT_PACKETS {
            let Some(packet) = scanner::INPUTS.pop() else {
                break;
            };
            if let Some(input) = Input::from_packet(packet) {
                *volume = pause.take(input, now).or(*volume);
            }
        }
        scanner::set_lights(Some(pause.lights(now)));
    }
    if let Some(shown) = display {
        let mut is_sent = true;
        let has_drawn = pause.draw_next(now, |region| is_sent &= send(shown, &region));
        end_step(display, is_sent, has_drawn);
    }
}
