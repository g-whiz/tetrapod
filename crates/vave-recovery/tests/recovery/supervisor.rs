use vave_recovery::{
    ANSWER_BYTES, Bridge, Duties, MESSAGE_HEADER, Parameters, Path, Progress, Reason, Record,
    StartDecision, Supervisor, TICKS_PER_MS,
};

use crate::random::Random;

const DOWNLOAD: [u8; 6] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];
const KEEP_ALIVE: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x01, 0xf7];
const NO_LIMITS: Parameters = Parameters::new(0, u32::MAX);

struct Bench {
    supervisor: Supervisor,
    progress: Progress,
    now: u32,
}

impl Bench {
    fn new(parameters: Parameters) -> Self {
        let StartDecision::Run(record) = StartDecision::new(None, 0) else {
            panic!("a fresh record does not start");
        };
        Self {
            supervisor: Supervisor::new(parameters, record, 0x04, 0x20),
            progress: Progress::default(),
            now: u32::MAX - 100 * TICKS_PER_MS,
        }
    }

    fn tick(&mut self, paths: &[Path]) -> Duties {
        for &path in paths {
            self.progress.report(path);
        }
        let duties = self
            .supervisor
            .tick(self.now, self.progress.take(), Bridge::Idle);
        self.now = self.now.wrapping_add(TICKS_PER_MS);
        duties
    }

    fn tick_after(&mut self, ms: u32, paths: &[Path]) -> Duties {
        self.now = self.now.wrapping_add((ms - 1) * TICKS_PER_MS);
        self.tick(paths)
    }

    fn feeds(&mut self, ms: u32, paths: &[Path]) -> Vec<u32> {
        (0..ms).filter(|_| self.tick(paths).feed).collect()
    }

    fn send(&mut self, message: &[u8]) -> Option<Reason> {
        message
            .iter()
            .find_map(|&byte| self.supervisor.receive(byte))
    }
}

fn all_but(stopped: Path) -> Vec<Path> {
    Path::ALL
        .into_iter()
        .filter(|&path| path != stopped)
        .collect()
}

#[test]
fn a_running_firmware_feeds_the_watchdog_four_times_a_second() {
    let mut bench = Bench::new(NO_LIMITS);
    let feeds = bench.feeds(60_001, &Path::ALL);
    assert_eq!(feeds.len(), 240);
    assert_eq!(feeds[0], 250);
    assert!(feeds.windows(2).all(|pair| pair[1] - pair[0] == 250));
}

#[test]
fn feeding_ends_two_seconds_after_any_one_path_stops() {
    for stopped in Path::ALL {
        let mut bench = Bench::new(NO_LIMITS);
        assert_ne!(bench.feeds(10_001, &Path::ALL), []);
        let feeds = bench.feeds(60_000, &all_but(stopped));
        assert_eq!(feeds.last(), Some(&1_999), "{stopped:?}");
        assert!(!bench.feeds(300, &Path::ALL).is_empty(), "{stopped:?}");
    }
}

#[test]
fn a_path_is_stopped_once_it_is_silent_for_more_than_two_seconds() {
    for stopped in Path::ALL {
        for (silent_ms, feeds) in [(2_000, true), (2_001, false)] {
            let mut bench = Bench::new(NO_LIMITS);
            assert!(!bench.tick(&Path::ALL).feed);
            let duties = bench.tick_after(silent_ms, &all_but(stopped));
            assert_eq!(duties.feed, feeds, "{stopped:?}, {silent_ms} ms");
        }
    }
}

#[test]
fn a_path_that_never_begins_ends_feeding_after_five_seconds() {
    for missing in Path::ALL {
        let mut bench = Bench::new(NO_LIMITS);
        let feeds = bench.feeds(60_000, &all_but(missing));
        assert_eq!(feeds.last(), Some(&4_750), "{missing:?}");
    }
}

#[test]
fn a_path_may_begin_for_less_than_five_seconds() {
    for missing in Path::ALL {
        for (running_ms, feeds) in [(4_999, true), (5_000, false)] {
            let mut bench = Bench::new(NO_LIMITS);
            assert!(!bench.tick(&all_but(missing)).feed);
            let duties = bench.tick_after(running_ms, &all_but(missing));
            assert_eq!(duties.feed, feeds, "{missing:?}, {running_ms} ms");
        }
    }
}

#[test]
fn a_path_that_begins_and_stops_counts_during_the_start_too() {
    let mut bench = Bench::new(NO_LIMITS);
    assert!(!bench.tick(&[Path::MainLoop]).feed);
    let feeds = bench.feeds(60_000, &[Path::Audio, Path::Usb]);
    assert_eq!(feeds.last(), Some(&1_999));
}

#[test]
fn a_stopped_clock_ends_feeding() {
    let mut bench = Bench::new(NO_LIMITS);
    assert_ne!(bench.feeds(1_000, &Path::ALL), []);
    assert!(bench.tick(&Path::ALL).feed);
    let stopped = bench.now;
    for _ in 0..100_000 {
        bench.now = stopped;
        assert!(!bench.tick(&Path::ALL).feed);
    }
}

