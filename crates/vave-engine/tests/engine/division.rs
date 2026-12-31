use vave_engine::{
    BlockCosts, Division, ReverbPlace,
    overload::{Cycles, costs},
};

use crate::random::Random;

fn all() -> impl Iterator<Item = Division> {
    (0..Division::COUNT).filter_map(Division::from_number)
}

fn costs([tracks @ .., reverb, sum_and_delay]: [u32; 6]) -> BlockCosts {
    BlockCosts {
        tracks: tracks.map(Cycles::new),
        reverb: Cycles::new(reverb),
        sum_and_delay: Cycles::new(sum_and_delay),
    }
}

/// Returns costs of up to a block for each part, some of them equal and some zero.
fn random_costs(random: &mut Random) -> [u32; 6] {
    let limit = [1, 4, 1000, 900_000][random.below(4) as usize];
    [(); 6].map(|()| random.below(limit) * [1, 100_000][usize::from(limit == 4)])
}

/// Returns the earliest end of a block by the times at which both cores are free, without the
/// divisions: each track goes to either core, one after another.
fn earliest(costs: [u32; 6]) -> u64 {
    fn slow(cycles: u32) -> u64 {
        u64::from(cycles) + u64::from(cycles / 128 * 9)
    }
    fn place(tracks: &[u32], here: u32, there: u32, has_job: bool, [reverb, sum]: [u32; 2]) -> u64 {
        let exchange = u64::from(costs::EXCHANGE.number());
        if let [track, rest @ ..] = tracks {
            let first = place(rest, here + track, there, has_job, [reverb, sum]);
            return first.min(place(rest, here, there + track, true, [reverb, sum]));
        }
        let join = |here: u64, there: u32, has_job: bool| {
            here.max(there.into()) + if has_job { exchange } else { 0 }
        };
        let ends = [
            join(slow(here + reverb), there, has_job) + slow(sum),
            join(slow(here), there + reverb, true) + slow(sum),
            join(slow(here), there, has_job) + join(slow(sum), reverb, true),
        ];
        ends.into_iter().min().unwrap()
    }
    let [tracks @ .., reverb, sum] = costs;
    place(&tracks, 0, 0, false, [reverb, sum])
}

#[test]
fn every_number_gives_another_division() {
    let divisions: Vec<_> = all().collect();
    assert_eq!(divisions.len(), 48);
    for (number, division) in divisions.iter().enumerate() {
        assert!(!divisions[..number].contains(division));
        assert_eq!(usize::from(division.number()), number);
    }
    assert!(divisions.contains(&Division::FIXED));
    assert_eq!(Division::from_number(48), None);
    assert_eq!(Division::from_number(u8::MAX), None);
}

#[test]
fn the_best_division_ends_as_early_as_a_search_finds() {
    let mut random = Random::new(5);
    for _ in 0..5_000 {
        let numbers = random_costs(&mut random);
        let costs = costs(numbers);
        let end = Division::best(&costs).end(&costs);
        assert_eq!(u64::from(end.number()), earliest(numbers), "{numbers:?}");
    }
}

#[test]
fn costs_of_nothing_and_of_too_much_give_a_division() {
    let best = Division::best(&costs([0; 6]));
    assert_eq!(
        best.end(&costs([0; 6])),
        Cycles::ZERO,
        "nothing is passed on"
    );
    let largest = costs([u32::MAX; 6]);
    assert_eq!(Division::best(&largest), Division::FIXED);
    assert_eq!(Division::FIXED.end(&largest), Cycles::new(u32::MAX));
}

#[test]
fn a_dearer_part_never_gives_an_earlier_end() {
    let mut random = Random::new(9);
    for _ in 0..1_000 {
        let cheap = random_costs(&mut random);
        for part in 0..6 {
            let mut dear = cheap;
            dear[part] += random.below(100_000);
            let (cheap, dear) = (costs(cheap), costs(dear));
            for division in all() {
                assert!(division.end(&dear) >= division.end(&cheap));
            }
            let best = |costs| Division::best(costs).end(costs);
            assert!(best(&dear) >= best(&cheap));
        }
    }
}

#[test]
fn the_fixed_division_stays_if_no_other_one_is_better() {
    let costs = costs([100_000, 100_000, 100_000, 100_000, 0, 0]);
    let is_as_good = |division: &Division| division.end(&costs) <= Division::FIXED.end(&costs);
    assert!(all().filter(is_as_good).count() > 1);
    assert_eq!(Division::best(&costs), Division::FIXED);
}

#[test]
fn the_reverb_alone_is_passed_on_only_beside_the_sum() {
    let costs = BlockCosts::of_tracks([Cycles::ZERO; 4]);
    let best = Division::best(&costs);
    assert_eq!(best.reverb(), ReverbPlace::SecondBesideSum);
}
