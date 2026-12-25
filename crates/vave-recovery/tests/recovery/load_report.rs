use vave_recovery::LoadReport;

#[test]
fn a_report_survives_its_way_through_a_message() {
    for mean_permille in [0, 1, 127, 128, 16_383] {
        for pictures in [0, 25, 127] {
            let report = LoadReport {
                mean_permille,
                slowest_permille: 16_383 - mean_permille,
                late_blocks: mean_permille / 2,
                pictures,
                has_display: pictures > 0,
                blocks: u32::from(mean_permille) << 14,
                values: [1, 1 << 7, 1 << 14, (1 << 28) - 1],
            };
            assert_eq!(LoadReport::from_bytes(report.to_bytes()), Some(report));
        }
    }
}

#[test]
fn numbers_that_do_not_fit_become_the_largest_ones() {
    let report = LoadReport {
        mean_permille: 16_384,
        slowest_permille: u16::MAX,
        late_blocks: u16::MAX,
        pictures: 128,
        has_display: true,
        blocks: 1 << 28,
        values: [u32::MAX; 4],
    };
    let mut largest = [127; LoadReport::BYTES];
    largest[7] = 1;
    assert_eq!(report.to_bytes(), largest);
}

#[test]
fn bytes_that_no_report_has_are_refused() {
    for place in 0..LoadReport::BYTES {
        let mut bytes = [1; LoadReport::BYTES];
        bytes[place] = 0x80;
        assert_eq!(LoadReport::from_bytes(bytes), None);
    }
    let mut bytes = [0; LoadReport::BYTES];
    bytes[7] = 2;
    assert_eq!(LoadReport::from_bytes(bytes), None);
}
