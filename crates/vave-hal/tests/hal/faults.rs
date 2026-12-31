use vave_hal::{
    simulated::{Extent, Variant, fill_with_an_old_update, fill_with_noise, find_misuse},
    store_range::STORE,
};

use crate::{
    device::{SimulatedDevice, VARIANT},
    unit::{Unit, project},
};

/// Starts again after a reset of the cores, and checks that the project is still there.
fn check_after_reset(mut unit: Unit) {
    let device = unit.device();
    assert!(
        device.has_reset && !device.has_window(),
        "the window came back"
    );
    assert_eq!(device.settings.port_d.0 & 1, 1, "the chip stays selected");
    let log = core::mem::take(&mut device.log);
    assert_eq!(find_misuse(&log, true), None);
    unit.restart(|mut device| {
        device.port.set_variant(VARIANT);
        device.restart_cores()
    });
    assert_eq!(unit.flash().fault(), None);
    assert!(matches!(unit.load(0).as_deref(), Some("Old" | "New")));
    unit.save(0, &project("Next", 40)).unwrap();
    assert_eq!(unit.load(0).as_deref(), Some("Next"));
    assert!(unit.device().is_untouched_outside());
}

fn unit_with_project() -> Unit {
    let mut unit = Unit::new();
    unit.save(0, &project("Old", 30)).unwrap();
    unit.take_log();
    unit
}

/// The stock firmware used parts of the store. Whatever it left there counts as free.
#[test]
fn old_data_of_other_firmware_is_no_project() {
    let whole = STORE;
    for fill in [fill_with_noise, fill_with_an_old_update] {
        for parts in [
            vec![whole.clone()],
            vec![0xe_a000..0xf_2000, 0xf_a000..0xf_e000],
        ] {
            let mut device = SimulatedDevice::new();
            for part in parts {
                let [start, end] = [part.start, part.end].map(|at| usize::try_from(at).unwrap());
                fill(&mut device.memory[start..end]);
            }
            let old = device.memory.clone();
            let mut unit = Unit::start(device.restart(Extent::Full));
            assert_eq!(unit.flash().fault(), None);
            assert!((0..4).all(|slot| unit.load(slot).is_none()));
            assert!(unit.device().memory == old, "a start changes the flash");
            for (slot, name) in (0..).zip(["A", "B", "C", "D"]) {
                unit.save(slot, &project(name, 512)).unwrap();
            }
            unit.save(1, &project("New", 30)).unwrap();
            unit.delete(2).unwrap();
            unit.restart(|device| device.restart(Extent::Full));
            let found: Vec<_> = (0..4).map(|slot| unit.load(slot)).collect();
            let names = [Some("A"), Some("New"), None, Some("D")];
            assert_eq!(found, names.map(|name| name.map(str::to_owned)));
            assert!(unit.device().is_untouched_outside());
        }
    }
}

#[test]
fn a_chip_that_stays_busy_is_reset_before_the_cores() {
    let variants = [
        (
            0x02,
            Variant {
                program_time: None,
                ..VARIANT
            },
        ),
        (
            0x20,
            Variant {
                erase_time: None,
                ..VARIANT
            },
        ),
    ];
    for (code, variant) in variants {
        for has_timer in [true, false] {
            let mut unit = unit_with_project();
            unit.flash().open().unwrap();
            unit.device().port.set_variant(variant);
            unit.device().stops_timer_in = (!has_timer).then_some(code);
            assert!(unit.save(0, &project("New", 30)).is_err());
            let log = &unit.device().log;
            let end: Vec<u8> = log
                .iter()
                .rev()
                .take(2)
                .map(|command| command.code)
                .collect();
            assert_eq!(end, [0x99, 0x66]);
            let last = log.iter().rev().find(|command| command.has_effect).unwrap();
            assert_eq!(last.code, code);
            check_after_reset(unit);
        }
    }
}

/// Lets the bus fail at each byte of the first operations of a save. An error before the first
/// byte that can change something gives the window back, and every later one resets the cores.
#[test]
fn a_bus_that_fails_in_a_save_stops_the_driver_or_the_cores() {
    let mut resets = 0;
    let mut refusals = 0;
    for bytes in (0..60).chain((60..700).step_by(45)) {
        let mut unit = unit_with_project();
        unit.device().port.fail_after(Some(bytes));
        let result = unit.save(0, &project("New", 0));
        assert!(result.is_err(), "{bytes}");
        let device = unit.device();
        if device.has_reset {
            resets += 1;
            check_after_reset(unit);
            continue;
        }
        refusals += 1;
        assert!(device.has_window() && !device.has_writer);
        assert_eq!(device.settings.port_d.0 & 1, 1);
        device.port.fail_after(None);
        unit.take_log();
        let is_stopped = unit.save(0, &project("New", 0)).is_err();
        assert!(
            is_stopped && unit.take_log().is_empty(),
            "the driver goes on"
        );
        assert_eq!(unit.load(0).as_deref(), Some("Old"));
        unit.restart(|device| device.restart(Extent::Full));
        unit.save(0, &project("New", 0)).unwrap();
    }
    assert!(resets > 40 && refusals > 3, "{resets} {refusals}");
}

/// A bus that always answers with the same byte would show a chip that is ready, or one that
/// never is.
#[test]
fn a_chip_that_answers_wrongly_during_a_save_resets_the_cores() {
    for answer in [0x00, 0x02, 0xff] {
        for operation in 1..6 {
            let mut unit = unit_with_project();
            let begun = unit.device().port.operations();
            unit.device().port.set_variant(Variant {
                stuck_answer: Some((begun + operation, answer)),
                ..VARIANT
            });
            assert!(unit.save(0, &project("New", 30)).is_err());
            let port = &unit.device().port;
            assert_eq!(port.operations(), begun + operation, "{answer:#x}");
            check_after_reset(unit);
        }
    }
}

/// The store reads everything back, so a chip that changes nothing cannot lose a project.
#[test]
fn a_chip_that_changes_nothing_keeps_the_old_project() {
    let mut unit = unit_with_project();
    unit.device().port.set_variant(Variant {
        is_worn: true,
        ..VARIANT
    });
    assert!(unit.save(0, &project("New", 30)).is_err());
    assert!(!unit.device().has_reset);
    unit.device().port.set_variant(VARIANT);
    unit.restart(|device| device.restart(Extent::Full));
    assert_eq!(unit.load(0).as_deref(), Some("Old"));
    assert!(unit.device().is_untouched_outside());
}

#[test]
fn a_controller_that_stays_wrong_resets_the_cores() {
    let mut unit = unit_with_project();
    unit.device().wrong_after_write = Some((1, u32::MAX));
    assert!(unit.save(0, &project("New", 0)).is_err());
    let device: &mut SimulatedDevice = unit.device();
    assert!(device.has_reset);
    assert_eq!(device.resets, 1);
}
