use std::{fs, path::PathBuf};

use vave_recovery::{
    CrashMark, Hold, Phase, Reason, Record, SecondCoreStart, Step, StepMark, StepOutcome,
    StepReport,
};

use crate::fake::Fake;

const CLOCK: usize = 0x80;
const CODE: usize = 0xc0;
const SECOND_CORE: usize = 0xe0;
const TEST: usize = 0x100;
const MARK: usize = 0x110;
const STEP: usize = 0x120;
const CRASH: usize = 0x190;
const DUMP: usize = 412;

const ALL_UNKNOWN: &str = "\
boot_record = unknown
clock_record = unknown
code_record = unknown
second_core_record = unknown
test_record = unknown
step_mark = none
step_record = unknown
last_stop = none
";

const CLOCK_REGISTERS: [u32; 7] = [
    0x0001_0200,
    0x0000_01c0,
    0x0000_0006,
    0x4540_0203,
    0x3f50_3026,
    0x0940_022b,
    0x0750_310c,
];

fn put(dump: &mut [u8], offset: usize, words: &[u32]) {
    for (place, word) in dump[offset..].as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *place = word.to_le_bytes();
    }
}

fn clock_record(result: u32, ticks: u32) -> Vec<u32> {
    let mut words = vec![u32::from_le_bytes(*b"VBCK"), 1, result, ticks];
    words.extend(CLOCK_REGISTERS);
    with_check_word(words)
}

fn code_record(last: u32) -> Vec<u32> {
    with_check_word(vec![
        u32::from_le_bytes(*b"VBPC"),
        0x01c5_0000,
        0x01c6_6c2c,
        0,
        last,
        0x0200_0120,
        0x0208_ffff,
    ])
}

fn second_core_record(control: u32) -> [u32; 8] {
    let found = SecondCoreStart {
        controls: [control; 2],
        counters: [7, 8],
        timer: [0x80a8, 9],
    };
    found.to_words()
}

fn with_check_word(mut words: Vec<u32>) -> Vec<u32> {
    let mut check = 0x5aa5_c33c_u32;
    for word in &words {
        check = (check ^ word).wrapping_mul(0x9e37_79b1);
        check ^= check >> 15;
    }
    words.push(check);
    words
}

fn whole_dump() -> [u8; DUMP] {
    let mut dump = [0xa5; DUMP];
    let boot = Record::entering_download_mode(Reason::FailedStarts);
    put(&mut dump, 0, &boot.to_words());
    put(&mut dump, CLOCK, &clock_record(1, 2457));
    put(&mut dump, CODE, &code_record(0x07ff_ffff));
    put(&mut dump, SECOND_CORE, &second_core_record(0x0100_0002));
    let mark = StepMark {
        step: Step::Fault,
        phase: Phase::Check,
    };
    put(&mut dump, MARK, &mark.to_words());
    let step = StepReport {
        step: Step::Hold,
        outcome: StepOutcome::HoldLost,
        values: [1, 2, 3, 4, 5, 6, 7, 8],
    };
    put(&mut dump, STEP, &step.to_words());
    put(
        &mut dump,
        CRASH,
        &CrashMark::Exception(0x0200_4568).to_words(),
    );
    let starts = 2_u32;
    let check = starts.rotate_left(16) ^ 0x3c5a_a5c3;
    put(
        &mut dump,
        TEST,
        &[u32::from_le_bytes(*b"VBNU"), starts, check],
    );
    dump
}

fn dump_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, bytes).expect("the test directory is writable");
    path
}

fn decode(name: &str, bytes: &[u8]) -> String {
    let path = dump_file(name, bytes);
    let fake = Fake::healthy();
    let (result, output) = fake.run(&["records", path.to_str().expect("the path is text")]);
    result.expect("the dump is decoded");
    assert_eq!(fake.sent(), [[]; 0]);
    output
}

