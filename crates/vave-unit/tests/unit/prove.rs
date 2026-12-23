extern crate alloc;

use alloc::rc::Rc;
use core::{cell::Cell, time::Duration};

use vave_unit::{Computer as _, Outcome};

use crate::device::{Switch, switched_on_before, unit_switched_on_before};
use crate::fake::{ALIVE, Fake, KEEP_ALIVE, STATUS, STATUS_REQUEST, World};

const STOP_MAIN_LOOP: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x10, 0xf7];
const HOLD_MAIN_LOOP: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x11, 0xf7];
const FAIL_STARTS: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x15, 0xf7];
const DOWNLOAD_MODE: [u8; 6] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

fn alive(reset_cause: u8, count: u8) -> [u8; 12] {
    let mut answer = ALIVE;
    answer[6] = reset_cause;
    answer[8] = count;
    answer
}

/// A test build whose keep-alive answer is `state`, and which calls `obey` with
/// each other message.
fn unit(state: &Rc<Cell<[u8; 12]>>, mut obey: impl FnMut(&mut World, &[u8]) + 'static) -> Fake {
    let state = Rc::clone(state);
    Fake::new("vave-breaker", move |world, message| {
        if message == STATUS_REQUEST {
            world.answer_after(3, &STATUS);
        } else if message == KEEP_ALIVE {
            world.answer_after(3, &state.get());
        } else {
            obey(world, message);
        }
    })
}

fn enters_download_mode(world: &mut World, leaves_after: u64, arrives_after: u64) {
    world.after(leaves_after, |world| world.names.clear());
    world.after(arrives_after, |world| world.downloads = vec!["1-1 9"]);
}

fn restarts_as(answer: [u8; 12]) -> Fake {
    let state = Rc::new(Cell::new(alive(1, 0)));
    let next = Rc::clone(&state);
    unit(&state, move |world, message| {
        assert_eq!(message, STOP_MAIN_LOOP);
        world.after(8000, |world| world.names.clear());
        let next = Rc::clone(&next);
        world.after(9000, move |world| {
            world.names = vec!["vave-breaker"];
            next.set(answer);
        });
    })
}

#[track_caller]
fn proves(fake: &Fake, name: &str, expected: &[&str]) {
    let (result, output) = fake.run(&["prove", name]);
    assert_eq!(result.expect("the unit proves it"), Outcome::Done);
    for line in expected {
        assert!(output.contains(line), "{output}");
    }
}

#[track_caller]
fn proves_nothing(fake: &Fake, name: &str, reason: &str) {
    let (result, _) = fake.run(&["prove", name]);
    let error = result.expect_err("the unit gives no proof");
    assert_eq!(error.exit_code(), 11);
    assert_eq!(
        error.to_string(),
        format!("the unit gave no proof, {reason}")
    );
}

#[test]
fn the_watchdog_restarts_the_unit_and_the_count_goes_on() {
    proves(
        &restarts_as(alive(0x04, 1)),
        "watchdog",
        &[
            "moment = before\nreset_cause = 0x01\n",
            "boot_count = 0\n",
            "sent = stop-main-loop\nanswered_after_ms = 9",
            "moment = after\nreset_cause = 0x04\n",
            "system_reset_cause = 0x01\n",
            "boot_count = 1\n",
        ],
    );
}

#[test]
fn another_reset_or_a_lost_count_is_no_proof_of_the_watchdog() {
    proves_nothing(
        &restarts_as(alive(0x40, 1)),
        "watchdog",
        "the reset cause does not name the watchdog",
    );
    for count in [0, 2] {
        proves_nothing(
            &restarts_as(alive(0x04, count)),
            "watchdog",
            "the boot record did not go on counting",
        );
    }
}

#[test]
fn a_unit_that_only_stands_still_has_no_working_watchdog() {
    let state = Rc::new(Cell::new(alive(4, 0)));
    let fake = unit(&state, |_, _| {});
    proves_nothing(&fake, "watchdog", "the watchdog did not restart it");
}

#[test]
fn download_mode_after_a_watchdog_reset_shows_a_lost_record() {
    let state = Rc::new(Cell::new(alive(1, 0)));
    let fake = unit(&state, |world, _| enters_download_mode(world, 8000, 9000));
    proves_nothing(
        &fake,
        "watchdog",
        "it entered download mode, so the RAM lost the boot record",
    );
}

