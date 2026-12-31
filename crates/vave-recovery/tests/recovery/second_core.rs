use vave_recovery::{
    CodeWindows, FailingStarts, LastPass, Mailbox, Phase, Record, SecondCoreAnswer,
    SecondCoreStart, SectorMark, Step, StepMark, StepOutcome, StepReport,
    interface::BOOT_RECORD_ADDRESS, judge_hold, judge_reset,
};

const HELD: u32 = 0x0100_0002;
const RELEASED: u32 = 0x0100_0000;
const SECOND: u32 = 24_000_000;
const FED: u32 = SECOND / 2;
/// The control register of TIMER4 while it counts.
const RUNNING: u32 = 9;

/// What a start finds after a reset that held the processor and cleared the timer.
const FOUND: SecondCoreStart = SecondCoreStart {
    controls: [HELD; 2],
    counters: [500; 2],
    timer: [9, SECOND],
};

fn every_report() -> impl Iterator<Item = StepReport> {
    Step::ALL.into_iter().flat_map(|step| {
        StepOutcome::ALL.into_iter().map(move |outcome| StepReport {
            step,
            outcome,
            values: [1, 2, 3, u32::MAX, 5, 6, 7, 0x8000_0000],
        })
    })
}

/// Checks that no change of a single bit leaves words valid.
fn check_bits<const N: usize>(words: [u32; N], is_valid: impl Fn([u32; N]) -> bool) {
    assert!(is_valid(words));
    for index in 0..N {
        for bit in 0..32 {
            let mut changed = words;
            changed[index] ^= 1 << bit;
            assert!(!is_valid(changed), "{index} {bit}");
        }
    }
}

#[test]
fn a_record_with_a_changed_bit_is_invalid() {
    assert_eq!(SecondCoreStart::from_words(FOUND.to_words()), Some(FOUND));
    check_bits(FOUND.to_words(), |words| {
        SecondCoreStart::from_words(words).is_some()
    });
    for step in Step::ALL {
        for phase in [Phase::Begin, Phase::Check] {
            let mark = StepMark { step, phase };
            assert_eq!(StepMark::from_words(mark.to_words()), Some(mark));
            check_bits(mark.to_words(), |words| {
                StepMark::from_words(words).is_some()
            });
        }
    }
    for report in every_report() {
        assert_eq!(StepReport::from_words(report.to_words()), Some(report));
        check_bits(report.to_words(), |words| {
            StepReport::from_words(words).is_some()
        });
    }
}

#[test]
fn the_records_lie_one_after_another() {
    let places = [
        (BOOT_RECORD_ADDRESS, Record::WORDS),
        (CodeWindows::ADDRESS, CodeWindows::WORDS),
        (SecondCoreStart::ADDRESS, SecondCoreStart::WORDS),
        (FailingStarts::ADDRESS, FailingStarts::WORDS),
        (StepMark::ADDRESS, StepMark::WORDS),
        (StepReport::ADDRESS, StepReport::WORDS),
        (SectorMark::ADDRESS, SectorMark::WORDS),
        (Mailbox::CODE, 64),
        (Mailbox::COUNTER, 3),
        (Mailbox::END, 0),
    ];
    for [(start, words), (next, _)] in places.array_windows() {
        assert!(start + 4 * words <= *next, "{start:#x}");
    }
}

#[test]
fn both_halves_of_an_answer_give_it_back() {
    for report in every_report() {
        for (start, flags) in [(None, false), (Some(FOUND), true)] {
            let answer = SecondCoreAnswer {
                start,
                report: Some(report),
                has_mailbox: flags,
                has_failed_hold: !flags,
            };
            let [first, second] = [false, true].map(|is_second| answer.to_message(is_second));
            let body = |message: &[u8]| message[1..43].iter().all(|byte| *byte < 0x80);
            assert!(body(&first) && body(&second));
            assert_eq!(
                SecondCoreAnswer::from_messages([first, second]),
                Some(answer)
            );
            assert_eq!(SecondCoreAnswer::from_messages([first, first]), None);
        }
    }
    let empty = SecondCoreAnswer::default();
    let halves = [false, true].map(|is_second| empty.to_message(is_second));
    assert_eq!(SecondCoreAnswer::from_messages(halves), Some(empty));
}

