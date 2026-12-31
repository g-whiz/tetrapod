//! The scenarios in which the recovery core must bring the unit back, and the
//! ones in which it must leave the firmware alone. They run together with those
//! of the clock and the status message.

use core::{
    cell::Cell,
    error::Error,
    fmt,
    ops::RangeInclusive,
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{
    sync::{Mutex, PoisonError},
    thread,
};

use fm1_soc::p33::P33;

use crate::{
    block::{
        CLOCK_TICKS, Parameters, RELEASE_PARAMETERS, TEST_PARAMETERS, clock_ticks, clock_ticks_at,
        names_feature, parameter_words, with_clock_ticks, with_parameters,
    },
    both_cores,
    bus::{EXPIRY_KEEPS_RUNNING, RetainedRam, SYSTEM_POWER_ON, SYSTEM_RESET, WATCHDOG_MODE, Words},
    clock_and_status,
    cpu1::Program,
    flash_look, flash_sector,
    instrument::LOUD,
    prototype::{FIRST_KEY, SCENE_KEY},
    second_core,
    unit::{Answer, CONNECTION_MS, MHZ, Unit, WATCHDOG_RESET, record_words},
};

pub(crate) const POWER_ON: u8 = 0;

pub(crate) const NO_REASON: u32 = 0;
pub(crate) const MESSAGE: u32 = 1;
pub(crate) const FAILED_STARTS: u32 = 2;
pub(crate) const KEEP_ALIVE: u32 = 3;
pub(crate) const REC: u32 = 4;
const LOST_RECORD: u32 = 5;
const NO_WATCHDOG: u32 = 6;
/// The time by which the image has tried to start the second processor and has held it.
const AFTER_THE_OWN_START: u64 = 100;

const NO_FAILURE: u8 = 0;
const RECORD_NOT_WRITTEN: u8 = 1;

const STOP_MAIN_LOOP: u8 = 0x10;
const HOLD_MAIN_LOOP: u8 = 0x11;
const STOP_AUDIO_REPORTS: u8 = 0x12;
pub(crate) const MASK_AND_STOP: u8 = 0x13;
pub(crate) const PANIC: u8 = 0x14;
const FAIL_STARTS: u8 = 0x15;
const START_WITHOUT_USB: u8 = 0x16;
const PLAY_DEMO: u8 = 0x17;

const OCTAVE_UP: u8 = 1;
/// The third black key, which opens a screen whose white keys are lit while they are held.
const KEYS_SCREEN: u8 = FIRST_KEY + 5;
const HELD_KEY: u8 = FIRST_KEY;
const OTHER_KEY: u8 = FIRST_KEY + 2;

/// A clock at which a block of the demo song takes longer than it lasts.
const OVERLOAD_MHZ: u32 = 36;

/// Limits that no scenario waits for.
pub(crate) const PATIENT: Parameters = Parameters {
    keep_alive_s: 0,
    clear_after_s: 1000,
    clear_needs_exchange: true,
};
/// Clears the counter after one second and an exchange.
pub(crate) const QUICK_TO_CLEAR: Parameters = Parameters {
    clear_after_s: 1,
    ..PATIENT
};
/// Waits for only one second for a keep-alive message.
pub(crate) const QUICK_KEEP_ALIVE: Parameters = Parameters {
    keep_alive_s: 1,
    ..PATIENT
};

/// The watchdog expires 8 s after the last feed, which is at most 250 ms before
/// interrupts are masked.
pub(crate) const AFTER_MASKING: RangeInclusive<u64> = 7_700..=8_100;
/// Feeding goes on for at most 2 s after a path stops.
const AFTER_STOPPING: RangeInclusive<u64> = 9_700..=10_100;
/// A path that never begins counts as stopped after 5 s.
const AFTER_STARTING_WITHOUT_A_PATH: RangeInclusive<u64> = 12_700..=13_100;
/// Each of the two resets has 100 ms before the core starts the watchdog again,
/// which then expires after 8 s.
const AFTER_BOTH_RESETS: RangeInclusive<u64> = 8_190..=8_250;
/// The core disconnects from USB for 30 ms before it asks for the reset.
pub(crate) const AT_ONCE: RangeInclusive<u64> = 30..=60;

/// One of the two builds that the scenarios boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Build {
    /// The release build.
    Release,
    /// The test build.
    Test,
}

/// One of the two parts of the scenarios, which take about the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Part {
    /// The first part.
    First,
    /// The second part.
    Second,
}

/// The builds that a scenario boots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Boots {
    release: bool,
    test: bool,
}

impl Boots {
    const RELEASE: Self = Self {
        release: true,
        test: false,
    };
    const TEST: Self = Self {
        release: false,
        test: true,
    };
    const BOTH: Self = Self {
        release: true,
        test: true,
    };

    /// Returns what the scenario `name` boots. [`run`] fails a scenario that boots anything
    /// else, so one that is missing in both lists cannot go unnoticed.
    fn of(name: &str) -> Self {
        if BOOT_THE_RELEASE_BUILD.contains(&name) {
            Self::RELEASE
        } else if BOOT_BOTH_BUILDS.contains(&name) {
            Self::BOTH
        } else {
            Self::TEST
        }
    }

    fn expect_those_of(self, name: &str) -> Result<(), String> {
        let expected = Self::of(name);
        if self == expected {
            Ok(())
        } else {
            Err(format!(
                "the scenario boots {self:?}, and the runner takes it for one of {expected:?}"
            ))
        }
    }

    const fn include(self, build: Build) -> bool {
        match build {
            Build::Release => self.release,
            Build::Test => self.test,
        }
    }
}