#[test]
fn three_failed_starts_lead_to_download_mode_once_the_count_is_clear() {
    let state = Rc::new(Cell::new(alive(1, 1)));
    let seen = Rc::clone(&state);
    let fake = unit(&state, move |world, message| {
        assert_eq!((message, seen.get()[8]), (&FAIL_STARTS[..], 0));
        enters_download_mode(world, 8000, 34_000);
    });
    fake.world().after(20_000, move |_| state.set(alive(1, 0)));
    proves(
        &fake,
        "failed-starts",
        &["sent = fail-starts-stopped\narrived_after_ms = 34"],
    );
}

#[test]
fn failed_starts_need_a_clear_count_and_download_mode() {
    let state = Rc::new(Cell::new(alive(1, 1)));
    let fake = unit(&state, |_, _| panic!("the count is not clear"));
    proves_nothing(
        &fake,
        "failed-starts",
        "its count of starts did not return to 0",
    );
    let state = Rc::new(Cell::new(alive(1, 0)));
    let fake = unit(&state, |world, _| world.names.clear());
    proves_nothing(
        &fake,
        "failed-starts",
        "it did not reach download mode in time",
    );
}

fn leaves_after_the_message(milliseconds: u64) -> Fake {
    let state = Rc::new(Cell::new(alive(1, 0)));
    let held = Cell::new(false);
    unit(&state, move |world, message| {
        if message == HOLD_MAIN_LOOP {
            held.set(true);
        } else {
            assert_eq!(message, DOWNLOAD_MODE);
            assert!(held.get(), "the main loop runs");
            enters_download_mode(world, milliseconds, milliseconds + 2000);
        }
    })
}

#[test]
fn only_a_unit_that_leaves_during_the_hold_proves_the_message() {
    proves(
        &leaves_after_the_message(100),
        "usb-recovery",
        &["sent = hold-main-loop\nsent = download-mode\nleft_after_ms = "],
    );
    proves_nothing(
        &leaves_after_the_message(3900),
        "usb-recovery",
        "it did not leave while its main loop was held",
    );
}

#[test]
fn rec_waits_for_a_person() {
    let state = Rc::new(Cell::new(alive(1, 0)));
    let fake = unit(&state, |_, _| {});
    enters_download_mode(&mut fake.world(), 60_000, 70_000);
    let action = "action = switch the unit off within 240 s, hold REC, switch it on within 60 s, and keep REC held for about 3 s\n";
    proves(&fake, "rec", &[action, "state = download-mode\n"]);

    let fake = unit(&state, |_, _| {});
    enters_download_mode(&mut fake.world(), 230_000, 285_000);
    proves(&fake, "rec", &["state = download-mode\n"]);
    let fake = unit(&state, |_, _| {});
    fake.world().after(60_000, |world| world.names.clear());
    proves_nothing(&fake, "rec", "it did not come back on USB");
}

/// A unit that is switched off after 60 s and has its firmware on USB between
/// the given times, in milliseconds after it was switched off.
fn starts_normally(from: u64, until: Option<u64>) -> Fake {
    let fake = unit(&Rc::new(Cell::new(alive(1, 0))), |_, _| {});
    let mut world = fake.world();
    world.after(60_000, |world| world.names.clear());
    world.after(60_000 + from, |world| world.names = vec!["vave-breaker"]);
    if let Some(until) = until {
        world.after(60_000 + until, |world| world.names.clear());
    }
    drop(world);
    fake
}

#[test]
fn a_normal_start_shows_that_rec_was_not_held() {
    for from in [2000, 58_000] {
        let (result, _) = starts_normally(from, None).run(&["prove", "rec"]);
        let error = result.expect_err("REC was not held");
        assert_eq!(error.exit_code(), 13);
        assert_eq!(error.to_string(), "the unit started normally, without REC");
    }
}

#[test]
fn a_unit_that_returns_only_for_a_moment_did_not_start_normally() {
    proves_nothing(
        &starts_normally(2000, Some(4000)),
        "rec",
        "it did not come back on USB",
    );
    let fake = starts_normally(2000, Some(4000));
    fake.world()
        .after(66_000, |world| world.downloads = vec!["1-1 9"]);
    proves(&fake, "rec", &["state = download-mode\n"]);
}

