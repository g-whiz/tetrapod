//! The scenarios in which a build looks at the flash chip at its start.

use vave_hal::{Facts, Refusal, simulated::Variant, store_range::STORE};
use vave_recovery::{FLASH_MESSAGE, FlashAnswer};

use crate::{
    bus::FLASH_CONTROL,
    recovery::{
        AFTER_MASKING, Images, MESSAGE, NO_REASON, PATIENT, Scenario, answer, enters_download_mode,
        starts_normally,
    },
    store_board::{StoreBoard, WrongControl},
    unit::{Unit, WATCHDOG_RESET},
};

/// How often a start reads the chip.
const LOOKS: u8 = 16;
/// The first pages of the five places, all erased.
const ERASED_PAGES_CRC: u32 = 0x94af_80bc;
/// What a broken bus makes of an address.
type Fault = fn(u32) -> u32;

const FACTS: Facts = Facts::fm1(0);
/// The bit of the control word that shows a transfer of the controller.
const BUSY_CONTROLLER: u32 = 1 << 31;
/// The commands that read the identifier, the status, the five places, and the four addresses
/// of the application.
const COMMANDS_PER_LOOK: usize = 12;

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
        let cases: [Case; 8] = [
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
            (Refusal::Chip, |store| {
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
            (Refusal::Controller, |store| {
                store.set_control(FACTS.control ^ 1 << 16);
            }),
            (Refusal::Busy, |store| {
                let busy = FACTS.control | BUSY_CONTROLLER;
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
        let faults: [(Refusal, Fault); 8] = [
            (Refusal::Window, |address| address.swap_bytes() >> 8),
            (Refusal::Window, |address| address << 1),
            (Refusal::Window, |address| address << 8 & 0xff_ffff | 0xff),
            (Refusal::Window, |address| {
                address & 0xff_0000 | address >> 8 & 0xffff
            }),
            (Refusal::Window, |address| address & 0x00_ffff),
            (Refusal::Addresses, |address| address ^ 1),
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
        for (bytes, looks) in [
            (0, 0),
            (3, 0),
            (40, 0),
            (700, 0),
            (1_400, 0),
            (2_300, 0),
            (3_000, 1),
        ] {
            let mut unit = images.test(PATIENT);
            store(&mut unit)?.port.fail_after(Some(bytes));
            let mut unit = starts_normally(unit)?;
            unit.reach_main_loop()?;
            let found = ask(&mut unit)?;
            if (found.refusal, found.looks) != (Refusal::Bus as u8, looks) {
                return Err(format!("expected a refusal of the bus, found {found:?}"));
            }
            unit.expect_unchanged_flash()?;
            last = Some(unit);
        }
        last.ok_or_else(|| "no case".to_owned())
    }),
    ("flash chip that changes after the first look", |images| {
        let mut unit = end_first_look(images)?;
        let board = store(&mut unit)?;
        board.change_byte(STORE.start, 0x7f);
        board.wrong_control = Some(WrongControl {
            bits: BUSY_CONTROLLER,
            reads: 2,
        });
        let mut unit = starts_normally(unit)?;
        unit.reach_main_loop()?;
        let found = ask(&mut unit)?;
        let expected = FlashAnswer {
            looks: LOOKS,
            differences: LOOKS - 1,
            controls: [FACTS.control, FACTS.control | BUSY_CONTROLLER],
            blank_places: 0b1_1111,
            identifier: FACTS.identifier,
            status: FACTS.status,
            pages_crc: ERASED_PAGES_CRC,
            longest_ticks: found.longest_ticks,
            address_matches: 0b1111,
            ..FlashAnswer::default()
        };
        expect(found, expected)?;

        let other = [0x85, 0x60, 0x14];
        let mut unit = end_first_look(images)?;
        store(&mut unit)?.port.set_variant(Variant {
            identifier: other,
            ..Variant::new(1, 1)
        });
        let mut unit = starts_normally(unit)?;
        unit.reach_main_loop()?;
        let found = ask(&mut unit)?;
        let (refusal, looks) = (Refusal::Chip as u8, 1);
        if (found.refusal, found.looks, found.identifier) == (refusal, looks, other) {
            Ok(unit)
        } else {
            Err(format!("the chip that has changed gives {found:?}"))
        }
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

/// The scenarios of a build that also looks beside the running second processor. A build that
/// writes the sector never turns the flash window off while that one runs.
pub(crate) const BESIDE_SCENARIOS: &[Scenario] = &[
    (
        "exception of the second processor while the flash window is off",
        |images| {
            let mut unit = images.test(PATIENT);
            unit.crash_cpu1_without_window()?;
            let mut unit = starts_normally(unit)?;
            unit.reach_main_loop()?;
            let found = ask(&mut unit)?;
            if found.refusal == Refusal::SecondProcessor as u8 {
                Ok(unit)
            } else {
                Err(format!(
                    "the look beside a stopped processor gives {found:?}"
                ))
            }
        },
    ),
    (
        "flash chip that changes beside the second processor",
        |images| {
            let mut unit = images.test(PATIENT);
            let first = COMMANDS_PER_LOOK * usize::from(LOOKS);
            unit.run_until_store(|store| !store.is_window_off() && store.log.len() > first)?;
            store(&mut unit)?.port.set_variant(Variant {
                identifier: [0x85, 0x60, 0x14],
                ..Variant::new(1, 1)
            });
            let mut unit = starts_normally(unit)?;
            unit.reach_main_loop()?;
            let found = ask(&mut unit)?;
            if (found.refusal, found.looks) == (Refusal::Chip as u8, LOOKS) {
                Ok(unit)
            } else {
                Err(format!("the chip that has changed late gives {found:?}"))
            }
        },
    ),
];

pub(crate) fn store(unit: &mut Unit) -> Result<&mut StoreBoard, String> {
    unit.bus().store_board()
}

fn ask(unit: &mut Unit) -> Result<FlashAnswer, String> {
    let message = unit.ask(&FLASH_MESSAGE, 20)?;
    let answer = message.as_slice().try_into().ok();
    answer
        .and_then(FlashAnswer::from_message)
        .ok_or_else(|| format!("{message:02x?} is no answer about the flash chip"))
}

/// Runs a start until its first look has read everything and the window is on again.
fn end_first_look(images: &Images<'_>) -> Result<Unit, String> {
    let mut unit = images.test(PATIENT);
    unit.run_until_store(|store| !store.is_window_off() && store.log.len() >= COMMANDS_PER_LOOK)?;
    Ok(unit)
}

fn expect(answer: FlashAnswer, expected: FlashAnswer) -> Result<(), String> {
    if answer == expected {
        Ok(())
    } else {
        Err(format!("the look gives {answer:?}, expected {expected:?}"))
    }
}
