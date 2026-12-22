//! Checks one device image in the emulator from the command line.

#![forbid(unsafe_code)]

use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

use vave_emulator_runner::{
    SILENT_FRAMES, StopAt, TONE_FRAMES, check_results, check_tone, describe_log,
    holds_log_register, record,
};
use vave_kernels::{RESULTS_END, TONE_LINE};

const USAGE: &str = "usage: vave-emulator-runner CHECK IMAGE

Boots IMAGE, the raw contents of the application flash, in the FM-1 emulator
and checks what it emits. CHECK is one of:
  tone            both channels play the test tone, the log is empty, and the
                  image does not hold the address of the log register
  tone-with-log   both channels play the test tone, and the log names it
  results         the kernel results in the log match those of this computer
Exits 1 when the image fails the check, and 2 when it cannot be read.
";

type Check = fn(&[u8]) -> Result<String, String>;

const LIMIT_MS: u64 = 10_000;

fn main() -> io::Result<ExitCode> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let (check, path): (Check, _) = match arguments.as_slice() {
        [name, path] if name == "tone" => (tone_without_log, path),
        [name, path] if name == "tone-with-log" => (tone_with_log, path),
        [name, path] if name == "results" => (results, path),
        _ => {
            io::stderr().write_all(USAGE.as_bytes())?;
            return Ok(ExitCode::from(2));
        }
    };
    let image = match fs::read(path) {
        Ok(image) => image,
        Err(error) => {
            writeln!(io::stderr(), "{path}: {error}")?;
            return Ok(ExitCode::from(2));
        }
    };
    match check(&image) {
        Ok(summary) => {
            writeln!(io::stdout(), "{path}: {summary}")?;
            Ok(ExitCode::SUCCESS)
        }
        Err(reason) => {
            writeln!(io::stderr(), "{path}: rejected, {reason}")?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn tone_without_log(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err("the image holds the address of the log register".to_owned());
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