#[test]
fn a_person_who_does_nothing_leaves_rec_untested() {
    let fake = unit(&Rc::new(Cell::new(alive(1, 0))), |_, _| {});
    let (result, _) = fake.run(&["prove", "rec"]);
    let error = result.expect_err("nobody acts");
    assert_eq!(error.exit_code(), 12);
    assert_eq!(error.to_string(), "nobody switched the unit off in time");
}

fn is_left_alone(leaves_after: u64, arrives_after: u64) -> Fake {
    let state = Rc::new(Cell::new(alive(1, 0)));
    let fake = unit(&state, |_, _| panic!("only silence is the trigger"));
    enters_download_mode(&mut fake.world(), leaves_after, arrives_after);
    fake
}

#[test]
fn a_unit_without_messages_enters_download_mode_after_its_time() {
    for leaves_after in [291_000, 300_000, 309_000] {
        let fake = is_left_alone(leaves_after, leaves_after + 2000);
        proves(
            &fake,
            "keep-alive",
            &[
                "waiting = 300 s without a keep-alive message\nleft_after_ms = ",
                "state = download-mode\n",
            ],
        );
        assert_eq!(fake.sent(), [STATUS_REQUEST, KEEP_ALIVE]);
    }
    proves_nothing(
        &is_left_alone(289_000, 291_000),
        "keep-alive",
        "it left before its keep-alive time was over",
    );
    proves_nothing(
        &is_left_alone(311_000, 313_000),
        "keep-alive",
        "it stayed connected without keep-alive messages",
    );
    proves_nothing(
        &is_left_alone(300_000, 321_000),
        "keep-alive",
        "it did not reach download mode in time",
    );
}

#[test]
fn a_connection_that_ends_before_the_trigger_is_no_failure() {
    let fake = Fake::healthy();
    fake.world().names.clear();
    assert_eq!(fake.fail(&["prove", "watchdog"]), 3);
    let fake = Fake::new("vave-breaker", |world, message| {
        if message == STATUS_REQUEST {
            world.answer_after(3, &STATUS);
        }
    });
    assert_eq!(fake.fail(&["prove", "watchdog"]), 5);
}

#[test]
fn a_connection_that_ends_after_the_trigger_is_a_failure() {
    let fake = unit(&Rc::new(Cell::new(alive(1, 0))), |world, message| {
        assert_eq!(message, HOLD_MAIN_LOOP);
        world.ended = true;
    });
    let (result, _) = fake.run(&["prove", "usb-recovery"]);
    let error = result.expect_err("the message cannot be sent");
    assert_eq!(error.exit_code(), 11);
    assert!(
        error
            .to_string()
            .starts_with("the unit gave no proof, the check ended early: the unit disappeared"),
        "{error}"
    );
}

#[test]
fn a_second_unit_in_download_mode_could_give_a_false_proof() {
    let fake = Fake::healthy();
    fake.world().downloads = vec!["1-1 7"];
    assert_eq!(fake.fail(&["prove", "rec"]), 4);
    assert_eq!(fake.world().sent.len(), 0);
}

#[test]
fn a_unit_in_download_mode_is_named_as_such() {
    let fake = Fake::healthy();
    fake.world().names.clear();
    fake.world().downloads = vec!["1-1 7"];
    let (result, _) = fake.run(&["prove", "watchdog"]);
    let error = result.expect_err("no firmware runs");
    assert_eq!(error.exit_code(), 10);
    assert_eq!(error.to_string(), "the unit is in download mode");
}

/// Times since the start around the moment at which the core may clear its count.
const UPTIMES: [u32; 6] = [10_000, 29_900, 29_995, 30_100, 60_000, 280_000];

#[test]
fn the_real_core_proves_the_watchdog_at_any_time_after_the_start() {
    for uptime in UPTIMES {
        let fake = switched_on_before(uptime);
        for _ in 0..2 {
            proves(
                &fake,
                "watchdog",
                &[
                    "boot_count = 0\n",
                    "moment = after\nreset_cause = 0x04\n",
                    "boot_count = 1\n",
                ],
            );
            fake.sleep(Duration::from_secs(31));
        }
    }
}

