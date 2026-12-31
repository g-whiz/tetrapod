use vave_emulator_runner::{
    Build, RecoveryError, Selection, check_recovery, check_recovery_within,
};

const PARAMETERS: usize = 0x1e0;
const CLOCK_TICKS: usize = 0x1f0;

/// How long each scenario looks for the USB device of an image that has none. The slowest
/// build of this project needs 371 ms of the emulated time.
const CONNECTION_MS: u64 = 500;

/// What a scenario says about an image that does nothing at all.
const REASONS: [&str; 6] = [
    "the host found no USB device within 500 ms",
    "the boot record is [",
    "the clock switches made [] and 0 writes",
    "no reset with cause 0x04 within",
    "no download mode within",
    "[00000000, 00000000, 00000000, 00000000, 00000000, 00000000",
];

/// `1: goto 1b`
const ENDLESS_LOOP: [u8; 2] = [0xf7, 0x9f];

fn endless_loop(parameters: [u32; 3], clock_ticks: u32) -> Vec<u8> {
    let mut image = vec![0; CLOCK_TICKS + 4];
    image[..2].copy_from_slice(&ENDLESS_LOOP);
    let words = parameters.map(u32::to_le_bytes);
    image[PARAMETERS..PARAMETERS + 12].copy_from_slice(words.as_flattened());
    image[CLOCK_TICKS..].copy_from_slice(&clock_ticks.to_le_bytes());
    image
}

#[test]
fn an_image_without_a_recovery_core_fails_every_scenario() {
    let (release, test) = (
        endless_loop([0, 30, 0], 2458),
        endless_loop([300, 30, 1], 2458),
    );
    let failures = [Build::Release, Build::Test].map(|build| {
        let selection = Selection::Booting(build);
        let error = check_recovery_within(&release, &test, selection, CONNECTION_MS).unwrap_err();
        let RecoveryError::Scenarios { failures } = error else {
            panic!("the images hold the right parameters");
        };
        failures
    });
    assert_eq!(
        failures.each_ref().map(Vec::len),
        [16, 115],
        "one scenario boots both builds: {failures:?}"
    );
    let mut failures = failures.concat();
    failures.sort_unstable();
    failures.dedup_by_key(|(name, _)| *name);
    for name in [
        "cold start with zeroed RAM",
        "stopped main loop",
        "three failed starts",
        "REC held",
        "second processor that cannot be held",
        "steps 1 to 4 with the second processor",
        "clock left at 360 MHz",
        "requests and commands that need no reset",
        "panic",
        "silence when the demo song ends in a panic",
        "display that never answers a release build",
    ] {
        assert!(
            failures.iter().any(|(failed, _)| *failed == name),
            "{failures:?}"
        );
    }
    assert_eq!(failures.len(), 130, "{failures:?}");
    for (name, reason) in &failures {
        assert!(
            REASONS.iter().any(|text| reason.contains(text)),
            "{name}: {reason}"
        );
    }
}

#[test]
fn images_with_other_parameters_are_not_run() {
    let release = endless_loop([0, 30, 0], 2458);
    let error = check_recovery(&release, &release, Selection::All).unwrap_err();
    assert_eq!(error, RecoveryError::Parameters);
    assert!(error.to_string().contains("parameters"), "{error}");
}

#[test]
fn images_that_check_for_another_clock_are_not_run() {
    let release = |ticks| endless_loop([0, 30, 0], ticks);
    let test = |ticks| endless_loop([300, 30, 1], ticks);
    for (release, test) in [(release(2185), test(2458)), (release(2458), test(2185))] {
        let error = check_recovery(&release, &test, Selection::All).unwrap_err();
        assert_eq!(error, RecoveryError::ClockTicks);
        assert!(error.to_string().contains("320 MHz"), "{error}");
    }
}
