use std::{fs, path::PathBuf};

use vave_recovery::{Reason, Record};

use crate::fake::Fake;

const CLOCK: usize = 0x80;
const TEST: usize = 0x100;

const ALL_UNKNOWN: &str = "\
boot_record = unknown
clock_record = unknown
test_record = unknown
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
    let mut check = 0x5aa5_c33c_u32;
    for word in &words {
        check = (check ^ word).wrapping_mul(0x9e37_79b1);
        check ^= check >> 15;
    }
    words.push(check);
    words
}

fn whole_dump() -> [u8; 268] {
    let mut dump = [0xa5; 268];
    let boot = Record::entering_download_mode(Reason::FailedStarts);
    put(&mut dump, 0, &boot.to_words());
    put(&mut dump, CLOCK, &clock_record(1, 2457));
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
test_record = valid
test_failure = without-usb
test_failure_text = the starts fail by running without USB
test_starts_left = 2
"
    );
}

fn with_starts(marker: [u8; 4], starts: u32) -> [u8; 268] {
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
    assert!(output.ends_with(
        "\
test_record = valid
test_failure = stopped
test_failure_text = the starts fail by stopping
test_starts_left = 3
"
    ));
}

#[test]
fn more_starts_than_a_command_makes_fail_are_no_record() {
    let output = decode("four", &with_starts(*b"VBFS", 4));
    assert!(output.ends_with("test_record = unknown\n"));
}

#[test]
fn random_ram_holds_no_record() {
    for (name, byte) in [("zeros", 0), ("ones", 0xff), ("pattern", 0xa5)] {
        assert_eq!(decode(name, &[byte; 268]), ALL_UNKNOWN);
    }
}

#[test]
fn a_change_of_any_byte_makes_only_its_record_unknown() {
    let whole = whole_dump();
    let records = [
        (0..20, "boot_record = unknown"),
        (CLOCK..CLOCK + 48, "clock_record = unknown"),
        (TEST..TEST + 12, "test_record = unknown"),
    ];
    for index in 0..whole.len() {
        let mut dump = whole;
        dump[index] ^= 0x10;
        let output = decode("changed", &dump);
        let unknown: Vec<_> = output
            .lines()
            .filter(|line| line.ends_with("unknown"))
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
fn every_clock_result_has_a_text_of_its_own() {
    let results = [
        1, 2, 3, 0x10, 0x20, 0x21, 0x22, 0x23, 0x24, 0x30, 0x31, 0x40, 0x50, 0x51,
    ];
    let mut texts = Vec::new();
    for result in results {
        let mut dump = [0; 268];
        put(&mut dump, CLOCK, &clock_record(result, 0));
        let output = decode("result", &dump);
        assert!(output.contains(&format!("clock_result = 0x{result:02x}\n")));
        assert!(output.contains("clock_mhz = unknown\n"));
        let text = output
            .lines()
            .find_map(|line| line.strip_prefix("clock_result_text = "))
            .expect("a result has a text");
        assert_eq!(text == "not a known result", result == 0x51);
        texts.push(text.to_owned());
    }
    texts.sort();
    texts.dedup();
    assert_eq!(texts.len(), results.len());
}

#[test]
fn an_extreme_tick_count_is_printed() {
    let mut dump = [0; 268];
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
