//! The scenarios in which the image must switch the clock or refuse to run, and
//! the ones in which it must answer a status request.

use core::ops::RangeInclusive;

use crate::{
    block::Parameters,
    clock::{
        BUS_DIVIDERS, CLOCK_PATH, CLOCK_SOURCE, ClockRegisters, Disturbance, MAIN_PLL_CONTROL,
        MAIN_PLL_MULTIPLIER, SECOND_PLL_CONTROL, SECOND_PLL_MULTIPLIER, SWITCH_WRITES,
    },
    recovery::{
        AFTER_MASKING, AT_ONCE, FAIL_STARTS, FAILED_STARTS, HOLD_MAIN_LOOP, Images, KEEP_ALIVE,
        MASK_AND_STOP, MESSAGE, NO_REASON, PATIENT, POWER_ON, Scenario, answer, starts_normally,
    },
    second_core,
    unit::{Reply, StatusAnswer, Unit, WATCHDOG_RESET},
};

const SWITCHED: u8 = 1;
const FOUND: u8 = 2;

/// What the record of the clock switch says when it did not end.
const UNFINISHED: u32 = 3;
const UNKNOWN_STATE: u32 = 0x10;
/// The first write did not read back. The others follow it.
const LOST_WRITE: u32 = 0x20;
/// The crystal stopped during the first wait. The second wait follows it.
const STOPPED_CRYSTAL: u32 = 0x30;
const WRONG_STATE: u32 = 0x40;
const WRONG_SPEED: u32 = 0x50;

const NO_TICKS: RangeInclusive<u32> = 0..=0;
/// The ticks that the additions take at the clock of the scenarios.
const TICKS: RangeInclusive<u32> = 3_274..=3_280;
/// The measured clock at the clock of the scenarios.
const CLOCK: RangeInclusive<u16> = 2_398..=2_402;
/// A clock of 320 MHz gives 2,457.6 ticks, which are read as whole numbers.
const CLOCK_AT_320_MHZ: RangeInclusive<u16> = 3_198..=3_201;

const NO_BATTERY: [u8; 2] = [0x7f, 0x7f];
/// The battery count of the emulator, 640.
const BATTERY: [u8; 2] = [5, 0];
const SUPPLY_READ: u8 = 1 << 6;

/// The time in milliseconds by which the switch of the clock is over.
const BY_THE_SWITCH: u64 = 50;
/// The watchdog starts just before the switch of the clock.
const AFTER_THE_START: RangeInclusive<u64> = 7_980..=8_020;
const AFTER_THE_SWITCH: RangeInclusive<u64> = 7_930..=7_970;

/// Longer than the 2 s for which the core goes on feeding the watchdog when a flood keeps a path
/// from its work.
const FLOOD_MS: u32 = 2_500;

/// The bit of a status for code in RAM that the processor may not run.
const CODE_REFUSED: u8 = 1 << 3;

