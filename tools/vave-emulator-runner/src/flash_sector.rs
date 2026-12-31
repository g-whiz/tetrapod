//! The scenarios in which a build writes one sector of the flash after a command of the host.

use core::{cell::Cell, num::NonZeroU32};

use vave_hal::{
    Refusal,
    simulated::{ERASE_REQUEST, Variant},
    store_range::TEST_SECTOR,
};
use vave_project::{PLACE_BYTES, Project, ProjectSlot, crc32, write_copy};
use vave_recovery::{SECTOR_MESSAGE, SectorAnswer, SectorState, WRITE_SECTOR_MESSAGE};

use crate::{
    board::Board,
    flash_look::store,
    recovery::{
        AFTER_MASKING, Images, MASK_AND_STOP, NO_REASON, QUICK_TO_CLEAR, REC, Scenario, answer,
        starts_again,
    },
    store::pairs_of_numbers,
    store_board::{index, store_places},
    unit::{FULL_BATTERY, LOW_BATTERY, Unit, WATCHDOG_RESET},
};

const SECTOR: u32 = TEST_SECTOR.start;
const PLACE: u32 = 3;
const PAGE: u32 = 0x100;
const OPERATIONS: u8 = 17;
const TICKS_PER_MS: u32 = 24_000;
/// An erase of 400 ms, and pages of 3 ms.
const SLOW_CHIP: Variant = Variant::new(96_000_000, 720_000);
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
        let answer = ask(&mut unit)?;
        let times = [answer.erase_ticks, answer.longest_page_ticks];
        let [erase, page] = times.map(|ticks| ticks / TICKS_PER_MS);
        if (400..=410).contains(&erase) && (3..=5).contains(&page) {
            Ok(unit)
        } else {
            Err(format!("the slow chip took {erase} ms and {page} ms"))
        }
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
        let mut unit = told(images, LOW_BATTERY)?;
        begin(&mut unit)?;
        unit.expect_no_reset(SOON)?;
        expect_state(&mut unit, SectorState::LowBattery, 0)?;
        expect_no_operation(&mut unit)?;
        Ok(unit)
    }),
    ("write of one sector of a stored project", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        let mut copy = [0; PLACE_BYTES];
        let slot = ProjectSlot::new(0).map_err(|error| error.to_string())?;
        if !write_copy(&Project::new(), slot, NonZeroU32::MIN, &mut copy) {
            return Err("the project does not fit in a place".to_owned());
        }
        let place = store_places().start + index(PLACE) * PLACE_BYTES;
        store(&mut unit)?.hold(place, &copy);
        begin(&mut unit)?;
        unit.expect_no_reset(1_000)?;
        expect_state(&mut unit, SectorState::Refused, Refusal::Project as u8)?;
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
            let mut unit = ready(images, FULL_BATTERY)?;
            store(&mut unit)?.port.set_variant(Variant {
                address_fault: Some(|address| address | 1 << 19),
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
        expect_interrupted(unit, 0)
    }),
    ("write of one sector that ends after some pages", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        while store(&mut unit)?.port.operations() < 3 {
            unit.expect_no_reset(SOON)?;
        }
        let variant = Variant::new(1, u64::MAX / 2);
        store(&mut unit)?.port.set_variant(variant);
        unit.expect_driver_reset(5_000)?;
        expect_interrupted(unit, 3)
    }),
    ("wrong numbers in the routine for one sector", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        let others = |request: u32| {
            let right = if request == ERASE_REQUEST {
                1..2
            } else {
                16..32
            };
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
        expect_interrupted(unit, 0)
    }),
    ("order to write before a start with REC held", |images| {
        let mut unit = ready(images, FULL_BATTERY)?;
        unit.send(&WRITE_SECTOR_MESSAGE);
        unit.expect_watchdog_reset(AFTER_MASKING)?;
        let now = unit.ms();
        unit.press_rec_at(now);
        unit.release_rec_at(now + 1_200);
        unit.expect_download_mode(1_000..=1_100, Some(REC))?;
        unit.expect_no_reset(200)?;
        let mut unit = starts_again(unit, REC)?;
        unit.reach_main_loop()?;
        expect_no_write(&mut unit)?;
        Ok(unit)
    }),
    (
        "start that is prepared and gets no order to write",
        |images| {
            let mut unit = told(images, FULL_BATTERY)?;
            expect_state(&mut unit, SectorState::Prepared, 0)?;
            expect_no_write(&mut unit)?;
            unit.send_command(MASK_AND_STOP);
            unit.expect_watchdog_reset(AFTER_MASKING)?;
            unit.connect()?;
            unit.reach_main_loop()?;
            expect_state(&mut unit, SectorState::Untold, 0)?;
            expect_no_write(&mut unit)?;
            Ok(unit)
        },
    ),
    ("write of one sector to a worn chip", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        store(&mut unit)?.port.set_variant(Variant {
            is_worn: true,
            ..Variant::new(48_000, 12_000)
        });
        begin(&mut unit)?;
        let answer = end_of_write(&mut unit)?;
        if (answer.state, answer.operations) == (SectorState::Different, OPERATIONS) {
            Ok(unit)
        } else {
            Err(format!("the write to a worn chip ended with {answer:?}"))
        }
    }),
    ("chip that changes after some pages", |images| {
        let mut unit = told(images, FULL_BATTERY)?;
        begin(&mut unit)?;
        while store(&mut unit)?.port.operations() < 3 {
            unit.expect_no_reset(SOON)?;
        }
        store(&mut unit)?.port.set_variant(Variant {
            identifier: [0; 3],
            ..Variant::new(1, 1)
        });
        unit.expect_no_reset(1_000)?;
        expect_state_after(&mut unit, SectorState::Refused, Refusal::Chip as u8, 3)?;
        Ok(unit)
    }),
];

