use vave_recovery::CrashMark;

const MARKS: [CrashMark; 7] = [
    CrashMark::Panic,
    CrashMark::LostInterrupt,
    CrashMark::Exception(0),
    CrashMark::Exception(1),
    CrashMark::Exception(2),
    CrashMark::Exception(0x0200_4568),
    CrashMark::Exception(u32::MAX),
];

#[test]
fn the_number_keeps_the_cause_apart_from_the_address() {
    assert_eq!(
        MARKS.map(CrashMark::number),
        [
            0x0400_0000,
            0x0800_0000,
            0x0c00_0000,
            0x0c00_0001,
            0x0c00_0002,
            0x0e00_4568,
            0x0fff_ffff
        ]
    );
    for mark in MARKS {
        assert!(mark.number() > CrashMark::LARGEST_WITHOUT_CAUSE, "{mark:?}");
    }
}

#[test]
fn a_change_of_any_bit_of_the_marker_leaves_no_mark() {
    for mark in MARKS {
        let [marker, cause, address] = mark.to_words();
        assert_eq!(CrashMark::from_words([marker, cause, address]), Some(mark));
        for bit in 0..32 {
            let words = [marker ^ 1 << bit, cause, address];
            assert_eq!(CrashMark::from_words(words), None, "{mark:?} {bit}");
        }
    }
}

#[test]
fn an_unknown_cause_is_no_mark() {
    for cause in [0, CrashMark::EXCEPTION + 1, u32::MAX] {
        assert_eq!(CrashMark::from_words([CrashMark::MARKER, cause, 0]), None);
    }
}