pub(crate) const SCENARIOS: &[Scenario] = &[
    ("clock left at 360 MHz", |images| {
        let mut unit = starts_normally(images.test(PATIENT))?;
        unit.expect_clock_writes(&[], SWITCH_WRITES)?;
        unit.expect_clock(ClockRegisters::V16)?;
        unit.expect_clock_record(SWITCHED.into(), TICKS, ClockRegisters::V15)?;
        unit.expect_second_core_record()?;
        expect_origin(&mut unit, SWITCHED)?;
        Ok(unit)
    }),
    ("windows that hold no code in RAM", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.bus().close_code_windows();
        unit.reach_main_loop()?;
        unit.expect_no_reset(500)?;
        let supply = unit.status()?.supply;
        if supply & CODE_REFUSED == 0 {
            return Err(format!("the status {supply:#x} names no refused code"));
        }
        unit.expect_dark_panel()?;
        Ok(unit)
    }),
    ("clock found at 320 MHz", |images| {
        let mut unit = starts_normally(starting_from(images, ClockRegisters::V16))?;
        unit.expect_clock_writes(&[], 0)?;
        unit.expect_clock(ClockRegisters::V16)?;
        unit.expect_clock_record(FOUND.into(), TICKS, ClockRegisters::V16)?;
        expect_origin(&mut unit, FOUND)?;
        Ok(unit)
    }),
    ("clock left at 360 MHz with other reserved bits", |images| {
        let registers = ClockRegisters::V15.with_other_reserved_bits();
        let mut unit = starts_normally(starting_from(images, registers))?;
        unit.expect_clock_writes(&[], SWITCH_WRITES)?;
        unit.expect_clock(ClockRegisters::V16.with_other_reserved_bits())?;
        unit.expect_clock_record(SWITCHED.into(), TICKS, registers)?;
        Ok(unit)
    }),
    (
        "clock found at 320 MHz with other reserved bits",
        |images| {
            let registers = ClockRegisters::V16.with_other_reserved_bits();
            let mut unit = starts_normally(starting_from(images, registers))?;
            unit.expect_clock_writes(&[], 0)?;
            unit.expect_clock(registers)?;
            unit.expect_clock_record(FOUND.into(), TICKS, registers)?;
            Ok(unit)
        },
    ),
    ("each named bit of the state at 360 MHz changed", |images| {
        refuses_each_changed_bit(images, ClockRegisters::V15)
    }),
    ("each named bit of the state at 320 MHz changed", |images| {
        refuses_each_changed_bit(images, ClockRegisters::V16)
    }),
    ("clock with another divider of the fast bus", |images| {
        refuses_state(
            images,
            ClockRegisters::V15.with_changed_bits(BUS_DIVIDERS, 1 << 17),
        )
    }),
    ("clock with the crystal as its path", |images| {
        refuses_state(
            images,
            ClockRegisters::V15.with_changed_bits(CLOCK_PATH, 1 << 8),
        )
    }),
    ("clock with the source of 320 MHz and both PLLs", |images| {
        refuses_state(
            images,
            ClockRegisters::V15.with_changed_bits(CLOCK_SOURCE, 0x04),
        )
    }),
    ("clock with another main PLL", |images| {
        refuses_state(
            images,
            ClockRegisters::V15.with_changed_bits(MAIN_PLL_CONTROL, 1 << 31),
        )
    }),
    ("clock with another multiplier of the main PLL", |images| {
        refuses_state(
            images,
            ClockRegisters::V15.with_changed_bits(MAIN_PLL_MULTIPLIER, 1 << 27),
        )
    }),
    ("clock with another second PLL", |images| {
        refuses_state(
            images,
            ClockRegisters::V15.with_changed_bits(SECOND_PLL_CONTROL, 1 << 27),
        )
    }),
    (
        "clock with another multiplier of the second PLL",
        |images| {
            refuses_state(
                images,
                ClockRegisters::V15.with_changed_bits(SECOND_PLL_MULTIPLIER, 1 << 26),
            )
        },
    ),
    (
        "clock at 320 MHz with a second PLL that is still set up",
        |images| {
            refuses_state(
                images,
                ClockRegisters::V16.with(SECOND_PLL_CONTROL, 0x0940_022b),
            )
        },
    ),
    (
        "clock at 320 MHz with a multiplier left in the second PLL",
        |images| {
            refuses_state(
                images,
                ClockRegisters::V16.with(SECOND_PLL_MULTIPLIER, 0x0750_310c),
            )
        },
    ),
    ("first write of the clock switch lost", |images| {
        refuses_lost_write(images, 0)
    }),
    ("second write of the clock switch lost", |images| {
        refuses_lost_write(images, 1)
    }),
    ("third write of the clock switch lost", |images| {
        refuses_lost_write(images, 2)
    }),
    ("fourth write of the clock switch lost", |images| {
        refuses_lost_write(images, 3)
    }),
    ("fifth write of the clock switch lost", |images| {
        refuses_lost_write(images, 4)
    }),
    (
        "TIMER4 stopped at the first write of the clock switch",
        |images| refuses_disturbance(images, 0, Disturbance::StopsTimer4, STOPPED_CRYSTAL),
    ),
    (
        "TIMER4 stopped at the third write of the clock switch",
        |images| refuses_disturbance(images, 2, Disturbance::StopsTimer4, STOPPED_CRYSTAL + 1),
    ),
    (
        "processor stopped at the first write of the clock switch",
        |images| refuses_disturbance(images, 0, Disturbance::StopsProcessor, UNFINISHED),
    ),
    (
        "processor stopped at the third write of the clock switch",
        |images| refuses_disturbance(images, 2, Disturbance::StopsProcessor, UNFINISHED),
    ),
    ("bus dividers changed by the clock switch", |images| {
        refuses_disturbance(images, 4, Disturbance::ChangesDividers, WRONG_STATE)
    }),
    ("unchanged image at 320 MHz", |images| {
        let mut unit = images.unchanged_release(320);
        unit.expect_no_reset(BY_THE_SWITCH)?;
        unit.expect_clock_writes(&[], SWITCH_WRITES)?;
        unit.connect()?;
        unit.reach_main_loop()?;
        let status = unit.status()?;
        if CLOCK_AT_320_MHZ.contains(&status.clock) {
            Ok(unit)
        } else {
            Err(format!("{status:?}, expected {CLOCK_AT_320_MHZ:?}"))
        }
    }),
    ("unchanged image at 360 MHz", |images| {
        let unit = images.unchanged_release(360);
        refuses(unit, SWITCH_WRITES, WRONG_SPEED, 2_180..=2_190)
    }),
    ("clock 3.9% slower than expected", |images| {
        starts_normally(images.release_expecting(3_154))
    }),
    ("clock 3.9% faster than expected", |images| {
        starts_normally(images.release_expecting(3_410))
    }),
    ("clock 4.1% slower than expected", |images| {
        refuses(
            images.release_expecting(3_148),
            SWITCH_WRITES,
            WRONG_SPEED,
            TICKS,
        )
    }),
    ("clock 4.1% faster than expected", |images| {
        refuses(
            images.release_expecting(3_417),
            SWITCH_WRITES,
            WRONG_SPEED,
            TICKS,
        )
    }),
    (
        "clock found at 320 MHz and slower than expected",
        |images| {
            let unit = with_registers(images.release_expecting(3_148), ClockRegisters::V16);
            refuses(unit, 0, WRONG_SPEED, TICKS)
        },
    ),
    ("download message after the clock switch", |images| {
        let mut unit = images.connected(PATIENT)?;
        unit.send_download();
        unit.expect_download_request(AT_ONCE, Some(MESSAGE))?;
        unit.expect_clock(ClockRegisters::V16)?;
        Ok(unit)
    }),
    ("clock switched again after a watchdog reset", |images| {
        let mut unit = images.running()?;
        unit.send_command(MASK_AND_STOP);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        unit.bus().clock.at_reset = ClockRegisters::V16;
        unit.connect()?;
        unit.reach_main_loop()?;
        unit.expect_clock_writes(&[SWITCH_WRITES], SWITCH_WRITES)?;
        expect_origin(&mut unit, SWITCHED)?;
        unit.send_command(MASK_AND_STOP);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        unit.connect()?;
        unit.reach_main_loop()?;
        unit.expect_clock_writes(&[SWITCH_WRITES; 2], 0)?;
        expect_origin(&mut unit, FOUND)?;
        Ok(unit)
    }),
    ("requests and commands that need no reset", |images| {
        let mut unit = images.running()?;
        unit.run_in_time();
        carry_out(&mut unit, QUICK_ANSWERS)?;
        unit.run_quietly();
        carry_out(&mut unit, WITHOUT_RESET)?;
        unit.expect_feeding()?;
        Ok(unit)
    }),
    ("status requests without a keep-alive message", |images| {
        let mut unit = images.test(Parameters {
            keep_alive_s: 4,
            ..PATIENT
        });
        unit.run_in_time();
        unit.connect()?;
        unit.reach_main_loop()?;
        unit.run_quietly();
        for _ in 0..6 {
            unit.status()?;
            unit.expect_no_reset(80)?;
        }
        expect_download_mode_at(&mut unit, 4_000, images)?;
        Ok(unit)
    }),
    ("command behind status requests", |images| {
        let mut unit = images.running()?;
        for _ in 0..20 {
            unit.send_status_request();
        }
        unit.send_command(MASK_AND_STOP);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        unit.take_messages();
        unit.connect()?;
        unit.expect_answer(answer(WATCHDOG_RESET, 2, NO_REASON))?;
        Ok(unit)
    }),
    ("kind of the build in the status", |images| {
        let mut unit = images.running()?;
        let test = unit.status()?.is_test_build;
        let mut unit = images.release(PATIENT);
        unit.connect()?;
        unit.reach_main_loop()?;
        let release = unit.status()?.is_test_build;
        if test && !release {
            Ok(unit)
        } else {
            Err(format!(
                "the test build answers {test} and the release build {release}"
            ))
        }
    }),
    ("ADC that never finishes", |images| {
        let mut unit = images.test(PATIENT);
        unit.bus().adc_is_stuck = true;
        unit.connect()?;
        unit.reach_main_loop()?;
        expect_values(&mut unit, NO_BATTERY, SUPPLY_READ)?;
        for (is_stuck, battery) in [(false, BATTERY), (true, NO_BATTERY), (false, BATTERY)] {
            unit.bus().adc_is_stuck = is_stuck;
            unit.expect_no_reset(500)?;
            expect_values(&mut unit, battery, SUPPLY_READ)?;
        }
        Ok(unit)
    }),
    ("status and keys while blocks come too late", |images| {
        let mut unit = images.overloaded()?;
        let first = unit.status()?.load;
        unit.expect_no_reset(3_500)?;
        let second = unit.status()?.load;
        let blocks = second.blocks - first.blocks;
        let late = u32::from(second.late - first.late);
        if first.mean <= 1_000 || second.mean <= 1_000 || blocks < 300 || late * 2 < blocks {
            return Err(format!(
                "too few blocks are late, {first:?} and then {second:?}"
            ));
        }
        unit.tap_play()?;
        unit.expect_no_reset(1_500)?;
        let third = unit.status()?.load;
        unit.expect_no_reset(1_500)?;
        let last = unit.status()?.load;
        let inputs = [second.input() > 0, third.input() > 0, last.input() > 0];
        if inputs == [false, true, false] && last.mean < second.mean {
            Ok(unit)
        } else {
            Err(format!(
                "PLAY has not stopped the song, {second:?}, {third:?} and then {last:?}"
            ))
        }
    }),
    (
        "flood of status requests without a keep-alive message",
        |images| {
            let mut unit = images.test(Parameters {
                keep_alive_s: 6,
                ..PATIENT
            });
            unit.run_in_time();
            unit.connect()?;
            unit.reach_main_loop()?;
            unit.run_quietly();
            let mut feeds = 0;
            for ms in 0..FLOOD_MS {
                if ms == FLOOD_MS - 300 {
                    feeds = unit.bus().bridge.feeds;
                }
                for _ in 0..8 {
                    unit.send_status_request();
                }
                unit.expect_no_reset(1)?;
                unit.take_messages();
            }
            if unit.bus().bridge.feeds == feeds {
                return Err("the core stops feeding the watchdog during the flood".to_owned());
            }
            expect_download_mode_at(&mut unit, 6_000, images)?;
            Ok(unit)
        },
    ),
    ("status across a wrap of TIMER4", |images| {
        let mut unit = images.release(PATIENT);
        unit.wrap_timer4_after(6);
        unit.connect()?;
        unit.reach_main_loop()?;
        let first = unit.status()?.seconds;
        let count = unit.timer4_count();
        unit.expect_no_reset(10_000)?;
        if unit.timer4_count() > count {
            return Err("the count of TIMER4 has not wrapped".to_owned());
        }
        let last = unit.status()?.seconds;
        if first == 0 && (10..=11).contains(&last) {
            Ok(unit)
        } else {
            Err(format!("the seconds went from {first} to {last}"))
        }
    }),
];

