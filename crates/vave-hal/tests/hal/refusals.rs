use vave_hal::{
    Facts, Refusal, Reporter, StoreFlash,
    simulated::{self, Command},
    store_range::STORE,
};
use vave_project::{FlashError, FlashPlace, PageIndex, ProjectFlash as _, SaveError, SectorIndex};

use crate::{
    device::{
        FACTS, HeldFault, MILLISECOND, SimulatedDevice, SpiFault, StepFault, USUAL_STATUS, VARIANT,
    },
    unit::{Unit, can_change, project},
};

/// A device that the driver must not write to, and the reason.
type Case = (Refusal, fn(&mut SimulatedDevice));

fn check_start((refusal, change): Case) {
    let mut device = SimulatedDevice::new();
    change(&mut device);
    let mut unit = Unit::start(device);
    assert_eq!(unit.flash().fault(), Some(refusal));
    assert_eq!(unit.save(0, &project("A", 0)), Err(SaveError::FlashRefused));
    assert_eq!(unit.last_refusal(), Some(refusal));
    assert!(!unit.take_log().iter().any(can_change), "{refusal}");
    let device = unit.device();
    assert!(!device.has_writer && !device.has_reset && device.has_window());
}

#[test]
fn a_device_with_a_fault_at_the_start_has_no_store() {
    let cases: [Case; 20] = [
        (Refusal::Timer, |device| device.stopped_at = Some(1)),
        (Refusal::Application, |device| {
            device.settings.header[1] = STORE.start - 0x4000 + 1;
        }),
        (Refusal::Application, |device| {
            device.settings.header[1] = 0x120;
        }),
        (Refusal::Application, |device| {
            device.settings.header[0] ^= 4;
        }),
        (Refusal::Application, |device| {
            device.settings.header[2] ^= 1;
        }),
        (Refusal::Application, |device| {
            device.settings.header[5] ^= 1;
        }),
        (Refusal::Application, |device| {
            device.settings.header[6] ^= 1;
        }),
        (Refusal::Controller, |device| device.settings.base = 0),
        (Refusal::Controller, |device| {
            device.settings.wrong_control = (0x400, 1_000);
        }),
        (Refusal::Controller, |device| {
            device.settings.wrong_control = (1 << 21, 1_000);
        }),
        (Refusal::Busy, |device| {
            device.settings.wrong_control = (1 << 31, u32::MAX);
        }),
        (Refusal::Busy, |device| device.settings.cache = 0),
        (Refusal::SecondProcessor, |device| {
            device.settings.cpu1_control = 0;
        }),
        (Refusal::CopyUnit, |device| {
            device.settings.copy_control = 0x103;
        }),
        (Refusal::ExceptionEntry, |device| {
            device.settings.exception_entry = 0x0200_1000;
        }),
        (Refusal::Processor, |device| device.settings.processor = 1),
        (Refusal::Chip, |device| {
            let identifier = [0x85, 0x60, 0x14];
            device.port.set_variant(simulated::Variant {
                identifier,
                ..VARIANT
            });
        }),
        (Refusal::Status, |device| {
            device.port.set_status([0x04, 0x02]);
        }),
        (Refusal::Status, |device| {
            device.port.set_status([0x00, 0x42]);
        }),
        (Refusal::Window, |device| {
            device.settings.ignores_plain_range = true;
        }),
    ];
    cases.into_iter().for_each(check_start);
}

/// Without the timer, the waits end by the number of looks. A fault of the bus at the start is
/// no reason for a reset, which would lead to download mode after some starts.
#[test]
fn a_bus_that_fails_at_the_start_leads_to_no_reset() {
    for bytes in (0..12).chain([500, 1_300]) {
        let mut device = SimulatedDevice::new();
        device.port.fail_after(Some(bytes));
        let mut unit = Unit::start(device);
        assert_eq!(unit.flash().fault(), Some(Refusal::Bus), "{bytes}");
        let device = unit.device();
        assert!(!device.has_reset && device.has_window());
        assert_eq!(unit.save(0, &project("A", 0)), Err(SaveError::FlashRefused));
    }
}

