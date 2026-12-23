//! Checks one device image in the emulator from the command line.

#![forbid(unsafe_code)]

use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

use vave_emulator_runner::{
    BlockCost, Cost, SILENT_FRAMES, StopAt, TONE_FRAMES, check_block, check_recovery,
    check_results, check_tone, describe_log, holds_log_register, measure_load, record,
};
use vave_kernels::{RESULTS_END, TONE_LINE};

const USAGE: &str = "usage: vave-emulator-runner CHECK IMAGE ...

Boots device images, each the raw contents of the application flash, in the
FM-1 emulator and checks what they do. CHECK is one of:
  tone IMAGE      both channels play the test tone, the log is empty, and the
                  image does not hold the address of the log register
  tone-with-log IMAGE
                  both channels play the test tone, and the log names it
  silence IMAGE   both channels play only silence, the log is empty, and the
                  image does not hold the address of the log register
  results IMAGE   the kernel results in the log match those of this computer
  cost IMAGE      an estimate of the cycles that each block of the full load and
                  of the modulation takes, without misses of the caches
  recovery RELEASE TEST
                  the recovery core of a release build and of a test build
                  resets a build that hangs, asks for download mode when it
                  must, and does neither while the firmware runs
  recovery-block RELEASE TEST CORE
                  both builds hold the linked recovery core CORE, and the
                  parameters of their kind
Exits 1 when an image fails the check, and 2 when one cannot be read.
";

const LIMIT_MS: u64 = 10_000;
const HOLDS_LOG_REGISTER: &str = "the image holds the address of the log register";

fn main() -> io::Result<ExitCode> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let Some((check, paths)) = arguments.split_first() else {
        return usage();
    };
    let mut images = Vec::new();
    for path in paths {
        match fs::read(path) {
            Ok(image) => images.push(image),
            Err(error) => {
                writeln!(io::stderr(), "{path}: {error}")?;
                return Ok(ExitCode::from(2));
            }
        }
    }
    let outcome = match (check.as_str(), images.as_slice()) {
        ("tone", [image]) => tone_without_log(image),
        ("tone-with-log", [image]) => tone_with_log(image),
        ("silence", [image]) => silence(image),
        ("results", [image]) => results(image),
        ("cost", [image]) => cost(image),
        ("recovery", [release, test]) => recovery(release, test),
        ("recovery-block", [release, test, core]) => recovery_block(release, test, core),
        _ => return usage(),
    };
    let names = paths.join(" ");
    match outcome {
        Ok(summary) => {
            writeln!(io::stdout(), "{names}: {summary}")?;
            Ok(ExitCode::SUCCESS)
        }
        Err(reason) => {
            writeln!(io::stderr(), "{names}: rejected, {reason}")?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn usage() -> io::Result<ExitCode> {
    io::stderr().write_all(USAGE.as_bytes())?;
    Ok(ExitCode::from(2))
}

fn recovery(release: &[u8], test: &[u8]) -> Result<String, String> {
    let scenarios = check_recovery(release, test).map_err(|error| error.to_string())?;
    Ok(format!("{scenarios} recovery scenarios went as expected"))
}

fn recovery_block(release: &[u8], test: &[u8], core: &[u8]) -> Result<String, String> {
    check_block(release, test, core).map_err(|error| error.to_string())?;
    Ok(format!(
        "the same recovery core of {} bytes, with the parameters of each build",
        core.len()
    ))
}

fn silence(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err(HOLDS_LOG_REGISTER.to_owned());
    }
    let recording = record(image, StopAt::Frames(SILENT_FRAMES + TONE_FRAMES), LIMIT_MS)
        .map_err(|error| error.to_string())?;
    if !recording.log().is_empty() {
        return Err(format!("found a {}", describe_log(recording.log())));
    }
    match recording.frames().iter().position(|frame| *frame != [0; 2]) {
        None => Ok(format!("{} silent frames", recording.frames().len())),
        Some(frame) => Err(format!("frame {frame} is not silent")),
    }
}

fn tone_without_log(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err(HOLDS_LOG_REGISTER.to_owned());
    }
    tone(image, "")
}

fn tone_with_log(image: &[u8]) -> Result<String, String> {
    tone(image, &format!("{TONE_LINE}\n"))
}

fn tone(image: &[u8], expected_log: &str) -> Result<String, String> {
    let stop = StopAt::Frames(SILENT_FRAMES + TONE_FRAMES);
    let recording = record(image, stop, LIMIT_MS).map_err(|error| error.to_string())?;
    let log = describe_log(recording.log());
    if String::from_utf8_lossy(recording.log()).trim_end_matches('\0') != expected_log {
        return Err(format!("expected the log {expected_log:?}, found a {log}"));
    }
    let [left, right] =
        check_tone(recording.frames()).map_err(|error| format!("{error}, {log}"))?;
    Ok(format!("left {left}, right {right}, {log}"))
}

fn cost(image: &[u8]) -> Result<String, String> {
    let kernels = measure_load(image, LIMIT_MS).map_err(|error| error.to_string())?;
    let mut lines = vec![format!(
        "estimated cycles of the slowest block of 128 frames\n{:<26} {:>12} {:>9} {:>9} {:>9} {:>7} {:>8} {:>7}",
        "kernel", "instructions", "low", "high", "of jumps", "waits", "branches", "calls"
    )];
    for (name, blocks) in kernels {
        let Some(slowest) = blocks.iter().max_by_key(|block| block.total().cycles()) else {
            continue;
        };
        lines.push(line(name, &slowest.total()));
        lines.extend(stages(slowest));
        if let Some(fastest) = blocks.iter().min_by_key(|block| block.total().cycles())
            && slowest.stages().len() > 1
        {
            lines.push(line("  (fastest block)", &fastest.total()));
        }
    }
    Ok(lines.join("\n"))
}

/// Describes the stages of a block that has more than one.
fn stages(block: &BlockCost) -> Vec<String> {
    match block.stages() {
        [_] => Vec::new(),
        stages => stages
            .iter()
            .map(|(stage, cost)| line(&format!("  {stage:?}"), cost))
            .collect(),
    }
}

fn line(name: &str, cost: &Cost) -> String {
    let [low, high] = cost.cycles();
    format!(
        "{name:<26} {:>12} {low:>9} {high:>9} {:>9} {:>7} {:>8} {:>7}",
        cost.instructions(),
        cost.jump_cycles(),
        cost.waits(),
        cost.taken_branches(),
        cost.calls()
    )
}

fn results(image: &[u8]) -> Result<String, String> {
    let end = RESULTS_END.map(u32::to_le_bytes);
    let stop = StopAt::LogEnd(end.as_flattened());
    let recording = record(image, stop, LIMIT_MS).map_err(|error| error.to_string())?;
    let counts = check_results(recording.log()).map_err(|error| error.to_string())?;
    let total: usize = counts.iter().map(|(_, count)| count).sum();
    Ok(format!(
        "{total} results match bit for bit, {}",
        counts
            .map(|(kernel, count)| format!("{kernel} {count}"))
            .join(", ")
    ))
}
