//! The firmware image of vave-breaker for the M-VAVE FM-1.
//!
//! The image runs the instrument of `vave-app` on the display, the keys, the knobs, the
//! lights, and the audio output of the device. It is a hardware crate that builds on the
//! board support crate `fm1`. On the host it only compiles, and starting it there
//! panics.
//!
//! The image embeds the recovery core, a program linked on its own, which it
//! starts before anything else. An interrupt scans the panel, and calls the core once
//! a millisecond and passes it what the USB host sends. The core feeds the watchdog while the
//! main loop, the audio path, and the USB poll all run. A panic or a processor
//! exception stops the image with interrupts masked, so the watchdog resets it.
//!
//! The image starts the second processor before the board, and both render each block. It
//! copies the busiest functions of the sound and the drawing into RAM once the core, the
//! watchdog, and the interrupt run, and before anything calls them. If the
//! processor may not run code from there, the image runs on with silence and a dark display,
//! and its status message says so.
//!
//! Directly after the core, the image brings the clock from 360 MHz to 320 MHz,
//! or stops when it cannot. A record in RAM then tells why. The main loop answers
//! a status request with the measured clock, the battery count, the supply
//! flags, and the late blocks. It plays, obeys the panel, and draws one part of a picture
//! at a time. A display that does not answer is left out.
//!
//! No sample is louder than a quarter of full scale.
//!
//! The package holds three more binaries. `vave-dsp-check` emits the results of
//! `vave-kernels`. Two are for the emulator only: `vave-prototype` runs the
//! interface, and `vave-drawing-cost` draws its screens for an estimate of the
//! cycles.
//!
//! # Features
//!
//! - `emulator-log`: Writes a line at start-up, and one when the audio output
//!   does not start, the demo song is not whole, an instrument refuses a setting,
//!   or the image panics, to the log of the emulator. Off by
//!   default, because the register that the emulator reads its log from records
//!   faults on the chip. The binary `vave-dsp-check` needs this feature.
//! - `emulator-prototype`: Builds the binaries `vave-prototype` and
//!   `vave-drawing-cost`, which have no recovery core and must never be flashed.
//!   Turns on `emulator-log`. Off by default.
//! - `load-report`: Measures how busy the main loop is, with the sound of a release build, and
//!   puts it into the status message. It turns on the feature of `vave-app` with this name. No
//!   build that somebody plays has it. Off by default.
//! - `recovery-test`: Makes a test build. It takes messages that make the image
//!   fail on purpose, gives the recovery core the limits of a test build, and
//!   replaces every sample of the audio output with silence. It also lights five
//!   buttons, to compare a pulse, a blink, and steady dim lights. It carries out the steps
//!   of the test of the second processor, and times single
//!   instructions and the parts of the service interrupt. It turns on the
//!   feature `measurement` of `vave-app`. Off by default.
//! - `store-read`: Turns on `recovery-test`, and reads the flash chip at the start, before
//!   the second processor runs. The message for the host tells what it has found. The entry
//!   of exceptions then lies in RAM. The image holds no routine that writes flash, unless
//!   the next feature is on. Off by default.
//! - `store-sector`: Turns on `store-read`, and writes a pattern to the flash
//!   `0xF7000..0xF8000` and to no other place, after two messages of the host. Off by default.
//! - `store`: Saves the projects in the flash `0xEA000..0xFE000`, and writes no other place. It
//!   plays sound, so it does not go with `recovery-test`. The image reads the flash chip at the
//!   start as with `store-read`, and starts with the list of the saved projects. Off by default.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod clock;
#[cfg(feature = "emulator-log")]
mod emulator_log;
#[cfg(target_os = "none")]
mod exception_entry;
#[cfg(feature = "store")]
mod flash_projects;
#[cfg(feature = "recovery-test")]
mod flash_reading;
#[cfg(feature = "store-sector")]
mod flash_sector;
#[cfg(any(feature = "store-read", feature = "store"))]
mod flash_store;
#[cfg(feature = "recovery-test")]
mod instruction_cases;
#[cfg(feature = "recovery-test")]
mod interrupt_times;
mod panel_lines;
mod panel_setup;
mod ram_code;
mod recovery;
mod retained;
mod scanner;
mod second_core;
mod service;
#[cfg(feature = "recovery-test")]
mod small_worker;
#[cfg(feature = "recovery-test")]
mod stall_counters;
mod status;
mod stop;
#[cfg(feature = "recovery-test")]
mod test_commands;
#[cfg(feature = "recovery-test")]
mod test_lights;
mod vector;
#[cfg_attr(
    all(feature = "emulator-prototype", not(feature = "store")),
    expect(
        dead_code,
        reason = "only another image of these features keeps projects"
    )
)]
mod zeros;

