//! The scenarios in which a build looks at the flash chip at its start.

use vave_hal::{Facts, Refusal, simulated::Variant};
use vave_recovery::{FLASH_MESSAGE, FlashAnswer};

use crate::{
    recovery::{
        AFTER_MASKING, MESSAGE, NO_REASON, PATIENT, Scenario, answer, enters_download_mode,
        starts_normally,
    },
    store_board::{FLASH_CONTROL, StoreBoard},
    unit::{Unit, WATCHDOG_RESET},
};

/// How often a start reads the chip.
const LOOKS: u8 = 16;
/// The first pages of the five places, all erased.
const ERASED_PAGES_CRC: u32 = 0x94af_80bc;
const FACTS: Facts = Facts::fm1(0);

/// A fault of the chip, and the reason with which the build then stops its looks.
type Case = (Refusal, fn(&mut StoreBoard));

pub(crate) const SCENARIOS: &[Scenario] = &[
    ("look at the flash chip", |images| {
        let mut unit = starts_normally(images.test(PATIENT))?;
        unit.reach_main_loop()?;
        let found = ask(&mut unit)?;
        let expected = FlashAnswer {
            refusal: 0,
            looks: LOOKS,
            differences: 0,
            blank_places: 0b1_1111,
            identifier: FACTS.identifier,
            status: FACTS.status,
            controls: [FACTS.control; 2],
            pages_crc: ERASED_PAGES_CRC,
            longest_ticks: found.longest_ticks,
            address_matches: 0b1111,
        };
        expect(found, expected)?;
        if found.longest_ticks == 0 {
            return Err("the longest look took no time".to_owned());
        }
        let store = store(&mut unit)?;
        if store.log.len() < 100 {
            return Err(format!(
                "the chip got only {} commands from {LOOKS} looks",
                store.log.len()
            ));
        }
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    ("flash chip with a fault at the look", |images| {
        let cases: [Case; 7] = [
            (Refusal::Chip, |store| {
                store.port.set_variant(Variant {
                    identifier: [0x85, 0x60, 0x14],
                    ..Variant::new(1, 1)
                });
            }),
            (Refusal::Chip, |store| {
                store.port.set_variant(Variant {
                    stuck_answer: Some((0, 0x00)),
                    ..Variant::new(1, 1)
                });
            }),
            (Refusal::Bus, |store| {
                store.port.set_variant(Variant {
                    stuck_answer: Some((0, 0xff)),
                    ..Variant::new(1, 1)
                });
            }),
            (Refusal::Status, |store| {
                store.port.set_status([0x04, 0x02]);
            }),
            (Refusal::Status, |store| {
                store.port.set_status([0x00, 0x00]);
            }),
            (Refusal::Window, |store| store.ignores_plain_range = true),
            (Refusal::Busy, |store| {
                let busy = FACTS.control | 1 << 31;
                store.fixed.insert(FLASH_CONTROL, busy);
            }),
        ];
        let mut last = None;
        for (refusal, change) in cases {
            let mut unit = images.test(PATIENT);
            change(store(&mut unit)?);
            let status = store(&mut unit)?.port.status();
            let mut unit = starts_normally(unit)?;
            unit.reach_main_loop()?;
            let found = ask(&mut unit)?;
            if (found.refusal, found.looks) != (refusal as u8, 0) {
                return Err(format!("expected the refusal {refusal}, found {found:?}"));
            }
            if refusal == Refusal::Status && found.status != status {
                return Err(format!("the status {status:x?} is not in {found:?}"));
            }
            unit.expect_unchanged_flash()?;
            last = Some(unit);
        }
        last.ok_or_else(|| "no case".to_owned())
    }),
    ("wrong address on the flash bus at the look", |images| {
        let faults: [(Refusal, fn(u32) -> u32); 6] = [
            (Refusal::Window, |address| address.swap_bytes() >> 8),
            (Refusal::Window, |address| address << 1),
            (Refusal::Window, |address| address & 0x00_ffff),
            (Refusal::Window, |address| address ^ 1),
            (Refusal::Addresses, |address| address & !(1 << 12)),
            (Refusal::Addresses, |address| address | 1 << 19),
        ];
        let mut last = None;
        for (refusal, fault) in faults {
            let mut unit = images.test(PATIENT);
            store(&mut unit)?.port.set_variant(Variant {
                address_fault: Some(fault),
                ..Variant::new(1, 1)
            });
            let mut unit = starts_normally(unit)?;
            unit.reach_main_loop()?;
            let found = ask(&mut unit)?;
            let is_refused = (found.refusal, found.looks) == (refusal as u8, 0);
            if !is_refused || found.address_matches == 0b1111 {
                return Err(format!("expected the refusal {refusal:?}, found {found:?}"));
            }
            unit.expect_unchanged_flash()?;
            last = Some(unit);
        }
        last.ok_or_else(|| "no case".to_owned())
    }),
    ("flash bus that fails at the look", |images| {
        let mut last = None;
        for bytes in [0, 3, 40, 700, 1_400, 2_300] {
            let mut unit = images.test(PATIENT);
            store(&mut unit)?.port.fail_after(Some(bytes));
            let mut unit = starts_normally(unit)?;
            unit.reach_main_loop()?;
            let found = ask(&mut unit)?;
            if (found.refusal, found.looks) != (Refusal::Bus as u8, 0) {
                return Err(format!("expected a refusal of the bus, found {found:?}"));
            }
            unit.expect_unchanged_flash()?;
            last = Some(unit);
        }
        last.ok_or_else(|| "no case".to_owned())
    }),
    ("exception while the flash window is off", |images| {
        let mut unit = images.test(PATIENT);
        unit.crash_without_window(0)?;
        unit.expect_watchdog_reset(0..=*AFTER_MASKING.end())?;
        unit.connect()?;
        unit.expect_answer(answer(WATCHDOG_RESET, 2, NO_REASON))?;
        unit.reach_main_loop()?;
        let found = ask(&mut unit)?;
        if (found.refusal, found.looks) == (0, LOOKS) {
            Ok(unit)
        } else {
            Err(format!("the look after the reset gives {found:?}"))
        }
    }),
];

pub(crate) fn store(unit: &mut Unit) -> Result<&mut StoreBoard, String> {
    let store = unit.bus().store.as_deref_mut();
    store.ok_or_else(|| "the build does not look at the flash chip".to_owned())
}

fn ask(unit: &mut Unit) -> Result<FlashAnswer, String> {
    unit.expect_silent_host_side()?;
    unit.send(&FLASH_MESSAGE);
    unit.expect_no_reset(20)?;
    let messages = unit.take_messages();
    let [message] = messages.as_slice() else {
        return Err(format!("expected one answer, found {messages:02x?}"));
    };
    let answer = message
        .first_chunk()
        .filter(|chunk| chunk.len() == message.len())
        .and_then(|message| FlashAnswer::from_message(*message));
    answer.ok_or_else(|| format!("{message:02x?} is no answer about the flash chip"))
}

fn expect(answer: FlashAnswer, expected: FlashAnswer) -> Result<(), String> {
    if answer == expected {
        Ok(())
    } else {
        Err(format!("the look gives {answer:?}, expected {expected:?}"))
    }
}
