use core::time::Duration;
use std::io::ErrorKind;

use vave_recovery::{
    CrashMark, FLASH_MESSAGE, FlashAnswer, SECTOR_MESSAGE, SectorAnswer, SectorState,
    WRITE_SECTOR_MESSAGE,
};
use vave_unit::Outcome;

use crate::fake::{
    ALIVE, Fake, KEEP_ALIVE, LOAD_TEXT, START_TIME, STATUS, STATUS_REQUEST, STATUS_TEXT,
    STATUS_WITH_LOAD, TEST_STATUS, Task, World,
};

const DOWNLOAD_MODE: [u8; 6] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

fn with_battery(count: u8) -> [u8; 16] {
    let mut answer = STATUS;
    answer[9] = 0;
    answer[10] = count;
    answer
}

/// Creates a unit that sends these pieces 10 ms apart after a status request.
fn answering(pieces: Vec<Vec<u8>>) -> Fake {
    Fake::new("vave-breaker", move |world: &mut World, _| {
        for (delay, piece) in (1..).zip(&pieces) {
            world.answer_after(delay * 10, piece);
        }
    })
}

fn assert_answered(fake: &Fake) {
    let (result, output) = fake.run(&["status"]);
    assert_eq!(result.expect("the unit answers"), Outcome::Done);
    let lines = output.split_once('\n').expect("the time comes first").1;
    assert_eq!(lines, STATUS_TEXT);
}

#[test]
fn status_prints_and_stores_the_answer_with_the_time_of_the_answer() {
    let fake = Fake::healthy();
    let (result, output) = fake.run(&["status"]);
    assert_eq!(result.expect("the unit answers").exit_code(), 0);
    assert_eq!(output, format!("time = {START_TIME}\n{STATUS_TEXT}"));
    assert_eq!(fake.world().stored, [output]);
    assert_eq!(fake.sent(), [STATUS_REQUEST]);
}

#[test]
fn an_answer_with_the_load_adds_lines() {
    let (result, output) = answering(vec![STATUS_WITH_LOAD.to_vec()]).run(&["status"]);
    result.expect("the unit answers");
    let lines = output.split_once('\n').expect("the time comes first").1;
    let status = STATUS_TEXT.replace("test_build = unknown", "test_build = no");
    assert_eq!(lines, format!("{status}{LOAD_TEXT}"));
}

/// Returns the lines about the last stop in the status with this fourth value and these flags.
fn last_stop(value: u32, flags: u8) -> Vec<String> {
    let mut answer = STATUS_WITH_LOAD;
    answer[11] |= flags;
    for (byte, shift) in answer[39..43].iter_mut().zip([21, 14, 7, 0]) {
        *byte = (value >> shift & 0x7f) as u8;
    }
    let (result, output) = answering(vec![answer.to_vec()]).run(&["status"]);
    result.expect("the unit answers");
    let lines = output.lines().filter(|line| line.starts_with("last_stop"));
    lines.map(str::to_owned).collect()
}

#[test]
fn the_status_names_why_the_last_run_stopped() {
    const REFUSES_RAM_CODE: u8 = 1 << 3;
    const TEST_BUILD: u8 = 1 << 5;
    const MEASUREMENT: &str = "last_stop_measurement = during a measurement, the fourth value is a result and says nothing about a stop";
    for (value, expected) in [
        (0, "last_stop = none"),
        (CrashMark::LARGEST_WITHOUT_CAUSE, "last_stop = none"),
        (CrashMark::Panic.number(), "last_stop = panic"),
        (
            CrashMark::LostInterrupt.number(),
            "last_stop = lost interrupt",
        ),
        (
            CrashMark::Exception(0).number(),
            "last_stop = exception at 0x00000000",
        ),
        (
            CrashMark::Exception(0x0200_4568).number(),
            "last_stop = exception at 0x02004568",
        ),
        (
            CrashMark::Exception(0x03ff_fffe).number(),
            "last_stop = exception at 0x03fffffe",
        ),
        (
            CrashMark::Exception(0x0400_0000).number(),
            "last_stop = exception at 0x03ffffff or above",
        ),
    ] {
        let lines = last_stop(value, 0);
        assert_eq!(lines[0], expected);
        let mut of_test_build = lines.clone();
        of_test_build.push(MEASUREMENT.to_owned());
        assert_eq!(last_stop(value, TEST_BUILD), of_test_build);
        let is_unknown = lines
            .iter()
            .any(|line| line.starts_with("last_stop_unknown"));
        assert_eq!(is_unknown, expected.contains("exception"));
        assert!(
            !lines
                .iter()
                .any(|line| line.starts_with("last_stop_check_first"))
        );
        assert_eq!(last_stop(value, REFUSES_RAM_CODE), [""; 0]);
    }
}

