//! The proof that the addresses reach the chip as the driver sends them.

use vave_hal::{Refusal, StoreFlash, simulated::Variant};
use vave_project::{FlashPlace, ProjectFlash, SectorIndex};

use crate::device::{FACTS, SimulatedDevice, VARIANT};

const APPLICATION_BYTES: u32 = 0xa_3123;
const LAST: u32 = 0x4000 + APPLICATION_BYTES - 0x100;

fn device(change: impl FnOnce(&mut SimulatedDevice)) -> StoreFlash<SimulatedDevice> {
    let mut device = SimulatedDevice::new();
    device.settings.header[1] = APPLICATION_BYTES;
    change(&mut device);
    let reports = device.reports();
    StoreFlash::new(device, FACTS, reports)
}

/// What the bus makes of an address.
type Fault = fn(u32) -> u32;

fn with_fault(fault: Fault) -> StoreFlash<SimulatedDevice> {
    let mut flash = device(|_| {});
    assert_eq!(flash.fault(), None);
    flash.hardware_mut().port.set_variant(Variant {
        address_fault: Some(fault),
        ..VARIANT
    });
    flash
}

fn check_refused(mut flash: StoreFlash<SimulatedDevice>, name: &str) {
    flash.hardware_mut().log.clear();
    flash.prove_addresses();
    assert_eq!(flash.fault(), Some(Refusal::Addresses), "{name}");
    assert_ne!(flash.found().address_matches, 0b1111, "{name}");
    assert_eq!(flash.open(), Err(Refusal::Addresses));
    let (place, sector) = (FlashPlace::new(3).unwrap(), SectorIndex::new(1).unwrap());
    flash.erase(place, sector).unwrap_err();
    let mut log = flash.hardware_mut().log.iter();
    assert!(log.all(|command| command.code == 0x03), "{name}");
}

#[test]
fn right_addresses_match_and_only_the_application_is_read() {
    let mut flash = device(|_| {});
    flash.hardware_mut().log.clear();
    flash.prove_addresses();
    assert_eq!(flash.fault(), None);
    assert_eq!(flash.found().address_matches, 0b1111);
    let log = &flash.hardware_mut().log;
    let commands: Vec<_> = log
        .iter()
        .map(|command| (command.code, command.address.unwrap(), command.bytes))
        .collect();
    let expected = [0x4000, 0x5_e5c3, 0xa_1a3c, LAST].map(|address| (0x03, address, 260));
    assert_eq!(commands, expected);
    flash.open().unwrap();
}

/// Each fault of a single wire or of the order of the bits and bytes is found.
#[test]
fn wrong_addresses_stop_the_store() {
    macro_rules! check_bits {
        ($($bit:literal)*) => {$(
            check_refused(with_fault(|address| address | 1 << $bit), "a bit that is always 1");
            check_refused(with_fault(|address| address & !(1 << $bit)), "a bit that is always 0");
            check_refused(with_fault(|address| address ^ 1 << $bit), "a bit that is inverted");
        )*};
    }
    check_bits!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19);
    let faults: [(&str, Fault); 17] = [
        ("shifted to the left", |address| address << 1),
        ("shifted to the right", |address| address >> 1),
        ("the first byte lost", |address| address << 8 & 0xff_ffff),
        ("the first byte lost, and the read following", |address| {
            address << 8 & 0xff_ffff | 0xff
        }),
        ("the first byte repeated", |address| {
            address & 0xff_0000 | address >> 8 & 0xffff
        }),
        ("an extra first byte", |address| address >> 8),
        ("the first byte 0", |address| address & 0x00_ffff),
        ("the middle byte 0", |address| address & 0xff_00ff),
        ("the last byte 0", |address| address & 0xff_ff00),
        ("the order reversed", |address| address.swap_bytes() >> 8),
        ("the first two bytes swapped", |address| {
            address & 0xff | (address & 0xff00) << 8 | (address & 0xff_0000) >> 8
        }),
        ("the last two bytes swapped", |address| {
            address & 0xff_0000 | (address & 0xff) << 8 | (address & 0xff00) >> 8
        }),
        ("the bits reversed", |address| address.reverse_bits() >> 8),
        ("the bits of each byte reversed", |address| {
            address.swap_bytes().reverse_bits()
        }),
        ("every address the same", |_| 0x4000),
        ("the next byte", |address| address + 1),
        ("the page before", |address| address - 0x100),
    ];
    for (name, fault) in faults {
        check_refused(with_fault(fault), name);
    }
}

/// Without this, a blank or repeated place would match at a wrong address too.
#[test]
fn places_with_the_same_bytes_prove_nothing() {
    let mut flash = device(|device| {
        for start in [0x5_e5c3, 0xa_1a3c] {
            device.memory[start..][..256].fill(0);
        }
    });
    flash.prove_addresses();
    assert_eq!(flash.fault(), Some(Refusal::Addresses));
    assert_eq!(flash.found().address_matches, 0b1001);
}

#[test]
fn an_application_that_ends_early_proves_nothing() {
    let mut flash = device(|device| device.settings.header[1] = 0x9_db00);
    flash.prove_addresses();
    assert_eq!(flash.fault(), Some(Refusal::Application));
}

/// The code in flash cannot run while the window shows something else than before.
#[test]
fn an_application_that_does_not_come_back_resets_the_cores() {
    const SECTOR: u32 = 4_096 / 32;
    for (discards, resets) in [(1, 1), (3, 1), (7, 1), (8, 0)] {
        let mut flash = device(|_| {});
        let device = flash.hardware_mut();
        device.loses_discards_from = Some(device.discards + discards * SECTOR);
        flash.prove_addresses();
        assert_eq!(flash.hardware_mut().resets, resets, "{discards}");
    }
}

/// The code in flash cannot run while a part of the application is not descrambled.
#[test]
fn a_bus_that_fails_does_not_leave_the_application_scrambled() {
    for bytes in (0..1_100).step_by(7) {
        let mut flash = device(|_| {});
        flash.hardware_mut().port.fail_after(Some(bytes));
        flash.prove_addresses();
        let refusal = if bytes < 4 * 260 {
            Some(Refusal::Bus)
        } else {
            None
        };
        assert_eq!(flash.fault(), refusal, "{bytes}");
    }
}

/// The same holds when nothing can take the application out of the plain range again.
#[test]
fn an_application_that_stays_in_the_plain_range_resets_the_cores() {
    for probe in 0..4 {
        let mut flash = device(|_| {});
        let device = flash.hardware_mut();
        device.keeps_cache_busy_after = Some(device.window_starts + 2 * probe + 1);
        flash.prove_addresses();
        let device = flash.hardware_mut();
        assert_eq!((device.has_reset, device.resets), (true, 1), "{probe}");
    }
}