/// Lets one check fail during a save, takes the fault away, and saves again. The second save
/// has to use the same place as one without a fault.
fn check_save((refusal, change): Case) {
    let mut expected = Unit::new();
    expected.save(0, &project("Old", 30)).unwrap();
    expected.save(0, &project("New", 30)).unwrap();

    let mut unit = Unit::new();
    unit.save(0, &project("Old", 30)).unwrap();
    unit.take_log();
    let settings = unit.device().settings.clone();
    change(unit.device());
    assert_eq!(
        unit.save(0, &project("New", 30)),
        Err(SaveError::FlashRefused)
    );
    assert_eq!(unit.last_refusal(), Some(refusal));
    assert_eq!(unit.flash().fault(), None);
    let log = unit.take_log();
    let is_sent = |code: u8| log.iter().rposition(|command| command.code == code);
    assert_eq!((is_sent(0x02), is_sent(0x20)), (None, None));
    assert!(
        is_sent(0x06) <= is_sent(0x04),
        "{refusal} leaves a permission"
    );
    let device = unit.device();
    assert!(!device.has_writer && !device.has_reset && device.has_window());
    assert_eq!(unit.load(0).as_deref(), Some("Old"));

    unit.device().settings = settings;
    unit.device().port.set_status(USUAL_STATUS);
    unit.device().port.set_variant(VARIANT);
    unit.save(0, &project("New", 30)).unwrap();
    assert_eq!(unit.device().port.status(), USUAL_STATUS);
    assert!(
        unit.device().memory == expected.device().memory,
        "{refusal} led to another place"
    );
}

#[test]
fn a_refused_save_leaves_the_place_in_use() {
    let cases: [Case; 20] = [
        (Refusal::SecondProcessor, |device| {
            device.settings.cpu1_control = 0;
        }),
        (Refusal::CopyUnit, |device| {
            device.settings.copy_control = 0x103;
        }),
        (Refusal::ExceptionEntry, |device| {
            device.settings.exception_entry = 0x0200_1000;
        }),
        (Refusal::Sound, |device| device.settings.audio[0] = 1),
        (Refusal::Sound, |device| {
            device.settings.audio[511] = u32::MAX;
        }),
        (Refusal::Sound, |device| device.settings.audio_half = 513),
        (Refusal::Sound, |device| {
            device.settings.plays_before_gates = true;
        }),
        (Refusal::Sound, |device| {
            device.settings.audio_buffer = 0x0200_0000;
        }),
        (Refusal::Sound, |device| {
            device.settings.audio_buffer = 0x01c7_fc00;
        }),
        (Refusal::Watchdog, |device| {
            device.settings.delay_before_gates = 1_100 * MILLISECOND;
        }),
        (Refusal::Routine, |device| {
            device.settings.has_wrong_routine = true;
        }),
        (Refusal::Controller, |device| {
            device.settings.wrong_control = (1 << 21, 1_000);
        }),
        (Refusal::Busy, |device| device.settings.cache = 0),
        (Refusal::Processor, |device| device.settings.processor = 1),
        (Refusal::Status, |device| {
            device.port.set_status([0x04, 0x02]);
        }),
        (Refusal::Status, |device| {
            device.port.set_status([0x00, 0x00]);
        }),
        (Refusal::Status, |device| {
            device.port.set_variant(simulated::Variant {
                ignores_permission: true,
                ..VARIANT
            });
        }),
        (Refusal::Chip, |device| {
            device.port.set_variant(simulated::Variant {
                stuck_answer: Some((0, 0x00)),
                ..VARIANT
            });
        }),
        (Refusal::Chip, |device| {
            device.port.set_variant(simulated::Variant {
                stuck_answer: Some((0, 0xff)),
                ..VARIANT
            });
        }),
        (Refusal::Reports, |device| device.settings.reporters.clear()),
    ];
    cases.into_iter().for_each(check_save);
}