#[test]
fn a_whole_dump_is_decoded() {
    assert_eq!(
        decode("whole", &whole_dump()),
        "\
boot_record = valid
boot_count = 0
boot_reason = 2
boot_reason_text = three starts in a row failed
boot_hold_failed = no
boot_found_cpu1_running = no
clock_record = valid
clock_result = 0x01
clock_result_text = the firmware switched the clock to 320 MHz
clock_ticks = 2457
clock_mhz = 320.1
clock_register_10008 = 0x00010200
clock_register_1000c = 0x000001c0
clock_register_10014 = 0x00000006
clock_register_119a0 = 0x45400203
clock_register_119a4 = 0x3f503026
clock_register_119a8 = 0x0940022b
clock_register_119ac = 0x0750310c
code_record = valid
code_in_ram = 0x01c50000..0x01c66c2c
code_window_0 = 0x00000000..=0x07ffffff
code_window_1 = 0x02000120..=0x0208ffff
code_allowed = yes
second_core_record = valid
second_core_control = 0x01000002 0x01000002
second_core_held = yes
second_core_counter = 7 8
timer4_before = 0x000080a8 9
test_record = valid
test_failure = without-usb
test_failure_text = the starts fail by running without USB
test_starts_left = 2
step_mark = 7
step_record = valid
step = 3
step_outcome = HoldLost
step_outcome_text = the hold of CPU1 did not read back
step_values = 1 2 3 4 5 6 7 8
last_stop = exception at 0x02004568
last_stop_text = the cause lies a little before this address, maybe in the image before a flash
last_stop_check_first = before the next start, read the 16 bytes from 0x01c7f710 in download mode, because a fault of CPU1 there makes this address meaningless
last_stop_check_next = an address inside vave_exception_entry means a second exception during the first one
"
    );
}

fn with_starts(marker: [u8; 4], starts: u32) -> [u8; DUMP] {
    let mut dump = whole_dump();
    let check = starts.rotate_left(16) ^ 0x3c5a_a5c3;
    put(
        &mut dump,
        TEST,
        &[u32::from_le_bytes(marker), starts, check],
    );
    dump
}

#[test]
fn starts_that_fail_by_stopping_are_named() {
    let output = decode("stopped", &with_starts(*b"VBFS", 3));
    assert!(output.contains(
        "\
test_record = valid
test_failure = stopped
test_failure_text = the starts fail by stopping
test_starts_left = 3
"
    ));
}

#[test]
fn windows_that_leave_out_the_code_in_ram_are_named() {
    let mut dump = [0; DUMP];
    put(&mut dump, CODE, &code_record(0x01c6_6c2a));
    assert!(decode("closed", &dump).contains("code_allowed = no\n"));
}

#[test]
fn a_second_core_that_ran_is_named() {
    let mut dump = [0; DUMP];
    put(&mut dump, SECOND_CORE, &second_core_record(0x0100_0000));
    let output = decode("ran", &dump);
    assert!(
        output.contains("second_core_control = 0x01000000 0x01000000\nsecond_core_held = no\n")
    );
}

#[test]
fn a_hold_that_failed_is_named() {
    let mut dump = [0; DUMP];
    let boot = Record::entering_download_mode(Reason::Message).with_hold(Hold {
        has_failed: true,
        found_running: true,
    });
    put(&mut dump, 0, &boot.to_words());
    let output = decode("hold", &dump);
    assert!(output.contains(
        "\
boot_reason = 1
boot_reason_text = a host sent the message for download mode
boot_hold_failed = yes
boot_found_cpu1_running = yes
"
    ));
}

#[test]
fn more_starts_than_a_command_makes_fail_are_no_record() {
    let output = decode("four", &with_starts(*b"VBFS", 4));
    assert!(output.contains("\ntest_record = unknown\n"));
}

#[test]
fn a_stop_without_an_address_is_named() {
    for (mark, text) in [
        (CrashMark::Panic, "panic\nlast_stop_text = CPU0 panicked"),
        (
            CrashMark::LostInterrupt,
            "lost interrupt\nlast_stop_text = the service interrupt no longer came",
        ),
    ] {
        let mut dump = [0; DUMP];
        put(&mut dump, CRASH, &mark.to_words());
        let output = decode("stop", &dump);
        let expected = format!("last_stop = {text}, maybe in the image before a flash\n");
        assert!(output.ends_with(&expected), "{output}");
    }
}

