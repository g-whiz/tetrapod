//! The scenarios in which the second processor fails while the instrument plays on both.

use core::ops::RangeInclusive;

use crate::{
    instrument::LOUD,
    prototype::SCENE_KEY,
    recovery::{NO_REASON, PATIENT, Scenario, answer, ends_in_download_mode},
    unit::{Unit, WATCHDOG_RESET},
};

/// The value of the load report that tells that the second processor does not render.
const LOST: u32 = 1 << 2;
/// The main loop feeds the watchdog until it stops at the failed hold.
const AFTER_THE_STOP: RangeInclusive<u64> = 7_900..=8_100;

pub(crate) const SCENARIOS: &[Scenario] = &[
    ("second processor that renders the sound", |images| {
        let mut unit = playing(images.test(PATIENT))?;
        expect_faults(&mut unit, 0)?;
        ends_in_download_mode(unit)
    }),
    (
        "second processor that never starts for the sound",
        |images| {
            let mut unit = images.test(PATIENT);
            unit.bus().cpu1_rules.never_starts = true;
            let mut unit = playing(unit)?;
            expect_faults(&mut unit, LOST)?;
            ends_in_download_mode(unit)
        },
    ),
    (
        "second processor that never starts for the sound of a release build",
        |images| {
            let mut unit = images.release_with_song(PATIENT);
            unit.bus().cpu1_rules.never_starts = true;
            let mut unit = playing(unit)?;
            unit.soc().periph.audio.clear();
            unit.expect_no_reset(1_000)?;
            unit.expect_sound(LOUD)?;
            expect_faults(&mut unit, LOST)?;
            ends_in_download_mode(unit)
        },
    ),
    ("second processor that stops during the sound", |images| {
        let mut unit = playing(images.test(PATIENT))?;
        unit.bus().cpu1_rules.stops_after = Some(0);
        unit.expect_no_reset(1_000)?;
        expect_faults(&mut unit, LOST)?;
        ends_in_download_mode(unit)
    }),
    (
        "second processor that stops during the sound of a release build",
        |images| {
            let mut unit = playing(images.release_with_song(PATIENT))?;
            unit.bus().cpu1_rules.stops_after = Some(0);
            unit.expect_no_reset(100)?;
            unit.soc().periph.audio.clear();
            unit.expect_no_reset(1_000)?;
            unit.expect_sound(LOUD)?;
            expect_faults(&mut unit, LOST)?;
            ends_in_download_mode(unit)
        },
    ),
    (
        "second processor that stops during the sound and whose hold is lost",
        |images| {
            let mut unit = playing(images.test(PATIENT))?;
            unit.bus().lost_holds = u32::MAX;
            unit.bus().cpu1_rules.stops_after = Some(0);
            unit.expect_watchdog_reset(AFTER_THE_STOP)?;
            unit.bus().lost_holds = 0;
            unit.bus().cpu1_rules.stops_after = None;
            unit.run_quietly();
            unit.connect()?;
            unit.expect_answer(answer(WATCHDOG_RESET, 2, NO_REASON))?;
            unit.reach_main_loop()?;
            unit.expect_no_reset(500)?;
            expect_faults(&mut unit, 0)?;
            Ok(unit)
        },
    ),
];

/// Returns the unit once it has played the demo song for a while.
fn playing(mut unit: Unit) -> Result<Unit, String> {
    unit.connect()?;
    unit.reach_main_loop()?;
    unit.run_in_time();
    unit.tap(SCENE_KEY)?;
    unit.expect_no_reset(500)?;
    Ok(unit)
}

fn expect_faults(unit: &mut Unit, expected: u32) -> Result<(), String> {
    let [_, _, faults, _] = unit.status()?.load.values;
    if faults == expected {
        Ok(())
    } else {
        Err(format!(
            "expected the faults {expected:#b} of the instrument, found {faults:#b}"
        ))
    }
}
