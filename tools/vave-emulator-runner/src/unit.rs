//! An emulated unit that runs over resets, and the state that it is in when it
//! asks for download mode.

use core::ops::RangeInclusive;

use fm1_core::Bus as _;
use fm1_soc::{Action, Soc, p33::P33};
use vave_recovery::CrashMark;

use vave_hal::simulated::{ERASE_REQUEST, PROGRAM_REQUEST};

use crate::{
    block::{clock_ticks_at, with_clock_ticks},
    board::{Board, Stop},
    bridge::Bridge,
    bus::{BoardBus, DOWNLOAD_MODE, State, Words},
    clock::{ClockRegisters, RAM},
    cpu1::{Cpu1, EXCEPTION_VECTOR, Program},
    machine::FLASH_WINDOW,
    machine::NOMINAL_MHZ,
    prototype::{Heard, PLAY},
    recovery::AFTER_MASKING,
    store_board::StoreBoard,
};

/// The processor clock of the scenarios, at which the image renders its sound in time. The
/// check of the clock measures the processor, so [`Unit::new`] gives the image the ticks
/// that match this clock.
pub(crate) const MHZ: u32 = NOMINAL_MHZ;
/// The clock of the scenarios whose starts all fail before the main loop, which a slow
/// processor only makes shorter to emulate.
const SLOW_MHZ: u32 = 24;
/// The speed at which the image runs once it has measured its clock, unless a scenario plays a
/// song. At this speed it still renders the silence of the instrument in time.
const QUIET_MHZ: u32 = 60;
/// A speed for long waits. The blocks come too late, but every path goes on.
const WAITING_MHZ: u32 = 15;
/// The longest time in milliseconds until the main loop runs, which first sets the display up
/// and computes the breaks of the sampler.
const MAIN_LOOP_START: u64 = 5_000;
/// The time in milliseconds in which every path reports once the main loop runs.
const FIRST_REPORTS: u64 = 100;
/// The core feeds the watchdog for at most 2 s after a path has stopped.
const PROGRESS_LIMIT: u64 = 2_100;
/// The time in milliseconds after a start in which each path has to begin. One that has not
/// counts as stopped after that.
const BEGIN_LIMIT: u64 = 5_100;
/// A little more than the time between two feeds.
const FEED_INTERVAL: u64 = 300;
/// While both processors compute songs, a pass of the main loop takes two blocks, so an answer
/// about a step may take this many milliseconds.
const STEP_ANSWER_LIMIT: u32 = 60;
const INSTRUCTIONS_PER_STEP: u32 = 2_400;

const RECORD_MARKER: u32 = u32::from_le_bytes(*b"VBBR");
const RECORD_VERSION: u32 = 1;
/// The record that the clock switch leaves: marker, version, result, ticks, the
/// seven registers as it found them, and a check word.
const CLOCK_RECORD_ADDRESS: u32 = 0x01c7_f080;
const CLOCK_RECORD_MARKER: u32 = u32::from_le_bytes(*b"VBCK");
const CLOCK_RECORD_VERSION: u32 = 1;
/// The record of what the core finds of the second processor at each start.
const SECOND_CORE_ADDRESS: u32 = 0x01c7_f0e0;
const SECOND_CORE_MARKER: u32 = u32::from_le_bytes(*b"VBSC");
/// The register while the processor is held.
const SECOND_CORE_HELD: u32 = 0x0100_0002;
const RETAINED_WORDS: core::ops::Range<u32> = 0x01c7_c000 / 4..0x01c7_fd00 / 4;

pub(crate) const TIMER4_CONTROL: u32 = 0x1_0800;
pub(crate) const TIMER4_COUNT: u32 = 0x1_0804;
const TIMER4_HZ: u32 = 24_000_000;
/// The core waits for 100 ms before it tries the second reset.
const SECOND_RESET: RangeInclusive<u64> = 99..=102;

pub(crate) const WATCHDOG_RESET: u8 = 1 << 2;
/// The cause that the emulator gives a reset through the power domain. The chip
/// resets its cores first, and what it shows then is unknown.
const SOFTWARE_RESET: u8 = 1 << 6;

const REC_KEY: u8 = 13;
pub(crate) const BATTERY_CHANNEL: usize = 3;
/// A count with which the firmware writes flash.
pub(crate) const FULL_BATTERY: u16 = 620;
/// The highest count at which it refuses to.
pub(crate) const LOW_BATTERY: u16 = 564;

/// How often a bridge that is busy at the start of the image reads busy.
const PRESELECTED_BUSY_READS: u32 = 500;

/// The bit of a status that names a test build, beside the supply flags.
const TEST_BUILD: u8 = 1 << 5;

const KEEP_ALIVE: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x01, 0xf7];
pub(crate) const STATUS: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x03, 0xf7];
const DOWNLOAD: [u8; 6] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

/// The words of a boot record, computed apart from the code of the firmware.
pub(crate) fn record_words(count: u32, reason: u32) -> Words {
    let check = check_word(&[RECORD_MARKER, RECORD_VERSION, count, reason]);
    [RECORD_MARKER, RECORD_VERSION, count, reason, check]
}

/// The word that covers the others in every record.
fn check_word(words: &[u32]) -> u32 {
    words.iter().fold(0x5aa5_c33c, |check, word| {
        let product = (check ^ word).wrapping_mul(0x9e37_79b1);
        product ^ (product >> 15)
    })
}

/// What an answer to a keep-alive message says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) cause: u8,
    pub(crate) system_cause: u8,
    pub(crate) count: u8,
    pub(crate) reason: u8,
    pub(crate) failures: u8,
}