/// Every refusal can also come after some operations.
#[test]
fn a_refusal_in_the_middle_of_a_save_closes_the_flash() {
    let mut unit = Unit::new();
    unit.save(0, &project("Old", 30)).unwrap();
    for operation in 1..9 {
        unit.device().plays_in = Some(operation);
        let result = unit.save(0, &project("New", 100));
        assert_eq!(result, Err(SaveError::FlashRefused), "{operation}");
        assert_eq!(unit.last_refusal(), Some(Refusal::Sound));
        let device = unit.device();
        assert!(!device.has_writer && device.has_window());
        device.settings.audio.fill(0);
        let name = unit.load(0);
        assert!(matches!(name.as_deref(), Some("Old" | "New")), "{name:?}");
    }
    unit.take_log();
    unit.save(0, &project("New", 100)).unwrap();
    assert_eq!(unit.load(0).as_deref(), Some("New"));
}

#[test]
fn no_operation_begins_without_the_report_of_a_path() {
    let all = [
        Reporter::MainLoop,
        Reporter::Audio,
        Reporter::Usb,
        Reporter::Watchdog,
    ];
    for missing in all {
        let mut unit = Unit::new();
        let reporters = &mut unit.device().settings.reporters;
        reporters.retain(|reporter| *reporter != missing);
        // The limit of the watchdog is 1 s, and that of the others 250 ms.
        unit.device().pass(1_010 * MILLISECOND);
        assert_eq!(unit.flash().open(), Err(Refusal::Reports), "{missing:?}");
        assert!(!unit.take_log().iter().any(can_change));
    }
}

/// Returns how many erases the driver carries out, 90 ms apart, without the report of a path.
fn erases_without(missing: Reporter) -> u32 {
    let mut unit = Unit::new();
    unit.flash().open().unwrap();
    let reporters = &mut unit.device().settings.reporters;
    reporters.retain(|reporter| *reporter != missing);
    let (place, sector) = (FlashPlace::new(0).unwrap(), SectorIndex::new(0).unwrap());
    for erases in 0..20 {
        unit.device().pass(90 * MILLISECOND);
        if unit.flash().erase(place, sector).is_err() {
            assert_eq!(unit.last_refusal(), Some(Refusal::Reports), "{missing:?}");
            return erases;
        }
    }
    panic!("{missing:?} is never asked for");
}

/// An erase of the simulated chip takes less than 1 ms.
#[test]
fn some_operations_may_follow_one_feed_and_none_an_old_report() {
    for path in [Reporter::Audio, Reporter::Usb] {
        assert_eq!(erases_without(path), 0, "{path:?}");
    }
    let erases = erases_without(Reporter::Watchdog);
    assert!((9..=11).contains(&erases), "{erases}");
}

#[test]
fn a_second_processor_that_waits_is_as_good_as_one_that_is_held() {
    let save = |parked: u32| {
        let mut unit = Unit::new();
        unit.device().settings.cpu1_control = 0;
        unit.device().settings.parked = parked;
        let result = unit.save(0, &project("A", 40));
        assert_eq!(result.is_err(), unit.last_refusal().is_some());
        (result.is_ok(), unit.last_refusal())
    };
    assert_eq!(save(Facts::PARKED), (true, None));
    let refused = (false, Some(Refusal::SecondProcessor));
    for bit in 0..32 {
        assert_eq!(save(Facts::PARKED ^ 1 << bit), refused, "bit {bit}");
    }
    for parked in [0, u32::MAX, 1] {
        assert_eq!(save(parked), refused, "{parked:#x}");
    }
}

#[test]
fn without_a_word_for_it_the_second_processor_has_to_be_held() {
    let mut device = SimulatedDevice::new();
    device.settings.cpu1_control = 0;
    device.settings.parked = Facts::PARKED;
    let reports = device.reports();
    let facts = Facts {
        parking: 0,
        ..FACTS
    };
    let mut flash = StoreFlash::new(device, facts, reports);
    assert_eq!(flash.fault(), Some(Refusal::SecondProcessor));
    assert_eq!(flash.open(), Err(Refusal::SecondProcessor));
}

