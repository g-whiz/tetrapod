use core::time::Duration;
use std::io::{self, ErrorKind, Write};

use vave_unit::run;

use crate::fake::{ALIVE, Fake, KEEP_ALIVE, START_TIME, STATUS, STATUS_REQUEST, World};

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
        if message == STATUS_REQUEST {
            return;
        }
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

fn keep_alive_times(fake: &Fake) -> Vec<Duration> {
    let world = fake.world();
    let messages = world.sent.iter();
    messages
        .filter(|(_, message)| message == &KEEP_ALIVE)
        .map(|(time, _)| *time)
        .collect()
}

/// Creates a unit that tells these uptimes in turn and then leaves.
fn with_uptimes(uptimes: Vec<u32>) -> Fake {
    let mut uptimes = uptimes.into_iter();
    Fake::new("vave-breaker", move |world: &mut World, message| {
        if message == KEEP_ALIVE {
            return world.answer_after(3, &ALIVE);
        }
        let Some(uptime) = uptimes.next() else {
            return world.names.clear();
        };
        let mut status = STATUS;
        for (byte, shift) in status[12..15].iter_mut().zip([14, 7, 0]) {
            *byte = u8::try_from(uptime >> shift & 0x7f).unwrap();
        }
        world.answer_after(3, &status);
    })
}

#[test]
fn keep_alive_ends_when_the_unit_has_started_again_between_two_messages() {
    for uptimes in [vec![100, 160, 18], vec![20, 38], vec![20, 21]] {
        let count = uptimes.len();
        let fake = with_uptimes(uptimes);
        let (result, _) = fake.run(&["keep-alive"]);
        let error = result.expect_err("the unit started again");
        assert_eq!(error.exit_code(), 7);
        assert_eq!(error.to_string(), "the unit started again");
        assert_eq!(keep_alive_times(&fake).len(), count);
    }
}

#[test]
fn keep_alive_goes_on_while_the_uptime_grows() {
    for uptimes in [vec![1, 61, 120, 181], vec![2_097_100, 2_097_151, 2_097_151]] {
        let count = uptimes.len();
        let fake = with_uptimes(uptimes);
        let (result, _) = fake.run(&["keep-alive"]);
        assert_eq!(
            result.expect_err("the unit leaves").to_string(),
            "the unit disappeared: no such device"
        );
        assert_eq!(keep_alive_times(&fake).len(), count + 1);
    }
}

#[test]
fn keep_alive_repeats_the_message_and_prints_the_content_only_when_it_changes() {
    let mut cleared = ALIVE;
    cleared[8] = 0;
    let fake = answering(vec![Some(ALIVE), Some(ALIVE), Some(cleared), Some(cleared)]);
    let (result, output) = fake.run(&["keep-alive"]);
    assert_eq!(result.expect_err("the unit leaves").exit_code(), 7);
    let expected = format!("time = {START_TIME}\n{ALIVE_TEXT}\n");
    let rest = output.strip_prefix(&expected).expect("the first answer");
    let answers: Vec<_> = rest.split("\n\n").collect();
    let unchanged = |seconds| format!("time = {}\nanswer = unchanged", START_TIME + seconds);
    assert_eq!(answers[0], unchanged(60));
    assert!(answers[1].contains("\nboot_count = 0\n"));
    assert_eq!(answers[2], unchanged(180));
    assert_eq!(times(&output), [0, 60, 120, 180, 240]);

    let sent: Vec<_> = keep_alive_times(&fake);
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
fn keep_alive_goes_on_after_another_program_has_used_the_device() {
    let fake = answering(vec![Some(ALIVE), Some(ALIVE)]);
    let busy = |world: &mut World| world.open_error = Some(ErrorKind::WouldBlock);
    fake.world().after(30_000, busy);
    fake.world().after(90_000, |world| world.open_error = None);
    let (_, output) = fake.run(&["keep-alive"]);
    let answers: Vec<_> = output
        .lines()
        .filter_map(|line| line.strip_prefix("answer = "))
        .collect();
    assert_eq!(answers, ["received", "busy", "received"]);
}

/// An output whose reader leaves after some writes.
struct Closing(usize);

impl Write for Closing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(1)
            .ok_or_else(|| io::Error::from(ErrorKind::BrokenPipe))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn keep_alive_sends_nothing_more_after_its_output_has_closed() {
    let fake = answering(vec![Some(ALIVE); 10]);
    let mut output = Closing(3);
    let error = run(&["keep-alive".into()], &fake, &mut output).expect_err("the output closes");
    assert_eq!(error.exit_code(), 1);
    assert_eq!(keep_alive_times(&fake).len(), 1);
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
    assert_eq!(times(&output), [0, 60, 120]);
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