use fm1::{
    Board, HeadphoneJack,
    audio::{Refill, RefillInterval, StartError, Stream},
    display::Display,
    time::{Timers, cycles},
};
use static_cell::ConstStaticCell;
use vave_app::{App, BLOCK_FRAMES, Block, Input, LoadReport, REGION_HEIGHT, Region, Storage, Time};
use vave_recovery::{CrashMark, Path, SysExReader, sysex_bytes};
#[cfg(feature = "recovery-test")]
use {fm1::power::SupplySetup, vave_app::BothCores, vave_recovery::STATUS_MESSAGE};

use crate::{second_core::Player, service::handle as handle_service, status::Status};

/// The time between two looks at the lights. Each one goes through the clip on the screen.
const LIGHTS_MILLIS: u32 = 40;

/// The time without the service interrupt after which it counts as lost. It comes 10,000
/// times a second, and the main loop never masks it for as long as this.
const LOST_INTERRUPT_TICKS: u32 = Timers::CRYSTAL_HZ / 10;

static STORAGE: Storage = Storage::with(zeros::SESSION, [zeros::TRACK; _]);
static BLOCK: ConstStaticCell<Block> = ConstStaticCell::new([[0; 2]; BLOCK_FRAMES]);

#[expect(
    unsafe_code,
    reason = "the start-up code calls the program by its name"
)]
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
extern "C" fn main() -> ! {
    run()
}

#[cfg(not(target_os = "none"))]
fn main() {
    run()
}

/// Starts the recovery core, then the board, then everything else, so that the
/// watchdog covers all of it.
#[expect(
    unsafe_code,
    reason = "the core and the board are taken over only once"
)]
fn run() -> ! {
    // SAFETY: The start-up code calls the program once, with interrupts masked.
    let core = unsafe { recovery::Core::start() };
    #[cfg(feature = "store-sector")]
    let sector_mark = flash_sector::take_mark();
    // SAFETY: Interrupts are still masked, and the core has started the watchdog
    // and TIMER4. No peripheral that needs a clock is in use yet.
    let clock = unsafe { clock::set_up() };
    #[cfg(feature = "recovery-test")]
    let without_usb = test_commands::fail_start_if_told();
    // SAFETY: This is the first processor, and no DMA and no other unit is in use yet. The
    // audio output, the display, and USB later read only buffers in RAM, and the second
    // processor starts no unit. The entry lies in RAM and only stops the image.
    #[cfg(any(feature = "store-read", feature = "store"))]
    let mut flash = unsafe { flash_store::look(vector::enable_exceptions()) };
    #[cfg(feature = "store")]
    flash_store::note_interruption(&flash);
    #[cfg(feature = "recovery-test")]
    let is_told = second_core::is_told();
    #[cfg(feature = "store-sector")]
    let sector_mark = sector_mark.filter(|_| !is_told);
    #[cfg(feature = "store-sector")]
    let is_told = is_told || sector_mark == Some(vave_recovery::SectorMark::Prepare);
    #[cfg(feature = "recovery-test")]
    let second_core = second_core::run_step_if_told();
    // A step leaves CPU1 held or uses it, and the ROM starts it only once. While the flash is
    // written, it has to be held.
    #[cfg(feature = "recovery-test")]
    let player = if is_told {
        Player::ABSENT
    } else {
        Player::start()
    };
    #[cfg(not(feature = "recovery-test"))]
    let player = Player::start();
    #[cfg(any(feature = "store-read", feature = "store"))]
    let player = {
        let mut player = player;
        flash_store::look_beside(&mut flash, &mut player);
        player
    };
    #[cfg(any(feature = "store-sector", feature = "store"))]
    let mut flash = Some(flash);
    #[cfg(feature = "recovery-test")]
    let counter_setting = stall_counters::setting_at_start();
    // SAFETY: The start-up code has set up RAM and runs on CPU0 with interrupts
    // masked. The recovery core has used the timer, the bridge to the power
    // domain, and the pins of one key, all of which the board sets up again, and
    // has released the write limit of the processor, which the board leaves off.
    let board = unsafe { Board::from_reset() };
    vector::enable_exceptions();
    let usb = board.take_usb();
    let power = board.take_power();
    #[cfg(feature = "recovery-test")]
    let usb = usb.filter(|_| !without_usb);
    // SAFETY: The board has just cleared the interrupt configuration, and only
    // the entry of exceptions, which never returns, has been added. The
    // confinement of USB writes is a property of the chip that no source proves.
    // Nothing in the image uses the memory-copy unit but the driver.
    unsafe { service::start(board.timer2, usb, board.panel, core) };

    #[cfg(feature = "recovery-test")]
    let has_supplies = matches!(board.supply_setup, SupplySetup::Complete { .. });
    let display = panel_setup::start(board.display);

    #[cfg(feature = "emulator-log")]
    emulator_log::write_line("vave-firmware: started");

    #[cfg(feature = "recovery-test")]
    let without_crash = counter_setting & CrashMark::LARGEST_WITHOUT_CAUSE;
    #[cfg(not(feature = "recovery-test"))]
    let without_crash = 0;
    let (app, refused) = match ram_code::load() {
        Ok(loaded) => (Some(create_app(&loaded, without_crash)), None),
        Err(windows) => (None, Some(windows)),
    };
    let status = Status::new(clock, power, refused);
    match board.audio.into_stream_with_frames() {
        Ok(stream) => {
            let mut device = Device::new(app, player, stream, status, display, board.headphones);
            #[cfg(feature = "recovery-test")]
            {
                device.take_second_core(second_core, has_supplies);
                #[cfg(feature = "store-sector")]
                {
                    device.sector = flash
                        .take()
                        .map(|flash| flash_sector::SectorWriter::new(flash, sector_mark));
                }
            }
            #[cfg(feature = "store")]
            if let (Some(app), Some(flash)) = (&mut device.app, flash.take()) {
                device.projects = flash_projects::Projects::offer(flash, app);
            }
            device.run()
        }
        Err(error) => report(error),
    }
    stop::halt()
}

