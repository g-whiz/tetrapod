//! The scenarios in which a build writes one sector of the flash after a command of the host.

use vave_hal::{Refusal, crc32, simulated::Variant};
use vave_recovery::{SECTOR_MESSAGE, SectorAnswer, SectorState, WRITE_SECTOR_MESSAGE};

use crate::{
    flash_look::store,
    recovery::{AFTER_MASKING, Images, NO_REASON, QUICK_TO_CLEAR, Scenario, answer},
    store::pairs_of_numbers,
    unit::{Unit, WATCHDOG_RESET},
};

const SECTOR: u32 = 0xd_5000;
const PLACE: u32 = 3;
const PAGE: u32 = 0x100;
const OPERATIONS: u8 = 17;
/// An erase of 400 ms, and pages of 3 ms.
const SLOW_CHIP: Variant = Variant::new(96_000_000, 720_000);
const FULL_BATTERY: u16 = 620;
/// Longer than 17 operations with their pauses take.
const LONGEST_WRITE_S: u32 = 9;
/// Shorter than the pause before each operation, and long enough to refuse the write.
const SOON: u64 = 200;

pub(crate) const SCENARIOS: &[Scenario] = &[
    ("write of one sector", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        for _ in 0..2 {
            begin(&mut unit)?;
            store(&mut unit)?.take_log()?;
            expect_done(&mut unit)?;
            let answer = unit.exchange()?;
            if answer.count != 0 {
                return Err(format!("the count of starts is not 0 in {answer:?}"));
            }
            tell(&mut unit)?;
        }
        Ok(unit)
    }),
    ("write of one sector with a slow chip", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        store(&mut unit)?.port.set_variant(SLOW_CHIP);
        begin(&mut unit)?;
        store(&mut unit)?.take_log()?;
        expect_done(&mut unit)?;
        Ok(unit)
    }),
    ("start that is not told to write", |images| {
        let mut unit = images.running()?;
        expect_state(&mut unit, SectorState::Untold, 0)?;
        let mut early = images.test(crate::recovery::PATIENT);
        early.set_battery(FULL_BATTERY);
        early.connect()?;
        early.reach_main_loop()?;
        early.send(&WRITE_SECTOR_MESSAGE);
        early.expect_no_reset(9_000)?;
        expect_state(&mut early, SectorState::Untold, 0)?;
        early.expect_unchanged_flash()?;
        Ok(unit)
    }),
    ("write of one sector with a low battery", |images| {
        let mut unit = told(images, 564)?;
        begin(&mut unit)?;
        unit.expect_no_reset(SOON)?;
        expect_state(&mut unit, SectorState::LowBattery, 0)?;
        expect_no_operation(&mut unit)?;
        Ok(unit)
    }),
    ("write of one sector to a chip that has changed", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        store(&mut unit)?.port.set_variant(Variant {
            identifier: [0; 3],
            ..Variant::new(1, 1)
        });
        unit.expect_no_reset(1_000)?;
        expect_state(&mut unit, SectorState::Refused, Refusal::Chip as u8)?;
        expect_no_operation(&mut unit)?;
        Ok(unit)
    }),
    (
        "write of one sector with a wrong address on the bus",
        |images| {
            let mut unit = images.connected(QUICK_TO_CLEAR)?;
            unit.set_battery(FULL_BATTERY);
            unit.exchange()?;
            unit.reach_main_loop()?;
            store(&mut unit)?.port.set_variant(Variant {
                address_fault: Some(|address| address & 0x00_ffff),
                ..Variant::new(1, 1)
            });
            tell(&mut unit)?;
            begin(&mut unit)?;
            unit.expect_no_reset(SOON)?;
            expect_state(&mut unit, SectorState::Refused, Refusal::Addresses as u8)?;
            expect_no_operation(&mut unit)?;
            Ok(unit)
        },
    ),
    ("write of one sector to a chip that stays busy", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        let variant = Variant::new(u64::MAX / 2, 1);
        store(&mut unit)?.port.set_variant(variant);
        unit.expect_driver_reset(5_000)?;
        Ok(unit)
    }),
    ("wrong numbers in the routine for one sector", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        let others = |request: u32| {
            let right = if request == 1 { 1..2 } else { 16..32 };
            let mut pairs = pairs_of_numbers();
            pairs.extend((0..=255).map(|place| (place, right.start)));
            pairs.retain(|(place, number)| *place != PLACE || !right.contains(number));
            pairs
        };
        for number in [1, 16] {
            unit.expect_no_reset(SOON)?;
            unit.call_writer((PLACE, number), others, Refusal::Address as u32)?;
        }
        expect_done(&mut unit)?;
        Ok(unit)
    }),
    ("exception during the erase of the sector", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        unit.expect_no_reset(SOON)?;
        unit.crash_without_window(1)?;
        unit.expect_watchdog_reset(0..=*AFTER_MASKING.end())?;
        unit.connect()?;
        unit.reach_main_loop()?;
        expect_state(&mut unit, SectorState::Untold, 0)?;
        Ok(unit)
    }),
];