/// What an answer to a status request says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StatusAnswer {
    /// How the image came to its clock.
    pub(crate) origin: u8,
    /// The measured clock in units of 0.1 MHz.
    pub(crate) clock: u16,
    /// The two bytes of the battery count.
    pub(crate) battery: [u8; 2],
    pub(crate) supply: u8,
    pub(crate) is_test_build: bool,
    pub(crate) seconds: u32,
    pub(crate) load: Load,
}

/// How busy the image says that it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Load {
    /// The mean time to render a block in the last second, in thousandths of its length.
    pub(crate) mean: u16,
    /// The longest time since the last answer.
    pub(crate) slowest: u16,
    pub(crate) late: u16,
    /// The pictures in the last second.
    pub(crate) pictures: u8,
    pub(crate) has_display: bool,
    /// The blocks since the start.
    pub(crate) blocks: u32,
    /// The four numbers that the instrument chooses.
    pub(crate) values: [u32; 4],
}

impl Load {
    /// Returns the ticks of the longest input since the last answer, or 0 without any input.
    pub(crate) const fn input(&self) -> u32 {
        let [input, ..] = self.values;
        input
    }
}

/// What the image tells about the last step with the second processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StepReport {
    pub(crate) has_report: bool,
    pub(crate) has_mailbox: bool,
    pub(crate) has_failed_hold: bool,
    /// The place of the step in the order of the test, counted from 0.
    pub(crate) step: u8,
    pub(crate) outcome: u8,
    pub(crate) values: [u32; 8],
}

/// An answer of either kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    KeepAlive(Answer),
    Status(StatusAnswer),
}

/// What ended a run early.
#[derive(Clone, Debug)]
enum Event {
    /// The image asked for a reset of the cores, which has no effect here.
    CoreReset {
        state: State,
        interrupts_enabled: bool,
    },
    /// The chip was reset, for the cause with these bits.
    Reset { cause: u8 },
}

/// How long the host looks for the USB device, unless a check says otherwise.
pub(crate) const CONNECTION_MS: u64 = 1000;

pub(crate) struct Unit {
    board: Board,
    mhz: u32,
    /// The time in milliseconds of the last reset, or 0 for the power-on.
    started_at: u64,
    /// How many writes the switch of the clock made in each start that a reset
    /// has ended.
    clock_writes: Vec<usize>,
    /// How long the host looks for the USB device.
    connection_ms: u64,
    /// The time of the last check that the audio output is silent, if it has to be.
    silent_at: Option<u64>,
    /// What the next record of a request for download mode says about the hold of the second
    /// processor.
    hold_flags: u32,
}

/// The bits of the reason in a boot record that say that the hold before download mode has
/// failed, and that it found a processor that ran.
const HOLD_FAILED: u32 = 1 << 16;
const FOUND_RUNNING: u32 = 1 << 17;

impl Unit {
    /// Switches a unit on at the clock of the scenarios, and gives the image the
    /// ticks that match it. The bootloader has left the key matrix off, and the
    /// watchdog in the mode in which its expiry resets nothing.
    pub(crate) fn new(image: &[u8]) -> Self {
        Self::at(&with_clock_ticks(image, clock_ticks_at(MHZ)), MHZ)
    }

    /// Switches a unit on like [`new`](Self::new), but at a clock that is too slow for the
    /// main loop.
    pub(crate) fn slow(image: &[u8]) -> Self {
        Self::at(&with_clock_ticks(image, clock_ticks_at(SLOW_MHZ)), SLOW_MHZ)
    }

    /// Switches a unit on at a clock of `mhz` with the image as it is.
    pub(crate) fn at(image: &[u8], mhz: u32) -> Self {
        let mut unit = Self {
            board: Board::power_on(image, mhz),
            mhz,
            started_at: 0,
            clock_writes: Vec::new(),
            connection_ms: CONNECTION_MS,
            silent_at: None,
            hold_flags: 0,
        };
        unit.bus().expect_second_core();
        unit.bus().disable_matrix();
        unit.bus().set_expiry_keeps_running();
        unit.run_quietly();
        unit
    }

    /// Lets the image run just fast enough for its silence.
    pub(crate) fn run_quietly(&mut self) {
        self.run_at(QUIET_MHZ);
    }

    /// Lets the image run as slowly as its paths allow, for a long wait.
    pub(crate) fn run_slowly(&mut self) {
        self.run_at(WAITING_MHZ);
    }

    /// Lets the image run at its full speed, which a song needs.
    pub(crate) const fn run_in_time(&mut self) {
        self.board.pace = 1;
    }

    /// Lets the image run as at `mhz`. A unit with a slower clock keeps its own speed.
    fn run_at(&mut self, mhz: u32) {
        self.board.pace = (self.mhz / mhz).max(1);
    }

    /// Stops the processor, which only a reset starts again.
    pub(crate) const fn halt(&mut self) {
        self.bus().clock.halt_processor();
    }

    /// Lets the host look for the USB device only for `ms` of the emulated time.
    pub(crate) const fn with_connection_limit(mut self, ms: u64) -> Self {
        self.connection_ms = ms;
        self
    }

    pub(crate) const fn bus(&mut self) -> &mut BoardBus {
        self.board.bus()
    }

    pub(crate) const fn soc(&mut self) -> &mut Soc {
        &mut self.bus().soc
    }

