use vave_hal::{
    Refusal,
    simulated::{Extent, Variant},
};
use vave_project::SaveError;

use crate::{
    device::{SimulatedDevice, USUAL_STATUS, VARIANT},
    unit::{Unit, project},
};

fn unit_with(variant: Variant) -> Unit {
    let mut unit = Unit::new();
    unit.device().port.set_variant(variant);
    unit
}

fn has_changed(unit: &mut Unit) -> bool {
    let log = unit.take_log();
    log.iter()
        .any(|command| matches!(command.code, 0x02 | 0x20))
}

/// After a reset of the cores in a save, the chip still protects the boot area. The first test
/// on a device protects the whole chip.
#[test]
fn a_start_brings_the_usual_status_back() {
    for left in [0x6c, 0x18] {
        let mut device = SimulatedDevice::new();
        device.port.set_status([left, 0x02]);
        let mut unit = Unit::start(device);
        assert_eq!(unit.flash().fault(), None);
        assert_eq!(unit.device().port.status(), USUAL_STATUS);
        assert!(!unit.device().has_writer);
        unit.save(0, &project("A", 0)).unwrap();
    }
}

#[test]
fn a_chip_that_ignores_the_protection_gets_no_write() {
    let mut unit = unit_with(Variant {
        ignores_status: true,
        ..VARIANT
    });
    assert_eq!(unit.save(0, &project("A", 0)), Err(SaveError::FlashRefused));
    assert_eq!(unit.last_refusal(), Some(Refusal::Protection));
    assert!(!has_changed(&mut unit) && unit.device().has_window());
}

/// The window cannot work without the bit for four lines.
#[test]
fn a_lost_bit_for_four_lines_comes_back_before_the_window() {
    let variant = Variant {
        loses_quad: true,
        ..VARIANT
    };
    let mut unit = unit_with(variant);
    assert_eq!(unit.save(0, &project("A", 0)), Err(SaveError::FlashRefused));
    assert_eq!(unit.last_refusal(), Some(Refusal::Protection));
    assert_eq!(unit.device().port.status(), USUAL_STATUS);
    assert!(!has_changed(&mut unit) && unit.device().has_window());

    let mut unit = unit_with(Variant {
        keeps_quad_lost: true,
        ..variant
    });
    assert!(unit.save(0, &project("A", 0)).is_err());
    assert!(unit.device().has_reset && !unit.device().has_window());
}

/// With a permission that is left, the write of the status could be permanent.
#[test]
fn a_permission_that_stays_prevents_the_write_of_the_status() {
    let mut unit = unit_with(Variant {
        keeps_permission: true,
        ..VARIANT
    });
    unit.device().port.set_status([0x02, 0x02]);
    assert_eq!(unit.save(0, &project("A", 0)), Err(SaveError::FlashRefused));
    assert_eq!(unit.last_refusal(), Some(Refusal::Status));
    let log = unit.take_log();
    assert!(
        !log.iter()
            .any(|command| matches!(command.code, 0x01 | 0x50))
    );

    let mut unit = Unit::new();
    unit.device().port.set_status([0x02, 0x02]);
    unit.save(0, &project("A", 0)).unwrap();
    assert_eq!(unit.device().port.stored_status(), USUAL_STATUS);
}

#[test]
fn a_lost_protection_stops_the_next_operation() {
    for operations in 1..12 {
        let mut unit = unit_with(Variant {
            protected_operations: Some(operations),
            ..VARIANT
        });
        let begun = unit.device().port.operations();
        assert_eq!(unit.save(0, &project("A", 0)), Err(SaveError::FlashRefused));
        assert_eq!(unit.last_refusal(), Some(Refusal::Protection));
        assert_eq!(unit.device().port.operations(), begun + operations);
        unit.take_log();
        unit.device().port.set_variant(VARIANT);
        unit.restart(|device| device.restart(Extent::Full));
        unit.save(0, &project("A", 0)).unwrap();
    }
}
