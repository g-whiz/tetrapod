use vave_kernels::{
    BLOCK_FRAMES,
    record::Input,
    timing::{LEAD_BLOCKS, Signal, TIMED_BLOCKS, statistics},
};

fn peaks(input: Input) -> Vec<f32> {
    let mut signal = Signal::new(input);
    let (mut left, mut right) = ([0.5; BLOCK_FRAMES], [0.5; BLOCK_FRAMES]);
    (0..LEAD_BLOCKS + TIMED_BLOCKS)
        .map(|_| {
            signal.fill(&mut left, &mut right);
            let peak = |samples: &[f32]| {
                samples
                    .iter()
                    .fold(0.0, |peak: f32, sample| peak.max(sample.abs()))
            };
            assert_eq!(peak(&left) == 0.0, peak(&right) == 0.0);
            peak(&left)
        })
        .collect()
}

#[test]
fn the_statistics_are_those_of_the_sorted_times() {
    let mut state = 1_u32;
    for limit in [1, 2, 700, u32::MAX] {
        let mut times = [0; TIMED_BLOCKS];
        for time in &mut times {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *time = state % limit;
        }
        let mut sorted = times;
        sorted.sort_unstable();
        let found = statistics(&mut times);
        assert_eq!(
            [found.smallest(), found.median(), found.largest()],
            [sorted[0], sorted[511], sorted[1023]]
        );
    }
}

#[test]
fn half_of_the_blocks_do_not_exceed_the_median() {
    let mut times = [9; TIMED_BLOCKS];
    times[512..].fill(4);
    assert_eq!(statistics(&mut times).median(), 4);
    let mut times = [9; TIMED_BLOCKS];
    times[513..].fill(4);
    assert_eq!(statistics(&mut times).median(), 9);
}

#[test]
fn each_signal_is_loud_and_silent_where_its_kind_says_so() {
    assert!(peaks(Input::FullScale).iter().all(|peak| *peak > 0.8));
    assert!(peaks(Input::Silence).iter().all(|peak| *peak == 0.0));
    let tail = peaks(Input::Tail);
    let (lead, timed) = tail.split_at(LEAD_BLOCKS);
    assert!(lead.iter().all(|peak| *peak > 0.8));
    assert!(timed.iter().all(|peak| *peak == 0.0));
}