/// Tells a build to write, and returns it after the reset.
fn told(images: &Images<'_>, battery: u16) -> Result<Unit, String> {
    let mut unit = images.connected(QUICK_TO_CLEAR)?;
    unit.set_battery(battery);
    unit.exchange()?;
    unit.reach_main_loop()?;
    unit.expect_record(0, NO_REASON)?;
    tell(&mut unit)?;
    Ok(unit)
}

fn tell(unit: &mut Unit) -> Result<(), String> {
    unit.send(&WRITE_SECTOR_MESSAGE);
    unit.expect_watchdog_reset(AFTER_MASKING)?;
    unit.connect()?;
    unit.reach_main_loop()
}

/// Lets the build clear the count of starts, after which it writes.
fn begin(unit: &mut Unit) -> Result<(), String> {
    expect_state(unit, SectorState::Waiting, 0)?;
    store(unit)?.allow_writes();
    unit.expect_answer(answer(WATCHDOG_RESET, 1, NO_REASON))
}

fn ask(unit: &mut Unit) -> Result<SectorAnswer, String> {
    unit.expect_silent_host_side()?;
    unit.send(&SECTOR_MESSAGE);
    unit.expect_no_reset(500)?;
    let messages = unit.take_messages();
    let [message] = messages.as_slice() else {
        return Err(format!("expected one answer, found {messages:02x?}"));
    };
    let answer = message
        .first_chunk()
        .filter(|chunk| chunk.len() == message.len())
        .and_then(|message| SectorAnswer::from_message(*message));
    answer.ok_or_else(|| format!("{message:02x?} is no answer about the sector"))
}

fn expect_state(unit: &mut Unit, state: SectorState, refusal: u8) -> Result<(), String> {
    let answer = ask(unit)?;
    if (answer.state, answer.refusal, answer.operations) == (state, refusal, 0) {
        Ok(())
    } else {
        Err(format!(
            "expected {state:?} with {refusal}, found {answer:?}"
        ))
    }
}

fn expect_no_operation(unit: &mut Unit) -> Result<(), String> {
    match store(unit)?.port.operations() {
        0 => Ok(()),
        count => Err(format!("the chip has begun {count} operations")),
    }
}

/// Waits for the end, and compares the commands with those of one erase and 16 pages.
fn expect_done(unit: &mut Unit) -> Result<(), String> {
    let mut answer = ask(unit)?;
    for _ in 0..2 * LONGEST_WRITE_S {
        if answer.state != SectorState::Writing {
            break;
        }
        answer = ask(unit)?;
    }
    let store = store(unit)?;
    let changes: Vec<_> = store
        .take_log()?
        .into_iter()
        .filter(|command| command.has_effect)
        .map(|command| (command.code, command.address))
        .collect();
    let pages = (0..16).map(|page| (0x02, Some(SECTOR + page * PAGE)));
    let expected: Vec<_> = core::iter::once((0x20, Some(SECTOR)))
        .chain(pages)
        .collect();
    if changes != expected {
        return Err(format!("the commands are {changes:x?}, {answer:?}"));
    }
    let sector = store.test_sector();
    let is_written = !sector.iter().all(|byte| *byte == sector[0]);
    let is_whole = (answer.state, answer.operations) == (SectorState::Done, OPERATIONS);
    if is_whole && is_written && answer.crc == crc32(sector.iter()) {
        Ok(())
    } else {
        Err(format!("the write ended with {answer:?}"))
    }
}