    /// Fills the RAM above the memory of the image with values that no record
    /// has.
    pub(crate) fn fill_retained_ram(&mut self, seed: u32) {
        let mut word = seed;
        for index in RETAINED_WORDS {
            word ^= word << 13;
            word ^= word >> 17;
            word ^= word << 5;
            self.soc().write32(4 * index, word);
        }
    }

    pub(crate) fn expect_record(&mut self, count: u32, reason: u32) -> Result<(), String> {
        let (found, expected) = (self.bus().record(), record_words(count, reason));
        if found == expected {
            Ok(())
        } else {
            Err(format!(
                "the boot record is {found:08x?}, expected count {count} and reason {reason}, {expected:08x?}"
            ))
        }
    }

    /// Presses REC when the unit has run for `ms`.
    pub(crate) fn press_rec_at(&mut self, ms: u64) {
        self.schedule_rec(ms, true);
    }

    /// Releases REC when the unit has run for `ms`.
    pub(crate) fn release_rec_at(&mut self, ms: u64) {
        self.schedule_rec(ms, false);
    }

    /// Presses PLAY for 50 ms.
    pub(crate) fn tap_play(&mut self) -> Result<(), String> {
        self.tap(PLAY)
    }

    /// Presses a key or a button for 50 ms.
    pub(crate) fn tap(&mut self, id: u8) -> Result<(), String> {
        self.schedule_key(id, 1, true);
        self.schedule_key(id, 51, false);
        self.expect_no_reset(100)
    }

    /// Moves a key or a button in `ms` milliseconds.
    pub(crate) fn schedule_key(&mut self, id: u8, ms: u64, down: bool) {
        let cycle = (self.ms() + ms) * self.cycles_per_ms();
        self.soc().periph.schedule(cycle, Action::Key { id, down });
    }

    /// Returns whether the light of a key was on in the next 100 ms.
    pub(crate) fn is_lit(&mut self, id: u8) -> Result<bool, String> {
        self.soc().periph.led_take();
        self.expect_no_reset(100)?;
        Ok(self.soc().periph.led_take()[usize::from(id)] > 0.0)
    }

    /// Expects no light in the next 100 ms.
    pub(crate) fn expect_dark_panel(&mut self) -> Result<(), String> {
        self.soc().periph.led_take();
        self.expect_no_reset(100)?;
        let lights = self.soc().periph.led_take();
        if lights.iter().any(|light| *light > 0.0) {
            return Err(format!("the panel is not dark: {lights:?}"));
        }
        Ok(())
    }

    fn schedule_rec(&mut self, ms: u64, down: bool) {
        let action = Action::Key { id: REC_KEY, down };
        let cycle = ms * self.cycles_per_ms();
        self.soc().periph.schedule(cycle, action);
    }

    /// Stops the timer from which the image takes its times, as soon as no interrupt runs.
    ///
    /// The USB driver waits for this timer without a limit inside the service interrupt. If the
    /// timer stops there, no message arrives any more, and the watchdog resets the chip.
    pub(crate) fn stop_timer4(&mut self) -> Result<(), String> {
        /// More instructions than an interrupt takes.
        const MOST_INSTRUCTIONS: u32 = 1_000_000;
        for _ in 0..MOST_INSTRUCTIONS {
            if self.board.main_stack_pointer().is_some() {
                self.soc().write32(TIMER4_CONTROL, 0);
                return Ok(());
            }
            self.board.next_instruction()?;
        }
        Err("the interrupt does not end".to_owned())
    }

    /// Leaves the causes of exceptions behind, as the bootloader may.
    pub(crate) fn leave_exception_causes(&mut self) {
        self.soc().emu_cause = u32::MAX;
    }

    pub(crate) fn expect_no_exception_causes(&mut self) -> Result<(), String> {
        match self.soc().emu_cause {
            0 => Ok(()),
            causes => Err(format!("the exception causes {causes:#x} are still set")),
        }
    }

    /// Starts the second processor, which then runs beside the image.
    pub(crate) fn start_cpu1(&mut self, program: Program) {
        self.board.start_cpu1(program);
        self.hold_flags = FOUND_RUNNING;
    }

    /// Checks that the second processor has written over the boot record.
    pub(crate) fn expect_overwritten_record(&mut self) -> Result<(), String> {
        match self.bus().record() {
            [Cpu1::WORD, Cpu1::WORD, Cpu1::WORD, Cpu1::WORD, Cpu1::WORD] => Ok(()),
            words => Err(format!(
                "the second processor did not write over the boot record {words:08x?}"
            )),
        }
    }

    /// Expects that the core holds the second processor at its start, so that the hold before
    /// download mode finds nothing to do.
    pub(crate) const fn expect_hold_at_start(&mut self) {
        self.hold_flags = 0;
    }

    pub(crate) fn raise_exception(&mut self) {
        self.soc().illegal(0);
    }

    /// Stops the timer of the service interrupt, which then never comes again.
    pub(crate) fn stop_service_interrupt(&mut self) {
        const TIMER2_CONTROL: u32 = 0x1_0600;
        self.soc().write32(TIMER2_CONTROL, 0);
    }

    /// Returns the words in which a stop of the image leaves its reason.
    pub(crate) fn crash_mark(&mut self) -> [u32; CrashMark::WORDS] {
        const PLACE: u32 = 0x01c7_f190;
        const { assert!(PLACE as usize == CrashMark::ADDRESS) };
        [PLACE, PLACE + 4, PLACE + 8].map(|address| self.soc().read32(address))
    }