/// Returns before the main loop starts, so that its temporary values leave the stack.
#[inline(never)]
fn create_app(_: &ram_code::Loaded, without_crash: u32) -> App {
    let mut app = App::new(&STORAGE, cycles);
    // A start without the instrument has no room for the crash in its status, so it leaves the
    // mark for a later one.
    app.note_start(retained::take_crash().map_or(without_crash, CrashMark::number));
    #[cfg(feature = "emulator-log")]
    if !app.has_whole_demo() {
        emulator_log::write_line("vave-firmware: the demo song is not whole");
    }
    app
}

/// What the main loop uses.
struct Device {
    /// The instrument, or nothing if its code cannot run from RAM.
    app: Option<App>,
    player: Player,
    block: &'static mut Block,
    stream: Option<Stream<BLOCK_FRAMES>>,
    status: Status,
    display: Option<Display>,
    headphones: HeadphoneJack,
    reader: SysExReader,
    last_advance: Time,
    last_lights: Time,
    /// The last time that the service interrupt has counted, and the ticks when it was new.
    last_interrupt: (Time, u32),
    #[cfg(feature = "recovery-test")]
    commands: test_commands::TestCommands,
    #[cfg(feature = "recovery-test")]
    second_core: Option<second_core::SecondCore>,
    #[cfg(feature = "recovery-test")]
    instructions: instruction_cases::InstructionCases,
    #[cfg(feature = "store-sector")]
    sector: Option<flash_sector::SectorWriter>,
    /// The projects, or nothing if the flash chip is not as expected.
    #[cfg(feature = "store")]
    projects: Option<flash_projects::Projects>,
    /// Whether work on the projects has kept the silent output waiting.
    #[cfg(feature = "store")]
    has_paused: bool,
}

impl Device {
    fn new(
        app: Option<App>,
        player: Player,
        stream: Stream<BLOCK_FRAMES>,
        status: Status,
        display: Option<Display>,
        headphones: HeadphoneJack,
    ) -> Self {
        Self {
            app,
            player,
            block: BLOCK.take(),
            stream: Some(stream),
            status,
            display,
            headphones,
            reader: SysExReader::new(),
            last_advance: now(),
            last_lights: now(),
            last_interrupt: (now(), cycles()),
            #[cfg(feature = "recovery-test")]
            commands: test_commands::TestCommands::new(),
            #[cfg(feature = "recovery-test")]
            second_core: None,
            #[cfg(feature = "recovery-test")]
            instructions: instruction_cases::InstructionCases::new(),
            #[cfg(feature = "store-sector")]
            sector: None,
            #[cfg(feature = "store")]
            projects: None,
            #[cfg(feature = "store")]
            has_paused: false,
        }
    }

