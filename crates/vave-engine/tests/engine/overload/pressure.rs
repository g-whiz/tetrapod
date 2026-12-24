use vave_engine::overload::{Budget, Cycles, Pressure, PressureState};

const LIMIT: u32 = 371_000;
const SECOND: u32 = 345;

/// Runs blocks that take a part of the limit in percent, and returns the pressure after
/// each.
fn run(state: &mut PressureState, percent: u32, blocks: u32) -> Vec<Pressure> {
    let spent = Cycles::new(LIMIT / 100 * percent);
    (0..blocks)
        .map(|_| {
            state.finish_block(spent, Cycles::new(LIMIT));
            state.pressure()
        })
        .collect()
}

#[test]
fn a_spike_lowers_the_budget_for_one_second() {
    let mut state = PressureState::new();
    run(&mut state, 97, 1000);
    assert_eq!(state.pressure(), Pressure::Zero);
    assert_eq!(run(&mut state, 130, 1), [Pressure::One]);

    let after = run(&mut state, 90, SECOND);
    let (last, before) = after.split_last().unwrap();
    assert!(before.iter().all(|pressure| *pressure == Pressure::One));
    assert_eq!(*last, Pressure::Zero);
    assert!(
        run(&mut state, 97, 1000)
            .iter()
            .all(|now| *now == Pressure::Zero)
    );
}

#[test]
fn a_lasting_overload_raises_the_pressure_every_eight_blocks() {
    let mut state = PressureState::new();
    let levels = run(&mut state, 101, 40);
    let rises: Vec<usize> = (1..levels.len())
        .filter(|block| levels[*block] != levels[block - 1])
        .collect();
    assert_eq!(levels[0], Pressure::One);
    assert_eq!(rises, [8, 16]);
    assert_eq!(state.pressure(), Pressure::Three);
}

#[test]
fn a_full_song_leaves_every_level_if_the_estimates_are_right() {
    let mut state = PressureState::new();
    run(&mut state, 101, 24);
    for (percent, below) in [
        (70, Pressure::Two),
        (80, Pressure::One),
        (90, Pressure::Zero),
    ] {
        assert_ne!(run(&mut state, percent, SECOND - 1).last(), Some(&below));
        assert_eq!(run(&mut state, percent, 1), [below]);
    }
}

#[test]
fn a_song_that_takes_more_than_planned_stays_at_its_level() {
    let mut state = PressureState::new();
    run(&mut state, 104, 1);
    assert!(
        run(&mut state, 97, 20 * SECOND)
            .iter()
            .all(|now| *now == Pressure::One)
    );

    run(&mut state, 97, SECOND / 2);
    run(&mut state, 95, SECOND - 1);
    assert_eq!(state.pressure(), Pressure::One);
    run(&mut state, 97, 1);
    run(&mut state, 95, SECOND - 1);
    assert_eq!(state.pressure(), Pressure::One);
    assert_eq!(run(&mut state, 95, 1), [Pressure::Zero]);
}

/// The song needs more than its limit at level 0 and fits well at level 1, so it goes back
/// and forth between the two.
#[test]
fn a_song_between_two_levels_rises_at_most_once_in_a_second() {
    let mut state = PressureState::new();
    let (mut rises, mut late) = (0, 0);
    for _ in 0..20 * SECOND {
        let before = state.pressure();
        let percent = if before == Pressure::Zero { 104 } else { 92 };
        run(&mut state, percent, 1);
        rises += u32::from(state.pressure() > before);
        late += u32::from(percent > 100);
        assert!(state.pressure() <= Pressure::One);
    }
    assert_eq!((rises, late), (20, 20));
}

#[test]
fn the_levels_stop_at_both_ends() {
    let levels = [
        Pressure::Zero,
        Pressure::One,
        Pressure::Two,
        Pressure::Three,
    ];
    for pair in levels.windows(2) {
        assert_eq!((pair[0].raised(), pair[1].lowered()), (pair[1], pair[0]));
    }
    assert_eq!(Pressure::Zero.lowered(), Pressure::Zero);
    assert_eq!(Pressure::Three.raised(), Pressure::Three);
}

#[test]
fn a_budget_leaves_room_for_the_error_and_the_reserve() {
    let budget = Budget::new(Cycles::new(371_200), Cycles::new(18_000));
    let levels = [
        Pressure::Zero,
        Pressure::One,
        Pressure::Two,
        Pressure::Three,
    ];
    let thousands = levels.map(|pressure| budget.cycles(pressure).number() / 1000);
    assert_eq!(thousands, [342, 306, 270, 234]);

    let nothing = Budget::new(Cycles::new(1000), Cycles::new(5000));
    assert_eq!(nothing.cycles(Pressure::Zero), Cycles::ZERO);
}

#[test]
fn the_largest_numbers_do_not_overflow() {
    let largest = Cycles::new(u32::MAX);
    let mut state = PressureState::new();
    state.finish_block(largest, Cycles::ZERO);
    assert_eq!(state.pressure(), Pressure::One);
    state.finish_block(largest, largest);
    state.finish_block(Cycles::ZERO, largest);
    assert_eq!(state.pressure(), Pressure::One);
    assert!(Budget::new(largest, Cycles::ZERO).cycles(Pressure::Zero) < largest);
    assert_eq!(largest.plus(largest), largest);
    assert_eq!(Cycles::ZERO.minus(largest), Cycles::ZERO);
}
