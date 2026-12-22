use vave_emulator_runner::{RecordError, StopAt, describe_log, holds_log_register, record};

/// `1: goto 1b`
const ENDLESS_LOOP: [u8; 2] = [0xf7, 0x9f];

/// `r0 = 0x1eee244; r1 = -2; [r0+0] = r1; 1: goto 1b`
const LOG_ONE_WORD: [u8; 12] = [
    0xc0, 0xff, 0x44, 0xe2, 0xee, 0x01, 0x11, 0x3e, 0x81, 0x60, 0xf7, 0x9f,
];

/// `r0 = 0x1eee240; r1 = 231; [r0+0] = r1; r0 = 0x1eee340; r1 = 32;
/// [r0+0] = r1; r2 = 0; [r2+0] = r1; 1: goto 1b`, which opens access to the
/// guard against invalid writes, arms it, and then writes to address 0.
const TRIP_GUARD: [u8; 26] = [
    0xc0, 0xff, 0x40, 0xe2, 0xee, 0x01, 0x79, 0x27, 0x81, 0x60, 0xc0, 0xff, 0x40, 0xe3, 0xee, 0x01,
    0x49, 0x20, 0x81, 0x60, 0x42, 0x20, 0xa1, 0x60, 0xf7, 0x9f,
];

fn fault_reason(image: &[u8]) -> String {
    match record(image, StopAt::Frames(1), 20).unwrap_err() {
        RecordError::Fault { reason, .. } => reason,
        error => panic!("{error}"),
    }
}

#[test]
fn an_image_that_never_plays_a_frame_times_out() {
    let error = record(&ENDLESS_LOOP, StopAt::Frames(1), 20).unwrap_err();
    assert!(
        matches!(error, RecordError::Timeout { limit_ms: 20, .. }),
        "{error}"
    );
}

#[test]
fn an_image_that_never_logs_times_out() {
    let error = record(&ENDLESS_LOOP, StopAt::LogEnd(b"DONE"), 20).unwrap_err();
    assert!(matches!(error, RecordError::Timeout { .. }), "{error}");
}

#[test]
fn a_timeout_keeps_the_exact_bytes_of_the_log() {
    let error = record(&LOG_ONE_WORD, StopAt::Frames(1), 20).unwrap_err();
    assert_eq!(
        error,
        RecordError::Timeout {
            limit_ms: 20,
            log: vec![0xfe, 0xff, 0xff, 0xff],
        }
    );
}

#[test]
fn an_erased_flash_faults_on_its_first_instruction() {
    let reason = fault_reason(&[0xff; 64]);
    assert!(reason.contains("UnknownInstruction"), "{reason}");
}

#[test]
fn a_tripped_guard_is_a_fault_although_the_processor_goes_on() {
    let reason = fault_reason(&TRIP_GUARD);
    assert!(reason.contains("a guard tripped"), "{reason}");
}

#[test]
fn the_log_register_and_its_neighbours_are_found_at_any_position() {
    let load = |low| [0xc5, 0xff, low, 0xe2, 0xee, 0x01];
    for low in [0x40, 0x44, 0x4f] {
        assert!(holds_log_register(&load(low)), "{low:#x}");
    }
    for low in [0x3f, 0x50] {
        assert!(!holds_log_register(&load(low)), "{low:#x}");
    }
    assert!(!holds_log_register(&[0x44, 0xe2, 0xee, 0x02, 0x01]));
    assert!(!holds_log_register(&[]));
}

#[test]
fn the_neighbours_of_the_log_register_are_allowed_in_the_recovery_core_only() {
    let holds_it_at = |offset: usize| {
        let mut image = vec![0; 0x2000];
        image[offset..offset + 4].copy_from_slice(&[0x40, 0xe2, 0xee, 0x01]);
        holds_log_register(&image)
    };
    assert!(holds_it_at(0x2df));
    assert!(!holds_it_at(0x2e0));
    assert!(!holds_it_at(0x12df));
    assert!(holds_it_at(0x12e0));
}