    /// Takes over the second processor, if a step of its test goes on, and replaces the
    /// instrument with the measurement of both processors if this is the step.
    #[cfg(feature = "recovery-test")]
    fn take_second_core(
        &mut self,
        mut second_core: Option<second_core::SecondCore>,
        has_supplies: bool,
    ) {
        if let (Some(core), Some(app)) = (&mut second_core, &mut self.app)
            && core.may_measure(has_supplies)
        {
            app.begin_split();
        }
        self.second_core = second_core;
    }

    /// Goes on with a step of the test of the second processor or with the times of the
    /// instructions.
    #[cfg(feature = "recovery-test")]
    fn test(&mut self) {
        if let Some(core) = &mut self.second_core {
            core.run();
            if let Some(app) = &mut self.app
                && let BothCores::Ended { wrong_blocks } = app.step_split(core)
            {
                core.note_end(wrong_blocks);
            }
        }
        self.instructions.run();
        // The interrupts were masked during an operation, so they were not lost.
        #[cfg(feature = "store-sector")]
        if self
            .sector
            .as_mut()
            .is_some_and(flash_sector::SectorWriter::run)
        {
            self.last_interrupt = (now(), cycles());
        }
    }

    /// Plays after a muted start.
    ///
    /// `fm1` holds the data line of the converter low and fills its two buffers with
    /// silence before it starts the output. The first block handed over is silent too,
    /// so no sample sounds before this loop runs on time.
    fn run(&mut self) -> ! {
        loop {
            recovery::report(Path::MainLoop);
            self.check_interrupt();
            self.status.update();
            self.take_messages();
            let has_played = self.play();
            self.take_inputs();
            #[cfg(feature = "recovery-test")]
            self.test();
            #[cfg(feature = "store")]
            self.serve_projects();
            if !has_played {
                self.draw();
            }
        }
    }

    /// Carries out what the interface asks for with a project.
    #[cfg(feature = "store")]
    fn serve_projects(&mut self) {
        let (Some(app), Some(projects)) = (&mut self.app, &mut self.projects) else {
            return;
        };
        if projects.serve(app, &mut self.player, &mut self.stream, &mut self.display) {
            self.has_paused = true;
            // The interrupts were masked during each operation, so they were not lost.
            self.last_interrupt = (now(), cycles());
        }
    }

    /// Stops the image if the service interrupt no longer comes. Only the interrupt feeds the
    /// watchdog and answers the host, so this takes nothing from the recovery core. It
    /// switches the lights off, which would otherwise stay on until the reset.
    fn check_interrupt(&mut self) {
        let (last, since) = self.last_interrupt;
        let (now, ticks) = (now(), cycles());
        if now != last {
            self.last_interrupt = (now, ticks);
        } else if ticks.wrapping_sub(since) > LOST_INTERRUPT_TICKS {
            retained::note_crash(CrashMark::LostInterrupt);
            stop::halt_masked();
        }
    }

    fn take_messages(&mut self) {
        // A host that never stops sending must not keep the loop from the audio.
        for _ in 0..service::RECEIVED_PACKETS {
            let Some(packet) = service::RECEIVED.pop() else {
                return;
            };
            for &byte in sysex_bytes(&packet) {
                let Some(message) = self.reader.push(byte) else {
                    continue;
                };
                self.status.take(message, || {
                    let load = self
                        .app
                        .as_mut()
                        .map_or_else(LoadReport::default, App::take_load);
                    #[cfg(feature = "recovery-test")]
                    let load = self.instructions.take_report(load);
                    LoadReport {
                        has_display: self.display.is_some(),
                        ..load
                    }
                });
                #[cfg(any(feature = "store-read", feature = "store"))]
                Status::take_flash(message);
                #[cfg(feature = "recovery-test")]
                {
                    Status::take_second_core(message);
                    #[cfg(feature = "store-sector")]
                    if let Some(sector) = &mut self.sector {
                        if message == vave_recovery::WRITE_SECTOR_MESSAGE {
                            sector.obey();
                        }
                        Status::take_sector(message, sector);
                    }
                    if message == STATUS_MESSAGE
                        && let Some(core) = &mut self.second_core
                    {
                        core.note_status();
                    }
                    self.commands.take(message);
                    if self.commands.take_instructions() {
                        self.instructions.start();
                    }
                    if self.commands.take_demo()
                        && let Some(app) = &mut self.app
                    {
                        app.play_demo(now());
                    }
                }
            }
        }
    }