#[test]
fn an_answer_with_the_length_of_another_version_is_damaged() {
    let mut old_with_load = STATUS_WITH_LOAD;
    old_with_load[5] = 1;
    let mut impossible_display = STATUS_WITH_LOAD;
    impossible_display[22] = 2;
    for answer in [old_with_load, impossible_display] {
        let fake = answering(vec![answer.to_vec()]);
        assert_eq!(fake.fail(&["status"]), 6, "{answer:?}");
    }
}

#[test]
fn unknown_values_of_the_status_are_named_unknown() {
    let mut answer = STATUS;
    answer[6] = 2;
    answer[9..12].copy_from_slice(&[0x7f, 0x7f, 0]);
    let (result, output) = answering(vec![answer.to_vec()]).run(&["status"]);
    result.expect("the unit answers");
    for line in [
        "clock = found-switched",
        "battery = unknown",
        "external_power = unknown",
        "charger_enabled = unknown",
        "charge_full = unknown",
    ] {
        assert!(output.lines().any(|found| found == line), "{line}");
    }
}

#[test]
fn an_answer_may_come_in_pieces_with_realtime_bytes_between() {
    let pieces = STATUS
        .iter()
        .flat_map(|&byte| [vec![byte], vec![0xf8, 0xfe]]);
    assert_answered(&answering(pieces.collect()));
}

#[test]
fn other_messages_before_the_answer_are_ignored() {
    let mut oversized = vec![0xf0, 0x7d, 0x56, 0x42, 0x04, 1];
    oversized.resize(100_000, 1);
    oversized.push(0xf7);
    let mut answer_to_another_request = STATUS;
    answer_to_another_request[4] = 0x02;
    let mut other_manufacturer = STATUS;
    other_manufacturer[1] = 0x22;
    assert_answered(&answering(vec![
        vec![0x90, 60, 100],
        vec![0xf0, 0xf7, 0xf7],
        STATUS_REQUEST.to_vec(),
        oversized,
        answer_to_another_request.to_vec(),
        other_manufacturer.to_vec(),
        STATUS[..9].to_vec(),
        vec![0x90, 60, 100],
        STATUS[9..].to_vec(),
        STATUS[..5].to_vec(),
        STATUS.to_vec(),
    ]));
}

#[test]
fn old_answers_that_wait_in_the_input_are_dropped() {
    let fake = Fake::healthy();
    fake.world().answer_after(0, &with_battery(1));
    fake.world().answer_after(150, &with_battery(2));
    assert_answered(&fake);
}

#[test]
fn a_steady_midi_clock_does_not_hide_the_answer() {
    let fake = Fake::healthy();
    for time in (0..5000).step_by(20) {
        fake.world().answer_after(time, &[0xf8]);
    }
    assert_answered(&fake);
}

#[test]
fn an_answer_with_impossible_content_is_damaged() {
    let changes: [(usize, u8); 5] = [(5, 2), (6, 0), (6, 3), (9, 8), (11, 0x01)];
    for (index, value) in changes {
        let mut answer = STATUS;
        answer[index] = value;
        let fake = answering(vec![answer.to_vec()]);
        assert_eq!(fake.fail(&["status"]), 6, "byte {index} is {value}");
        assert_eq!(fake.world().stored, [""; 0]);
    }
    let mut short = STATUS.to_vec();
    short.remove(7);
    assert_eq!(answering(vec![short]).fail(&["status"]), 6);
}

#[test]
fn a_whole_answer_after_a_damaged_one_counts() {
    let mut damaged = STATUS;
    damaged[5] = 9;
    assert_answered(&answering(vec![damaged.to_vec(), STATUS.to_vec()]));
}

