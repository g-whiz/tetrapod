use vave_hal::{
    Refusal,
    simulated::{Command, Extent, find_misuse},
    store_range::place_address,
};
use vave_project::FlashPlace;

use crate::{
    device::{CONTROL, FACTS, SimulatedDevice, USUAL_STATUS},
    unit::{Unit, can_change, project},
};

#[test]
fn the_start_only_reads() {
    let mut unit = Unit::new();
    assert_eq!(unit.flash().fault(), None);
    let log = unit.take_log();
    assert!(!log.is_empty() && !log.iter().any(can_change));
    assert!(!unit.device().has_writer);
}

#[test]
fn a_look_tells_what_the_chip_holds() {
    let mut device = SimulatedDevice::new();
    let digits = b"123456789".iter().chain([0xff; 247].iter());
    let place = usize::try_from(place_address(FlashPlace::new(2).unwrap())).unwrap();
    for (byte, digit) in device.memory[place..].iter_mut().zip(digits) {
        *byte = *digit;
    }
    let mut unit = Unit::start(device.restart(Extent::Full));
    unit.take_log();
    for _ in 0..3 {
        unit.flash().look_again();
        let found = unit.flash().found();
        assert_eq!(found.identifier, FACTS.identifier);
        assert_eq!(found.status, USUAL_STATUS);
        assert_eq!(found.control, CONTROL);
        assert_eq!(found.blank_places, 0b1_1011);
        // Python's zlib.crc32 of the same 1280 bytes.
        assert_eq!(found.pages_crc, 0x6d94_c782);
        assert!(found.ticks > 0);
        assert!(!unit.take_log().iter().any(can_change));
    }
    unit.device().port.set_status([0x04, 0x02]);
    unit.flash().look_again();
    assert_eq!(unit.flash().found().status, [0x04, 0x02]);
    assert_eq!(unit.flash().fault(), Some(Refusal::Status));
}

#[test]
fn projects_are_saved_deleted_and_loaded() {
    let mut unit = Unit::new();
    for (number, notes) in (0..).zip([0, 40, 512, 300]) {
        unit.save(number, &project("One", notes)).unwrap();
    }
    for round in ["2nd", "3rd", "4th"] {
        for (number, notes) in (0..).zip([512, 0, 100, 511]) {
            unit.save(number, &project(round, notes)).unwrap();
            assert_eq!(unit.load(number).as_deref(), Some(round));
        }
    }
    unit.delete(1).unwrap();
    let log = unit.take_log();
    assert!(log.iter().any(can_change));
    for start in [SimulatedDevice::restart_cores, |device: SimulatedDevice| {
        device.restart(Extent::Full)
    }] {
        unit.restart(start);
        assert_eq!(unit.flash().fault(), None);
        for number in 0..4 {
            let name = (number != 1).then_some("4th");
            assert_eq!(unit.load(number).as_deref(), name);
        }
    }
    let device = unit.device();
    assert!(device.is_untouched_outside());
    assert_eq!(device.port.stored_status(), USUAL_STATUS);
}

#[test]
fn a_command_that_writes_a_status_register_is_a_misuse() {
    for code in [0x01, 0x11, 0x31, 0x50] {
        let command = Command {
            code,
            bytes: 2,
            address: None,
            has_effect: false,
            status: USUAL_STATUS,
        };
        assert!(find_misuse(&[command], false).is_some(), "{code:#x}");
        assert!(find_misuse(&[command], true).is_some(), "{code:#x}");
    }
}

/// A reset can come between the permission to write and the write.
#[test]
fn a_permission_that_is_left_does_not_stop_the_store() {
    let mut device = SimulatedDevice::new();
    device.port.set_status([0x02, 0x02]);
    let mut unit = Unit::start(device);
    assert_eq!(unit.flash().fault(), None);
    unit.save(0, &project("A", 0)).unwrap();
    assert_eq!(unit.device().port.status(), USUAL_STATUS);
}

#[test]
fn the_routine_lies_in_ram_only_during_a_save() {
    let mut unit = Unit::new();
    assert!(!unit.device().has_writer);
    unit.flash().open().unwrap();
    assert!(unit.device().has_writer);
    unit.flash().close();
    assert!(!unit.device().has_writer);
}

/// Cuts the power in each erase and each program of a save and of a deletion, before, in the
/// middle of, and after its effect.
#[test]
fn a_loss_of_power_leaves_the_old_or_the_new_version() {
    let mut first = Unit::new();
    for number in 0..4 {
        first.save(number, &project("Old", 20)).unwrap();
    }
    let start = first.device().clone();
    for is_deletion in [false, true] {
        for extent in [Extent::None, Extent::Half, Extent::Full] {
            for operation in 1.. {
                let mut unit = Unit::start(start.clone().restart(Extent::Full));
                unit.device().loses_power_in = Some(operation);
                if is_deletion {
                    unit.delete(2).unwrap();
                } else {
                    unit.save(2, &project("New", 512)).unwrap();
                }
                if unit.device().lost.is_none() {
                    assert!(operation > 2, "nothing was cut");
                    break;
                }
                unit.restart(|device| device.restart(extent));
                assert_eq!(unit.flash().fault(), None);
                let name = unit.load(2);
                let new = (!is_deletion).then_some("New");
                assert!(name.as_deref() == Some("Old") || name.as_deref() == new);
                for other in [0, 1, 3] {
                    assert_eq!(unit.load(other).as_deref(), Some("Old"));
                }
                unit.save(2, &project("Next", 100)).unwrap();
                assert_eq!(unit.load(2).as_deref(), Some("Next"));
            }
        }
    }
}
