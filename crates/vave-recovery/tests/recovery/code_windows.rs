use vave_recovery::{ClockRecord, CodeWindows, FailingStarts};

const FOUND: CodeWindows = CodeWindows {
    windows: [[0x0200_0120, 0x0208_ffff], [0x01c5_0000, 0x01c6_ffff]],
    code: [0x01c5_0000, 0x01c7_0000],
};

#[test]
fn a_record_with_a_changed_bit_is_invalid() {
    let words = FOUND.to_words();
    assert_eq!(CodeWindows::from_words(words), Some(FOUND));
    for index in 0..CodeWindows::WORDS {
        for bit in 0..32 {
            let mut changed = words;
            changed[index] ^= 1 << bit;
            assert_eq!(CodeWindows::from_words(changed), None, "{index} {bit}");
        }
    }
}

#[test]
fn the_record_lies_between_its_neighbours() {
    let start = ClockRecord::ADDRESS + 4 * ClockRecord::WORDS;
    let end = CodeWindows::ADDRESS + 4 * CodeWindows::WORDS;
    assert!(start <= CodeWindows::ADDRESS && end <= FailingStarts::ADDRESS);
}

#[test]
fn either_window_can_allow_the_code_and_only_a_whole_one() {
    let allows = |windows| CodeWindows { windows, ..FOUND }.allow_code();
    let [flash, ram] = FOUND.windows;
    assert!(allows([flash, ram]) && allows([ram, flash]));
    assert!(!allows([flash, flash]) && !allows([[0; 2]; 2]));
    assert!(!allows([[0x01c5_0001, u32::MAX], [0, 0x01c6_fffe]]));
}