#[test]
fn no_answer_ends_the_command_after_two_seconds() {
    let fake = Fake::new("vave-breaker", |_, _| {});
    assert_eq!(fake.fail(&["status"]), 5);
    let sent = fake.world().sent[0].0;
    let waited = vave_unit::Computer::elapsed(&fake).saturating_sub(sent);
    assert!(waited >= Duration::from_secs(2) && waited < Duration::from_millis(2100));
}

#[test]
fn a_unit_that_leaves_during_the_exchange_is_reported() {
    let fake = Fake::new("vave-breaker", |world, _| {
        world.answer_after(10, &STATUS[..8]);
        world.after(20, |world| world.names.clear());
    });
    assert_eq!(fake.fail(&["status"]), 7);
}

#[test]
fn every_command_needs_exactly_one_unit() {
    let commands: [&[&str]; 4] = [
        &["status"],
        &["keep-alive"],
        &["test", "panic"],
        &["download-mode"],
    ];
    for command in commands {
        let fake = Fake::healthy();
        fake.world().names = vec!["Some Keyboard"];
        assert_eq!(fake.fail(command), 3, "{command:?}");
        fake.world().names = vec!["vave-breaker", "Some Keyboard", "M-VAVE FM-1"];
        assert_eq!(fake.fail(command), 4, "{command:?}");
        assert_eq!(fake.sent(), [[]; 0]);
    }
}

#[test]
fn another_device_does_not_hide_the_unit() {
    let fake = Fake::healthy();
    fake.world().names = vec!["Some Keyboard", "vave-breaker", "vave-breaker 2"];
    assert_answered(&fake);
}

#[test]
fn other_firmware_gets_only_the_message_for_download_mode() {
    let fake = Fake::new("FM-1", |_, _| {});
    for command in [&["status"][..], &["keep-alive"], &["test", "panic"]] {
        assert_eq!(fake.fail(command), 8, "{command:?}");
    }
    assert_eq!(fake.sent(), [[]; 0]);
    let (result, output) = fake.run(&["download-mode"]);
    result.expect("the message is sent");
    assert_eq!(output, "sent = download-mode\n");
    assert_eq!(fake.sent(), [DOWNLOAD_MODE]);
}

#[test]
fn a_device_in_use_is_tried_again_for_a_while() {
    for kind in [ErrorKind::WouldBlock, ErrorKind::ResourceBusy] {
        let fake = Fake::healthy();
        fake.world().open_error = Some(kind);
        fake.world().after(3000, |world| world.open_error = None);
        assert_answered(&fake);

        fake.world().open_error = Some(kind);
        assert_eq!(fake.fail(&["status"]), 9);
    }
}

#[test]
fn a_device_that_cannot_be_opened_is_not_tried_again() {
    for (kind, status) in [(ErrorKind::NotFound, 7), (ErrorKind::PermissionDenied, 1)] {
        let fake = Fake::healthy();
        fake.world().open_error = Some(kind);
        assert_eq!(fake.fail(&["status"]), status, "{kind:?}");
        assert_eq!(fake.world().sent.len(), 0);
        assert_eq!(vave_unit::Computer::elapsed(&fake), Duration::ZERO);
    }
}

#[test]
fn a_device_that_ends_has_disappeared() {
    let fake = Fake::healthy();
    fake.world().ended = true;
    assert_eq!(fake.fail(&["status"]), 7);
    let fake = Fake::new("FM-1", |_, _| {});
    fake.world().ended = true;
    assert_eq!(fake.fail(&["download-mode"]), 7);
}

#[test]
fn each_supply_flag_is_printed() {
    let flags = [
        (0x40, ["no", "no", "no"]),
        (0x41, ["yes", "no", "no"]),
        (0x42, ["no", "yes", "no"]),
        (0x44, ["no", "no", "yes"]),
        (0x47, ["yes", "yes", "yes"]),
    ];
    for (supply, [external, enabled, full]) in flags {
        let mut answer = STATUS;
        answer[11] = supply;
        let (_, output) = answering(vec![answer.to_vec()]).run(&["status"]);
        let expected = format!(
            "external_power = {external}\ncharger_enabled = {enabled}\ncharge_full = {full}\n"
        );
        assert!(output.contains(&expected), "{supply:#x}: {output}");
    }
}