#[test]
fn a_late_report_leads_to_a_wait() {
    for (delay, is_in_time) in [(1, true), (90, true), (101, false)] {
        let mut unit = Unit::new();
        unit.flash().open().unwrap();
        unit.device().settings.report_delay = delay * MILLISECOND;
        let result = unit.save(0, &project("A", 0));
        assert_eq!(result.is_ok(), is_in_time, "{delay} ms");
        if !is_in_time {
            assert_eq!(unit.last_refusal(), Some(Refusal::Reports));
        }
    }
}

/// The firmware masks interrupts around such an operation, so no path can report during it.
#[test]
fn an_operation_without_a_wait_looks_at_the_reports_once() {
    use vave_hal::Hardware as _;
    let (place, sector) = (FlashPlace::new(0).unwrap(), SectorIndex::new(0).unwrap());
    let mut unit = Unit::new();
    unit.flash().open().unwrap();
    unit.flash().wait().unwrap();
    unit.flash().erase_now(place, sector).unwrap();
    unit.device().settings.report_delay = 50 * MILLISECOND;
    unit.take_log();
    let before = unit.device().ticks();
    let result = unit.flash().erase_now(place, sector);
    assert_eq!(result, Err(FlashError::Refused));
    assert_eq!(unit.last_refusal(), Some(Refusal::Reports));
    assert!(unit.device().ticks().wrapping_sub(before) < MILLISECOND);
    assert!(!unit.take_log().iter().any(can_change));

    unit.flash().open().unwrap();
    unit.flash().wait().unwrap();
    let page = PageIndex::new(0).unwrap();
    unit.flash().program_now(place, page, &[0; 256]).unwrap();
}

/// The driver looks at the reports only once before an operation, so one that comes during this
/// look must not count as old.
#[test]
fn a_report_right_after_a_look_at_the_clock_refuses_nothing() {
    let mut unit = Unit::new();
    unit.device().reports_after_clock = true;
    unit.save(0, &project("A", 0)).unwrap();
    assert_eq!(unit.last_refusal(), None);
}

#[test]
fn a_refusal_is_forgotten_when_the_flash_opens_again() {
    let mut unit = Unit::new();
    unit.device().settings.audio[0] = 1;
    unit.save(0, &project("A", 0)).unwrap_err();
    assert_eq!(unit.last_refusal(), Some(Refusal::Sound));
    unit.device().settings.audio.fill(0);
    unit.save(0, &project("A", 0)).unwrap();
    assert_eq!(unit.last_refusal(), None);
}

#[test]
fn a_closed_flash_refuses_every_write() {
    let mut unit = Unit::new();
    unit.take_log();
    let flash = unit.flash();
    let (place, sector) = (FlashPlace::new(0).unwrap(), SectorIndex::new(0).unwrap());
    assert_eq!(flash.erase(place, sector), Err(FlashError::Refused));
    let page = PageIndex::new(0).unwrap();
    assert_eq!(
        flash.program(place, page, &[0; 256]),
        Err(FlashError::Refused)
    );
    assert_eq!(flash.last_refusal(), Some(Refusal::Closed));
    assert_eq!(unit.take_log(), []);
}

/// A fault changes the numbers after the checks of the types.
#[test]
fn the_routine_refuses_numbers_outside_the_store() {
    let mut unit = Unit::new();
    let numbers = [
        0,
        3,
        4,
        5,
        6,
        63,
        64,
        255,
        256,
        1 << 16,
        1 << 26,
        1 << 31,
        u32::MAX,
    ];
    for place in numbers {
        for number in numbers {
            unit.device().numbers = Some((place, number));
            if place < 5 && number < 64 {
                continue;
            }
            let result = unit.save(0, &project("A", 0));
            assert_eq!(result, Err(SaveError::FlashRefused));
            assert_eq!(
                unit.last_refusal(),
                Some(Refusal::Address),
                "{place} {number}"
            );
        }
    }
    assert!(
        !unit
            .take_log()
            .iter()
            .any(|command| matches!(command.code, 0x02 | 0x06 | 0x20))
    );
    assert!(unit.device().is_untouched_outside());
}