type Check = (&'static str, fn(&mut Unit) -> Result<(), String>);

/// Runs each of the checks and expects that the unit then answers as before. The first failure
/// ends them, because a unit in an unknown state tells nothing about the others.
fn carry_out(unit: &mut Unit, checks: &[Check]) -> Result<(), String> {
    for (index, (name, check)) in checks.iter().enumerate() {
        check(unit)
            .and_then(|()| unit.expect_silent_host_side())
            .and_then(|()| unit.expect_answer(answer(POWER_ON, 1, NO_REASON)))
            .map_err(|error| {
                let left = checks.len() - index - 1;
                format!("{name}: {error}, and {left} checks after it did not run")
            })?;
    }
    Ok(())
}

/// The checks of answers that have to come within a few milliseconds, at full speed.
const QUICK_ANSWERS: &[Check] = &[
    ("status request between two keep-alive messages", |unit| {
        for _ in 0..20 {
            unit.send_keep_alive();
            unit.send_status_request();
            unit.expect_no_reset(5)?;
            unit.send_keep_alive();
            unit.expect_no_reset(5)?;
            expect_kinds(unit, &[Kind::KeepAlive, Kind::Status, Kind::KeepAlive])?;
        }
        Ok(())
    }),
    ("keep-alive message while a status waits", |unit| {
        unit.pause_host_reads(true);
        for send in [
            Unit::send_status_request,
            Unit::send_status_request,
            Unit::send_keep_alive,
        ] {
            send(unit);
            unit.expect_no_reset(10)?;
        }
        unit.expect_silent_host_side()?;
        unit.pause_host_reads(false);
        unit.expect_no_reset(10)?;
        expect_kinds(unit, &[Kind::Status, Kind::KeepAlive, Kind::Status])
    }),
    ("100 status requests in a row", |unit| {
        for _ in 0..100 {
            unit.send_status_request();
        }
        unit.expect_no_reset(1_000)?;
        expect_statuses(unit, 5..=30)?;
        unit.expect_answer(answer(POWER_ON, 1, NO_REASON))
    }),
];

/// The checks that share one start, because each leaves the unit as it found it.
const WITHOUT_RESET: &[Check] = &[
    ("status request with realtime bytes inside", |unit| {
        unit.send(&[0xf0, 0xf8, 0x7d, 0x56, 0xfe, 0x42, 0x03, 0xff, 0xf7]);
        unit.expect_no_reset(20)?;
        expect_statuses(unit, 1..=1).map(|_| ())
    }),
    ("status request while a status waits", |unit| {
        unit.pause_host_reads(true);
        for count in [100, 200, 300] {
            unit.set_battery(count);
            unit.expect_no_reset(250)?;
            unit.send_status_request();
        }
        unit.expect_no_reset(10)?;
        unit.expect_silent_host_side()?;
        unit.pause_host_reads(false);
        unit.expect_no_reset(10)?;
        let counts: Vec<[u8; 2]> = expect_statuses(unit, 2..=2)?
            .iter()
            .map(|status| status.battery)
            .collect();
        if counts != [[0, 100], [1, 72]] {
            return Err(format!("the battery counts are {counts:?}"));
        }
        expect_values(unit, [2, 44], SUPPLY_READ)?;
        unit.set_battery(640);
        unit.expect_no_reset(250)
    }),
    ("status that waits when the host disconnects", |unit| {
        unit.pause_host_reads(true);
        for _ in 0..2 {
            unit.send_status_request();
            unit.expect_no_reset(10)?;
        }
        unit.reconnect()?;
        unit.expect_no_reset(100)?;
        unit.expect_silent_host_side()?;
        unit.status().map(|_| ())
    }),
    ("supply flags read at their own pace", |unit| {
        let before = unit.bus().bridge.supply_reads;
        for _ in 0..100 {
            unit.status()?;
            unit.expect_no_reset(80)?;
        }
        let reads = unit.bus().bridge.supply_reads - before;
        if (19..=21).contains(&reads) {
            Ok(())
        } else {
            Err(format!(
                "the image read the supply flags {reads} times in 10 s"
            ))
        }
    }),
    ("battery counts", |unit| {
        for (count, bytes) in [
            (0, [0, 0]),
            (127, [0, 127]),
            (128, [1, 0]),
            (564, [4, 52]),
            (565, [4, 53]),
            (1023, [7, 127]),
            (640, BATTERY),
        ] {
            unit.set_battery(count);
            unit.expect_no_reset(250)?;
            expect_values(unit, bytes, SUPPLY_READ)?;
        }
        Ok(())
    }),
    ("supply flags", |unit| {
        for (register, value, flag) in [(0xa1, 1 << 5, 1), (0x1a, 1, 1 << 1), (0x19, 1, 1 << 2)] {
            let bus = unit.bus();
            let old = bus.soc.p33.reg(register, false);
            bus.set_power_register(register, value);
            unit.expect_no_reset(600)?;
            expect_values(unit, BATTERY, SUPPLY_READ | flag)?;
            unit.bus().set_power_register(register, old);
        }
        unit.expect_no_reset(600)?;
        expect_values(unit, BATTERY, SUPPLY_READ)
    }),
    ("supply flags while the bridge is busy", |unit| {
        unit.open_transfer()?;
        unit.expect_no_reset(1_000)?;
        expect_values(unit, BATTERY, 0)?;
        unit.close_transfer(0)?;
        unit.expect_no_reset(600)?;
        expect_values(unit, BATTERY, SUPPLY_READ)
    }),
    ("feed delayed by an open transfer", |unit| {
        unit.open_transfer()?;
        unit.close_transfer(400)?;
        unit.expect_feeding()
    }),
    ("messages that only look like another one", |unit| {
        for message in LOOKALIKES {
            unit.send(message);
            unit.expect_no_reset(20)?;
        }
        unit.expect_silent_host_side()?;
        unit.status().map(|_| ())
    }),
    ("commands refused before the counter is cleared", |unit| {
        for command in [FAIL_STARTS, second_core::HOLD_STEP] {
            unit.send_command(command);
            unit.expect_no_reset(1_000)?;
            unit.status()?;
        }
        let report = unit.step_report()?;
        if report.has_report {
            return Err(format!("the step was carried out, {report:?}"));
        }
        Ok(())
    }),
    ("main loop held for 4 s", |unit| {
        unit.send_command(HOLD_MAIN_LOOP);
        unit.expect_no_reset(4_100)?;
        unit.expect_feeding()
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
    &[0xf0, 0x7c, 0x56, 0x42, 0x03, 0xf7],
    &[0xf0, 0x7d, 0x57, 0x42, 0x03, 0xf7],
    &[0xf0, 0x7d, 0x56, 0x43, 0x03, 0xf7],
    &[0xf0, 0x7d, 0x56, 0x42, 0x04, 0xf7],
    &[0xf0, 0x7d, 0x56, 0x42, 0xf7],
    &[0xf0, 0x56, 0x42, 0x03, 0xf7],
    &[0xf0, 0x7d, 0x56, 0x42, 0x03, 0x00, 0xf7],
    &[0xf0, 0x00, 0x7d, 0x56, 0x42, 0x03, 0xf7],
];

fn with_registers(mut unit: Unit, registers: ClockRegisters) -> Unit {
    let bus = unit.bus();
    bus.clock.at_reset = registers;
    bus.clock.reset(&mut bus.soc);
    unit
}

fn starting_from(images: &Images<'_>, registers: ClockRegisters) -> Unit {
    with_registers(images.test(PATIENT), registers)
}

/// Expects each start to end in a watchdog reset after `writes` writes of the
/// clock switch, until the recovery core enters download mode. The record then
/// tells what went wrong.
fn refuses(
    mut unit: Unit,
    writes: usize,
    result: u32,
    ticks: RangeInclusive<u32>,
) -> Result<Unit, String> {
    let found = unit.bus().clock.at_reset;
    unit.expect_no_reset(BY_THE_SWITCH)?;
    unit.expect_clock_writes(&[], writes)?;
    unit.expect_watchdog_reset(AFTER_THE_SWITCH)?;
    for failed in 2..=3 {
        unit.expect_watchdog_reset(AFTER_THE_START)
            .map_err(|error| format!("start {failed}: {error}"))?;
    }
    unit.expect_download_request(AT_ONCE, Some(FAILED_STARTS))?;
    unit.expect_clock_writes(&[writes; 3], 0)?;
    unit.expect_clock_record(result, ticks, found)?;
    Ok(unit)
}

fn refuses_state(images: &Images<'_>, registers: ClockRegisters) -> Result<Unit, String> {
    refuses(
        with_registers(images.failing(), registers),
        0,
        UNKNOWN_STATE,
        NO_TICKS,
    )
}

/// Checks the first start alone, because the other scenarios show what follows a
/// refusal.
fn refuses_each_changed_bit(images: &Images<'_>, state: ClockRegisters) -> Result<Unit, String> {
    let mut last = images.failing();
    for registers in state.with_each_named_bit_changed() {
        last = with_registers(images.failing(), registers);
        last.expect_no_reset(BY_THE_SWITCH)?;
        last.expect_clock_writes(&[], 0)?;
        last.expect_clock_record(UNKNOWN_STATE, NO_TICKS, registers)?;
    }
    Ok(last)
}

fn refuses_lost_write(images: &Images<'_>, index: u8) -> Result<Unit, String> {
    let mut unit = images.failing();
    unit.bus().clock.lost_write = Some(index.into());
    let result = LOST_WRITE + u32::from(index);
    refuses(unit, usize::from(index) + 1, result, NO_TICKS)
}

fn refuses_disturbance(
    images: &Images<'_>,
    index: usize,
    disturbance: Disturbance,
    result: u32,
) -> Result<Unit, String> {
    let mut unit = images.failing();
    unit.bus().clock.disturbance = Some((index, disturbance));
    refuses(unit, index + 1, result, NO_TICKS)
}

/// Expects download mode for want of a keep-alive message, `ms` after the first start.
fn expect_download_mode_at(unit: &mut Unit, ms: u64, images: &Images<'_>) -> Result<(), String> {
    let left = ms.saturating_sub(unit.ms());
    unit.expect_download_mode(left..=left + 100 + images.masked_ms(), Some(KEEP_ALIVE))
}

fn expect_origin(unit: &mut Unit, origin: u8) -> Result<(), String> {
    let status = unit.status()?;
    if status.origin == origin && CLOCK.contains(&status.clock) {
        Ok(())
    } else {
        Err(format!(
            "{status:?}, expected the origin {origin} and the clock {CLOCK:?}"
        ))
    }
}

fn expect_values(unit: &mut Unit, battery: [u8; 2], supply: u8) -> Result<(), String> {
    let status = unit.status()?;
    if (status.battery, status.supply) == (battery, supply) {
        Ok(())
    } else {
        Err(format!(
            "{status:?}, expected the battery {battery:?} and the supply {supply:#04x}"
        ))
    }
}

/// Checks that the image has sent whole statuses only, and how many.
fn expect_statuses(
    unit: &mut Unit,
    count: RangeInclusive<usize>,
) -> Result<Vec<StatusAnswer>, String> {
    let replies = unit.take_replies()?;
    let statuses: Vec<StatusAnswer> = replies
        .iter()
        .filter_map(|reply| match reply {
            Reply::Status(status) if CLOCK.contains(&status.clock) => Some(*status),
            _ => None,
        })
        .collect();
    if statuses.len() == replies.len() && count.contains(&statuses.len()) {
        Ok(statuses)
    } else {
        Err(format!(
            "found {} replies {replies:?}, expected {count:?} statuses",
            replies.len()
        ))
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    KeepAlive,
    Status,
}

/// Checks the answers since the last call, their order, and what they say.
fn expect_kinds(unit: &mut Unit, expected: &[Kind]) -> Result<(), String> {
    let replies = unit.take_replies()?;
    let fits = |(reply, kind): (&Reply, &Kind)| match (reply, kind) {
        (Reply::KeepAlive(found), Kind::KeepAlive) => *found == answer(POWER_ON, 1, NO_REASON),
        (Reply::Status(status), Kind::Status) => {
            status.origin == SWITCHED && CLOCK.contains(&status.clock)
        }
        _ => false,
    };
    if replies.len() == expected.len() && replies.iter().zip(expected).all(fits) {
        Ok(())
    } else {
        Err(format!(
            "the answers are {replies:?}, expected {expected:?}"
        ))
    }
}