#[test]
fn a_message_goes_out_whole_when_the_device_takes_it_in_pieces() {
    let fake = Fake::healthy();
    fake.world().write_limit = Some(4);
    assert_answered(&fake);
    assert_eq!(fake.sent(), [STATUS_REQUEST]);

    fake.world().write_limit = Some(0);
    assert_eq!(fake.fail(&["status"]), 1);
}

#[test]
fn a_status_that_cannot_be_stored_is_still_printed() {
    let fake = Fake::healthy();
    fake.world().failing.push(Task::Store);
    let (result, output) = fake.run(&["status"]);
    assert_eq!(result.expect_err("the store is full").exit_code(), 1);
    assert!(output.ends_with(STATUS_TEXT));
}

#[test]
fn each_test_command_follows_an_answered_status_request() {
    let commands = [
        ("stop-main-loop", 0x10),
        ("hold-main-loop", 0x11),
        ("stop-audio", 0x12),
        ("stop-masked", 0x13),
        ("panic", 0x14),
        ("fail-starts-stopped", 0x15),
        ("fail-starts-without-usb", 0x16),
        ("play-demo", 0x17),
    ];
    for (name, number) in commands {
        let fake = Fake::test_build();
        let (result, output) = fake.run(&["test", name]);
        result.expect("the command is sent");
        assert_eq!(output, format!("sent = {name}\n"));
        assert_eq!(
            fake.sent(),
            [STATUS_REQUEST, [0xf0, 0x7d, 0x56, 0x42, number, 0xf7]]
        );
    }
}

#[test]
fn only_a_test_build_gets_the_messages_for_test_builds() {
    for command in [
        &["test", "panic"][..],
        &["prove", "watchdog"],
        &["prove", "rec"],
    ] {
        for status in [&STATUS[..], &STATUS_WITH_LOAD] {
            let fake = answering(vec![status.to_vec()]);
            assert_eq!(fake.fail(command), 8, "{command:?}");
            assert_eq!(fake.sent(), [STATUS_REQUEST]);
        }
    }
}

#[test]
fn a_clock_before_1970_is_no_time() {
    let fake = Fake::healthy();
    fake.world().failing.push(Task::TellTime);
    for command in ["status", "wait", "keep-alive"] {
        assert_eq!(fake.fail(&[command]), 1, "{command}");
    }
    assert_eq!(fake.world().stored, [""; 0]);
}

#[test]
fn a_test_command_is_not_sent_without_an_answer() {
    let fake = Fake::new("vave-breaker", |_, _| {});
    assert_eq!(fake.fail(&["test", "panic"]), 5);
    assert_eq!(fake.sent(), [STATUS_REQUEST]);
}

#[test]
fn flash_chip_prints_what_the_look_at_the_start_has_found() {
    let answer = FlashAnswer {
        refusal: 0,
        looks: 16,
        differences: 1,
        blank_places: 0b1_0110,
        identifier: [0xb3, 0x60, 0x14],
        status: [0x00, 0x02],
        controls: [0x0098_03b5, 0x8098_03b5],
        pages_crc: 0x94af_80bc,
        longest_ticks: 4321,
        address_matches: 0b1011,
    };
    let fake = answering(vec![answer.to_message().to_vec()]);
    let (result, output) = fake.run(&["flash-chip"]);
    result.expect("the unit answers");
    assert_eq!(
        output,
        "refusal = 0
looks = 16
differences = 1
identifier = 0xB36014
status = 0x00 0x02
control_always = 0x009803b5
control_sometimes = 0x809803b5
blank_places = 0b10110
address_matches = 0b1011
pages_crc = 0x94af80bc
longest_ticks = 4321
"
    );
    assert_eq!(fake.sent(), [FLASH_MESSAGE.to_vec()]);
}

