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
