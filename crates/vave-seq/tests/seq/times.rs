use vave_seq::{Frame, SongTime, TICKS, TickIndex};

use crate::random::Random;

fn time(quarter: u32, pulse: u16) -> SongTime {
    SongTime::new(quarter, pulse).unwrap()
}

#[test]
fn times_move_back_and_forth() {
    let mut random = Random::new(0x5eed_0003);
    for _ in 0..100_000 {
        let start = time(random.word(), u16::try_from(random.below(960)).unwrap());
        let pulses = random.word() >> random.below(32);
        assert_eq!(start.plus(pulses).minus(pulses), start);
        assert_eq!(start.minus(pulses).plus(pulses), start);
        let distance = i32::try_from(pulses).unwrap_or(i32::MAX);
        if pulses < 2_147_482_000 {
            assert_eq!(start.plus(pulses).pulses_since(start), distance);
            assert_eq!(start.pulses_since(start.plus(pulses)), -distance);
        }
    }
}

#[test]
fn times_wrap_around_at_both_ends() {
    let last = time(u32::MAX, 959);
    assert_eq!(last.plus(1), SongTime::START);
    assert_eq!(SongTime::START.minus(1), last);
    assert_eq!(SongTime::START.minus(960), time(u32::MAX, 0));
    assert_eq!(SongTime::START.pulses_since(last), 1);
}

#[test]
fn far_times_have_the_largest_distance() {
    let far = time(1 << 30, 0);
    assert_eq!(far.pulses_since(SongTime::START), i32::MAX);
    assert_eq!(SongTime::START.pulses_since(far), i32::MIN);
    let edge = time(2_236_962, 959);
    assert_eq!(edge.pulses_since(SongTime::START), i32::MAX);
    assert_eq!(SongTime::START.pulses_since(edge), i32::MIN);
    let near = time(2_236_962, 0);
    assert_eq!(near.pulses_since(SongTime::START), 2_147_483_520);
}

#[test]
fn numbers_past_the_end_are_refused() {
    assert!(SongTime::new(0, 960).is_err());
    assert!(Frame::new(127).is_ok());
    assert!(Frame::new(128).is_err());
    assert_eq!(TickIndex::all().count(), TICKS);
}