/// The scenarios that boot only the release build.
const BOOT_THE_RELEASE_BUILD: &[&str] = &[
    "display that never answers a release build",
    "audio output of a release build after a processor exception",
    "release build without a host",
    "release build with a host that sends no keep-alive message",
    "download message in a release build",
    "unchanged image at 320 MHz",
    "unchanged image at 360 MHz",
    "clock 3.9% slower than expected",
    "clock 3.9% faster than expected",
    "clock 4.1% slower than expected",
    "clock 4.1% faster than expected",
    "clock found at 320 MHz and slower than expected",
    "status after more than two minutes",
    "second processor that never starts for the sound of a release build",
    "second processor that stops during the sound of a release build",
];
/// The scenarios that boot one build after the other.
const BOOT_BOTH_BUILDS: &[&str] = &["kind of the build in the status"];

/// The slowest scenarios with the part of each one. They start first, so that none of them runs
/// alone at the end. The names of the others decide their part.
const SLOWEST: &[(&str, Part)] = &[
    ("endless work without a download message", Part::Second),
    ("status after more than two minutes", Part::Second),
    (
        "download message beside endless work of the second processor",
        Part::First,
    ),
    (
        "second processor that runs on although its hold reads back",
        Part::First,
    ),
    ("steps 1 to 4 with the second processor", Part::First),
    ("second processor that runs on through step 4", Part::First),
    (
        "second processor that the bootloader holds after step 4",
        Part::First,
    ),
    (
        "second processor that runs on through a watchdog reset",
        Part::Second,
    ),
    ("three starts without a USB device", Part::Second),
    (
        "second processor that the restored windows stop",
        Part::Second,
    ),
    ("release build without a host", Part::First),
    (
        "clock found at 320 MHz and slower than expected",
        Part::First,
    ),
    ("display that never answers a release build", Part::First),
    ("display that stops during its start-up", Part::Second),
    ("display that stops during the song", Part::First),
    ("display that never answers", Part::Second),
    ("fault of the second processor alone", Part::First),
    (
        "panic of the first processor beside endless work",
        Part::Second,
    ),
    ("writes to the boot record have no effect", Part::First),
    ("songs on both processors", Part::Second),
];

pub(crate) struct Images<'a> {
    release: &'a [u8],
    test: &'a [u8],
    /// Whether the second processor starts when an image starts it.
    starts_second_core: bool,
    connection_ms: u64,
    boots: &'a Cell<Boots>,
}

impl<'a> Images<'a> {
    pub(crate) const fn new(release: &'a [u8], test: &'a [u8], boots: &'a Cell<Boots>) -> Self {
        Self {
            release,
            test,
            starts_second_core: true,
            connection_ms: CONNECTION_MS,
            boots,
        }
    }

    /// Boots the release build as it is.
    pub(crate) fn unchanged_release(&self, mhz: u32) -> Unit {
        Unit::at(self.release_image(), mhz).with_connection_limit(self.connection_ms)
    }

    /// Boots the release build with other ticks for the check of its clock.
    pub(crate) fn release_expecting(&self, ticks: u32) -> Unit {
        Unit::at(&with_clock_ticks(self.release_image(), ticks), MHZ)
            .with_connection_limit(self.connection_ms)
    }

    fn release_image(&self) -> &'a [u8] {
        self.boots.set(Boots {
            release: true,
            ..self.boots.get()
        });
        self.release
    }

    fn test_image(&self) -> &'a [u8] {
        self.boots.set(Boots {
            test: true,
            ..self.boots.get()
        });
        self.test
    }

    /// Returns the images on a chip whose second processor never obeys them, so that a scenario
    /// can run its own program there.
    const fn with_free_second_core(&self) -> Self {
        Self {
            starts_second_core: false,
            ..*self
        }
    }

    pub(crate) fn release(&self, parameters: Parameters) -> Unit {
        Unit::new(&with_parameters(self.release_image(), parameters))
            .with_connection_limit(self.connection_ms)
    }

    /// Returns a release build that can play its demo song, also if it saves projects.
    pub(crate) fn release_with_song(&self, parameters: Parameters) -> Unit {
        let mut unit = self.release(parameters);
        if let Some(store) = &mut unit.bus().store {
            store.keep_song();
        }
        unit
    }

    pub(crate) fn test(&self, parameters: Parameters) -> Unit {
        let mut unit = Unit::new(&with_parameters(self.test_image(), parameters))
            .with_connection_limit(self.connection_ms)
            .require_silence();
        unit.bus().cpu1_rules.never_starts = !self.starts_second_core;
        unit
    }

    /// Returns a connected unit whose clock is too slow for the demo song, which plays.
    pub(crate) fn overloaded(&self) -> Result<Unit, String> {
        let image = with_clock_ticks(
            &with_parameters(self.test_image(), PATIENT),
            clock_ticks_at(OVERLOAD_MHZ),
        );
        let mut unit = Unit::at(&image, OVERLOAD_MHZ)
            .with_connection_limit(self.connection_ms)
            .require_silence();
        unit.connect()?;
        unit.expect_no_reset(4_000)?;
        unit.send_command(PLAY_DEMO);
        unit.expect_no_reset(12_000)?;
        Ok(unit)
    }

    /// Returns a unit for a start that must fail before the main loop.
    pub(crate) fn failing(&self) -> Unit {
        Unit::slow(&with_parameters(self.test_image(), PATIENT))
            .with_connection_limit(self.connection_ms)
            .require_silence()
    }

    pub(crate) fn connected(&self, parameters: Parameters) -> Result<Unit, String> {
        let mut unit = self.test(parameters);
        unit.connect()?;
        Ok(unit)
    }

    /// Returns a unit that has run for a while, so that every path has reported.
    pub(crate) fn running(&self) -> Result<Unit, String> {
        let mut unit = self.connected(PATIENT)?;
        unit.reach_main_loop()?;
        Ok(unit)
    }
}

/// A transfer to the display in the middle of its start-up. The driver of the board support
/// crate sends 8 bytes before it.
const START_UP_TRANSFER: u32 = 40;

