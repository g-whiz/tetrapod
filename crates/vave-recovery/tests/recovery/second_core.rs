use vave_recovery::{CodeWindows, FailingStarts, SecondCore};

#[test]
fn a_record_with_a_changed_bit_is_invalid() {
    let found = SecondCore {
        control: 0x0100_0002,
    };
    let words = found.to_words();
    assert_eq!(SecondCore::from_words(words), Some(found));
    for index in 0..SecondCore::WORDS {
        for bit in 0..32 {
            let mut changed = words;
            changed[index] ^= 1 << bit;
            assert_eq!(SecondCore::from_words(changed), None, "{index} {bit}");
        }
    }
}

#[test]
fn the_record_lies_between_its_neighbours() {
    let start = CodeWindows::ADDRESS + 4 * CodeWindows::WORDS;
    let end = SecondCore::ADDRESS + 4 * SecondCore::WORDS;
    assert!(start <= SecondCore::ADDRESS && end <= FailingStarts::ADDRESS);
}