#[test]
fn the_real_core_proves_failed_starts_at_any_time_after_the_start() {
    for uptime in UPTIMES {
        proves(
            &switched_on_before(uptime),
            "failed-starts",
            &["boot_count = 0\n", "state = download-mode\n"],
        );
    }
}

#[test]
fn the_real_core_proves_the_message_and_the_keep_alive_timer() {
    for uptime in UPTIMES {
        for name in ["usb-recovery", "keep-alive"] {
            proves(
                &switched_on_before(uptime),
                name,
                &["state = download-mode\n"],
            );
        }
    }
}

#[test]
fn the_real_core_stays_out_of_the_way_of_a_person() {
    for uptime in UPTIMES {
        let fake = switched_on_before(uptime);
        enters_download_mode(&mut fake.world(), 235_000, 240_000);
        proves(&fake, "rec", &["state = download-mode\n"]);
    }
}

/// Proves a function on the simulated unit, and starts the unit again.
fn after_the_proof_of(name: &str) -> (Fake, Switch) {
    let (fake, switch) = unit_switched_on_before(1000);
    proves(&fake, name, &["state = download-mode\n"]);
    switch.off(&mut fake.world());
    switch.on(&mut fake.world());
    (fake, switch)
}

/// Lets a person switch the unit off and on every 2 s, 60 s from now.
fn starts_quickly(fake: &Fake, switch: &Switch, starts: u64) {
    fake.sleep(Duration::from_secs(1));
    for start in 0..starts {
        let (off, on) = (switch.clone(), switch.clone());
        let mut world = fake.world();
        world.after(60_000 + start * 2000, move |world| off.off(world));
        world.after(61_000 + start * 2000, move |world| on.on(world));
    }
}

#[test]
fn quick_starts_without_rec_after_failed_starts_cannot_pass_for_rec() {
    let (fake, switch) = after_the_proof_of("failed-starts");
    starts_quickly(&fake, &switch, 4);
    let (result, output) = fake.run(&["prove", "rec"]);
    let error = result.expect_err("the record could not show the difference");
    assert_eq!((error.exit_code(), output.as_str()), (14, ""));
    fake.sleep(Duration::from_secs(60));
    assert_eq!(switch.record(), Some((2, 0)));
    assert_eq!(fake.world().downloads.len(), 1);
}

#[test]
fn quick_starts_without_rec_after_another_step_change_the_record() {
    for (name, reason) in [("usb-recovery", 1), ("keep-alive", 3)] {
        let (fake, switch) = after_the_proof_of(name);
        starts_quickly(&fake, &switch, 4);
        let expected = format!("boot_reason = {reason}\n");
        proves(&fake, "rec", &["boot_count = 0\n", &expected]);
        assert_eq!(switch.record(), Some((2, 0)));
    }
}

#[test]
fn rec_leaves_the_record_as_it_was_before_the_action() {
    for (name, reason) in [("usb-recovery", 1), ("keep-alive", 3)] {
        let (fake, switch) = after_the_proof_of(name);
        let off = switch.clone();
        fake.world().after(60_000, move |world| {
            off.off(world);
            Switch::on_with_rec(world);
        });
        let expected = format!("boot_reason = {reason}\n");
        proves(&fake, "rec", &["boot_count = 0\n", &expected]);
        assert_eq!(switch.record(), Some((reason, 0)));
    }
}

#[test]
fn a_restart_between_two_looks_at_usb_shows_in_the_uptime() {
    let state = Rc::new(Cell::new(alive(1, 0)));
    let uptime = Rc::new(Cell::new(100));
    let (next, restarted) = (Rc::clone(&state), Rc::clone(&uptime));
    let fake = Fake::new("vave-breaker", move |world, message| {
        if message == STATUS_REQUEST {
            let mut status = STATUS;
            status[12..15].copy_from_slice(&[0, 0, uptime.get()]);
            world.answer_after(3, &status);
        } else if message == KEEP_ALIVE {
            world.answer_after(3, &state.get());
        } else {
            let (next, restarted) = (Rc::clone(&next), Rc::clone(&restarted));
            world.after(9000, move |_| {
                next.set(alive(4, 1));
                restarted.set(1);
            });
        }
    });
    proves(&fake, "watchdog", &["moment = after\nreset_cause = 0x04\n"]);
}