/// The writes to the power domain in one attempt to start the watchdog.
const WRITES_PER_ATTEMPT: u32 = 4;
/// The writes to the power domain that a scenario loses.
const MODE_WRITE: (u16, u8) = (WATCHDOG_MODE, !EXPIRY_KEEPS_RUNNING);
const PERIOD_WRITE: (u16, u8) = (P33::WDT_CON, 0x4d);
const ENABLE_WRITE: (u16, u8) = (P33::WDT_CON, 0x10);
const STOP_WRITE: (u16, u8) = (P33::WDT_CON, 0);

pub(crate) type Scenario = (&'static str, fn(&Images<'_>) -> Result<Unit, String>);

const SCENARIOS: &[Scenario] = &[
    ("cold start with zeroed RAM", |images| {
        starts_normally(images.test(PATIENT))
    }),
    ("cold start with random retained RAM", |images| {
        let mut unit = images.test(PATIENT);
        unit.fill_retained_ram(0x2545_f491);
        starts_normally(unit)
    }),
    ("record of another project", |images| {
        let [_, version, _, reason, check] = record_words(3, MESSAGE);
        let foreign = [u32::from_le_bytes(*b"MBLD"), version, 3, reason, check];
        starts_normally(with_record(images, foreign))
    }),
    ("record with a wrong check word", |images| {
        let [marker, version, count, reason, check] = record_words(3, MESSAGE);
        starts_normally(with_record(
            images,
            [marker, version, count, reason, check ^ 1],
        ))
    }),
    ("record with a count above the limit", |images| {
        starts_normally(with_record(images, record_words(4, MESSAGE)))
    }),
    ("stopped main loop", |images| {
        fails_after(images, STOP_MAIN_LOOP, AFTER_STOPPING)
    }),
    ("stopped audio reports", |images| {
        fails_after(images, STOP_AUDIO_REPORTS, AFTER_STOPPING)
    }),
    (
        "stopped audio reports while blocks come too late",
        |images| {
            let mut unit = images.overloaded()?;
            unit.send_command(STOP_AUDIO_REPORTS);
            fails(unit, AFTER_STOPPING)
        },
    ),
    ("stopped main loop while blocks come too late", |images| {
        let mut unit = images.overloaded()?;
        unit.send_command(STOP_MAIN_LOOP);
        fails(unit, AFTER_STOPPING)
    }),
    ("download message while blocks come too late", |images| {
        let mut unit = images.overloaded()?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    ("masked interrupts", |images| {
        fails_after(images, MASK_AND_STOP, AFTER_MASKING)
    }),
    ("panic", |images| fails_after(images, PANIC, AFTER_MASKING)),
    ("silence when the demo song ends in a panic", |images| {
        stays_silent(images, PANIC, AFTER_MASKING)
    }),
    (
        "silence when the demo song ends with masked interrupts",
        |images| stays_silent(images, MASK_AND_STOP, AFTER_MASKING),
    ),
    (
        "silence when the demo song ends with a stopped main loop",
        |images| stays_silent(images, STOP_MAIN_LOOP, AFTER_STOPPING),
    ),
    ("display that never answers", |images| {
        ends_in_download_mode(plays_without_display(images.test(PATIENT), Some(0))?)
    }),
    ("display that never answers a release build", |images| {
        let unit = plays_without_display(images.release_with_song(PATIENT), Some(0))?;
        unit.expect_sound(LOUD)?;
        ends_in_download_mode(unit)
    }),
    ("display that stops during its start-up", |images| {
        let unit = images.test(PATIENT);
        ends_in_download_mode(plays_without_display(unit, Some(START_UP_TRANSFER))?)
    }),
    ("display that stops during the song", |images| {
        ends_in_download_mode(plays_without_display(images.test(PATIENT), None)?)
    }),
    (
        "key released while the queue of the panel is full",
        releases_key,
    ),
    ("processor exception", |images| {
        let mut unit = images.running()?;
        unit.raise_exception();
        fails(unit, AFTER_MASKING)
    }),
    ("audio output after a panic", |images| {
        stops_audio(images.running()?, |unit| unit.send_command(PANIC))
    }),
    ("audio output after masked interrupts", |images| {
        stops_audio(images.running()?, |unit| unit.send_command(MASK_AND_STOP))
    }),
    ("audio output after a processor exception", |images| {
        stops_audio(images.running()?, Unit::raise_exception)
    }),
    (
        "audio output of a release build after a processor exception",
        |images| {
            let mut unit = images.release_with_song(PATIENT);
            unit.connect()?;
            unit.reach_main_loop()?;
            unit.tap(SCENE_KEY)?;
            unit.expect_no_reset(3_000)?;
            unit.expect_sound(LOUD)?;
            stops_audio(unit, Unit::raise_exception)
        },
    ),
    ("exception causes left by the bootloader", |images| {
        let mut unit = images.test(PATIENT);
        unit.leave_exception_causes();
        unit = starts_normally(unit)?;
        unit.expect_no_exception_causes()?;
        Ok(unit)
    }),
    ("main loop held for 4 s", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.send_command(HOLD_MAIN_LOOP);
        unit.expect_no_reset(14_000)?;
        unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
        Ok(unit)
    }),
    ("panic right after the main loop was held", |images| {
        let mut unit = images.running()?;
        unit.send_command(HOLD_MAIN_LOOP);
        unit.send_command(PANIC);
        fails(unit, AFTER_STOPPING)
    }),
    ("three failed starts", |images| {
        three_failed_starts(images, FAIL_STARTS, AFTER_MASKING)
    }),
    ("three starts without a USB device", |images| {
        three_failed_starts(images, START_WITHOUT_USB, AFTER_STARTING_WITHOUT_A_PATH)
    }),
    ("record lost over a watchdog reset", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.reach_main_loop()?;
        unit.send_command(MASK_AND_STOP);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        unit.fill_retained_ram(0x6c07_8965);
        enters_download_mode(unit, LOST_RECORD)
    }),
    ("writes to the boot record have no effect", |images| {
        let mut unit = images.test(PATIENT);
        unit.bus().retained_ram = RetainedRam::LosesRecord;
        unit.connect()?;
        unit.expect_answer(Answer {
            failures: RECORD_NOT_WRITTEN,
            ..answer(POWER_ON, 1, NO_REASON)
        })?;
        unit.reach_main_loop()?;
        unit.send_command(MASK_AND_STOP);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        unit.expect_download_mode(AT_ONCE, None)?;
        Ok(unit)
    }),
    ("write limit over the boot record", |images| {
        let mut unit = images.test(PATIENT);
        unit.bus().retained_ram = RetainedRam::ObeysWriteLimit;
        unit.bus().set_write_limit();
        unit.connect()?;
        unit.expect_record(1, NO_REASON)?;
        unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
        unit.bus().set_write_limit();
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    ("transfer open at the start", |images| {
        let mut unit = images.test(PATIENT);
        unit.preselect_bridge();
        unit.connect()?;
        unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
        unit.reach_main_loop()?;
        unit.send_command(MASK_AND_STOP);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        unit.preselect_bridge();
        unit.connect()?;
        unit.expect_answer(answer(WATCHDOG_RESET, 2, NO_REASON))?;
        Ok(unit)
    }),
    ("watchdog that starts at the third attempt", |images| {
        let mut unit = images.test(PATIENT);
        unit.bus().bridge.lost_writes = 2 * WRITES_PER_ATTEMPT;
        unit.connect()?;
        unit.reach_main_loop()?;
        unit.send_command(MASK_AND_STOP);
        fails(unit, AFTER_MASKING)
    }),
    ("watchdog whose first mode write is lost", |images| {
        starts_after_losing(images, MODE_WRITE)
    }),
    ("watchdog whose first period write is lost", |images| {
        starts_after_losing(images, PERIOD_WRITE)
    }),
    ("watchdog whose first enabling write is lost", |images| {
        starts_after_losing(images, ENABLE_WRITE)
    }),
    (
        "download message when the first stop of the watchdog is lost",
        |images| {
            let mut unit = images.connected(PATIENT)?;
            unit.bus().bridge.lost_write = Some(STOP_WRITE);
            unit.send_download();
            enters_download_mode(unit, MESSAGE)
        },
    ),
    ("bridge that stays busy", |images| {
        let mut unit = images.test(PATIENT);
        unit.bus().bridge.stuck = true;
        unit.expect_download_request(AT_ONCE, Some(NO_WATCHDOG))?;
        Ok(unit)
    }),
    ("bridge that loses every write", |images| {
        let mut unit = images.test(PATIENT);
        unit.bus().bridge.lost_writes = u32::MAX;
        unit.expect_download_request(AT_ONCE, Some(NO_WATCHDOG))?;
        Ok(unit)
    }),
    (
        "failing starts refused before the counter is cleared",
        |images| {
            let mut unit = images.connected(PATIENT)?;
            unit.send_command(FAIL_STARTS);
            unit.expect_no_reset(9_000)?;
            Ok(unit)
        },
    ),
    ("counter cleared after an exchange", |images| {
        let mut unit = images.connected(QUICK_TO_CLEAR)?;
        unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
        unit.expect_no_reset(500)?;
        unit.expect_record(1, NO_REASON)?;
        unit.expect_no_reset(600)?;
        unit.expect_record(0, NO_REASON)?;
        unit.expect_answer(answer(POWER_ON, 0, NO_REASON))?;
        Ok(unit)
    }),
    ("counter kept without an exchange", |images| {
        let mut unit = images.connected(QUICK_TO_CLEAR)?;
        unit.expect_no_reset(3_000)?;
        unit.expect_record(1, NO_REASON)?;
        Ok(unit)
    }),
    ("release build without a host", |images| {
        let mut unit = images.release(RELEASE_PARAMETERS);
        unit.expect_no_reset(29_000)?;
        unit.expect_record(1, NO_REASON)?;
        unit.expect_no_reset(6_000)?;
        unit.expect_record(0, NO_REASON)?;
        Ok(unit)
    }),
    (
        "release build with a host that sends no keep-alive message",
        |images| {
            let mut unit = images.release(Parameters {
                clear_after_s: 1,
                ..RELEASE_PARAMETERS
            });
            unit.connect()?;
            unit.expect_no_reset(12_000)?;
            unit.expect_record(0, NO_REASON)?;
            unit.expect_silent_host_side()?;
            Ok(unit)
        },
    ),
    ("download message", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    ("download message in a release build", |images| {
        let mut unit = images.release(PATIENT);
        unit.connect()?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    (
        "download message split with realtime bytes between",
        |images| {
            let mut unit = images.connected(PATIENT)?;
            for _ in 0..14 {
                unit.send(&[0xf8]);
            }
            unit.send(&[
                0xf0, 0xf8, 0x22, 0xfe, 0x24, 0xf8, 0x35, 0xff, 0x7d, 0xfa, 0xf8, 0xf7,
            ]);
            enters_download_mode(unit, MESSAGE)
        },
    ),
    ("download message with the main loop stopped", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.send_command(STOP_MAIN_LOOP);
        unit.reach_main_loop()?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    ("download message during an open transfer", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.open_transfer()?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    ("download message with TIMER4 stopped", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.stop_timer4()?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    (
        "download message while the second processor runs",
        |images| {
            let images = &images.with_free_second_core();
            beside_each_program(|program| {
                let mut unit = with_running_cpu1(images.connected(PATIENT)?, program)?;
                unit.send_download();
                enters_download_mode(unit, MESSAGE)
            })
        },
    ),
    (
        "no keep-alive message while the second processor runs",
        |images| {
            let images = &images.with_free_second_core();
            beside_each_program(|program| {
                let mut unit = images.test(QUICK_KEEP_ALIVE);
                unit.expect_no_reset(AFTER_THE_OWN_START)?;
                let mut unit = with_running_cpu1(unit, program)?;
                unit.expect_download_mode(800..=1_000, Some(KEEP_ALIVE))?;
                starts_again(unit, KEEP_ALIVE)
            })
        },
    ),
    ("REC held while the second processor runs", |images| {
        let images = &images.with_free_second_core();
        beside_each_program(|program| {
            let mut unit = images.test(PATIENT);
            unit.start_cpu1(program);
            unit.expect_hold_at_start();
            unit.press_rec_at(0);
            unit.release_rec_at(1_200);
            unit.expect_download_mode(1_000..=1_100, Some(REC))?;
            unit.expect_no_reset(200)?;
            starts_again(unit, REC)
        })
    }),
    (
        "record lost over a watchdog reset while the second processor runs",
        |images| {
            let images = &images.with_free_second_core();
            beside_each_program(|program| {
                let mut unit = images.connected(PATIENT)?;
                unit.reach_main_loop()?;
                unit.send_command(MASK_AND_STOP);
                unit.expect_watchdog_reset(AFTER_MASKING)?;
                unit.fill_retained_ram(0x6c07_8965);
                unit.start_cpu1(program);
                unit.expect_hold_at_start();
                enters_download_mode(unit, LOST_RECORD)
            })
        },
    ),
    (
        "bridge that stays busy while the second processor runs",
        |images| {
            let images = &images.with_free_second_core();
            beside_each_program(|program| {
                let mut unit = images.test(PATIENT);
                unit.bus().bridge.stuck = true;
                unit.start_cpu1(program);
                unit.expect_download_request(AT_ONCE, Some(NO_WATCHDOG))?;
                Ok(unit)
            })
        },
    ),
    (
        "too many failed starts while the second processor runs",
        |images| {
            let images = &images.with_free_second_core();
            let mut unit = with_record(images, record_words(3, NO_REASON));
            unit.start_cpu1(Program::KeepsLock);
            unit.expect_hold_at_start();
            enters_download_mode(unit, FAILED_STARTS)
        },
    ),
    (
        "second processor that is held at the third attempt",
        |images| {
            let images = &images.with_free_second_core();
            let unit = images.connected(PATIENT)?;
            let mut unit = with_running_cpu1(unit, Program::OverwritesRecord)?;
            unit.bus().lost_holds = 2;
            unit.send_download();
            enters_download_mode(unit, MESSAGE)
        },
    ),
    ("second processor that cannot be held", |images| {
        let images = &images.with_free_second_core();
        let unit = images.connected(PATIENT)?;
        let mut unit = with_running_cpu1(unit, Program::KeepsLock)?;
        unit.bus().lost_holds = u32::MAX;
        unit.send_download();
        unit.expect_download_mode_beside_cpu1(AT_ONCE, Some(MESSAGE))?;
        starts_again(unit, MESSAGE)
    }),
    (
        "second processor that runs on through a watchdog reset",
        |images| {
            let images = &images.with_free_second_core();
            beside_each_program(|program| {
                let mut unit = with_running_cpu1(images.running()?, program)?;
                unit.bus().cpu1_rules.runs_through_resets = true;
                unit.send_command(MASK_AND_STOP);
                if program == Program::OverwritesRecord {
                    unit.expect_watchdog_reset(AFTER_MASKING)?;
                    enters_download_mode(unit, LOST_RECORD)
                } else {
                    let mut unit = fails(unit, AFTER_MASKING)?;
                    unit.send_download();
                    enters_download_mode(unit, MESSAGE)
                }
            })
        },
    ),
    ("fault of the second processor alone", |images| {
        let images = &images.with_free_second_core();
        let mut unit = with_running_cpu1(images.running()?, Program::Faults)?;
        unit.expect_no_reset(*AFTER_STOPPING.end())?;
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    (
        "fault of the second processor that reaches the first one",
        |images| {
            let images = &images.with_free_second_core();
            let mut unit = images.running()?;
            unit.bus().cpu1_rules.faults_reach_cpu0 = true;
            unit.start_cpu1(Program::Faults);
            fails(unit, AFTER_MASKING)
        },
    ),
    ("download message when neither reset works", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.bus().bridge.ignores_reset = true;
        unit.send_download();
        unit.expect_download_request(AT_ONCE, Some(MESSAGE))?;
        unit.expect_watchdog_reset(AFTER_BOTH_RESETS)?;
        Ok(unit)
    }),
    ("feed delayed by an open transfer", |images| {
        let mut unit = images.running()?;
        unit.open_transfer()?;
        unit.close_transfer(400)?;
        unit.expect_no_reset(9_000)?;
        Ok(unit)
    }),
    (
        "messages that only look like the download message",
        |images| {
            let mut unit = images.connected(PATIENT)?;
            for message in LOOKALIKES {
                unit.send(message);
                unit.expect_no_reset(20)?;
            }
            unit.expect_no_reset(1_000)?;
            unit.expect_silent_host_side()?;
            unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
            Ok(unit)
        },
    ),
    ("no keep-alive message", |images| {
        let mut unit = images.test(QUICK_KEEP_ALIVE);
        unit.expect_download_mode(1_000..=1_100, Some(KEEP_ALIVE))?;
        starts_again(unit, KEEP_ALIVE)
    }),
    ("keep-alive messages in time", |images| {
        let mut unit = images.connected(QUICK_KEEP_ALIVE)?;
        for _ in 0..6 {
            unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
            unit.expect_no_reset(800)?;
        }
        unit.expect_silent_host_side()?;
        unit.expect_download_mode(100..=300, Some(KEEP_ALIVE))?;
        Ok(unit)
    }),
    ("REC held", |images| {
        let mut unit = images.test(PATIENT);
        unit.press_rec_at(0);
        unit.release_rec_at(1_200);
        unit.expect_download_mode(1_000..=1_100, Some(REC))?;
        unit.expect_no_reset(200)?;
        starts_again(unit, REC)
    }),
    ("REC tapped", |images| {
        let mut unit = images.test(PATIENT);
        unit.press_rec_at(0);
        unit.release_rec_at(600);
        starts_normally(unit)
    }),
];

const LOOKALIKES: &[&[u8]] = &[
    &[0xf0, 0x22, 0x24, 0x35, 0x7f, 0xf7],
    &[0xf0, 0x21, 0x24, 0x35, 0x7d, 0xf7],
    &[0xf0, 0x22, 0x25, 0x35, 0x7d, 0xf7],
    &[0xf0, 0x22, 0x24, 0x34, 0x7d, 0xf7],
    &[0xf0, 0x22, 0x24, 0x35, 0x7c, 0xf7],
    &[0xf0, 0x22, 0x24, 0x35, 0xf7],
    &[0xf0, 0x24, 0x35, 0x7d, 0xf7],
    &[0xf0, 0x22, 0x24, 0x35, 0x7d, 0x00, 0xf7],
    &[0xf0, 0x00, 0x22, 0x24, 0x35, 0x7d, 0xf7],
];

pub(crate) fn answer(cause: u8, count: u8, reason: u32) -> Answer {
    Answer {
        cause,
        system_cause: if cause == POWER_ON {
            SYSTEM_POWER_ON
        } else {
            SYSTEM_RESET
        },
        count,
        reason: reason.to_le_bytes()[0],
        failures: NO_FAILURE,
    }
}

fn with_record(images: &Images<'_>, words: Words) -> Unit {
    let mut unit = images.test(PATIENT);
    unit.bus().set_record(words);
    unit
}

/// Repeats a scenario for each program that keeps the second processor running.
fn beside_each_program(scenario: impl Fn(Program) -> Result<Unit, String>) -> Result<Unit, String> {
    let [idles, overwrites, keeps] = Program::RUNNING.map(|program| {
        let unit = scenario(program).map_err(|error| format!("{program:?}: {error}"))?;
        unit.expect_unchanged_flash()?;
        Ok(unit)
    });
    idles.and(overwrites).and(keeps)
}

/// Starts the second processor beside a running image.
fn with_running_cpu1(mut unit: Unit, program: Program) -> Result<Unit, String> {
    unit.expect_no_reset(20)?;
    unit.start_cpu1(program);
    unit.expect_no_reset(20)?;
    if program == Program::OverwritesRecord {
        unit.expect_overwritten_record()?;
    }
    Ok(unit)
}

pub(crate) fn starts_normally(mut unit: Unit) -> Result<Unit, String> {
    unit.expect_no_reset(2_000)?;
    unit.expect_record(1, NO_REASON)?;
    unit.connect()?;
    unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
    Ok(unit)
}

/// Expects a normal start after download mode, whatever cause of the reset the
/// power domain names.
pub(crate) fn starts_again(mut unit: Unit, reason: u32) -> Result<Unit, String> {
    unit.connect()?;
    let found = unit.exchange()?;
    let expected = Answer {
        cause: found.cause,
        system_cause: SYSTEM_RESET,
        ..answer(POWER_ON, 1, reason)
    };
    if found == expected {
        Ok(unit)
    } else {
        Err(format!("the answer is {found:?}, expected {expected:?}"))
    }
}

/// Loses one write of the first attempt to start the watchdog, and expects the
/// next attempt to make up for it.
fn starts_after_losing(images: &Images<'_>, write: (u16, u8)) -> Result<Unit, String> {
    let mut unit = images.test(PATIENT);
    unit.bus().bridge.lost_write = Some(write);
    unit.connect()?;
    unit.reach_main_loop()?;
    unit.send_command(MASK_AND_STOP);
    fails(unit, AFTER_MASKING)
}

pub(crate) fn enters_download_mode(mut unit: Unit, reason: u32) -> Result<Unit, String> {
    unit.expect_download_mode(AT_ONCE, Some(reason))?;
    starts_again(unit, reason)
}

/// Sends the command to a running build and expects a watchdog reset.
fn fails_after(
    images: &Images<'_>,
    command: u8,
    after: RangeInclusive<u64>,
) -> Result<Unit, String> {
    let mut unit = images.running()?;
    unit.send_command(command);
    fails(unit, after)
}

fn fails(mut unit: Unit, after: RangeInclusive<u64>) -> Result<Unit, String> {
    unit.expect_watchdog_reset(after)?;
    unit.connect()?;
    unit.expect_answer(answer(WATCHDOG_RESET, 2, NO_REASON))?;
    Ok(unit)
}

/// Stops a unit whose audio output runs, and expects that the output stops with it and stays off
/// until the watchdog resets the unit.
fn stops_audio(mut unit: Unit, stop: impl FnOnce(&mut Unit)) -> Result<Unit, String> {
    unit.expect_running_audio(true)?;
    stop(&mut unit);
    unit.expect_no_reset(20)?;
    unit.expect_running_audio(false)?;
    unit.expect_no_reset(7_000)?;
    unit.expect_running_audio(false)?;
    unit.expect_watchdog_reset(1..=1_000)?;
    Ok(unit)
}

/// Ends the demo song with a command, and expects an audio output without a sound before,
/// during, and after the reset.
fn stays_silent(
    images: &Images<'_>,
    command: u8,
    after: RangeInclusive<u64>,
) -> Result<Unit, String> {
    let mut unit = images.running()?;
    let idle = unit.status()?.load.mean;
    unit.send_command(PLAY_DEMO);
    unit.expect_no_reset(3_000)?;
    let playing = unit.status()?.load.mean;
    if playing <= idle {
        return Err(format!(
            "a block takes {playing} thousandths of its length in the song, and {idle} before it"
        ));
    }
    unit.send_command(command);
    let mut unit = fails(unit, after)?;
    unit.reach_main_loop()?;
    unit.expect_no_reset(500)?;
    unit.expect_audio_output()?;
    Ok(unit)
}

/// Holds a key, fills the queue of the panel while the main loop is held, and lets the key
/// go. Expects that the image notices it.
fn releases_key(images: &Images<'_>) -> Result<Unit, String> {
    const TAPS: u64 = 50;
    let mut unit = images.running()?;
    unit.tap(KEYS_SCREEN)?;
    unit.schedule_key(HELD_KEY, 1, true);
    unit.expect_no_reset(100)?;
    if !unit.is_lit(HELD_KEY)? {
        return Err("a held key has no light".to_owned());
    }
    unit.send_command(HOLD_MAIN_LOOP);
    for tap in 0..TAPS {
        unit.schedule_key(OTHER_KEY, 100 + 40 * tap, true);
        unit.schedule_key(OTHER_KEY, 120 + 40 * tap, false);
    }
    unit.schedule_key(HELD_KEY, 200 + 40 * TAPS, false);
    unit.expect_no_reset(5_000)?;
    for key in [HELD_KEY, OTHER_KEY] {
        if unit.is_lit(key)? {
            return Err(format!("key {key} is still held"));
        }
    }
    Ok(unit)
}

/// Lets the display stop answering after `last` transfers, or in the middle of the song,
/// and expects that everything else goes on. The driver waits up to 50 ms for the end of a
/// transfer, so a display that stops during the song may cost it one late block.
fn plays_without_display(mut unit: Unit, last: Option<u32>) -> Result<Unit, String> {
    unit.bus().last_display_transfer = last;
    unit.connect()?;
    unit.reach_main_loop()?;
    let idle = unit.status()?.load.mean;
    unit.tap(SCENE_KEY)?;
    unit.expect_no_reset(3_000)?;
    if last.is_none() {
        let before = unit.status()?;
        if !before.load.has_display {
            return Err(format!("the display does not work, {before:?}"));
        }
        unit.bus().last_display_transfer = Some(unit.bus().display_transfers());
        unit.expect_no_reset(1_000)?;
    }
    let before = unit.status()?.load;
    unit.tap(OCTAVE_UP)?;
    unit.expect_no_reset(12_000)?;
    let after = unit.status()?.load;
    let is_right = !before.has_display
        && !after.has_display
        && before.late <= u16::from(last.is_none())
        && after.late == before.late
        && after.blocks > before.blocks + 2_000
        && after.input() > 0
        && before.mean > idle
        && after.mean > idle;
    if !is_right {
        return Err(format!(
            "expected a build that plays in time without its display, found {before:?} and then {after:?}, and a mean of {idle} before the song"
        ));
    }
    Ok(unit)
}

pub(crate) fn ends_in_download_mode(mut unit: Unit) -> Result<Unit, String> {
    unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
    unit.send_download();
    enters_download_mode(unit, MESSAGE)
}

/// Sends a command that stops the build and makes its next three starts fail,
/// each of them for `after`.
fn three_failed_starts(
    images: &Images<'_>,
    command: u8,
    after: RangeInclusive<u64>,
) -> Result<Unit, String> {
    let mut unit = images.connected(QUICK_TO_CLEAR)?;
    unit.expect_answer(answer(POWER_ON, 1, NO_REASON))?;
    unit.reach_main_loop()?;
    unit.expect_record(0, NO_REASON)?;
    unit.send_command(command);
    unit.expect_watchdog_reset(AFTER_MASKING)?;
    for failed in 1..=3 {
        unit.expect_watchdog_reset(after.clone())
            .map_err(|error| format!("failed start {failed}: {error}"))?;
        unit.expect_record(failed, NO_REASON)?;
    }
    unit.expect_download_mode(AT_ONCE, Some(FAILED_STARTS))?;
    starts_again(unit, FAILED_STARTS)
}

/// The reason why [`check_recovery`] rejected two builds.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoveryError {
    /// The builds do not hold the parameters of a release build and of a test
    /// build, so no scenario ran.
    Parameters,
    /// The builds do not check for a clock of 320 MHz, so no scenario ran.
    ClockTicks,
    /// Scenarios went wrong.
    Scenarios {
        /// The name of each such scenario, and what happened.
        failures: Vec<(&'static str, String)>,
    },
}

impl fmt::Display for RecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parameters => {
                write!(f, "the images do not hold the parameters of their build")
            }
            Self::ClockTicks => write!(f, "the images do not check for a clock of 320 MHz"),
            Self::Scenarios { failures } => {
                write!(f, "{} recovery scenarios went wrong", failures.len())?;
                for (name, reason) in failures {
                    write!(f, "\n{name}: {reason}")?;
                }
                Ok(())
            }
        }
    }
}

impl Error for RecoveryError {}

fn run(
    release: &[u8],
    test: &[u8],
    connection_ms: u64,
    (name, scenario): Scenario,
) -> Result<(), String> {
    let boots = Cell::default();
    let images = Images {
        connection_ms,
        ..Images::new(release, test, &boots)
    };
    scenario(&images)?.expect_unchanged_flash()?;
    boots.get().expect_those_of(name)
}

/// Returns the scenarios for a test build. One that uses the driver of the flash has more.
fn all_scenarios(test: &[u8]) -> Vec<Scenario> {
    let [looks, beside, writes]: [&[Scenario]; 3] = if names_feature(test, "store-sector") {
        [flash_look::SCENARIOS, &[], flash_sector::SCENARIOS]
    } else if names_feature(test, "store-read") {
        [flash_look::SCENARIOS, flash_look::BESIDE_SCENARIOS, &[]]
    } else {
        [&[]; 3]
    };
    [
        SCENARIOS,
        clock_and_status::SCENARIOS,
        second_core::SCENARIOS,
        both_cores::SCENARIOS,
        looks,
        beside,
        writes,
    ]
    .concat()
}

/// Returns the part of a scenario that is not among the slowest. It follows from the name
/// alone, by the hash FNV-1a, so a new scenario moves no other one to the other part.
fn part_of(name: &str) -> Part {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    if hash.count_ones() % 2 == 0 {
        Part::First
    } else {
        Part::Second
    }
}

/// Returns the scenarios that boot the build `only`, or all, and of these the ones in
/// `part`, or all, in the order in which they start.
fn chosen(test: &[u8], only: Option<Build>, part: Option<Part>) -> Vec<Scenario> {
    let all = all_scenarios(test);
    let is_slow = |name| SLOWEST.iter().any(|(slow, _)| *slow == name);
    let slowest = SLOWEST.iter().flat_map(|(slow, part)| {
        all.iter()
            .filter(move |(name, _)| name == slow)
            .map(|scenario| (*part, scenario))
    });
    let others = all
        .iter()
        .filter(|(name, _)| !is_slow(*name))
        .map(|scenario| (part_of(scenario.0), scenario));
    slowest
        .chain(others)
        .filter(|(its, _)| part.is_none_or(|part| part == *its))
        .map(|(_, scenario)| *scenario)
        .filter(|(name, _)| only.is_none_or(|build| Boots::of(name).include(build)))
        .collect()
}

/// Runs the scenarios on a release build and a test build, and returns how
/// many ran. With `only`, leaves out those that do not boot that build, and with `part`
/// those of the other part.
///
/// Scenarios run at the same time, one for each processor of the host. They
/// write shorter limits into their own copy of an image.
///
/// # Errors
///
/// Returns [`RecoveryError::Parameters`] when the images are not those of the
/// two builds, [`RecoveryError::ClockTicks`] when they check for another clock,
/// and [`RecoveryError::Scenarios`] when a scenario went wrong.
pub fn check_recovery(
    release: &[u8],
    test: &[u8],
    only: Option<Build>,
    part: Option<Part>,
) -> Result<usize, RecoveryError> {
    check_recovery_within(release, test, only, part, CONNECTION_MS)
}

/// Does the same as [`check_recovery`], but lets the host look for the USB device only for
/// `connection_ms` of the emulated time.
///
/// An image that never connects then fails sooner. This is for tests with such images, so
/// that no check of a real build depends on the limit.
///
/// # Errors
///
/// Returns the errors of [`check_recovery`].
pub fn check_recovery_within(
    release: &[u8],
    test: &[u8],
    only: Option<Build>,
    part: Option<Part>,
    connection_ms: u64,
) -> Result<usize, RecoveryError> {
    if parameter_words(release) != Some(RELEASE_PARAMETERS.words())
        || parameter_words(test) != Some(TEST_PARAMETERS.words())
    {
        return Err(RecoveryError::Parameters);
    }
    if clock_ticks(release) != Some(CLOCK_TICKS) || clock_ticks(test) != Some(CLOCK_TICKS) {
        return Err(RecoveryError::ClockTicks);
    }
    let scenarios = chosen(test, only, part);
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(1, usize::from);
    thread::scope(|scope| {
        for _ in 0..workers.min(scenarios.len()) {
            scope.spawn(|| {
                while let Some(scenario) = scenarios.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(error) = run(release, test, connection_ms, *scenario) {
                        failures
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push((scenario.0, error));
                    }
                }
            });
        }
    });
    let failures = failures
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    if failures.is_empty() {
        Ok(scenarios.len())
    } else {
        Err(RecoveryError::Scenarios { failures })
    }
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use super::{
        BOOT_BOTH_BUILDS, BOOT_THE_RELEASE_BUILD, Boots, Build, Images, Part, RELEASE_PARAMETERS,
        SLOWEST, TEST_PARAMETERS, all_scenarios, chosen,
    };

    fn sorted_names(only: Option<Build>, part: Option<Part>) -> Vec<&'static str> {
        let mut names: Vec<_> = chosen(&[], only, part)
            .iter()
            .map(|(name, _)| *name)
            .collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn both_parts_together_hold_each_scenario_once() {
        let mut all: Vec<_> = all_scenarios(&[]).iter().map(|(name, _)| *name).collect();
        all.sort_unstable();
        assert!(all.is_sorted_by(|one, next| one < next), "{all:?}");
        assert_eq!(sorted_names(None, None), all);
        for only in [None, Some(Build::Release), Some(Build::Test)] {
            let mut both = [Part::First, Part::Second]
                .map(|part| sorted_names(only, Some(part)))
                .concat();
            both.sort_unstable();
            assert_eq!(
                both,
                sorted_names(only, None),
                "a scenario is missing or in both parts"
            );
        }
    }

    #[test]
    fn the_slowest_scenarios_exist_and_start_first() {
        let slowest: Vec<_> = SLOWEST.iter().map(|(name, _)| *name).collect();
        let started: Vec<_> = chosen(&[], None, None)
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(started.get(..slowest.len()), Some(slowest.as_slice()));
    }

    #[test]
    fn a_scenario_in_the_wrong_list_fails() {
        let lists = [
            (BOOT_THE_RELEASE_BUILD[0], Boots::RELEASE),
            (BOOT_BOTH_BUILDS[0], Boots::BOTH),
            ("a scenario in no list", Boots::TEST),
        ];
        for (name, expected) in lists {
            for booted in [Boots::default(), Boots::RELEASE, Boots::TEST, Boots::BOTH] {
                let result = booted.expect_those_of(name);
                assert_eq!(
                    result.is_ok(),
                    booted == expected,
                    "{name} with {booted:?}: {result:?}"
                );
            }
        }
    }

    #[test]
    fn each_boot_is_recorded() {
        let image = [0; 0x1000];
        let boots = Cell::default();
        let images = Images::new(&image, &image, &boots);
        let release: [fn(&Images<'_>); 3] = [
            |images| drop(images.release(RELEASE_PARAMETERS)),
            |images| drop(images.unchanged_release(320)),
            |images| drop(images.release_expecting(2458)),
        ];
        for boot in release {
            boots.set(Boots::default());
            boot(&images);
            assert_eq!(boots.get(), Boots::RELEASE);
        }
        boots.set(Boots::default());
        drop(images.test(TEST_PARAMETERS));
        assert_eq!(boots.get(), Boots::TEST);
        drop(images.release(RELEASE_PARAMETERS));
        assert_eq!(boots.get(), Boots::BOTH);
    }
}
