use std::process::Command;

use vave_emulator_runner::{TimingReport, report_ram_timing};
use vave_kernels::load::Stage;
use vave_ram_timing::{
    CASES, Header, KNOWN_CYCLES, LOADS, Measurement, Results, Spread, StageRecorder, StageTimes,
};

const SAMPLES: u32 = 24;
const OVERHEAD: u32 = 48;

/// Results in which each case takes `cycles` more than the first one, on a
/// processor that makes `per_tick` cycles for each tick of the timer.
fn results(cycles: u32, per_tick: u32) -> Results {
    let spread = |value| Spread {
        smallest: value,
        median: value,
        largest: value,
        sum: value * SAMPLES,
    };
    let cases = (0..).zip(CASES).map(|(number, _)| {
        let cycles = OVERHEAD + if number == 0 { 0 } else { cycles };
        Measurement {
            samples: SAMPLES,
            cycles: spread(cycles),
            ticks: spread(cycles.checked_div(per_tick).unwrap_or_default()),
            digest: number,
            is_timer_free: per_tick > 0,
        }
    });
    let words = Header::default()
        .words()
        .into_iter()
        .chain(cases.flat_map(|case| case.words()))
        .chain((0..LOADS).flat_map(|_| stages(cycles).words()));
    let bytes: Vec<u8> = words.flat_map(u32::to_le_bytes).collect();
    Results::parse(&bytes).unwrap()
}

/// One block, in which the modulation takes `cycles`.
fn stages(cycles: u32) -> StageTimes {
    let mut recorder = StageRecorder::new();
    recorder.add(Stage::Modulation, cycles);
    recorder.end_block();
    recorder.times()
}

/// Changes one word of the case at `index`.
fn changed(results: &Results, index: usize, word: usize, value: u32) -> Results {
    let mut bytes = results.to_bytes();
    let place = 4 * (8 + 12 * index + word);
    bytes[place..place + 4].copy_from_slice(&value.to_le_bytes());
    Results::parse(&bytes).unwrap()
}

fn place(name: &str) -> usize {
    CASES.iter().position(|case| case.name == name).unwrap()
}

fn line<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .find(|fields| fields.first() == Some(&name))
        .unwrap()
}

fn problems(report: &TimingReport) -> String {
    report.problems().join(", ")
}

#[test]
fn a_report_gives_cycles_per_unit_and_the_clock() {
    let estimates = [results(12_800, 8), results(38_400, 8), results(20_480, 8)];
    let report = report_ram_timing(&results(25_600, 16), &estimates);
    assert_eq!(problems(&report), "");
    let text = report.to_string();
    assert!(text.starts_with("processor clock 96.00 MHz"), "{text}");
    let fields = line(&text, "eq");
    assert_eq!(
        fields[1..8],
        [
            "frame", "200.00", "200.00", "100.00", "300.00", "160.00", "1.25"
        ]
    );
    assert_eq!(line(&text, "add")[4], "0.9..1");
}

#[test]
fn a_counter_that_stands_still_leaves_the_timer() {
    let good = results(25_600, 8);
    let mut measured = good;
    for index in 0..CASES.len() {
        for word in 1..5 {
            measured = changed(&measured, index, word, 0);
        }
    }
    let report = report_ram_timing(&measured, &[good; 3]);
    assert!(problems(&report).contains("the cycle counter stood still"));
    let text = report.to_string();
    let fields = line(&text, "eq");
    assert_eq!(fields[2..4], ["0.00", "200.00"]);
    assert_eq!(fields[7], "1.00");
}

#[test]
fn a_report_compares_the_sample_of_known_length() {
    let good = results(25_600, 8);
    let median = OVERHEAD + KNOWN_CYCLES + 2_400;
    let measured = changed(&good, place("known-cycles"), 2, median);
    let text = report_ram_timing(&measured, &[good; 3]).to_string();
    assert!(
        text.contains(
            "The sample of known length took 2400 cycles more than expected, or 1.00% of 239987"
        ),
        "{text}"
    );
}

