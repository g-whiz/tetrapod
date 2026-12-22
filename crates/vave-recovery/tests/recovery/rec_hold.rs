use vave_recovery::{Contact, HoldState, RecHold, TICKS_PER_MS};

const SECOND: u32 = 1000 * TICKS_PER_MS;

#[test]
fn a_released_key_is_known_after_two_readings() {
    let mut hold = RecHold::new(0);
    assert_eq!(hold.read(Contact::Open, 1), HoldState::Undecided);
    assert_eq!(hold.read(Contact::Open, 2), HoldState::Released);
}

#[test]
fn a_key_counts_as_held_after_a_full_second_and_not_before() {
    for start in [0, 5, u32::MAX - SECOND / 2] {
        let mut hold = RecHold::new(start);
        for ms in 0..1000 {
            let now = start.wrapping_add(ms * TICKS_PER_MS);
            assert_eq!(hold.read(Contact::Closed, now), HoldState::Undecided);
        }
        let last = start.wrapping_add(SECOND - 1);
        assert_eq!(hold.read(Contact::Closed, last), HoldState::Undecided);
        let end = start.wrapping_add(SECOND);
        assert_eq!(hold.read(Contact::Closed, end), HoldState::Held);
    }
}

#[test]
fn a_tapped_key_counts_as_released() {
    let mut hold = RecHold::new(0);
    assert_eq!(hold.read(Contact::Closed, 0), HoldState::Undecided);
    assert_eq!(hold.read(Contact::Closed, SECOND / 2), HoldState::Undecided);
    assert_eq!(hold.read(Contact::Open, SECOND - 2), HoldState::Undecided);
    assert_eq!(hold.read(Contact::Open, SECOND - 1), HoldState::Released);
}

#[test]
fn one_open_reading_starts_the_second_again() {
    let mut hold = RecHold::new(0);
    assert_eq!(hold.read(Contact::Open, SECOND - 2), HoldState::Undecided);
    let since = SECOND - 1;
    assert_eq!(hold.read(Contact::Closed, since), HoldState::Undecided);
    let early = since + SECOND - 1;
    assert_eq!(hold.read(Contact::Closed, early), HoldState::Undecided);
    assert_eq!(hold.read(Contact::Closed, early + 1), HoldState::Held);
}