    /// Leaves a transfer open on the bridge to the power domain, once the core
    /// does not use it.
    pub(crate) fn open_transfer(&mut self) -> Result<(), String> {
        while Bridge::is_selected(self.soc()) {
            if let Some(event) = self.step()? {
                return Err(format!("unexpected {event:?}"));
            }
        }
        let bus = self.bus();
        bus.bridge.open_transfer(&mut bus.soc, 0);
        Ok(())
    }

    /// Hands the bridge to the image as busy, with a transfer open.
    pub(crate) fn preselect_bridge(&mut self) {
        let bus = self.bus();
        bus.bridge
            .open_transfer(&mut bus.soc, PRESELECTED_BUSY_READS);
    }

    /// Ends the open transfer, and checks that the core has waited for this and
    /// feeds the watchdog at once.
    pub(crate) fn close_transfer(&mut self, open_ms: u64) -> Result<(), String> {
        let before = self.bus().bridge.feeds;
        self.expect_no_reset(open_ms)?;
        let during = self.bus().bridge.feeds;
        let bus = self.bus();
        bus.bridge.close_transfer(&mut bus.soc);
        self.expect_no_reset(2)?;
        let after = self.bus().bridge.feeds;
        if (during, after) == (before, before + 1) {
            Ok(())
        } else {
            Err(format!(
                "the watchdog was fed {} times during an open transfer and {} times right after it",
                during - before,
                after - during
            ))
        }
    }

    fn cycles_per_ms(&self) -> u64 {
        u64::from(self.mhz) * 1000
    }

    pub(crate) fn ms(&self) -> u64 {
        self.board.soc().periph.cycles / self.cycles_per_ms()
    }

    /// Lets every further run fail as soon as the memory of the audio output holds anything
    /// but zeros, also over resets.
    pub(crate) fn require_silence(mut self) -> Self {
        self.silent_at = Some(self.ms());
        self
    }

    fn check_silence(&mut self) -> Result<(), String> {
        let now = self.ms();
        if self.silent_at.is_none_or(|last| last == now) {
            return Ok(());
        }
        self.silent_at = Some(now);
        match self.bus().loudest_word() {
            None | Some(0) => Ok(()),
            Some(word) => Err(format!(
                "the audio output of a silent build got a word of the size {word} after {now} ms"
            )),
        }
    }

    /// Checks that the unit has played a sample of at least this size.
    pub(crate) fn expect_sound(&self, level: u16) -> Result<(), String> {
        let samples = &self.board.soc().periph.audio;
        let loudest = Heard::of(samples).loudest();
        if loudest >= level {
            Ok(())
        } else {
            Err(format!(
                "expected a sample of at least {level} in the song, and the loudest one is {loudest}"
            ))
        }
    }

    /// Checks that the audio output has started, without which its silence says nothing.
    pub(crate) fn expect_audio_output(&mut self) -> Result<(), String> {
        let word = self.bus().loudest_word();
        word.map(|_| ())
            .ok_or_else(|| "the audio output never started".to_owned())
    }

    /// Expects that the audio output plays in the next 100 ms, or that it stands still.
    pub(crate) fn expect_running_audio(&mut self, runs: bool) -> Result<(), String> {
        let before = self.soc().periph.audio.len();
        self.expect_no_reset(100)?;
        let samples = self.soc().periph.audio.len() - before;
        if (samples > 0) == runs {
            Ok(())
        } else {
            Err(format!(
                "the audio output played {samples} samples in 100 ms"
            ))
        }
    }

    fn step(&mut self) -> Result<Option<Event>, String> {
        let stop = self.board.run(INSTRUCTIONS_PER_STEP)?;
        self.check_silence()?;
        Ok(match stop {
            Stop::Budget | Stop::Waited => None,
            Stop::CoreReset {
                state,
                interrupts_enabled,
            } => Some(Event::CoreReset {
                state,
                interrupts_enabled,
            }),
            Stop::ResetDue => {
                let writes = self.bus().clock.writes();
                self.clock_writes.push(writes);
                self.board.reset()?;
                self.hold_flags = 0;
                self.started_at = self.ms();
                let cause = self.soc().p33.reg(P33::RST_SRC, false);
                Some(Event::Reset { cause })
            }
        })
    }

    /// Runs until the time `end` or until something happens, whichever comes
    /// first.
    fn run_until(&mut self, end: u64) -> Result<Option<Event>, String> {
        while self.ms() < end {
            if let Some(event) = self.step()? {
                return Ok(Some(event));
            }
        }
        Ok(None)
    }

    /// Runs for `ms`, also over the resets of the chip.
    pub(crate) fn run_through_resets(&mut self, ms: u64) -> Result<(), String> {
        let end = self.ms() + ms;
        while self.run_until(end)?.is_some() {}
        Ok(())
    }

    /// Runs for `ms` and fails if the unit resets.
    pub(crate) fn expect_no_reset(&mut self, ms: u64) -> Result<(), String> {
        let start = self.ms();
        match self.run_until(start + ms)? {
            None => Ok(()),
            Some(event) => Err(format!(
                "unexpected reset after {} ms, {event:?}",
                self.ms() - start
            )),
        }
    }

    fn expect_reset(&mut self, cause: u8, ms: RangeInclusive<u64>) -> Result<(), String> {
        let start = self.ms();
        let event = self.run_until(start + ms.end())?;
        let after = self.ms() - start;
        match event {
            Some(Event::Reset { cause: found }) if found == cause && ms.contains(&after) => Ok(()),
            Some(event) => Err(format!(
                "expected a reset with cause {cause:#04x} after {ms:?} ms, found {event:?} after {after} ms"
            )),
            None => Err(format!(
                "no reset with cause {cause:#04x} within {} ms",
                ms.end()
            )),
        }
    }

