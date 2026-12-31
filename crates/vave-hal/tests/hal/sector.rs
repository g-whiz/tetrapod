//! A build that writes a single sector.

use vave_hal::{Refusal, simulated::find_misuse, store_range::TEST_SECTOR};
use vave_project::{FlashError, FlashPlace, PageIndex, ProjectFlash, SectorIndex};

use crate::unit::Unit;

const PLACE: u8 = 3;
const SECTOR: u8 = 1;

/// Every other sector and page of the store counts as an address outside it.
#[test]
fn only_the_test_sector_is_erased_and_programmed() {
    let mut unit = Unit::new();
    for place in FlashPlace::all() {
        let is_place = place == FlashPlace::new(PLACE).unwrap();
        for sector in 0..4 {
            unit.flash().open().unwrap();
            let expected = is_place && sector == SECTOR;
            let result = unit.flash().erase(place, SectorIndex::new(sector).unwrap());
            check(&unit.flash().last_refusal(), result, expected);
        }
        for page in 0..64 {
            unit.flash().open().unwrap();
            let expected = is_place && page / 16 == SECTOR;
            let page = PageIndex::new(page).unwrap();
            let result = unit.flash().program(place, page, &[0; 256]);
            check(&unit.flash().last_refusal(), result, expected);
        }
    }
    let log = unit.take_log();
    assert_eq!(find_misuse(&log, false), None);
    let addresses: Vec<_> = log
        .iter()
        .filter(|command| command.has_effect)
        .map(|command| command.address.unwrap())
        .collect();
    assert_eq!(addresses.len(), 17);
    assert!(
        addresses
            .iter()
            .all(|address| TEST_SECTOR.contains(address))
    );
    let permissions = log.iter().filter(|command| command.code == 0x06).count();
    assert_eq!(permissions, addresses.len());
}

fn check(refusal: &Option<Refusal>, result: Result<(), FlashError>, is_expected: bool) {
    if is_expected {
        assert_eq!(result, Ok(()));
    } else {
        assert_eq!(result, Err(FlashError::Refused));
        assert_eq!(*refusal, Some(Refusal::Address));
    }
}

/// The routine checks the numbers again, so no wrong one leads to a command that writes.
#[test]
fn no_other_number_reaches_the_chip() {
    let mut unit = Unit::new();
    let single_bits = (0..32).map(|bit| 1 << bit);
    let places: Vec<u32> = (0..8).chain([255]).chain(single_bits.clone()).collect();
    let numbers: Vec<u32> = (0..8)
        .chain([15, 16, 31, 32, 63, 64, 255])
        .chain(single_bits)
        .collect();
    let place = FlashPlace::new(PLACE).unwrap();
    for wrong in places {
        for &number in &numbers {
            let is_erase_right = wrong == u32::from(PLACE) && number == u32::from(SECTOR);
            let is_page_right = wrong == u32::from(PLACE) && number / 16 == u32::from(SECTOR);
            unit.device().numbers = Some((wrong, number));
            if !is_erase_right {
                unit.flash().open().unwrap();
                let result = unit.flash().erase(place, SectorIndex::new(SECTOR).unwrap());
                check(&unit.flash().last_refusal(), result, false);
            }
            if !is_page_right {
                unit.flash().open().unwrap();
                let page = PageIndex::new(16 * SECTOR).unwrap();
                let result = unit.flash().program(place, page, &[0; 256]);
                check(&unit.flash().last_refusal(), result, false);
            }
        }
    }
    let changes = |code| matches!(code, 0x02 | 0x06 | 0x20);
    assert!(!unit.take_log().iter().any(|command| changes(command.code)));
    assert!(unit.device().is_untouched_outside());
}