#[test]
fn a_busy_bridge_delays_a_feed_to_the_next_tick() {
    let mut bench = Bench::new(NO_LIMITS);
    assert_eq!(bench.feeds(250, &Path::ALL), []);
    for _ in 0..10 {
        for path in Path::ALL {
            bench.progress.report(path);
        }
        let reports = bench.progress.take();
        let duties = bench.supervisor.tick(bench.now, reports, Bridge::Busy);
        assert!(!duties.feed);
        bench.now = bench.now.wrapping_add(TICKS_PER_MS);
    }
    assert!(bench.tick(&Path::ALL).feed);
}

#[test]
fn time_is_neither_lost_nor_gained_with_uneven_ticks() {
    let mut random = Random::new(3);
    let mut bench = Bench::new(Parameters::new(20, u32::MAX));
    let mut elapsed = 0;
    assert_eq!(bench.tick(&Path::ALL).enter_download_mode, None);
    bench.now = bench.now.wrapping_sub(TICKS_PER_MS);
    loop {
        let step = random.below(3 * TICKS_PER_MS);
        elapsed += step;
        bench.now = bench.now.wrapping_add(step);
        let entered = bench.tick(&Path::ALL).enter_download_mode;
        bench.now = bench.now.wrapping_sub(TICKS_PER_MS);
        assert_eq!(entered.is_some(), elapsed >= 20_000 * TICKS_PER_MS);
        if entered.is_some() {
            break;
        }
    }
}

#[test]
fn the_counter_is_cleared_once_after_its_time() {
    let mut bench = Bench::new(Parameters::new(0, 30));
    for _ in 0..=30_000 {
        assert_eq!(bench.tick(&Path::ALL).record, None);
    }
    let record = bench.tick(&Path::ALL).record.expect("the time has passed");
    assert_eq!(record.count(), 0);
    for _ in 0..60_000 {
        assert_eq!(bench.tick(&Path::ALL).record, None);
    }
}

#[test]
fn the_counter_stays_when_a_path_stops_before_its_time() {
    for stopped in Path::ALL {
        for running_ms in [0, 1, 22_000, 25_000, 28_500, 29_999, 30_001] {
            let mut bench = Bench::new(Parameters::new(0, 30));
            for _ in 0..running_ms {
                assert_eq!(bench.tick(&Path::ALL).record, None);
            }
            for _ in 0..40_000 {
                let duties = bench.tick(&all_but(stopped));
                assert_eq!(duties.record, None, "{stopped:?}, {running_ms} ms");
            }
        }
    }
}

#[test]
fn the_counter_stays_while_a_path_is_stopped() {
    let mut bench = Bench::new(Parameters::new(0, 1).with_exchange_before_clearing());
    for _ in 0..2_000 {
        assert_eq!(bench.tick(&Path::ALL).record, None);
    }
    for _ in 0..2_001 {
        assert_eq!(bench.tick(&all_but(Path::Audio)).record, None);
    }
    assert_eq!(bench.send(&KEEP_ALIVE), None);
    bench.supervisor.note_answer_sent();
    assert_eq!(bench.tick(&all_but(Path::Audio)).record, None);
    assert!(bench.tick(&Path::ALL).record.is_some());
}

#[test]
fn a_required_exchange_needs_the_message_and_the_accepted_answer() {
    let parameters = Parameters::new(0, 1).with_exchange_before_clearing();
    let mut bench = Bench::new(parameters);
    let cleared = |bench: &mut Bench| {
        (0..5_000)
            .filter_map(|_| bench.tick(&Path::ALL).record)
            .count()
    };
    assert_eq!(cleared(&mut bench), 0);
    bench.supervisor.note_answer_sent();
    assert_eq!(cleared(&mut bench), 0, "no message came before the answer");
    assert_eq!(bench.send(&KEEP_ALIVE), None);
    assert_eq!(cleared(&mut bench), 0, "the answer was not accepted");
    bench.supervisor.note_answer_sent();
    assert_eq!(cleared(&mut bench), 1);
}

#[test]
fn the_keep_alive_timer_runs_out_only_without_messages() {
    let mut bench = Bench::new(Parameters::new(2, u32::MAX));
    for _ in 0..20 {
        for _ in 0..1_900 {
            assert_eq!(bench.tick(&Path::ALL).enter_download_mode, None);
        }
        assert_eq!(bench.send(&KEEP_ALIVE), None);
    }
    let silent =
        (0..10_000).find(|_| bench.tick(&Path::ALL).enter_download_mode == Some(Reason::KeepAlive));
    assert_eq!(silent, Some(1_999));
}

