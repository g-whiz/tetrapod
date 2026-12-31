use vave_recovery::SectorMark;

/// The memory holds anything after a loss of power.
#[test]
fn a_mark_with_a_wrong_bit_is_none() {
    for mark in [SectorMark::Prepare, SectorMark::Begun { operations: 3 }] {
        let words = mark.to_words();
        assert_eq!(SectorMark::from_words(words), Some(mark));
        for (word, bit) in [0, 1]
            .into_iter()
            .flat_map(|word| (0..32).map(move |bit| (word, bit)))
        {
            let mut wrong = words;
            wrong[word] ^= 1 << bit;
            assert_eq!(SectorMark::from_words(wrong), None, "{mark:?} {word} {bit}");
        }
    }
}

/// Such words fit their complement, but no mark has them.
#[test]
fn whole_words_that_no_mark_has_are_none() {
    for bytes in [
        *b"VS\x01\x01",
        *b"VS\x03\x00",
        *b"VS\x00\x00",
        *b"VX\x02\x01",
    ] {
        let word = u32::from_le_bytes(bytes);
        assert_eq!(SectorMark::from_words([word, !word]), None, "{bytes:?}");
    }
}