#[test]
fn a_damaged_answer_about_the_flash_chip_is_refused() {
    let mut other_version = FlashAnswer::default().to_message();
    other_version[5] = 2;
    let mut short = FlashAnswer::default().to_message().to_vec();
    short.remove(10);
    for answer in [other_version.to_vec(), short] {
        assert_eq!(answering(vec![answer]).fail(&["flash-chip"]), 6);
    }
}

#[test]
fn sector_prints_how_far_the_write_has_come() {
    let answer = SectorAnswer {
        state: SectorState::Done,
        refusal: 0,
        operations: 17,
        erase_ticks: 480_000,
        longest_page_ticks: 72_000,
        crc: 0x1234_abcd,
    };
    let fake = answering(vec![answer.to_message().to_vec()]);
    let (result, output) = fake.run(&["sector"]);
    result.expect("the unit answers");
    assert_eq!(
        output,
        "state = done
refusal = 0
operations = 17
erase_ticks = 480000
longest_page_ticks = 72000
crc = 0x1234abcd
"
    );
    assert_eq!(fake.sent(), [SECTOR_MESSAGE.to_vec()]);
}

/// Creates a test build that knows the sector, with a state and a count of starts.
fn sector_build(state: SectorState, count: u8) -> Fake {
    let answer = SectorAnswer {
        state,
        ..SectorAnswer::default()
    };
    let mut alive = ALIVE;
    alive[8] = count;
    Fake::new("vave-breaker", move |world: &mut World, message| {
        if message == STATUS_REQUEST {
            world.answer_after(3, &TEST_STATUS);
        } else if message == KEEP_ALIVE {
            world.answer_after(3, &alive);
        } else if message == SECTOR_MESSAGE {
            world.answer_after(3, &answer.to_message());
        }
    })
}

#[test]
fn write_sector_prints_the_state_before_the_command() {
    for (state, count, name) in [
        (SectorState::Untold, 0, "untold"),
        (SectorState::Interrupted, 0, "interrupted"),
        (SectorState::Prepared, 1, "prepared"),
        (SectorState::Prepared, 0, "prepared"),
    ] {
        let fake = sector_build(state, count);
        let (result, output) = fake.run(&["write-sector"]);
        result.expect("the unit takes it");
        assert!(output.starts_with(&format!("state = {name}\n")), "{output}");
        assert!(output.ends_with("\nsent = write-sector\n"), "{output}");
        assert_eq!(fake.sent().last(), Some(&WRITE_SECTOR_MESSAGE.to_vec()));
    }
}

#[test]
fn write_sector_is_not_sent_to_a_unit_that_would_ignore_it() {
    let release = Fake::healthy();
    assert_eq!(release.fail(&["write-sector"]), 8);
    assert_eq!(release.sent(), [STATUS_REQUEST]);

    let without_sector = Fake::test_build();
    assert_eq!(without_sector.fail(&["write-sector"]), 8);
    let starting = sector_build(SectorState::Untold, 1);
    assert_eq!(starting.fail(&["write-sector"]), 18);
    for fake in [without_sector, starting] {
        assert!(!fake.sent().contains(&WRITE_SECTOR_MESSAGE.to_vec()));
    }
}

#[test]
fn a_damaged_answer_about_the_sector_is_refused() {
    let mut other_state = SectorAnswer::default().to_message();
    other_state[10] = 9;
    let mut other_form = SectorAnswer::default().to_message();
    other_form[6] = 0x7f;
    let mut short = SectorAnswer::default().to_message().to_vec();
    short.remove(10);
    for answer in [other_state.to_vec(), other_form.to_vec(), short] {
        assert_eq!(answering(vec![answer]).fail(&["sector"]), 6);
    }
}

#[test]
fn sector_names_every_state() {
    let names = SectorState::ALL.map(|state| {
        let answer = SectorAnswer {
            state,
            ..SectorAnswer::default()
        };
        let (result, output) = answering(vec![answer.to_message().to_vec()]).run(&["sector"]);
        result.expect("the unit answers");
        output.lines().next().unwrap_or_default().to_owned()
    });
    let expected = [
        "untold",
        "prepared",
        "waiting",
        "low-battery",
        "writing",
        "refused",
        "different",
        "done",
        "interrupted",
    ];
    assert_eq!(names, expected.map(|name| format!("state = {name}")));
}