#[test]
fn a_long_log_is_described_by_its_length_and_its_end() {
    assert_eq!(describe_log(b"a\n\x80"), r#"log of 3 bytes "a\n\x80""#);
    let description = describe_log(&[vec![b'a'; 200_000], vec![b'b']].concat());
    assert!(description.starts_with("log of 200001 bytes \"...a"));
    assert!(description.ends_with("ab\""));
    assert!(description.len() < 200, "{description}");
}

/// `r0 = address; r1 = value; [r0+0] = r1`
fn store(address: u32, value: u32) -> Vec<u8> {
    let load = |register, constant: u32| {
        let [a, b, c, d] = constant.to_le_bytes();
        [register, 0xff, a, b, c, d]
    };
    [&load(0xc0, address)[..], &load(0xc1, value), &[0x81, 0x60]].concat()
}

/// `r0 = address; b[r0+0] = r1`
fn store_byte(address: u32) -> Vec<u8> {
    let [code @ .., _, _] = &store(address, 0)[..] else {
        panic!("a store has more than two bytes");
    };
    [code, &[0x89, 0x40]].concat()
}

/// Lets the image write what only the board support crate writes.
fn after_the_switch() -> Vec<u8> {
    store(0x01ee_f100, 0)
}

/// Writes one register of the power domain, and reads the bridge after each byte
/// for as long as it is busy: `r2 = [r0+0]`, three times.
fn store_in_power_domain(register: u8, value: u8) -> Vec<u8> {
    const CONTROL: u32 = 0x1_3e08;
    const DATA: u32 = 0x1_3e0c;
    let mut code = store(CONTROL, 0x01);
    for byte in [0, register, value] {
        code.extend(store(DATA, byte.into()));
        code.extend(store(CONTROL, 0x11));
        code.extend([0x02, 0x60].repeat(3));
    }
    code.extend(store(CONTROL, 0));
    code
}

fn then_loop(code: Vec<u8>) -> Vec<u8> {
    [code, ENDLESS_LOOP.to_vec()].concat()
}

#[test]
fn a_write_to_a_clock_or_power_register_that_no_source_allows_is_a_fault() {
    for (address, value) in [
        (0x1_0008, 0x0001_0100),
        (0x1_000c, 0x1c0),
        (0x1_0010, 0x4),
        (0x1_0014, 0x0150_0002),
        (0x1_1900, 1),
        (0x1_19a8, 0),
        (0x4_0200, 0x8088_03b5),
    ] {
        for start in [Vec::new(), after_the_switch()] {
            let code = [start, store(address, value)].concat();
            let reason = fault_reason(&then_loop(code));
            assert!(reason.contains("clock or power register"), "{reason}");
        }
    }
    for (register, value) in [
        (0x00, 0x03),
        (0x05, 0x07),
        (0x06, 0x02),
        (0x09, 0x0f),
        (0x17, 0x01),
        (0x18, 0x00),
        (0x80, 0x1c),
    ] {
        let reason = fault_reason(&then_loop(store_in_power_domain(register, value)));
        assert!(reason.contains("of the power domain"), "{reason}");
    }
}

#[test]
fn a_write_that_a_source_allows_is_no_fault() {
    let code = [
        after_the_switch(),
        store(0x1_0014, 0x0150_0006),
        store_in_power_domain(0x06, 0x01),
        store_in_power_domain(0x09, 0x01),
        store_in_power_domain(0x80, 0x4d),
    ]
    .concat();
    let error = record(&then_loop(code), StopAt::Frames(1), 20).unwrap_err();
    assert!(matches!(error, RecordError::Timeout { .. }), "{error}");
}

#[test]
fn a_clock_switch_that_goes_on_in_flash_is_a_fault() {
    let reason = fault_reason(&then_loop(store(0x1_000c, 0xc1)));
    assert!(reason.contains("outside RAM"), "{reason}");
}

#[test]
fn a_write_that_only_the_board_support_crate_makes_is_a_fault_before_the_switch() {
    let reason = fault_reason(&then_loop(store(0x1_0014, 0x0150_0006)));
    assert!(reason.contains("clock or power register"), "{reason}");
}

#[test]
fn a_write_of_a_part_of_a_clock_or_power_register_is_a_fault() {
    for address in [0x1_000c, 0x1_19a9, 0x1_3e08, 0x1_3e0c] {
        let reason = fault_reason(&then_loop(store_byte(address)));
        assert!(reason.contains("a part of the register"), "{reason}");
    }
}

#[test]
fn a_fault_does_not_hide_the_forbidden_write_before_it() {
    let jump_over_two_bytes = vec![0x04, 0x81, 0, 0];
    let code = [store(0x1_0008, 0), jump_over_two_bytes, vec![0xff; 16]].concat();
    let reason = fault_reason(&code);
    assert!(reason.contains("clock or power register"), "{reason}");
    assert!(reason.contains("UnknownInstruction"), "{reason}");
}