#[test]
fn halves_of_two_answers_are_none() {
    let [passed, late] = [StepOutcome::Passed, StepOutcome::Late].map(|outcome| SecondCoreAnswer {
        report: Some(StepReport {
            outcome,
            ..StepReport::begun(Step::Fault)
        }),
        ..SecondCoreAnswer::default()
    });
    let halves = [passed.to_message(false), late.to_message(true)];
    assert_eq!(SecondCoreAnswer::from_messages(halves), None);
}

#[test]
fn a_hold_passes_only_when_nothing_moved() {
    assert_eq!(judge_hold(FOUND, 500), StepOutcome::Passed);
    for (controls, counters, outcome) in [
        ([HELD; 2], [499; 2], StepOutcome::Unexplained),
        ([HELD; 2], [500, 501], StepOutcome::Unexplained),
        ([RELEASED; 2], [600, 700], StepOutcome::RanOn),
        ([RELEASED; 2], [500; 2], StepOutcome::Unexplained),
        ([RELEASED, HELD], [500; 2], StepOutcome::Unexplained),
    ] {
        let found = SecondCoreStart {
            controls,
            counters,
            ..FOUND
        };
        assert_eq!(judge_hold(found, 500), outcome, "{found:?}");
    }
}

#[test]
fn a_reset_passes_only_when_the_program_ran_until_it() {
    let until = FED + 8 * SECOND;
    let with = |controls, counters| SecondCoreStart {
        controls,
        counters,
        ..FOUND
    };
    for (found, ran, outcome) in [
        (FOUND, until, StepOutcome::Passed),
        (FOUND, FED + 7 * SECOND, StepOutcome::Passed),
        (FOUND, FED + 7 * SECOND - 1, StepOutcome::StoppedBefore),
        (FOUND, FED, StepOutcome::StoppedBefore),
        (FOUND, FED - 1, StepOutcome::HeldLater),
        (with([RELEASED; 2], [500, 501]), until, StepOutcome::RanOn),
        (
            with([RELEASED; 2], [500; 2]),
            until,
            StepOutcome::Unexplained,
        ),
        (with([HELD; 2], [500, 501]), until, StepOutcome::Unexplained),
        (
            with([HELD, RELEASED], [500; 2]),
            until,
            StepOutcome::Unexplained,
        ),
    ] {
        let last = LastPass {
            count: ran,
            control: RUNNING,
        };
        assert_eq!(judge_reset(found, FED, last), outcome, "{found:?} {ran}");
    }
}

#[test]
fn a_reset_that_keeps_the_count_passes_only_when_the_program_stopped_with_the_timer() {
    let fed = 41_558;
    let kept = 199_669_164;
    let found = SecondCoreStart {
        controls: [HELD; 2],
        counters: [110_904_383; 2],
        timer: [0, kept],
    };
    let with = |timer| SecondCoreStart { timer, ..found };
    let moving = SecondCoreStart {
        counters: [110_904_383, 110_904_384],
        ..found
    };
    let released = SecondCoreStart {
        controls: [RELEASED; 2],
        ..moving
    };
    for (found, count, control, outcome) in [
        (found, kept - 1, RUNNING, StepOutcome::Passed),
        (found, kept, RUNNING, StepOutcome::Passed),
        (found, kept - 24, RUNNING, StepOutcome::Passed),
        (found, kept - 25, RUNNING, StepOutcome::StoppedBefore),
        (found, fed - 1, RUNNING, StepOutcome::StoppedBefore),
        (found, kept, 0, StepOutcome::HeldLater),
        (found, kept + 1, RUNNING, StepOutcome::Unexplained),
        (
            with([RUNNING, kept]),
            kept - 1,
            RUNNING,
            StepOutcome::TimerKept,
        ),
        (
            with([0, fed + 7 * SECOND]),
            fed + 7 * SECOND,
            RUNNING,
            StepOutcome::Passed,
        ),
        (
            with([0, fed + 7 * SECOND - 1]),
            fed + 7 * SECOND - 1,
            RUNNING,
            StepOutcome::Unexplained,
        ),
        (moving, kept - 1, RUNNING, StepOutcome::Unexplained),
        (released, kept, 0, StepOutcome::RanOn),
    ] {
        let last = LastPass { count, control };
        assert_eq!(judge_reset(found, fed, last), outcome, "{found:?} {last:?}");
    }
}
