use vave_recovery::{
    FlashAnswer, SecondCoreAnswer, SectorAnswer, SectorState, Step, StepOutcome, StepReport,
};

/// A host decodes these messages with a tool that may be older.
#[test]
fn the_messages_keep_their_bytes() {
    let sector = SectorAnswer {
        state: SectorState::Done,
        operations: 17,
        crc: 0xf123_4567,
        ..SectorAnswer::default()
    };
    let flash = FlashAnswer {
        looks: 16,
        identifier: [0xb3, 0x60, 0x14],
        longest_ticks: u32::MAX,
        ..FlashAnswer::default()
    };
    let second_core = SecondCoreAnswer {
        report: Some(StepReport {
            step: Step::Hold,
            outcome: StepOutcome::Passed,
            values: [1, 2, 3, 4, 5, 6, 7, 0x8000_0001],
        }),
        ..SecondCoreAnswer::default()
    };
    let head = |bytes: [u8; 6]| [[0xf0, 0x7d, 0x56, 0x42].as_slice(), &bytes].concat();
    let sector_words = [[0; 10].as_slice(), &[15, 9, 13, 10, 103], &[0; 17], &[0xf7]];
    let expected = [head([13, 1, 0, 0, 68, 0]), vec![7], sector_words.concat()].concat();
    assert_eq!(sector.to_message().as_slice(), expected);
    let flash_words = [
        [0, 0, 0, 81, 65, 51].as_slice(),
        &[0; 20],
        &[15, 127, 127, 127, 127, 0, 0, 0xf7],
    ];
    let expected = [head([10, 1, 0, 0, 0, 32]), flash_words.concat()].concat();
    assert_eq!(flash.to_message().as_slice(), expected);
    let second_core_words = [
        [0, 0, 2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 4, 0, 0, 0, 0, 5].as_slice(),
        &[0, 0, 0, 0, 6, 0, 0, 0, 0, 7, 8, 0, 0, 0, 1, 0xf7],
    ];
    let expected = [head([8, 1, 18, 3, 0, 0]), second_core_words.concat()].concat();
    assert_eq!(second_core.to_message(true).as_slice(), expected);
}