/// The driver takes the address into registers twice for each byte that it sends in a write.
const HOLDS: u32 = 2;
const ERASE: u8 = 0x20;
const PROGRAM: u8 = 0x02;

/// A fault changes the address after its first check, before one of its bytes.
#[test]
fn an_address_that_changes_before_a_byte_reaches_no_chip() {
    let faults: [HeldFault; 9] = [
        |address, inverse| (address ^ 1 << 12, inverse),
        |address, inverse| (address, inverse ^ 1 << 18),
        |address, inverse| (address ^ 1 << 31, inverse),
        |_, _| (0, 0),
        |_, _| (0, !0),
        |_, _| (0xe_0000, !0xe_0000),
        |_, _| (0xe_9000, !0xe_9000),
        |_, _| (0xf_e000, !0xf_e000),
        |address, _| (address + 1, !(address + 1)),
    ];
    let mut clean = Unit::new();
    clean.save(0, &project("A", 0)).unwrap();
    let log = clean.take_log();
    let operations = log
        .iter()
        .filter(|command| matches!(command.code, ERASE | PROGRAM));
    let codes = operations.map(|command| command.code);
    let codes: Vec<u8> = codes.collect();
    let chosen = [ERASE, PROGRAM].into_iter().flat_map(|code| {
        let operation = codes.iter().position(|other| *other == code);
        let sent = 3 * u32::try_from(operation.unwrap()).unwrap();
        sent + 1..=sent + 3
    });
    let chosen: Vec<u32> = chosen.collect();
    let mut codes = Vec::new();
    for (number, fault) in (0..).zip(faults) {
        for byte in chosen.iter().copied() {
            let hold = HOLDS * byte - (number + byte) % HOLDS;
            let mut unit = Unit::new();
            let before = unit.device().holds;
            unit.device().held_fault = Some((before + hold, fault));
            let result = unit.save(0, &project("A", 0));
            assert_eq!(result, Err(SaveError::FlashRefused), "{hold}");
            assert_eq!(unit.last_refusal(), Some(Refusal::Address), "{hold}");
            let device = unit.device();
            assert_eq!(device.holds, before + HOLDS * byte);
            assert_eq!(device.port.status(), USUAL_STATUS);
            assert!(device.has_window() && !device.has_reset);
            assert!(device.is_untouched_outside());
            let log = unit.take_log();
            let [.., cut, end, look] = &log[..] else {
                panic!("the log holds {log:?}");
            };
            assert_eq!((cut.address, cut.has_effect), (None, false));
            assert_eq!(usize::try_from((byte - 1) % 3).unwrap() + 1, cut.bytes);
            assert_eq!((end.code, look.code), (0x04, 0x05));
            codes.push(cut.code);
        }
    }
    assert!(codes.contains(&0x20) && codes.contains(&0x02));
}

/// A fault moves both copies of the address to another sector in the limits, after the routine
/// has calculated the middle byte.
#[test]
fn a_byte_that_does_not_belong_to_the_checked_address_is_not_sent() {
    let mut clean = Unit::new();
    let first = clean.device().holds;
    clean.save(0, &project("A", 0)).unwrap();
    let bytes = (clean.device().holds - first) / HOLDS;
    for byte in (2..=bytes).step_by(3) {
        let mut unit = Unit::new();
        let before = unit.device().holds;
        unit.device().held_fault = Some((before + HOLDS * byte, |address, _| {
            (address + 0x1000, !(address + 0x1000))
        }));
        let result = unit.save(0, &project("A", 0));
        assert_eq!(result, Err(SaveError::FlashRefused), "{byte}");
        assert_eq!(unit.last_refusal(), Some(Refusal::Address), "{byte}");
        assert!(unit.device().is_untouched_outside());
    }
}

