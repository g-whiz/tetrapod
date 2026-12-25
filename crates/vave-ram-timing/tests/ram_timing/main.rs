//! Tests of the results, their statistics, and the table of cases.

use vave_dsp::{
    Frequency,
    fm::{Feedback, FmPair, Index, Ratio},
};
use vave_kernels::{Kernel, load::Stage};
use vave_ram_timing::{
    CASES, DrumHit, FIRST_COMMAND, Header, LOADS, Measurement, READ_RAM, RESULT_WORDS, Results,
    Spread, StageRecorder, StageTimes, Work,
};

fn measurement(number: u32) -> Measurement {
    let spread = |first| Spread {
        smallest: first,
        median: first + 1,
        largest: first + 2,
        sum: first + 3,
    };
    Measurement {
        samples: 24,
        cycles: spread(100 * number),
        ticks: spread(100 * number + 50),
        digest: number ^ 0xffff_ffff,
        is_timer_free: number.is_multiple_of(2),
    }
}

fn stages(load: u8) -> StageTimes {
    let cycles = 1 + 10 * u32::from(load);
    let mut recorder = StageRecorder::new();
    for block in 1..=2 {
        recorder.add(Stage::Modulation, block * cycles);
        recorder.add(Stage::Limiter, 7 * cycles);
        recorder.end_block();
    }
    recorder.times()
}

fn dump() -> Vec<u8> {
    let header = Header {
        timer_control: 0x8000,
        counter_control: 0x100,
    };
    let cases = (0..).zip(CASES).map(|(number, _)| measurement(number));
    header
        .words()
        .into_iter()
        .chain(cases.flat_map(|case| case.words()))
        .chain((0..).take(LOADS).flat_map(|load| stages(load).words()))
        .flat_map(u32::to_le_bytes)
        .collect()
}

#[test]
fn results_survive_the_way_through_the_ram() {
    let results = Results::parse(&dump()).unwrap();
    assert_eq!(results.header().timer_control, 0x8000);
    assert_eq!(results.header().counter_control, 0x100);
    for (number, case) in (0..).zip(results.measurements()) {
        assert_eq!(*case, measurement(number));
    }
    let mut load = 0;
    for (index, case) in CASES.iter().enumerate() {
        if matches!(case.work, Work::Load(_)) {
            assert_eq!(results.stages(index), Some(&stages(load)));
            load += 1;
        } else {
            assert_eq!(results.stages(index), None);
        }
    }
    assert_eq!(usize::from(load), LOADS);
    assert_eq!(results.to_bytes().as_slice(), dump());
}

#[test]
fn a_dump_of_another_layout_is_refused() {
    let dump = dump();
    assert_eq!(dump.len(), 4 * RESULT_WORDS);
    assert!(Results::parse(&dump[1..]).is_none());
    assert!(Results::parse(&dump[4..]).is_none());
    for (place, wrong) in [
        (0, 1),
        (4, 9),
        (8, 0),
        (32, 200),
        (32 + 40, 2),
        (32 + 44, 1),
    ] {
        let mut dump = dump.clone();
        dump[place] = wrong;
        assert!(Results::parse(&dump).is_none(), "byte {place}");
    }
}

#[test]
fn a_spread_describes_its_samples() {
    assert_eq!(Spread::of(&mut []), Spread::default());
    let spread = Spread::of(&mut [9, 2, u32::MAX, 4]);
    let expected = Spread {
        smallest: 2,
        median: 4,
        largest: u32::MAX,
        sum: 14,
    };
    assert_eq!(spread, expected);
}

#[test]
fn every_kernel_of_a_case_exists() {
    for case in CASES {
        let has_kernel = Kernel::ALL.iter().any(|kernel| kernel.name() == case.name);
        let needs_kernel = matches!(case.work, Work::Block | Work::Ticks);
        assert!(has_kernel || !needs_kernel, "{}", case.name);
    }
}

/// The commands of its loader end at `FC46`, and those of the ROM start with `FB`.
#[test]
fn no_command_of_a_case_belongs_to_m_flasher() {
    let last = FIRST_COMMAND + u16::try_from(CASES.len()).unwrap();
    assert!(!(FIRST_COMMAND..last).contains(&READ_RAM));
    assert!(FIRST_COMMAND > 0xfc46 && last <= 0xfcff);
}

#[test]
fn a_drum_hit_sounds_until_it_starts_again() {
    let mut hit = DrumHit::new().unwrap();
    let mut tone = FmPair::new(
        Frequency::new(180.0).unwrap(),
        Ratio::new(2.0).unwrap(),
        Index::new(1.5).unwrap(),
        Feedback::MIN,
    );
    let mut without_tone = [[0.0_f32; 128]; 17];
    for block in &mut without_tone {
        let mut tones = [0.0; 128];
        hit.render(block);
        tone.render(&mut tones);
        for (sample, tone) in block.iter_mut().zip(tones) {
            *sample -= tone;
        }
        assert!(block.iter().all(|sample| sample.is_finite()));
        assert!(block.iter().any(|sample| sample.abs() > 0.001));
    }
    let is_close = |other: &[f32; 128]| {
        let mut pairs = without_tone[0].iter().zip(other);
        pairs.all(|(first, sample)| (first - sample).abs() < 1.0e-5)
    };
    assert!(is_close(&without_tone[16]));
    assert!(!is_close(&without_tone[15]));
}

#[test]
fn a_recorder_keeps_the_stages_of_the_slowest_block() {
    let mut recorder = StageRecorder::new();
    for (eq, limiter) in [(10, 5), (20, 40), (50, 1)] {
        recorder.add(Stage::Eq, eq);
        recorder.add(Stage::Limiter, limiter);
        recorder.add(Stage::Eq, 1);
        recorder.end_block();
    }
    let times = recorder.times();
    let of =
        |stages: [u32; Stage::COUNT]| (stages[Stage::Eq as usize], stages[Stage::Limiter as usize]);
    assert_eq!(times.slowest_block, 1);
    assert_eq!(of(times.in_slowest_block), (21, 40));
    assert_eq!(of(times.sums), (83, 46));

    let words = times.words();
    assert_eq!(words[0], 1);
    assert_eq!(words[1..=Stage::COUNT], times.in_slowest_block);
    assert_eq!(words[1 + Stage::COUNT..], times.sums);
}

#[test]
fn every_case_has_a_name_of_its_own() {
    for (place, case) in CASES.iter().enumerate() {
        assert!(
            CASES[..place].iter().all(|other| other.name != case.name),
            "{}",
            case.name
        );
    }
}
