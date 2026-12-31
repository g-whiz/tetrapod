use vave_mod::{SongPosition, TICK_FRAMES};
use vave_seq::{BLOCK_FRAMES, Clock, SongTime, Tempo, TickIndex};

use crate::random::Random;

const UNITS_PER_PULSE: u128 = 4_687_500;
const UNITS_PER_QUARTER: u128 = 960 * UNITS_PER_PULSE;
const BLOCKS_PER_HOUR: u32 = 1_240_809;

/// Counts units from the first frame on, without ever dropping a pulse.
struct ExactClock {
    clock: Clock,
    units: u128,
    time: SongTime,
    next_pulse: u128,
    first_frames: [u32; 129],
}

impl ExactClock {
    fn new(tempo: Tempo) -> Self {
        Self {
            clock: Clock::new(tempo),
            units: 0,
            time: SongTime::START,
            next_pulse: 0,
            first_frames: [0; 129],
        }
    }

    /// Checks the frame of every pulse in the next block, and sometimes the
    /// positions, which take longer.
    fn check_block(&mut self) {
        let block = self.clock.next_block();
        let units_per_frame = 17 * u128::from(self.clock.tempo().hundredths());
        let current = self.units / UNITS_PER_PULSE;
        assert_eq!(u128::from(block.first_pulse()), current);
        assert_eq!(
            u128::from(self.time.quarter()) * 960 + u128::from(self.time.pulse()),
            current
        );
        while let Ok(number) = u32::try_from(self.next_pulse - current) {
            let wait = (self.next_pulse * UNITS_PER_PULSE).saturating_sub(self.units);
            let exact = u32::try_from(wait.div_ceil(units_per_frame)).unwrap();
            let frame = block.frame(number).map(|frame| u32::from(frame.number()));
            if exact >= u32::from(BLOCK_FRAMES) {
                self.first_frames[128] += u32::from(exact == 128);
                assert_eq!((frame, number), (None, block.last_pulse() + 1));
                break;
            }
            assert_eq!(frame, Some(exact));
            self.first_frames[usize::try_from(exact).unwrap()] += 1;
            self.next_pulse += 1;
        }

        let has_positions = current.is_multiple_of(4);
        if has_positions {
            assert_near(block.position(self.time), self.units);
        }
        for tick in TickIndex::all().filter(|_| has_positions) {
            let end = self.units
                + (u128::from(tick.number()) + 1) * u128::from(TICK_FRAMES) * units_per_frame;
            assert_near(block.tick(self.time, tick).position(), end);
        }
        self.units += u128::from(BLOCK_FRAMES) * units_per_frame;
        self.time = self.time.plus(block.pulses());
    }
}

/// Checks that `position` is at most 6 units of its fraction before the exact
/// one.
fn assert_near(position: SongPosition, units: u128) {
    let exact = (units << 32) / UNITS_PER_QUARTER;
    let found = u128::from(position.quarter_notes()) << 32 | u128::from(position.fraction());
    assert!(
        found <= exact && exact - found <= 6,
        "{position:?} differs from {units} units"
    );
}

#[test]
fn three_minutes_at_a_fixed_tempo_have_no_drift() {
    check_tempos(BLOCKS_PER_HOUR / 20);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn an_hour_at_a_fixed_tempo_has_no_drift() {
    check_tempos(BLOCKS_PER_HOUR);
}

fn check_tempos(blocks: u32) {
    let tempos: Vec<_> = (0..20)
        .map(|index| Tempo::new(2_000 + index * 1_473).unwrap())
        .collect();
    std::thread::scope(|scope| {
        for tempos in tempos.chunks(5) {
            scope.spawn(move || tempos.iter().for_each(|tempo| check_tempo(*tempo, blocks)));
        }
    });
}

fn check_tempo(tempo: Tempo, blocks: u32) {
    let mut clock = ExactClock::new(tempo);
    for _ in 0..blocks {
        clock.check_block();
    }
    let expected = u32::from(tempo.hundredths()) * 6 / 10 / (BLOCKS_PER_HOUR / blocks);
    assert!(clock.time.quarter().abs_diff(expected) <= 1);
}

#[test]
fn an_hour_of_tempo_changes_has_no_drift() {
    let mut random = Random::new(0x5eed_0001);
    let mut clock = ExactClock::new(Tempo::MAX);
    for _ in 0..BLOCKS_PER_HOUR {
        clock.check_block();
        clock.clock.set_tempo(random.tempo());
    }
    assert!(clock.first_frames.iter().all(|count| *count > 0));
}

#[test]
fn a_block_has_at_most_14_pulses() {
    let mut clock = Clock::new(Tempo::MAX);
    let blocks: Vec<_> = (0..10_000).map(|_| clock.next_block()).collect();
    assert_eq!(blocks.iter().map(|block| block.pulses()).max(), Some(14));
    for block in blocks {
        for pulse in [block.last_pulse() + 1, 1 << 20, u32::MAX] {
            assert_eq!(block.frame(pulse), None);
        }
    }
}

#[test]
fn a_tick_ends_with_the_pulses_that_have_a_frame_in_it() {
    let mut random = Random::new(0x5eed_0002);
    let mut clock = Clock::new(Tempo::MAX);
    for _ in 0..10_000 {
        let start = SongTime::new(random.word(), 700).unwrap();
        let block = clock.next_block();
        for tick in TickIndex::all() {
            let limit = TICK_FRAMES * (u16::from(tick.number()) + 1);
            let last = (0..=14)
                .rfind(|pulse| {
                    block
                        .frame(*pulse)
                        .is_some_and(|frame| u16::from(frame.number()) < limit)
                })
                .unwrap();
            assert_eq!(block.tick(start, tick).last_pulse(), start.plus(last));
        }
        clock.set_tempo(random.tempo());
    }
}

#[test]
fn a_tempo_stays_in_its_range() {
    for (hundredths, is_valid) in [
        (0, false),
        (1_999, false),
        (2_000, true),
        (30_000, true),
        (30_001, false),
        (u16::MAX, false),
    ] {
        assert_eq!(Tempo::new(hundredths).is_ok(), is_valid);
    }
}