/// Carries out one operation on the first sector or page of the third place, and returns the
/// address of the command that the chip has carried out.
fn change_once(unit: &mut Unit, code: u8) -> Option<u32> {
    let place = FlashPlace::new(2).unwrap();
    unit.flash().open().unwrap();
    unit.take_log();
    let result = if code == ERASE {
        unit.flash().erase(place, SectorIndex::new(0).unwrap())
    } else {
        let page = PageIndex::new(0).unwrap();
        unit.flash().program(place, page, &[0; 256])
    };
    unit.flash().close();
    let log = unit.take_log();
    let mut changes = log
        .iter()
        .filter(|command| command.has_effect && matches!(command.code, ERASE | PROGRAM));
    let address = changes.next().map(|command| command.address.unwrap());
    assert!(changes.next().is_none());
    assert_eq!(address.is_some(), result.is_ok());
    if result.is_err() {
        assert_eq!(unit.last_refusal(), Some(Refusal::Address));
    }
    address
}

/// The data of the unit ends where the first sector begins, and more follows the last one.
#[test]
fn no_wrong_number_changes_anything_outside_the_store() {
    let mut unit = Unit::new();
    let numbers: Vec<u32> = (0..=6)
        .chain([
            15,
            16,
            20,
            63,
            64,
            65,
            255,
            256,
            320,
            1 << 18,
            (1 << 18) - 1,
            1 << 20,
            1 << 24,
        ])
        .chain([1 << 30, u32::MAX - 31, u32::MAX - 1, u32::MAX])
        .collect();
    for (code, count, bytes) in [(ERASE, 4, 0x1000), (PROGRAM, 64, 0x100)] {
        for place in &numbers {
            for number in &numbers {
                unit.device().numbers = Some((*place, *number));
                let is_right = *place < 5 && *number < count;
                let expected = is_right.then(|| STORE.start + place * 0x4000 + number * bytes);
                assert_eq!(change_once(&mut unit, code), expected, "{place} {number}");
            }
        }
    }
    assert!(unit.device().is_untouched_outside());
}

/// A fault puts the address of any sector of the chip in both copies, or of a page at an edge of
/// the store, or one that the chip takes for a place of it. All limits lie between two sectors. A mixture of two addresses in the store can lie in front of it or behind it.
#[test]
fn no_address_in_the_place_of_the_right_one_reaches_the_chip() {
    let mut unit = Unit::new();
    let place = STORE.start + 0x8000;
    let edges = [STORE.start, STORE.end, place];
    let edges = edges
        .into_iter()
        .flat_map(|edge| [edge - 0x100, edge + 0x100]);
    let pages = (0..0x10_0000).step_by(0x1000).chain(edges).chain([
        0x1e_a000,
        0x10e_a000,
        0x8000_0000 | STORE.start,
    ]);
    for code in [ERASE, PROGRAM] {
        for page in pages.clone() {
            for hold in 1..=3 * HOLDS {
                unit.device().held_address = Some((unit.device().holds + hold, page));
                let address = change_once(&mut unit, code);
                assert!(
                    address.is_none_or(|address| address == place),
                    "{page:#x} {hold} {address:x?}"
                );
            }
        }
    }
    assert!(unit.device().is_untouched_outside());
}

/// Erases a sector or programs a page with a fault that stops the routine, and returns the
/// commands. The cores have been reset without the window.
fn change_until_reset(code: u8, fault: impl FnOnce(&mut SimulatedDevice)) -> Vec<Command> {
    let mut unit = Unit::new();
    unit.save(0, &project("A", 0)).unwrap();
    unit.flash().open().unwrap();
    unit.take_log();
    unit.device().transfers = 0;
    fault(unit.device());
    let place = FlashPlace::new(2).unwrap();
    let result = if code == ERASE {
        unit.flash().erase(place, SectorIndex::new(0).unwrap())
    } else {
        unit.flash()
            .program(place, PageIndex::new(0).unwrap(), &[0; 256])
    };
    assert!(result.is_err());
    let device = unit.device();
    assert!(device.has_reset && !device.has_window());
    assert!(!device.port.is_busy(u64::MAX));
    assert!(device.is_untouched_outside());
    core::mem::take(&mut device.log)
}