#[test]
fn random_ram_holds_no_record() {
    for (name, byte) in [("zeros", 0), ("ones", 0xff), ("pattern", 0xa5)] {
        assert_eq!(decode(name, &[byte; DUMP]), ALL_UNKNOWN);
    }
}

#[test]
fn a_change_of_any_byte_makes_only_its_record_unknown() {
    let whole = whole_dump();
    let records = [
        (0..20, "boot_record = unknown"),
        (CLOCK..CLOCK + 48, "clock_record = unknown"),
        (CODE..CODE + 32, "code_record = unknown"),
        (
            SECOND_CORE..SECOND_CORE + 32,
            "second_core_record = unknown",
        ),
        (TEST..TEST + 12, "test_record = unknown"),
        (MARK..MARK + 12, "step_mark = none"),
        (STEP..STEP + 44, "step_record = unknown"),
        (CRASH..CRASH + 8, "last_stop = none"),
    ];
    for index in 0..whole.len() {
        let mut dump = whole;
        dump[index] ^= 0x10;
        let output = decode("changed", &dump);
        let unknown: Vec<_> = output
            .lines()
            .filter(|line| line.ends_with("unknown") || line.ends_with("none"))
            .collect();
        let expected: Vec<_> = records
            .iter()
            .filter(|(range, _)| range.contains(&index))
            .map(|(_, line)| *line)
            .collect();
        assert_eq!(unknown, expected, "byte {index}");
    }
}

#[test]
fn every_clock_result_has_its_text() {
    let results = [
        (0x01, "the firmware switched the clock to 320 MHz"),
        (0x02, "the firmware found the clock at 320 MHz"),
        (0x03, "the switch began and did not end"),
        (0x10, "the clock registers match no known state"),
        (
            0x20,
            "the first write of the switch, to 0x1000c, did not read back",
        ),
        (
            0x21,
            "the second write of the switch, to 0x10014, did not read back",
        ),
        (
            0x22,
            "the third write of the switch, to 0x1000c, did not read back",
        ),
        (
            0x23,
            "the fourth write of the switch, to 0x119a8, did not read back",
        ),
        (
            0x24,
            "the fifth write of the switch, to 0x119ac, did not read back",
        ),
        (0x30, "the crystal counter stood still in the first wait"),
        (0x31, "the crystal counter stood still in the second wait"),
        (0x40, "the registers are wrong after the switch"),
        (0x50, "the measured speed is not 320 MHz"),
        (0x51, "not a known result"),
    ];
    for (result, text) in results {
        let mut dump = [0; DUMP];
        put(&mut dump, CLOCK, &clock_record(result, 0));
        let output = decode("result", &dump);
        let expected = format!("clock_result = 0x{result:02x}\nclock_result_text = {text}\n");
        assert!(output.contains(&expected), "{output}");
        assert!(output.contains("clock_mhz = unknown\n"));
    }
}

#[test]
fn an_extreme_tick_count_is_printed() {
    let mut dump = [0; DUMP];
    put(&mut dump, CLOCK, &clock_record(0x50, u32::MAX));
    assert!(decode("extreme", &dump).contains("clock_ticks = 4294967295\n"));
}

#[test]
fn a_dump_of_another_length_is_refused() {
    let whole = whole_dump();
    let long = [&whole[..], &[0]].concat();
    for (name, bytes) in [("empty", &[][..]), ("short", &whole[1..]), ("long", &long)] {
        let path = dump_file(name, bytes);
        let path = path.to_str().expect("the path is text");
        assert_eq!(Fake::healthy().fail(&["records", path]), 1);
    }
    assert_eq!(
        Fake::healthy().fail(&["records", "/tmp/none/records.bin"]),
        1
    );
}