    pub(crate) fn expect_watchdog_reset(&mut self, ms: RangeInclusive<u64>) -> Result<(), String> {
        self.expect_reset(WATCHDOG_RESET, ms)
    }

    /// Runs until the image asks for the first of its two resets, and checks the
    /// state that the ROM would find. The boot record is checked against
    /// `reason`, unless it is `None`.
    pub(crate) fn expect_download_request(
        &mut self,
        ms: RangeInclusive<u64>,
        reason: Option<u32>,
    ) -> Result<(), String> {
        self.expect_request(ms, reason, &[])
    }

    fn expect_request(
        &mut self,
        ms: RangeInclusive<u64>,
        reason: Option<u32>,
        still_on: &[&str],
    ) -> Result<(), String> {
        let start = self.ms();
        let event = self.run_until(start + ms.end())?;
        let after = self.ms() - start;
        let (state, interrupts_enabled) = match event {
            Some(Event::CoreReset {
                state,
                interrupts_enabled,
            }) => (state, interrupts_enabled),
            Some(event) => return Err(format!("expected download mode, found {event:?}")),
            None => return Err(format!("no download mode within {} ms", ms.end())),
        };
        if !ms.contains(&after) {
            return Err(format!(
                "download mode after {after} ms, expected it after {ms:?} ms"
            ));
        }
        if state.text != *DOWNLOAD_MODE {
            return Err(format!(
                "the ROM would read \"{}\" and not the request for download mode",
                state.text.escape_ascii()
            ));
        }
        if state.watchdog_stopped_early {
            return Err(
                "the watchdog was stopped before the request for download mode was in RAM"
                    .to_owned(),
            );
        }
        if state.still_on != still_on {
            return Err(format!(
                "still on at the request for download mode: {:?}, expected {still_on:?}",
                state.still_on
            ));
        }
        if interrupts_enabled {
            return Err("interrupts are not masked at the request for download mode".to_owned());
        }
        let hold_flags = if self.bus().has_just_held_worker() {
            self.hold_flags | FOUND_RUNNING
        } else {
            self.hold_flags
        };
        if let Some(reason) = reason
            && state.record != record_words(0, reason | hold_flags)
        {
            return Err(format!(
                "the boot record is {:08x?} in download mode, expected count 0 and reason {reason} with the flags {:#x}",
                state.record, hold_flags
            ));
        }
        Ok(())
    }

    /// Checks the first request like
    /// [`expect_download_request`](Self::expect_download_request), and then that
    /// the image resets the chip in the other way, because the first request had
    /// no effect.
    pub(crate) fn expect_download_mode(
        &mut self,
        ms: RangeInclusive<u64>,
        reason: Option<u32>,
    ) -> Result<(), String> {
        self.expect_download_request(ms, reason)?;
        self.expect_reset(SOFTWARE_RESET, SECOND_RESET)
    }

    /// Checks the way into download mode like
    /// [`expect_download_mode`](Self::expect_download_mode), but with the second
    /// processor still running at the first request.
    pub(crate) fn expect_download_mode_beside_cpu1(
        &mut self,
        ms: RangeInclusive<u64>,
        reason: Option<u32>,
    ) -> Result<(), String> {
        self.hold_flags = FOUND_RUNNING | HOLD_FAILED;
        self.expect_request(ms, reason, &["the second processor"])?;
        self.expect_reset(SOFTWARE_RESET, SECOND_RESET)
    }

    /// Plugs the cable in, or waits for the host after a reset.
    pub(crate) fn connect(&mut self) -> Result<(), String> {
        if !self.soc().usb.cable {
            self.soc().usb_plug();
        }
        let limit = self.connection_ms;
        for _ in 0..limit {
            if self.soc().usb.product().is_some() {
                return Ok(());
            }
            self.expect_no_reset(1)?;
        }
        Err(format!(
            "the host found no USB device within {limit} ms, {:?}",
            self.soc().usb.events
        ))
    }

    /// Waits until the image answers a status request in its main loop and every path has
    /// reported.
    pub(crate) fn reach_main_loop(&mut self) -> Result<(), String> {
        self.expect_silent_host_side()?;
        self.send_status_request();
        for _ in 0..MAIN_LOOP_START {
            self.expect_no_reset(1)?;
            let messages = self.take_messages();
            if !messages.is_empty() {
                read_only_status(&messages)?;
                return self.expect_no_reset(FIRST_REPORTS);
            }
        }
        Err(format!(
            "the main loop answered no message within {MAIN_LOOP_START} ms"
        ))
    }

    /// Lets the count of TIMER4 wrap `seconds` after the core has cleared it.
    pub(crate) const fn wrap_timer4_after(&mut self, seconds: u32) {
        self.bus().timer4.ahead = (seconds * TIMER4_HZ).wrapping_neg();
    }

    pub(crate) fn timer4_count(&mut self) -> u32 {
        self.bus().read32(TIMER4_COUNT)
    }

    /// Expects that the core still feeds the watchdog after a time in which a path that has
    /// stopped or has never begun would have ended this. No reset can then follow from what
    /// happened before.
    pub(crate) fn expect_feeding(&mut self) -> Result<(), String> {
        let until_begun = (self.started_at + BEGIN_LIMIT).saturating_sub(self.ms());
        self.expect_no_reset(until_begun.max(PROGRESS_LIMIT))?;
        let before = self.bus().bridge.feeds;
        self.expect_no_reset(FEED_INTERVAL)?;
        if self.bus().bridge.feeds == before {
            Err("the core no longer feeds the watchdog".to_owned())
        } else {
            Ok(())
        }
    }