/// The commands in front of an erase or a program: three that look at the chip, the permission,
/// and a look at the result.
const COMMANDS_BEFORE: u32 = 5;

/// The step of the last command stays, as after a jump over its reset. The chip is then not even
/// selected for the next command.
#[test]
fn a_step_that_is_not_the_first_keeps_the_chip_unselected() {
    for code in [ERASE, PROGRAM] {
        for lost in 1..=COMMANDS_BEFORE {
            let log = change_until_reset(code, |device| {
                device.step_fault = Some(StepFault::After(lost));
            });
            assert_eq!(log.len(), usize::try_from(lost).unwrap());
            assert!(log.iter().all(|command| command.code != code));
        }
    }
}

/// Chip select stays low, as after a jump over the end of a command. The next command would
/// then belong to the one before.
#[test]
fn a_chip_that_is_still_selected_gets_no_command() {
    for code in [ERASE, PROGRAM] {
        // The first time is the start of the routine, which sets the pin up.
        for kept in 2..=1 + COMMANDS_BEFORE {
            let log = change_until_reset(code, |device| device.kept_selected = Some(kept));
            assert_eq!(log.len(), usize::try_from(kept - 2).unwrap());
            assert!(log.iter().all(|command| command.code != code));
        }
    }
}

/// SPI0 still shows the end of an earlier byte. A wait for the next one would end at once, so
/// the chip gets none.
#[test]
fn a_byte_waits_until_the_end_of_the_last_one_is_forgotten() {
    for code in [ERASE, PROGRAM] {
        let log = change_until_reset(code, |device| device.spi_fault = Some(SpiFault::Finished));
        assert!(log.iter().all(|command| command.bytes == 0), "{log:?}");
    }
}

/// SPI0 is off, so the chip would never get the byte that the routine counts.
#[test]
fn a_byte_waits_until_spi0_is_on() {
    for code in [ERASE, PROGRAM] {
        let log = change_until_reset(code, |device| device.spi_fault = Some(SpiFault::Off));
        assert!(log.iter().all(|command| command.bytes == 0), "{log:?}");
    }
}

/// The bytes in front of the code of an erase or a program: 4 for the identifier, 2 for each of
/// two looks at the status, 1 for the permission, and 2 for its result.
const BYTES_BEFORE: u32 = 4 + 2 + 2 + 1 + 2;

/// The wait for a byte ends while the byte is still on its way, as after a jump over the wait.
/// No other byte follows, because SPI0 may lose it.
#[test]
fn no_byte_follows_one_that_is_on_its_way() {
    for (code, last) in [(ERASE, 4), (PROGRAM, 8)] {
        for early in 1..=BYTES_BEFORE + last {
            let log = change_until_reset(code, |device| {
                device.spi_fault = Some(SpiFault::EndsAt(early));
            });
            let sent: usize = log.iter().map(|command| command.bytes).sum();
            assert_eq!(sent, usize::try_from(early).unwrap(), "{log:?}");
        }
    }
}

/// A byte that was not sent ends the routine at once. A lost byte of an address is another
/// case, because the routine then takes the address for the wrong one.
#[test]
fn a_transfer_without_its_step_ends_the_routine() {
    for (code, contents) in [(ERASE, 0), (PROGRAM, 256)] {
        let address = BYTES_BEFORE + 1..BYTES_BEFORE + 4;
        let end = address.end + contents;
        let first = 1..=address.start;
        let behind = address.end + 1..=address.end + 3;
        for lost in first.chain(behind).chain(end + 1..=end + 3) {
            let log = change_until_reset(code, |device| device.lost_transfer = Some(lost));
            let has_begun = log.iter().any(|command| command.has_effect);
            assert_eq!(
                has_begun,
                lost > address.end + u32::from(contents > 0),
                "{lost}"
            );
        }
    }
}