#[test]
fn a_message_that_only_looks_like_a_keep_alive_message_has_no_effect() {
    let mut others: Vec<Vec<u8>> = (0..KEEP_ALIVE.len())
        .flat_map(|position| {
            (0..8).map(move |bit| {
                let mut message = KEEP_ALIVE.to_vec();
                message[position] ^= 1 << bit;
                message
            })
        })
        .collect();
    others.push(KEEP_ALIVE[..5].to_vec());
    others.push([&MESSAGE_HEADER[..], &[0xf7]].concat());
    others.push([&KEEP_ALIVE[..5], &[0x01, 0xf7]].concat());
    for message in others {
        let mut bench = Bench::new(Parameters::new(2, u32::MAX));
        assert_eq!(bench.tick(&Path::ALL), Duties::default());
        assert_eq!(
            bench.tick_after(1_999, &Path::ALL).enter_download_mode,
            None
        );
        assert_eq!(bench.send(&message), None, "{message:02x?}");
        assert_eq!(bench.supervisor.answer(), None, "{message:02x?}");
        assert_eq!(
            bench.tick(&Path::ALL).enter_download_mode,
            Some(Reason::KeepAlive),
            "{message:02x?}"
        );
    }
}

#[test]
fn times_and_limits_beyond_32_bits_saturate() {
    const LONGEST_TICK_MS: u32 = u32::MAX / TICKS_PER_MS;
    let mut bench = Bench::new(Parameters::new(4_294_968, 0));
    assert_eq!(bench.tick(&Path::ALL).enter_download_mode, None);
    let ticks = u32::MAX.div_ceil(LONGEST_TICK_MS);
    for tick in 1..ticks {
        let duties = bench.tick_after(LONGEST_TICK_MS, &[]);
        assert_eq!(duties.enter_download_mode, None, "tick {tick}");
        assert!(!duties.feed, "tick {tick}");
    }
    for _ in 0..3 {
        let duties = bench.tick_after(LONGEST_TICK_MS, &[]);
        assert_eq!(duties.enter_download_mode, Some(Reason::KeepAlive));
        assert!(!duties.feed);
    }
}

#[test]
fn no_keep_alive_limit_means_no_end() {
    let mut bench = Bench::new(Parameters::new(0, 1));
    for _ in 0..400_000 {
        assert_eq!(bench.tick(&Path::ALL).enter_download_mode, None);
    }
}

#[test]
fn the_answer_reports_the_start_and_waits_until_it_is_sent() {
    let mut bench = Bench::new(Parameters::new(0, 1));
    assert_eq!(bench.supervisor.answer(), None);
    assert_eq!(bench.send(&KEEP_ALIVE), None);
    let expected: [u8; ANSWER_BYTES] = [0xf0, 0x7d, 0x56, 0x42, 0x02, 1, 0x04, 0x20, 1, 0, 0, 0xf7];
    assert_eq!(bench.supervisor.answer(), Some(expected));
    assert_eq!(bench.supervisor.answer(), Some(expected));
    bench.supervisor.note_answer_sent();
    assert_eq!(bench.supervisor.answer(), None);
}

#[test]
fn the_answer_stays_seven_bit_and_names_a_record_that_was_not_written() {
    let record = Record::entering_download_mode(Reason::RecKey);
    let mut supervisor = Supervisor::new(NO_LIMITS, record, 0xff, u32::MAX);
    supervisor.note_record_failure();
    supervisor.note_record_failure();
    assert!(KEEP_ALIVE.iter().all(|&b| supervisor.receive(b).is_none()));
    let answer = supervisor.answer().expect("a message arrived");
    assert_eq!(answer[5..11], [1, 0x7f, 0x7f, 0, 4, 1]);
    assert!(answer[1..11].iter().all(|&byte| byte < 0x80));
}

#[test]
fn only_the_exact_message_ends_the_firmware() {
    let send = |message: &[u8]| Bench::new(NO_LIMITS).send(message);
    assert_eq!(send(&DOWNLOAD), Some(Reason::Message));
    for position in 0..DOWNLOAD.len() {
        for value in 0..=0xff {
            let mut message = DOWNLOAD;
            message[position] = value;
            if message != DOWNLOAD {
                assert_eq!(send(&message), None, "{message:02x?}");
            }
        }
        let mut short = DOWNLOAD.to_vec();
        short.remove(position);
        assert_eq!(send(&short), None, "{short:02x?}");
    }
    for position in 1..DOWNLOAD.len() {
        let mut long = DOWNLOAD.to_vec();
        long.insert(position, 0x35);
        assert_eq!(send(&long), None, "{long:02x?}");
    }
}

#[test]
fn the_message_works_after_any_garbage() {
    let mut random = Random::new(99);
    for _ in 0..10_000 {
        let mut bench = Bench::new(NO_LIMITS);
        let garbage: Vec<u8> = (0..random.below(20)).map(|_| random.byte()).collect();
        assert_eq!(bench.send(&garbage), None, "{garbage:02x?}");
        assert_eq!(bench.send(&DOWNLOAD), Some(Reason::Message));
    }
}