    pub(crate) fn send(&mut self, message: &[u8]) {
        self.soc().usb.midi_send(message);
    }

    pub(crate) fn send_command(&mut self, command: u8) {
        self.send(&[0xf0, 0x7d, 0x56, 0x42, command, 0xf7]);
    }

    pub(crate) fn send_download(&mut self) {
        self.send(&DOWNLOAD);
    }

    pub(crate) fn expect_silent_host_side(&mut self) -> Result<(), String> {
        let messages = self.soc().usb.midi_take();
        if messages.is_empty() {
            Ok(())
        } else {
            Err(format!("unexpected messages {messages:02x?}"))
        }
    }

    /// Sends a keep-alive message and returns the one answer.
    pub(crate) fn exchange(&mut self) -> Result<Answer, String> {
        read_answer(&self.ask(&KEEP_ALIVE, 20)?)
    }

    /// Sends a request, and returns the only message that comes within `ms` milliseconds.
    pub(crate) fn ask(&mut self, request: &[u8], ms: u64) -> Result<Vec<u8>, String> {
        self.expect_silent_host_side()?;
        self.send(request);
        self.expect_no_reset(ms)?;
        let mut messages = self.take_messages();
        match (messages.pop(), messages.as_slice()) {
            (Some(message), []) => Ok(message),
            (last, _) => Err(format!(
                "expected one answer, found {messages:02x?} {last:02x?}"
            )),
        }
    }

    pub(crate) fn expect_answer(&mut self, expected: Answer) -> Result<(), String> {
        let answer = self.exchange()?;
        if answer == expected {
            Ok(())
        } else {
            Err(format!("the answer is {answer:?}, expected {expected:?}"))
        }
    }

    pub(crate) fn send_status_request(&mut self) {
        self.send(&STATUS);
    }

    pub(crate) fn send_keep_alive(&mut self) {
        self.send(&KEEP_ALIVE);
    }

    /// Returns the messages that the image has sent since the last call.
    pub(crate) fn take_messages(&mut self) -> Vec<Vec<u8>> {
        self.soc().usb.midi_take()
    }

    /// Returns the answers that the image has sent since the last call, and fails
    /// on anything else.
    pub(crate) fn take_replies(&mut self) -> Result<Vec<Reply>, String> {
        self.take_messages()
            .iter()
            .map(|message| match message.get(4) {
                Some(0x02) => read_answer(message).map(Reply::KeepAlive),
                _ => read_status(message).map(Reply::Status),
            })
            .collect()
    }

    /// Sends a status request and returns the one answer.
    pub(crate) fn status(&mut self) -> Result<StatusAnswer, String> {
        self.expect_silent_host_side()?;
        self.send_status_request();
        self.expect_no_reset(20)?;
        read_only_status(&self.take_messages())
    }

    /// Sets the count that the ADC reads from the battery.
    pub(crate) fn set_battery(&mut self, count: u16) {
        self.soc().periph.adc_value[BATTERY_CHANNEL] = count;
    }

    /// Checks the number of writes of the clock switch in each start that a reset
    /// has ended, and in the last start.
    pub(crate) fn expect_clock_writes(
        &mut self,
        ended: &[usize],
        last: usize,
    ) -> Result<(), String> {
        let found = self.bus().clock.writes();
        if self.clock_writes == ended && found == last {
            Ok(())
        } else {
            Err(format!(
                "the clock switches made {:?} and {found} writes, expected {ended:?} and {last}",
                self.clock_writes
            ))
        }
    }

    /// Checks the record that the clock switch keeps in RAM over a reset.
    pub(crate) fn expect_clock_record(
        &mut self,
        result: u32,
        ticks: RangeInclusive<u32>,
        found: ClockRegisters,
    ) -> Result<(), String> {
        let mut address = CLOCK_RECORD_ADDRESS;
        let words = [(); 12].map(|()| {
            let word = self.soc().read32(address);
            address += 4;
            word
        });
        let [
            marker,
            version,
            found_result,
            found_ticks,
            registers @ ..,
            check,
        ] = words;
        if [marker, version, check]
            != [
                CLOCK_RECORD_MARKER,
                CLOCK_RECORD_VERSION,
                check_word(&words[..11]),
            ]
        {
            return Err(format!("{words:08x?} is no record of the clock switch"));
        }
        if found_result == result && ticks.contains(&found_ticks) && registers == found.values() {
            Ok(())
        } else {
            Err(format!(
                "the clock switch recorded the result {found_result:#x}, {found_ticks} ticks, and the registers {registers:08x?}, expected {result:#x}, {ticks:?}, and {:08x?}",
                found.values()
            ))
        }
    }

    /// Checks what the core has found of the second processor at the last start, when this
    /// was held and no program had used its counter.
    pub(crate) fn expect_second_core_record(&mut self) -> Result<(), String> {
        let words = [0, 4, 8, 12, 16, 20, 24, 28]
            .map(|offset| self.soc().read32(SECOND_CORE_ADDRESS + offset));
        let [marker, first, second, .., check] = words;
        if [marker, first, second] == [SECOND_CORE_MARKER, SECOND_CORE_HELD, SECOND_CORE_HELD]
            && check == check_word(&words[..7])
        {
            Ok(())
        } else {
            Err(format!(
                "{words:08x?} is no record of a second processor that is held"
            ))
        }
    }