/// Without a byte of its address, an erase or a program changes nothing.
#[test]
fn a_lost_byte_of_an_address_changes_nothing() {
    for code in [ERASE, PROGRAM] {
        for lost in BYTES_BEFORE + 2..=BYTES_BEFORE + 4 {
            let mut unit = Unit::new();
            unit.save(0, &project("A", 0)).unwrap();
            unit.flash().open().unwrap();
            unit.take_log();
            unit.device().transfers = 0;
            unit.device().lost_transfer = Some(lost);
            assert_eq!(change_once(&mut unit, code), None, "{lost}");
            assert!(unit.device().is_untouched_outside());
        }
    }
}

/// The window is off again behind the last look at the controller. No code in flash can run then.
#[test]
fn a_window_that_goes_off_at_the_end_resets_the_cores() {
    for code in [ERASE, PROGRAM] {
        let log = change_until_reset(code, |device| {
            device.loses_window_after = Some(device.window_starts + 1);
        });
        let changes = log.iter().filter(|command| command.has_effect).count();
        assert_eq!(changes, 1, "{log:?}");
    }
}

/// Some bits may change by themselves, and one that must not can read wrong for a moment.
#[test]
fn a_control_word_that_reads_wrong_is_written_again() {
    for (bits, times) in [(1 << 16, u32::MAX), (1 << 21, 2)] {
        let mut unit = Unit::new();
        let device = unit.device();
        device.wrong_after_write = Some((bits, times));
        (device.window_starts, device.window_settings) = (0, 0);
        unit.save(0, &project("A", 0)).unwrap();
        let device = unit.device();
        assert!(device.has_window() && device.window_starts > 0);
        let settings_per_start = if bits == 1 << 21 { 3 } else { 1 };
        assert_eq!(
            device.window_settings,
            settings_per_start * device.window_starts
        );
    }
}

/// The counter of the crystal comes round after 179 s. The end of the last operation then seems
/// to lie just before the next save, and after the last reports of the main loop and the
/// audio, which come only between two calls of the driver.
#[test]
fn a_save_begins_when_the_counter_has_come_round_since_the_last_one() {
    const NEARLY_ROUND: u32 = u32::MAX - 50 * MILLISECOND;
    for is_refused in [false, true] {
        let mut unit = Unit::new();
        unit.save(0, &project("Old", 30)).unwrap();
        if is_refused {
            let control = core::mem::take(&mut unit.device().settings.cpu1_control);
            assert!(unit.flash().open().is_err());
            unit.device().settings.cpu1_control = control;
        }
        unit.device().pass(NEARLY_ROUND);
        let reporters = core::mem::take(&mut unit.device().settings.reporters);
        unit.device().pass(100 * MILLISECOND);
        assert_eq!(unit.flash().open(), Ok(()));
        unit.device().settings.reporters = reporters;
        unit.flash().close();
        unit.save(0, &project("New", 30)).unwrap();
        assert_eq!(unit.load(0).as_deref(), Some("New"));
    }
}

/// What the DMA does not play needs no silence.
#[test]
fn a_stopped_output_may_hold_a_sound() {
    let mut unit = Unit::new();
    unit.device().settings.audio.fill(1);
    unit.device().settings.audio_control = 0;
    unit.save(0, &project("A", 0)).unwrap();
}

#[test]
fn a_timer_that_stops_between_two_operations_does_not_hold_the_driver() {
    let mut unit = Unit::new();
    unit.flash().open().unwrap();
    unit.device().stop_timer();
    unit.device().settings.reporters.clear();
    let (place, sector) = (FlashPlace::new(0).unwrap(), SectorIndex::new(0).unwrap());
    let result = unit.flash().erase(place, sector);
    assert_eq!(result, Err(FlashError::Refused));
    assert_eq!(unit.last_refusal(), Some(Refusal::Reports));
    let device = unit.device();
    assert!(!device.has_reset && !device.has_writer);
}
