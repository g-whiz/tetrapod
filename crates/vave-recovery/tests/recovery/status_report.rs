use vave_recovery::{
    LoadReport, MESSAGE_HEADER, STATUS_ANSWER, STATUS_VERSION, StatusReport, SupplyFlags,
    status_answer,
};

const REPORT: StatusReport = StatusReport {
    has_switched_clock: true,
    clock_tenths_of_mhz: 3201,
    battery: Some(612),
    supply: Some(SupplyFlags {
        external_power: true,
        charger_enabled: false,
        charge_full: true,
    }),
    is_test_build: true,
    has_refused_ram_code: false,
    has_failed_hold: false,
    uptime_s: 16_513,
};

#[test]
fn a_report_survives_its_way_through_a_message() {
    for number in 0..512_u16 {
        let flag = |bit: u16| number >> bit & 1 != 0;
        let report = StatusReport {
            has_switched_clock: flag(0),
            clock_tenths_of_mhz: number * 32,
            battery: flag(1).then_some(number * 2),
            supply: flag(2).then_some(SupplyFlags {
                external_power: flag(3),
                charger_enabled: flag(4),
                charge_full: flag(5),
            }),
            is_test_build: flag(6),
            has_refused_ram_code: flag(7),
            has_failed_hold: flag(8),
            uptime_s: u32::from(number) * 4_095,
        };
        assert_eq!(StatusReport::from_bytes(report.to_bytes()), Some(report));
    }
}

#[test]
fn numbers_that_do_not_fit_become_the_largest_ones() {
    let report = StatusReport {
        clock_tenths_of_mhz: u16::MAX,
        battery: Some(u16::MAX),
        uptime_s: u32::MAX,
        ..REPORT
    };
    let bytes = report.to_bytes();
    assert_eq!(bytes, [1, 127, 127, 7, 127, 0x65, 127, 127, 127]);
}

#[test]
fn bytes_that_no_report_has_are_refused() {
    for place in 0..StatusReport::BYTES {
        let mut bytes = REPORT.to_bytes();
        bytes[place] |= 0x80;
        assert_eq!(StatusReport::from_bytes(bytes), None, "{place}");
    }
    for (place, byte) in [(0, 0), (0, 3), (3, 8), (5, 0x01), (5, 0x04)] {
        let mut bytes = REPORT.to_bytes();
        bytes[place] = byte;
        assert_eq!(StatusReport::from_bytes(bytes), None, "{place}");
    }
}

#[test]
fn an_answer_holds_both_reports() {
    let load = LoadReport {
        blocks: 5,
        ..LoadReport::default()
    };
    let expected = [
        &MESSAGE_HEADER[..],
        &[STATUS_ANSWER, STATUS_VERSION],
        &REPORT.to_bytes(),
        &load.to_bytes(),
        &[0xf7],
    ]
    .concat();
    assert_eq!(status_answer(REPORT, load).to_vec(), expected);
}
