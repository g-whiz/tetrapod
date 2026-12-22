use core::time::Duration;

use crate::fake::{ALIVE, Fake, KEEP_ALIVE, START_TIME, World};

const ALIVE_TEXT: &str = "\
answer = received
reset_cause = 0x01
reset_cause_text = power-on
system_reset_cause = 0x01
system_reset_cause_text = power-on
boot_count = 1
boot_reason = 0
boot_reason_text = none yet
boot_record_written = yes
";

/// Creates a unit that gives these answers in turn and then leaves.
fn answering(answers: Vec<Option<[u8; 12]>>) -> Fake {
    let mut answers = answers.into_iter();
    Fake::new("vave-breaker", move |world: &mut World, message| {
        assert_eq!(message, KEEP_ALIVE);
        match answers.next() {
            Some(Some(answer)) => world.answer_after(3, &answer),
            Some(None) => {}
            None => world.names.clear(),
        }
    })
}

fn times(output: &str) -> Vec<u64> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("time = "))
        .map(|time| time.parse::<u64>().expect("a time is a number") - START_TIME)
        .collect()
}

#[test]
fn keep_alive_repeats_the_message_and_prints_only_changes() {
    let mut cleared = ALIVE;
    cleared[8] = 0;
    let fake = answering(vec![Some(ALIVE), Some(ALIVE), Some(cleared), Some(cleared)]);
    let (result, output) = fake.run(&["keep-alive"]);
    assert_eq!(result.expect_err("the unit leaves").exit_code(), 7);
    let expected = format!("time = {START_TIME}\n{ALIVE_TEXT}\n");
    let changed = output.strip_prefix(&expected).expect("the first answer");
    assert!(changed.contains("\nboot_count = 0\n"));
    assert_eq!(times(&output), [0, 120]);

    let sent: Vec<_> = fake.world().sent.iter().map(|(time, _)| *time).collect();
    assert_eq!(sent.len(), 5);
    for pair in sent.windows(2) {
        assert_eq!(pair[1], pair[0] + Duration::from_secs(60));
    }
}

#[test]
fn keep_alive_goes_on_after_a_missing_and_a_damaged_answer() {
    let mut damaged = ALIVE;
    damaged[5] = 2;
    let fake = answering(vec![Some(ALIVE), None, Some(damaged), Some(ALIVE)]);
    let (_, output) = fake.run(&["keep-alive"]);
    let answers: Vec<_> = output
        .lines()
        .filter_map(|line| line.strip_prefix("answer = "))
        .collect();
    assert_eq!(answers, ["received", "none", "damaged", "received"]);
}

#[test]
fn keep_alive_ends_when_the_first_message_gets_no_answer() {
    let fake = answering(vec![None]);
    assert_eq!(fake.fail(&["keep-alive"]), 5);
}

#[test]
fn keep_alive_leaves_the_device_free_between_messages() {
    let fake = answering(vec![Some(ALIVE), Some(ALIVE)]);
    fake.world()
        .after(30_000, |world| assert_eq!(world.opened, 0));
    let (_, output) = fake.run(&["keep-alive"]);
    assert_eq!(times(&output), [0]);
}

#[test]
fn keep_alive_names_every_cause_and_reason() {
    let reasons = [
        "none yet",
        "a host sent the message for download mode",
        "three starts in a row failed",
        "no keep-alive message came in time",
        "REC was held at the start",
        "a watchdog reset left no valid boot record",
        "the watchdog did not start",
        "not a known reason",
    ];
    for (number, text) in (0..).zip(reasons) {
        let mut answer = ALIVE;
        answer[6..11].copy_from_slice(&[0x46, 0x20, 3, number, 1]);
        let (_, output) = answering(vec![Some(answer)]).run(&["keep-alive"]);
        for line in [
            "reset_cause = 0x46",
            "reset_cause_text = bit 1, watchdog, reset through PR_PWR",
            "system_reset_cause_text = core reset",
            "boot_count = 3",
            &format!("boot_reason = {number}"),
            &format!("boot_reason_text = {text}"),
            "boot_record_written = no",
        ] {
            assert!(output.lines().any(|found| found == line), "{line}");
        }
    }
}

#[test]
fn a_keep_alive_answer_with_impossible_content_is_damaged() {
    for (index, value) in [(5, 0), (8, 4), (10, 2)] {
        let mut answer = ALIVE;
        answer[index] = value;
        let fake = answering(vec![Some(answer)]);
        assert_eq!(fake.fail(&["keep-alive"]), 6, "byte {index} is {value}");
    }
}
