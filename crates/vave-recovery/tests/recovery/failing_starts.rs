use vave_recovery::{FailingStarts, StartFailure};

#[test]
fn a_record_with_too_many_starts_or_a_changed_bit_is_invalid() {
    for failure in [StartFailure::Stopped, StartFailure::WithoutUsb] {
        for left in 0..=FailingStarts::MAX_STARTS {
            let record = FailingStarts { failure, left };
            let words = record.to_words();
            assert_eq!(FailingStarts::from_words(words), Some(record));
            for index in 0..FailingStarts::WORDS {
                for bit in 0..32 {
                    let mut changed = words;
                    changed[index] ^= 1 << bit;
                    assert_eq!(FailingStarts::from_words(changed), None, "{index} {bit}");
                }
            }
        }
        let left = FailingStarts::MAX_STARTS + 1;
        let record = FailingStarts { failure, left };
        assert_eq!(FailingStarts::from_words(record.to_words()), None);
    }
}