    /// Returns what the image tells about the last step with the second processor.
    pub(crate) fn step_report(&mut self) -> Result<StepReport, String> {
        let mut words = Vec::new();
        let mut head = [0; 2];
        for (request, answer) in [(5, 6), (7, 8)] {
            self.expect_silent_host_side()?;
            self.send_command(request);
            let mut messages = Vec::new();
            for _ in 0..STEP_ANSWER_LIMIT {
                self.expect_no_reset(1)?;
                messages.extend(self.take_messages());
            }
            let [message] = messages.as_slice() else {
                return Err(format!("expected one answer, found {messages:02x?}"));
            };
            let [
                0xf0,
                0x7d,
                0x56,
                0x42,
                kind,
                1,
                state,
                outcome,
                body @ ..,
                0xf7,
            ] = message.as_slice()
            else {
                return Err(format!("{message:02x?} is no answer about a step"));
            };
            if *kind != answer || body.len() != 35 {
                return Err(format!("{message:02x?} is no half {answer} of an answer"));
            }
            head = [*state, *outcome];
            words.extend(body.chunks(5).map(|bytes| {
                let fold = |word: u32, byte: &u8| word << 7 | u32::from(*byte);
                bytes.iter().fold(0, fold)
            }));
        }
        let [state, outcome] = head;
        let values = words[6..].first_chunk();
        Ok(StepReport {
            has_report: state & 1 << 1 != 0,
            has_mailbox: state & 1 << 2 != 0,
            has_failed_hold: state & 1 << 3 != 0,
            step: state >> 4,
            outcome,
            values: *values.ok_or("the answer has another length")?,
        })
    }

    /// Changes a word of the RAM that keeps its contents over a reset.
    pub(crate) fn change_word(&mut self, address: u32) {
        let word = self.soc().read32(address);
        self.soc().write32(address, !word);
    }

    /// Returns the counter that a program on the second processor raises.
    pub(crate) fn second_core_counter(&mut self) -> u32 {
        self.soc().read32(0x01c7_f700)
    }

    /// Stops or resumes the host's reads of its MIDI input.
    pub(crate) fn pause_host_reads(&mut self, paused: bool) {
        self.bus().host_reads.paused = paused;
    }

    /// Pulls the cable, waits, and plugs it in again.
    pub(crate) fn reconnect(&mut self) -> Result<(), String> {
        self.soc().usb.cable = false;
        self.bus().host_reads.disconnect();
        self.expect_no_reset(100)?;
        if self.soc().usb.product().is_some() {
            return Err("the host still sees the USB device".to_owned());
        }
        self.connect()
    }

    pub(crate) fn expect_clock(&mut self, expected: ClockRegisters) -> Result<(), String> {
        let found = ClockRegisters::read(self.soc());
        if found == expected {
            Ok(())
        } else {
            Err(format!(
                "the clock registers are {found:x?}, expected {expected:x?}"
            ))
        }
    }

    /// Expects that the image resets the cores by itself, and lets the watchdog do it, because
    /// the board carries no reset of the cores out.
    pub(crate) fn expect_driver_reset(&mut self, ms: u64) -> Result<(), String> {
        let start = self.ms();
        match self.run_until(start + ms)? {
            Some(Event::CoreReset { state, .. }) if state.text != *DOWNLOAD_MODE => {
                self.expect_watchdog_reset(0..=*AFTER_MASKING.end())
            }
            event => Err(format!("expected a reset by the driver, found {event:?}")),
        }
    }

    pub(crate) const fn board(&mut self) -> &mut Board {
        &mut self.board
    }

    /// Lets an exception come at the first instruction after the image has turned the flash
    /// window off and the chip has begun as many operations.
    pub(crate) fn crash_without_window(&mut self, operations: u32) -> Result<(), String> {
        self.run_until_store(|store| {
            store.is_window_off() && store.port.operations() >= operations
        })?;
        let entry = self.soc().read32(EXCEPTION_VECTOR);
        self.board.cpu().pc = entry;
        Ok(())
    }

    /// Runs until the image has turned the flash window off while the second processor runs,
    /// and sends that one to its exception entry.
    pub(crate) fn crash_cpu1_without_window(&mut self) -> Result<(), String> {
        const MOST_LOOKS: usize = 1_000;
        for _ in 0..MOST_LOOKS {
            self.run_until_store(|store| !store.is_window_off())?;
            self.run_until_store(StoreBoard::is_window_off)?;
            if self.board.crash_cpu1() {
                return Ok(());
            }
        }
        Err("the second processor does not run while the flash window is off".to_owned())
    }

    /// Runs one instruction after the other until the board of the store is in a state.
    pub(crate) fn run_until_store(
        &mut self,
        is_there: impl Fn(&StoreBoard) -> bool,
    ) -> Result<(), String> {
        /// More instructions than an image needs before it looks at the flash chip.
        const MOST_INSTRUCTIONS: u32 = 50_000_000;
        for _ in 0..MOST_INSTRUCTIONS {
            self.board.next_instruction()?;
            if self.board.bus().store.as_deref().is_some_and(&is_there) {
                return self.board.check_reserves();
            }
        }
        Err("the store does not get into the state".to_owned())
    }