/// Orders the write of the sector, and lets `run` do the rest.
pub(crate) fn with_write<T>(
    image: &[u8],
    run: impl FnOnce(&mut Board) -> Result<T, String>,
) -> Result<T, String> {
    let boots = Cell::default();
    let mut unit = told(&Images::new(image, image, &boots), FULL_BATTERY)?;
    begin(&mut unit)?;
    run(unit.board())
}

/// Expects that a start after an interrupted write tells how many operations had ended, and
/// that the start does not write.
fn expect_interrupted(mut unit: Unit, operations: u8) -> Result<Unit, String> {
    unit.connect()?;
    unit.reach_main_loop()?;
    expect_state_after(&mut unit, SectorState::Interrupted, 0, operations)?;
    let before = store(&mut unit)?.port.operations();
    unit.exchange()?;
    unit.expect_no_reset(1_000)?;
    let after = store(&mut unit)?.port.operations();
    if before == after {
        Ok(unit)
    } else {
        Err(format!("the start has begun {} operations", after - before))
    }
}

/// Lets the build clear the count of starts, and expects no erase and no page after that.
fn expect_no_write(unit: &mut Unit) -> Result<(), String> {
    unit.exchange()?;
    unit.expect_no_reset(1_000)?;
    let count = unit.exchange()?.count;
    if count != 0 {
        return Err(format!("the count of starts is {count}"));
    }
    expect_no_operation(unit)?;
    unit.expect_unchanged_flash()
}

/// Returns a build that is prepared to write after a reset.
fn told(images: &Images<'_>, battery: u16) -> Result<Unit, String> {
    let mut unit = ready(images, battery)?;
    tell(&mut unit)?;
    Ok(unit)
}

/// Returns a running build whose count of starts is 0.
fn ready(images: &Images<'_>, battery: u16) -> Result<Unit, String> {
    let mut unit = images.connected(QUICK_TO_CLEAR)?;
    unit.set_battery(battery);
    unit.exchange()?;
    unit.reach_main_loop()?;
    unit.expect_record(0, NO_REASON)?;
    Ok(unit)
}

fn tell(unit: &mut Unit) -> Result<(), String> {
    unit.send(&WRITE_SECTOR_MESSAGE);
    unit.expect_watchdog_reset(AFTER_MASKING)?;
    unit.connect()?;
    unit.reach_main_loop()
}

/// Orders the write, and lets the build clear the count of starts, after which it writes.
fn begin(unit: &mut Unit) -> Result<(), String> {
    expect_state(unit, SectorState::Prepared, 0)?;
    unit.send(&WRITE_SECTOR_MESSAGE);
    expect_state(unit, SectorState::Waiting, 0)?;
    store(unit)?.allow_writes();
    unit.expect_answer(answer(WATCHDOG_RESET, 1, NO_REASON))
}

fn ask(unit: &mut Unit) -> Result<SectorAnswer, String> {
    let message = unit.ask(&SECTOR_MESSAGE, 500)?;
    let answer = message.as_slice().try_into().ok();
    answer
        .and_then(SectorAnswer::from_message)
        .ok_or_else(|| format!("{message:02x?} is no answer about the sector"))
}

fn expect_state(unit: &mut Unit, state: SectorState, refusal: u8) -> Result<(), String> {
    expect_state_after(unit, state, refusal, 0)
}

fn expect_state_after(
    unit: &mut Unit,
    state: SectorState,
    refusal: u8,
    operations: u8,
) -> Result<(), String> {
    let answer = ask(unit)?;
    if (answer.state, answer.refusal, answer.operations) == (state, refusal, operations) {
        Ok(())
    } else {
        Err(format!(
            "expected {state:?} with {refusal} after {operations}, found {answer:?}"
        ))
    }
}

/// Returns the state in which the write ends.
fn end_of_write(unit: &mut Unit) -> Result<SectorAnswer, String> {
    let mut answer = ask(unit)?;
    for _ in 0..2 * LONGEST_WRITE_S {
        if answer.state != SectorState::Writing {
            break;
        }
        answer = ask(unit)?;
    }
    Ok(answer)
}

/// Returns a byte that the build writes, calculated apart from it.
pub(crate) fn written_byte(offset: usize) -> u8 {
    let mixed = (offset * 7) ^ ((offset >> 8) * 0x35) ^ 0xa5;
    mixed.to_le_bytes()[0]
}

fn expect_no_operation(unit: &mut Unit) -> Result<(), String> {
    match store(unit)?.port.operations() {
        0 => Ok(()),
        count => Err(format!("the chip has begun {count} operations")),
    }
}

/// Waits for the end, and compares the commands with those of one erase and 16 pages.
fn expect_done(unit: &mut Unit) -> Result<(), String> {
    let answer = end_of_write(unit)?;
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
    let mut bytes = sector.iter().enumerate();
    let is_written = bytes.all(|(offset, byte)| *byte == written_byte(offset));
    let is_whole = (answer.state, answer.operations) == (SectorState::Done, OPERATIONS);
    if is_whole && is_written && answer.crc == crc32(sector) {
        Ok(())
    } else {
        Err(format!("the write ended with {answer:?}"))
    }
}
