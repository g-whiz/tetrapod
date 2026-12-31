use vave_hal::{Reporter, Reports};

const MS: u32 = 24_000;
const PATHS: [Reporter; 3] = [Reporter::MainLoop, Reporter::Audio, Reporter::Usb];

/// Returns whether the driver may go on at `now`, in ms, when an operation has ended at
/// `last_end`, every path but `silent` reports, and the watchdog was fed at `fed`.
fn has_rested(now: u32, last_end: u32, fed: Option<u32>, silent: Option<Reporter>) -> bool {
    let reports = Reports::new();
    for path in PATHS {
        let is_silent = silent == Some(path);
        let time = if is_silent { last_end - 1 } else { now };
        reports.note(path, time * MS);
    }
    if let Some(fed) = fed {
        reports.note(Reporter::Watchdog, fed * MS);
    }
    reports.has_rested(|| now * MS, last_end * MS)
}

/// The core counts the time to the next feed anew after each operation, so it leaves out the
/// feed that would be due then.
#[test]
fn no_noted_feed_is_later_than_the_last_one_of_the_core() {
    for (operation, pause) in [(1, 20), (20, 20), (400, 20), (400, 350), (1_900, 299)] {
        let reports = Reports::new();
        let (mut fed, mut open_since, mut last_dark) = (100, 100, 100);
        let mut next_operation = 1_000;
        let mut now = 100;
        while now < 20_000 {
            now += 1;
            if now == next_operation {
                now += operation;
                (last_dark, open_since) = (now, now);
                next_operation = now + pause;
            }
            if now - open_since >= 250 {
                (fed, open_since) = (now, now);
            }
            reports.note_feed(now * MS, last_dark * MS);
            for path in PATHS {
                reports.note(path, now * MS);
            }
            let is_too_old = now - fed > 800;
            let short = reports.has_rested(|| now * MS, (now - 20) * MS);
            assert!(
                !(short && is_too_old),
                "{operation} {pause} at {now}, fed at {fed}"
            );
        }
    }
}

#[test]
fn a_short_pause_suffices_only_after_a_young_feed() {
    for (pause, feed_age, expected) in [
        (19, Some(100), false),
        (20, Some(100), true),
        (20, Some(800), true),
        (20, Some(801), false),
        (20, None, false),
        (349, Some(801), false),
        (350, Some(801), true),
        (350, Some(1_001), false),
        (350, None, false),
    ] {
        let now = 5_000;
        let fed = feed_age.map(|age| now - age);
        let found = has_rested(now, now - pause, fed, None);
        assert_eq!(found, expected, "{pause} ms, fed {feed_age:?} ms ago");
    }
}

/// A step between two operations can take longer than the pause.
#[test]
fn a_long_step_needs_a_new_report_of_the_paths_that_it_held_up() {
    for pause in [20, 60, 350] {
        for silent in [Reporter::Audio, Reporter::Usb] {
            let now = 5_000;
            assert!(!has_rested(now, now - pause, Some(now), Some(silent)));
            assert!(has_rested(now, now - pause, Some(now), None));
        }
    }
}
