use vave_emulator_runner::{TimingReport, report_ram_timing};
use vave_ram_timing::{CASES, Header, KNOWN_CYCLES, Measurement, Results, Spread};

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
        .chain(cases.flat_map(|case| case.words()));
    let bytes: Vec<u8> = words.flat_map(u32::to_le_bytes).collect();
    Results::parse(&bytes).unwrap()
}

/// Changes one word of the case at `index`.
fn changed(results: &Results, index: usize, word: usize, value: u32) -> Results {
    let mut bytes = results.to_bytes();
    let place = 4 * (8 + 12 * index + word);
    bytes[place..place + 4].copy_from_slice(&value.to_le_bytes());
    Results::parse(&bytes).unwrap()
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
    let place = CASES
        .iter()
        .position(|case| case.name == "known-cycles")
        .unwrap();
    let median = OVERHEAD + KNOWN_CYCLES + 2_400;
    let measured = changed(&good, place, 2, median);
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
    for (measured, problem) in [
        (results(25_600, 0), "TIMER4 did not count"),
        (changed(&good, 18, 9, 99), "eq gave another output"),
        (changed(&good, 18, 0, 0), "eq has not run"),
        (
            changed(&good, 18, 4, 25_000 * SAMPLES),
            "the two clocks disagree",
        ),
    ] {
        let report = report_ram_timing(&measured, &[good; 3]);
        assert!(problems(&report).contains(problem), "{problem}");
    }
}
