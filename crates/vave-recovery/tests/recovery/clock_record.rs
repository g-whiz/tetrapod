use vave_recovery::{ClockRecord, ClockResult};

const RECORD: ClockRecord = ClockRecord {
    result: 0x50,
    ticks: 2185,
    registers: [1, 2, 3, 4, 5, 6, 7],
};

#[test]
fn a_change_of_any_bit_makes_the_record_invalid() {
    let words = RECORD.to_words();
    assert_eq!(ClockRecord::from_words(words), Some(RECORD));
    for index in 0..ClockRecord::WORDS {
        for bit in 0..32 {
            let mut changed = words;
            changed[index] ^= 1 << bit;
            assert_eq!(ClockRecord::from_words(changed), None, "{index} {bit}");
        }
    }
}

#[test]
fn every_result_has_a_number_of_its_own() {
    for result in ClockResult::ALL {
        assert_eq!(ClockResult::from_number(result.number()), Some(result));
    }
    assert_eq!(ClockResult::from_number(0), None);
    assert_eq!(ClockResult::from_number(0x51), None);
}
