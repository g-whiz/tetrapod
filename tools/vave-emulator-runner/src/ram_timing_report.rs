use core::{fmt, iter::zip};

use vave_ram_timing::{CASES, KNOWN_CYCLES, Measurement, Results, TIMER_MHZ};

/// The frequency of the ROM, which counts only when the cycle counter stands still.
const ROM_MHZ: f64 = 48.0;

/// A sample of fewer ticks says too little about the ratio of the two clocks.
const LEAST_TICKS: f64 = 200.0;

/// The largest difference between two cases in the ratio of the clocks.
const RATIO_TOLERANCE: f64 = 0.01;

/// The times that a unit gave, beside published costs and the estimate for the same
/// instructions.
#[derive(Clone, Debug)]
pub struct TimingReport {
    lines: Vec<String>,
    problems: Vec<String>,
}

impl TimingReport {
    /// Returns what makes the results doubtful.
    #[must_use]
    pub fn problems(&self) -> &[String] {
        &self.problems
    }
}

impl fmt::Display for TimingReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.lines.join("\n"))
    }
}

/// The cycles of one sample in two ways, without what each sample costs itself.
#[derive(Clone, Copy)]
struct Cycles {
    counter: f64,
    timer: f64,
}

/// Compares `measured`, which a unit gave, with the lowest, the highest, and the
/// calibrated estimate of [`check_ram_timing`](crate::check_ram_timing) for the same program.
#[must_use]
pub fn report_ram_timing(measured: &Results, estimates: &[Results; 3]) -> TimingReport {
    let mut problems = Vec::new();
    let (mhz, is_counting) = frequency(measured, &mut problems);
    let [low, high, calibrated] = estimates.each_ref().map(cycles_by_counter);
    let own = cycles(measured, mhz);

    let mut lines = vec![
        format!(
            "processor clock {mhz:.2} MHz against TIMER4, TIMER4 control {:#x}, counter control {:#x} before the run",
            measured.header().timer_control,
            measured.header().counter_control
        ),
        format!(
            "{:<20} {:>16} {:>9} {:>9} {:>11} {:>9} {:>9} {:>10} {:>7} {:>9} {:>9}",
            "case",
            "unit",
            "counter",
            "timer",
            "published",
            "low",
            "high",
            "calibrated",
            "ratio",
            "smallest",
            "largest"
        ),
    ];
    let mut excess = None;
    for (index, case) in CASES.iter().enumerate() {
        let measurement = measured.measurements()[index];
        if measurement.samples == 0 {
            problems.push(format!("{} has not run", case.name));
            continue;
        }
        if measurement.digest != estimates[0].measurements()[index].digest {
            problems.push(format!(
                "{} gave another output than in the emulator",
                case.name
            ));
        }
        let units = f64::from(case.units);
        let best = if is_counting {
            own[index].counter
        } else {
            own[index].timer
        };
        if case.name == "known-cycles" {
            excess = Some(best - units);
        }
        let published = case.published.map_or_else(String::new, |tenths| {
            let [low, high] = tenths.map(|cost| f64::from(cost) / 10.0);
            format!("{low}..{high}")
        });
        lines.push(format!(
            "{:<20} {:>16} {:>9.2} {:>9.2} {:>11} {:>9.2} {:>9.2} {:>10.2} {:>7.2} {:>9} {:>9}",
            case.name,
            case.unit,
            own[index].counter / units,
            own[index].timer / units,
            published,
            low[index] / units,
            high[index] / units,
            calibrated[index] / units,
            best / calibrated[index],
            measurement.cycles.smallest,
            measurement.cycles.largest,
        ));
    }
    lines.push(
        "counter, timer, low, high, and calibrated are cycles per unit. All but the first row leave out the first. ratio is the measured value divided by the calibrated one. smallest and largest are cycles of a whole sample."
            .to_owned(),
    );
    if let Some(added) = excess {
        let known = f64::from(KNOWN_CYCLES);
        lines.push(format!(
            "The sample of known length took {added:.0} cycles more than expected, or {:.2}% of {KNOWN_CYCLES}. The estimates contain no interrupts.",
            100.0 * added / known
        ));
    }
    TimingReport { lines, problems }
}

/// Returns the MHz of the processor from the ratio of the two clocks, and whether the
/// cycle counter ran.
fn frequency(results: &Results, problems: &mut Vec<String>) -> (f64, bool) {
    let ticks = by_mean(results, |case| case.ticks.sum);
    let cycles = by_mean(results, |case| case.cycles.sum);
    let long: Vec<(f64, f64)> = zip(cycles, ticks)
        .skip(1)
        .filter(|(_, ticks)| *ticks >= LEAST_TICKS)
        .collect();
    if long.is_empty() {
        problems.push("TIMER4 did not count, so only the cycle counter tells the time".to_owned());
        return (ROM_MHZ, true);
    }
    let ratios = long.iter().map(|(cycles, ticks)| cycles / ticks);
    let smallest = ratios.clone().fold(f64::INFINITY, f64::min);
    let largest = ratios.fold(0.0, f64::max);
    if largest <= 0.0 {
        problems.push("the cycle counter stood still, so only the timer tells the time, and its cycles assume 48 MHz".to_owned());
        return (ROM_MHZ, false);
    }
    if largest - smallest > RATIO_TOLERANCE * largest {
        problems.push(format!(
            "the two clocks disagree, with {smallest:.3} to {largest:.3} cycles for each tick"
        ));
    }
    let [cycles, ticks] = long
        .iter()
        .fold([0.0; 2], |[a, b], (cycles, ticks)| [a + cycles, b + ticks]);
    (cycles / ticks * f64::from(TIMER_MHZ), true)
}

/// Returns the mean of the samples of each case. It is finer than one tick, unlike
/// their median.
fn by_mean(results: &Results, sum: fn(&Measurement) -> u32) -> Vec<f64> {
    let means = results.measurements().iter();
    without_first(
        means
            .map(|case| f64::from(sum(case)) / f64::from(case.samples.max(1)))
            .collect(),
    )
}

fn cycles(results: &Results, mhz: f64) -> Vec<Cycles> {
    let per_tick = mhz / f64::from(TIMER_MHZ);
    zip(
        cycles_by_counter(results),
        by_mean(results, |case| case.ticks.sum),
    )
    .map(|(counter, ticks)| Cycles {
        counter,
        timer: ticks * per_tick,
    })
    .collect()
}

fn cycles_by_counter(results: &Results) -> Vec<f64> {
    let medians = results.measurements().iter();
    without_first(medians.map(|case| f64::from(case.cycles.median)).collect())
}

fn without_first(mut samples: Vec<f64>) -> Vec<f64> {
    if let Some((first, others)) = samples.split_first_mut() {
        for sample in others {
            *sample -= *first;
        }
    }
    samples
}