    /// Runs until the image calls the routine that writes flash for the place and the number,
    /// and calls it with other numbers first, each of which has to give `expected`.
    ///
    /// # Errors
    ///
    /// Returns a description if the image never calls the routine, if a call with other numbers
    /// gives another result, or if the call with the right ones does not give 0.
    pub(crate) fn call_writer(
        &mut self,
        (place, number): (u32, u32),
        others: impl Fn(u32) -> Vec<(u32, u32)>,
        expected: u32,
    ) -> Result<(), String> {
        const MOST_INSTRUCTIONS: u32 = 50_000_000;
        for _ in 0..MOST_INSTRUCTIONS {
            let was_in_flash = self.board.cpu().pc >= FLASH_WINDOW;
            self.board.next_instruction()?;
            if !was_in_flash || self.board.cpu().pc >= FLASH_WINDOW {
                continue;
            }
            let call = self.board.this_call();
            let [job, ..] = call.registers;
            if !RAM.contains(&job) || !RAM.contains(&(job + 8)) {
                continue;
            }
            let [request, found_place, found_number] =
                [0, 4, 8].map(|offset| self.soc().read32(job + offset));
            if ![ERASE_REQUEST, PROGRAM_REQUEST].contains(&request)
                || (found_place, found_number) != (place, number)
            {
                continue;
            }
            for (place, number) in others(request) {
                self.soc().write32(job + 4, place);
                self.soc().write32(job + 8, number);
                let result = self.board.call(&call)?;
                if result != expected {
                    return Err(format!("the numbers {place} and {number} gave {result}"));
                }
            }
            self.soc().write32(job + 4, place);
            self.soc().write32(job + 8, number);
            return match self.board.call(&call)? {
                0 => Ok(()),
                result => Err(format!("the right numbers gave {result}")),
            };
        }
        Err("no call of the routine that writes".to_owned())
    }

    pub(crate) fn expect_unchanged_flash(&self) -> Result<(), String> {
        if self.board.flash_has_changed() {
            Err("the image wrote to flash".to_owned())
        } else {
            Ok(())
        }
    }
}

/// Reads an answer to a keep-alive message.
pub(crate) fn read_answer(message: &[u8]) -> Result<Answer, String> {
    let [
        0xf0,
        0x7d,
        0x56,
        0x42,
        0x02,
        1,
        cause,
        system_cause,
        count,
        reason,
        failures,
        0xf7,
    ] = *message
    else {
        return Err(format!(
            "expected an answer of version 1, found {message:02x?}"
        ));
    };
    Ok(Answer {
        cause,
        system_cause,
        count,
        reason,
        failures,
    })
}

/// Reads the answer to a status request, which has to be the only message.
pub(crate) fn read_only_status(messages: &[Vec<u8>]) -> Result<StatusAnswer, String> {
    let [message] = messages else {
        return Err(format!("expected one status, found {messages:02x?}"));
    };
    read_status(message)
}

/// Reads an answer to a status request.
fn read_status(message: &[u8]) -> Result<StatusAnswer, String> {
    let &[
        0xf0,
        0x7d,
        0x56,
        0x42,
        0x04,
        2,
        origin,
        clock_high,
        clock_low,
        battery_high,
        battery_low,
        supply,
        seconds_high,
        seconds_middle,
        seconds_low,
        mean_high,
        mean_low,
        slowest_high,
        slowest_low,
        late_high,
        late_low,
        pictures,
        display @ 0..=1,
        blocks_highest,
        blocks_high,
        blocks_middle,
        blocks_low,
        ref values @ ..,
        0xf7,
    ] = message
    else {
        return Err(format!(
            "expected a status of version 2, found {message:02x?}"
        ));
    };
    let (values, rest) = values.as_chunks::<4>();
    let (Ok(values), []) = (<[_; 4]>::try_from(values), rest) else {
        return Err(format!(
            "expected a status with 4 values, found {message:02x?}"
        ));
    };
    let pair = |high: u8, low: u8| u16::from(high) << 7 | u16::from(low);
    let join = |high: u32, low: u8| high << 7 | u32::from(low);
    Ok(StatusAnswer {
        origin,
        clock: pair(clock_high, clock_low),
        battery: [battery_high, battery_low],
        supply: supply & !TEST_BUILD,
        is_test_build: supply & TEST_BUILD != 0,
        seconds: join(join(seconds_high.into(), seconds_middle), seconds_low),
        load: Load {
            mean: pair(mean_high, mean_low),
            slowest: pair(slowest_high, slowest_low),
            late: pair(late_high, late_low),
            pictures,
            has_display: display == 1,
            blocks: join(
                join(join(blocks_highest.into(), blocks_high), blocks_middle),
                blocks_low,
            ),
            values: values.map(|digits| digits.into_iter().fold(0, join)),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::{STATUS, read_only_status, read_status};

    /// A status whose bytes after the blocks are `values`.
    fn status(values: &[u8]) -> Vec<u8> {
        let mut message = vec![0xf0, 0x7d, 0x56, 0x42, 4, 2, 0, 25, 0, 5, 0, 1, 0, 0, 9];
        message.extend([1, 2, 3, 4, 0, 5, 6, 1, 0, 0, 1, 7]);
        message.extend(values);
        message.push(0xf7);
        message
    }

    #[test]
    fn a_status_gives_every_number() {
        let values = [0, 0, 2, 5, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0];
        let answer = read_only_status(&[status(&values)]).unwrap();
        let load = answer.load;
        assert_eq!((load.mean, load.slowest, load.blocks), (130, 388, 135));
        assert_eq!(load.values, [261, 1, 1 << 21, 128]);
    }

    #[test]
    fn a_status_with_a_missing_byte_or_beside_another_message_is_refused() {
        for length in [0, 12, 15, 17, 20] {
            assert!(read_status(&status(&vec![0; length])).is_err(), "{length}");
        }
        assert!(read_only_status(&[status(&[0; 16]), STATUS.to_vec()]).is_err());
        assert!(read_only_status(&[]).is_err());
    }
}
