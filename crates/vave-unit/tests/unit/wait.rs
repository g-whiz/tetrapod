use core::time::Duration;

use vave_unit::{Computer as _, Outcome};

use crate::fake::{Fake, STATUS_TEXT, Task};

const IN_DOWNLOAD_MODE: &str = "state = download-mode\n";

fn restarting() -> Fake {
    let fake = Fake::healthy();
    let mut world = fake.world();
    world.names.clear();
    world.downloads = vec!["1-1 7"];
    world.after(5000, |world| world.downloads.clear());
    drop(world);
    fake
}

#[test]
fn wait_ends_when_the_restarted_unit_answers() {
    let fake = restarting();
    fake.world()
        .after(8000, |world| world.names = vec!["vave-breaker"]);
    let (result, output) = fake.run(&["wait"]);
    assert_eq!(result.expect("the unit answers"), Outcome::Done);
    let output = output.strip_prefix("state = running\ntime = ");
    assert!(
        output
            .expect("the state comes first")
            .ends_with(STATUS_TEXT)
    );
    assert_eq!(fake.world().stored, [""; 0]);
}

#[test]
fn wait_reports_a_unit_that_comes_back_in_download_mode() {
    let fake = restarting();
    fake.world()
        .after(5000, |world| world.names = vec!["vave-breaker"]);
    fake.world().after(5100, |world| world.names.clear());
    fake.world()
        .after(9000, |world| world.downloads = vec!["1-1 9"]);
    let (result, output) = fake.run(&["wait"]);
    let outcome = result.expect("the unit comes back");
    assert_eq!((outcome, outcome.exit_code()), (Outcome::DownloadMode, 10));
    assert_eq!(output, IN_DOWNLOAD_MODE);
    assert!(fake.elapsed() < Duration::from_secs(10));
}

#[test]
fn wait_notices_a_return_to_download_mode_between_two_looks() {
    let fake = Fake::healthy();
    fake.world().names.clear();
    fake.world().downloads = vec!["1-1 7"];
    fake.world()
        .after(5000, |world| world.downloads = vec!["1-1 9"]);
    let (result, _) = fake.run(&["wait"]);
    assert_eq!(result.ok(), Some(Outcome::DownloadMode));
    assert!(fake.elapsed() < Duration::from_secs(6));
}

#[test]
fn wait_gives_a_unit_that_never_leaves_download_mode_the_whole_time() {
    let fake = Fake::healthy();
    fake.world().names.clear();
    fake.world().downloads = vec!["1-1 7"];
    let (result, output) = fake.run(&["wait"]);
    assert_eq!(result.ok(), Some(Outcome::DownloadMode));
    assert_eq!(output, IN_DOWNLOAD_MODE);
    assert!(fake.elapsed() >= Duration::from_secs(60));
}

#[test]
fn wait_ends_when_the_devices_cannot_be_listed() {
    let fake = Fake::healthy();
    fake.world().names.clear();
    fake.world()
        .after(5000, |world| world.failing.push(Task::ListDevices));
    assert_eq!(fake.fail(&["wait"]), 1);
    assert!(fake.elapsed() < Duration::from_secs(6));
}

#[test]
fn wait_ends_after_a_minute_without_a_unit() {
    let fake = restarting();
    assert_eq!(fake.fail(&["wait"]), 3);
    let waited = fake.elapsed();
    assert!(waited >= Duration::from_secs(60) && waited < Duration::from_secs(61));
}

#[test]
fn wait_says_why_a_unit_that_is_there_does_not_count() {
    let silent = Fake::new("vave-breaker", |_, _| {});
    assert_eq!(silent.fail(&["wait"]), 5);

    let stock = Fake::new("FM-1", |_, _| {});
    assert_eq!(stock.fail(&["wait"]), 8);
    assert_eq!(stock.sent(), [[]; 0]);

    let several = Fake::healthy();
    several.world().names.push("FM-1");
    assert_eq!(several.fail(&["wait"]), 4);
    assert_eq!(several.elapsed(), Duration::ZERO);
}
