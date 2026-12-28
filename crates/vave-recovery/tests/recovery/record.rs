use vave_recovery::{Hold, Reason, Record, StartDecision};

use crate::random::Random;

const POWER_ON: u8 = 1;
const WATCHDOG: u8 = 1 << 2;

const fn hold(has_failed: bool, found_running: bool) -> Hold {
    Hold {
        has_failed,
        found_running,
    }
}

const HOLDS: [Hold; 4] = [
    hold(false, false),
    hold(true, false),
    hold(false, true),
    hold(true, true),
];

fn started(record: Record) -> Record {
    match StartDecision::new(Some(record), WATCHDOG) {
        StartDecision::Run(next) => next,
        StartDecision::EnterDownloadMode(_) => panic!("{record:?} does not start"),
    }
}

fn every_record() -> impl Iterator<Item = Record> {
    let fresh = [Record::default()].into_iter();
    fresh
        .chain(Reason::ALL.map(Record::entering_download_mode))
        .flat_map(|record| HOLDS.map(|hold| record.with_hold(hold)))
        .flat_map(|record| {
            let one = started(record);
            let two = started(one);
            [record, one, two, started(two)]
        })
}

#[test]
fn the_fourth_start_after_three_failures_enters_download_mode() {
    let mut record = Record::default();
    for count in 1..=3 {
        record = started(record);
        assert_eq!(record.count(), count);
    }
    assert_eq!(
        StartDecision::new(Some(record), WATCHDOG),
        StartDecision::EnterDownloadMode(Reason::FailedStarts)
    );
    assert_eq!(started(record.cleared()).count(), 1);
}

#[test]
fn a_start_after_download_mode_runs_and_still_tells_the_reason() {
    for reason in Reason::ALL {
        let next = started(Record::entering_download_mode(reason));
        assert_eq!((next.count(), next.reason()), (1, reason.number()));
        assert_eq!(next.cleared().reason(), reason.number());
    }
}

#[test]
fn a_failed_hold_stays_in_the_record() {
    for hold in HOLDS {
        for reason in Reason::ALL {
            let next = started(Record::entering_download_mode(reason).with_hold(hold));
            assert_eq!((next.hold(), next.cleared().hold()), (hold, hold));
            assert_eq!(next.reason(), reason.number());
        }
    }
}

#[test]
fn a_missing_record_is_a_first_start_unless_the_watchdog_reset_the_chip() {
    for cause in 0..=u8::MAX {
        let decision = StartDecision::new(None, cause);
        if cause & WATCHDOG == 0 {
            assert_eq!(decision, StartDecision::Run(started(Record::default())));
        } else {
            assert_eq!(
                decision,
                StartDecision::EnterDownloadMode(Reason::LostRecord)
            );
        }
    }
    let first = started(Record::default());
    for cause in [0, POWER_ON, WATCHDOG, u8::MAX] {
        assert_eq!(
            StartDecision::new(Some(first), cause),
            StartDecision::Run(started(first))
        );
    }
}

#[test]
fn every_record_survives_its_words() {
    for record in every_record() {
        assert_eq!(Record::from_words(record.to_words()), Some(record));
    }
}

#[test]
fn a_changed_bit_or_pair_of_bits_makes_a_record_invalid() {
    for record in every_record() {
        for first in 0..160 {
            for second in first..160 {
                let mut words = record.to_words();
                words[first / 32] ^= 1 << (first % 32);
                if second != first {
                    words[second / 32] ^= 1 << (second % 32);
                }
                assert_eq!(Record::from_words(words), None, "bits {first}, {second}");
            }
        }
    }
}

#[test]
fn random_and_uniform_memory_holds_no_record() {
    let mut random = Random::new(0x1234_5678);
    for _ in 0..100_000 {
        assert_eq!(Record::from_words([(); 5].map(|()| random.word())), None);
    }
    for word in [0, u32::MAX, 0xaaaa_aaaa, 0x5555_5555] {
        assert_eq!(Record::from_words([word; 5]), None);
    }
}

#[test]
fn every_reason_has_a_number_of_its_own() {
    for (number, reason) in (1..).zip(Reason::ALL) {
        assert_eq!(reason.number(), number);
        assert_eq!(Reason::from_number(number), Some(reason));
    }
    assert_eq!(Reason::from_number(0), None);
    assert_eq!(Reason::from_number(7), None);
}