    /// Hands over the finished block and renders the next one. Returns whether the
    /// output had room for it.
    fn play(&mut self) -> bool {
        let mut is_late = false;
        let block = &*self.block;
        let Some(stream) = &mut self.stream else {
            return false;
        };
        let refill = stream.try_write_with_interval(|interval| {
            is_late = matches!(interval, RefillInterval::Elapsed(periods) if periods.get() > 1);
            block
        });
        if refill == Refill::WouldBlock {
            return false;
        }
        #[cfg(feature = "recovery-test")]
        let reports = self.commands.audio_reports();
        #[cfg(not(feature = "recovery-test"))]
        let reports = true;
        if reports {
            recovery::report(Path::Audio);
        }
        let Some(app) = &mut self.app else {
            return true;
        };
        let is_late = is_late || refill == Refill::Late;
        #[cfg(feature = "store")]
        let is_late = !core::mem::take(&mut self.has_paused) && is_late;
        if is_late {
            app.give_way();
        }
        #[cfg(any(feature = "load-report", feature = "recovery-test"))]
        let start = cycles();
        app.render(self.block, &mut self.player);
        finish(self.block);
        #[cfg(any(feature = "load-report", feature = "recovery-test"))]
        app.note_block(cycles().wrapping_sub(start));
        #[cfg(feature = "emulator-log")]
        if app.take_refusal() {
            emulator_log::write_line("vave-firmware: a setting is refused");
        }
        true
    }

    /// Obeys the panel once a millisecond.
    fn take_inputs(&mut self) {
        let now = now();
        let Some(app) = &mut self.app else {
            return;
        };
        if self.last_advance == now {
            return;
        }
        self.last_advance = now;
        app.set_headphones(self.headphones.is_inserted(), now);
        app.set_battery(scanner::battery(), service::has_host());
        app.advance(now);
        // Keys that never rest must not keep the loop from the audio.
        for _ in 0..scanner::INPUT_PACKETS {
            let Some(packet) = scanner::INPUTS.pop() else {
                break;
            };
            if let Some(input) = Input::from_packet(packet) {
                app.take(input, now);
            }
        }
        if now.millis_since(self.last_lights) >= LIGHTS_MILLIS {
            self.last_lights = now;
            let lights = app.lights(now);
            #[cfg(feature = "recovery-test")]
            let lights = lights.map(|lights| test_lights::add_to(lights, now));
            scanner::set_lights(lights);
        }
    }

    /// Draws the next part of the picture, or waits for the end of the last one. The
    /// driver of a display that has failed once refuses everything until the next reset.
    fn draw(&mut self) {
        let (Some(app), Some(display)) = (&mut self.app, &mut self.display) else {
            return;
        };
        let mut is_sent = true;
        let has_drawn = app.draw_next(now(), |region| is_sent &= send(display, &region));
        end_step(&mut self.display, is_sent, has_drawn);
    }
}

/// Starts to send a region, and returns whether the display has taken it.
fn send(display: &mut Display, region: &Region<'_>) -> bool {
    let (x, y, width) = (region.x(), region.y(), region.width());
    display
        .write_rect_buffered(x, y, width, REGION_HEIGHT, region.bytes())
        .is_ok()
}

/// Waits for the end of the last region if nothing was drawn, and leaves a display out that has
/// failed.
fn end_step(display: &mut Option<Display>, is_sent: bool, has_drawn: bool) {
    let has_ended = |display: &mut Display| has_drawn || display.flush().is_ok();
    if !is_sent || !display.as_mut().is_some_and(has_ended) {
        *display = None;
    }
}

fn now() -> Time {
    Time::from_millis(scanner::millis())
}

/// Replaces the finished block with silence, after the work to render it.
#[cfg(feature = "recovery-test")]
fn finish(block: &mut Block) {
    core::hint::black_box(&*block);
    *block = [[0; 2]; BLOCK_FRAMES];
}

/// Limits every sample to a quarter of full scale, whatever the instrument renders.
#[cfg(not(feature = "recovery-test"))]
fn finish(block: &mut Block) {
    vave_app::limit(block);
}

fn report(error: StartError) {
    let line = match error {
        StartError::Clock => "vave-firmware: no audio output, unknown clock settings",
        StartError::Busy => "vave-firmware: no audio output, already running",
    };
    #[cfg(feature = "emulator-log")]
    emulator_log::write_line(line);
    #[cfg(not(feature = "emulator-log"))]
    let _ = line;
}