#[test]
fn a_report_names_what_is_doubtful() {
    let good = results(25_600, 8);
    let eq = place("eq");
    for (measured, problem) in [
        (results(25_600, 0), "TIMER4 did not count"),
        (changed(&good, eq, 9, 99), "eq gave another output"),
        (changed(&good, eq, 0, 0), "eq has not run"),
        (
            changed(&good, eq, 4, 25_000 * SAMPLES),
            "the two clocks disagree",
        ),
    ] {
        let report = report_ram_timing(&measured, &[good; 3]);
        assert!(problems(&report).contains(problem), "{problem}");
    }
}

#[test]
fn a_report_compares_the_branches() {
    let good = results(12_800, 8);
    let measured = changed(&good, place("branch-random"), 2, OVERHEAD + 12_800 + 1_280);
    let text = report_ram_timing(&measured, &[good; 3]).to_string();
    assert!(
        text.contains("costs 50.00 cycles per pass if its order does not matter"),
        "{text}"
    );
    assert!(
        text.contains("Alternating costs +0.00 and random +5.00 against that"),
        "{text}"
    );
}

fn rows<'a>(text: &'a str, name: &str) -> Vec<Vec<&'a str>> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|fields| fields.first() == Some(&name))
        .collect()
}

/// The word of the results that holds the number of the slowest block of `load`.
const SLOWEST_BLOCK: usize = 8 + 12 * CASES.len();

#[test]
fn a_report_shows_the_stages_of_each_load() {
    let measured = results(25_600, 8);
    let text = report_ram_timing(&measured, &[results(12_800, 8); 3]).to_string();
    let stages = rows(&text, "Modulation");
    assert_eq!(stages.len(), LOADS);
    assert_eq!(stages[0][1..4], ["25600", "12800", "2.000"]);
    assert_eq!(stages[0][6], "2.000");
}

#[test]
fn a_report_compares_each_statistic_of_a_load_with_the_same_one() {
    let load = place("load");
    let good = results(12_800, 8);
    let mut measured = changed(&good, load, 2, 20_000);
    measured = changed(&measured, load, 3, 40_000);
    measured = changed(&measured, load, 4, 30_000 * SAMPLES);
    let estimates = [good, good, changed(&good, load, 3, 32_000)];
    let expected = [
        ["slowest", "40000", "12848", "12848", "32000", "1.250"],
        ["median", "20000", "12848", "12848", "12848", "1.557"],
        ["mean", "30000", "12848", "12848", "12848", "2.335"],
    ];
    let text = report_ram_timing(&measured, &estimates).to_string();
    let shown = rows(&text, "load");
    assert_eq!(
        shown[1..].iter().map(|row| &row[1..]).collect::<Vec<_>>(),
        expected
    );
    assert!(
        text.contains("adds 27152 cycles to the slowest block and 0 to the mean one"),
        "{text}"
    );
}

#[test]
fn slowest_blocks_with_different_numbers_have_no_ratio() {
    let good = results(12_800, 8);
    let mut bytes = good.to_bytes();
    bytes[4 * SLOWEST_BLOCK] = 5;
    let measured = Results::parse(&bytes).unwrap();
    let text = report_ram_timing(&measured, &[good; 3]).to_string();
    let load = rows(&text, "load");
    assert_eq!(load[1][6], "-");
    assert_eq!(load[3][6], "1.000");
    let stages = rows(&text, "Modulation");
    assert_eq!([stages[0][3], stages[0][6]], ["-", "1.000"]);
    assert_eq!(stages[1][3], "1.000");
}

#[test]
fn the_flash_gate_test_uses_the_real_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_vave-emulator-runner"))
        .arg("ram-timing-arguments")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("../../../../scripts/fixtures/flash-gate/ram-timing-arguments"),
        "store the new output in the file"
    );
}
