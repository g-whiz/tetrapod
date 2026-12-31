//! Checks one device image in the emulator from the command line.

#![forbid(unsafe_code)]

use core::iter::{self, zip};
use std::{
    env, fs,
    io::{self, Write},
    process::{self, ExitCode},
};

use vave_emulator_runner::{
    ALL_SCENES, BlockCost, Build, CacheShape, ChipModel, Cost, CostFigure, ImageCost,
    InterruptModel, MissCycles, Output, Package, Part, RamTimingCheck, SLOWEST_SCENES, SceneLoad,
    SceneSetup, ScreenCost, SongReport, Step, StopAt, check_block, check_instrument,
    check_prototype, check_ram_reader, check_ram_timing, check_recovery, check_results,
    check_saving, check_scenes, check_store, compare_cost_table, emulator_package,
    holds_log_register, largest_stages, measure_cost, measure_drawing, measure_songs,
    measure_songs_in_time, record, record_scenes, record_songs, report_ram_timing, step_8,
    time_instructions,
};
use vave_kernels::{BLOCK_FRAMES, RESULTS_END, load::Stage};
use vave_ram_timing::{CASES, FIRST_COMMAND, IMAGE_START, RESULT_WORDS, RESULTS_START, Results};

const USAGE: &str = "usage: vave-emulator-runner CHECK IMAGE ...
       vave-emulator-runner package PACKAGE OUTPUT
       vave-emulator-runner emulator-package IMAGE OUTPUT
       vave-emulator-runner song-times IMAGE OUTPUT
       vave-emulator-runner step-8 IMAGE OUTPUT
       vave-emulator-runner time-instructions IMAGE OUTPUT
       vave-emulator-runner song-times-with-caches IMAGE OUTPUT CODE DATA INTERRUPT
       vave-emulator-runner record-songs IMAGE OUTPUT CODE DATA INTERRUPT START
       vave-emulator-runner record-scenes IMAGE OUTPUT CODE DATA INTERRUPT
       vave-emulator-runner sound-in-time IMAGE CODE DATA INTERRUPT
       vave-emulator-runner modulation-in-time IMAGE CODE DATA INTERRUPT
       vave-emulator-runner effects-in-time IMAGE CODE DATA INTERRUPT
       vave-emulator-runner everything-in-time IMAGE CODE DATA INTERRUPT
       vave-emulator-runner costliest-in-time IMAGE CODE DATA INTERRUPT
       vave-emulator-runner limit-in-time IMAGE CODE DATA INTERRUPT
       vave-emulator-runner ram-timing-estimate PROGRAM OUTPUT
       vave-emulator-runner ram-timing-executed PROGRAM OUTPUT
       vave-emulator-runner ram-timing-arguments

Boots device images, each the raw contents of the application flash, in the
FM-1 emulator and checks what they do. CHECK is one of:
  sound IMAGE     the firmware sets the display up, shows its screens, lights
                  its keys, and plays its song in time and never louder than a
                  quarter of full scale, the log is empty, and the image does
                  not hold the address of the log register
  sound-with-log IMAGE
                  the same, except that the log names the start
  silence IMAGE   the same as sound, except that both channels play only silence
  results IMAGE   the kernel results in the log match those of this computer
  cost IMAGE      an estimate of the cycles that each block of the full load and
                  of the modulation takes, without misses of the caches,
                  and the largest cost of each stage in any block
  cost-table IMAGE
                  the costs with which the engine plans a block match the
                  estimates for this image
  drawing-cost IMAGE
                  an estimate of the cycles that the drawing of each screen takes,
                  without misses of the caches
  prototype IMAGE the interface starts, answers keys on every screen that the
                  script opens, plays its song in time, and stops
  store IMAGE     the image saves, deletes, and loads projects with a model of the
                  flash chip, writes nothing but the store, and refuses or
                  resets the cores when something is wrong
  saving IMAGE    the firmware saves a project with SAVE, loads it after a
                  restart, refuses a save it must not begin, and keeps the old
                  or the new project when its power is cut
  recovery RELEASE TEST
                  the recovery core of a release build and of a test build
                  resets a build that hangs, asks for download mode when it
                  must, and does neither while the firmware runs
  recovery-release RELEASE TEST, recovery-test RELEASE TEST
                  the scenarios of recovery that boot the release build, or
                  those that boot the test build
  recovery-1 RELEASE TEST, recovery-2 RELEASE TEST,
  recovery-test-1 RELEASE TEST, recovery-test-2 RELEASE TEST
                  one of the two parts of recovery or of recovery-test, which
                  together leave no scenario out
  recovery-block RELEASE TEST CORE
                  both builds hold the linked recovery core CORE, and the
                  parameters of their kind
  ram-reader PROGRAM
                  the program that reads RAM in download mode answers its
                  command within its limits, and leaves all else to the ROM
  ram-timing PROGRAM
                  the program that times instructions and kernels in download
                  mode uses only its own memory, TIMER4, and the cycle counter,
                  puts every register back, and ends each command in time
  ram-timing-report PROGRAM RESULTS
                  the results that a unit gave for PROGRAM, beside published
                  costs and the estimate for the same instructions
The check package boots nothing. It accepts a .fwsc package that holds one
application for the application area of the flash and nothing else, and writes
the application to OUTPUT, which the other checks can boot.
emulator-package packs IMAGE into a .fwsc file that the web version of the
emulator opens. Never install it on a unit.
song-times lets a test build time the songs of the real engine, and writes its
reports to OUTPUT, one in each line, as vave-unit prints them.
step-8 lets the host tool carry out step 8 of the test of the second processor with
a test build and writes what it prints to OUTPUT. time-instructions does the same
for the times of the instructions.
song-times-with-caches does the same as song-times in the time that the chip needs by a model
of its caches. CODE and DATA describe the caches for the instructions and for the
constants as SIZE:WAYS:LINE:RULE:MISS, with the size in KiB, the bytes of a line,
the rule lru, tree, fifo, or random, and the cycles of a miss. MISS can be
APART/NEXT, and NEXT is then the cost of the line behind the one before it. DATA
can be shared:MISS for constants in the cache of the instructions. INTERRUPT is
TENTHS:LINES, the time of the instructions of an interrupt in tenths of the usual
one, and the lines of code that it uses besides those that the emulator sees.
record-songs writes the lines of code that the songs run, for the program that
proposes the functions for RAM. START is the address at which a block starts.
record-scenes writes those that the demo song of a release build runs.
sound-in-time plays each scene of that song in the time of the same model, and fails if
a block comes too late, the screen shows fewer than 15 pictures in a second, or the
water of the overview stands still for more than 60 ms.
effects-in-time does the same after the controls have put three insert effects on each
track, modulation-in-time after they have assigned four modulators on each track, and
everything-in-time after both, where the modulators also move an equalizer on each
track. costliest-in-time also stretches each chop and moves the cycles, makes each
filter steep, chooses the distortion that needs the most time, and turns a macro that
moves 8 values. limit-in-time does the same as costliest-in-time with only the two
slowest scenes. With effects, the knobs also turn on their pages.
ram-timing-estimate writes the results that PROGRAM would give if the lowest
estimate were right, in the form that ram-timing-report reads.
ram-timing-executed runs the check ram-timing, and writes the address of each
instruction that ran to OUTPUT, one in each line.
ram-timing-arguments prints the arguments with which the command run-ram of
M-Flasher loads the timing program, runs every case, and reads the results.
Exits 1 when a file fails the check, and 2 when one cannot be read or written.
";

const START_LOG: &[u8] = b"vave-firmware: started\n";
const LIMIT_MS: u64 = 10_000;
const DRAWING_LIMIT_MS: u64 = 60_000;
/// The checks that run recovery scenarios: all, or those that boot one build, or a part.
const RECOVERY: [(&str, Option<Build>, Option<Part>); 7] = [
    ("recovery", None, None),
    ("recovery-1", None, Some(Part::First)),
    ("recovery-2", None, Some(Part::Second)),
    ("recovery-release", Some(Build::Release), None),
    ("recovery-test", Some(Build::Test), None),
    ("recovery-test-1", Some(Build::Test), Some(Part::First)),
    ("recovery-test-2", Some(Build::Test), Some(Part::Second)),
];
const IN_TIME: [&str; 6] = [
    "sound-in-time",
    "effects-in-time",
    "modulation-in-time",
    "everything-in-time",
    "costliest-in-time",
    "limit-in-time",
];
const HOLDS_LOG_REGISTER: &str = "the image holds the address of the log register";

fn main() -> io::Result<ExitCode> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let Some((check, paths)) = arguments.split_first() else {
        return usage();
    };
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    match (check.as_str(), paths.as_slice()) {
        ("package", [package, output]) => return convert(package, output, unpack),
        ("emulator-package", [image, output]) => {
            return convert(image, output, |image| Ok((emulator_package(image), None)));
        }
        ("song-times", [image, output]) => {
            return convert(image, output, |image| song_times(measure_songs(image)?));
        }
        ("step-8", [image, output]) => {
            return convert(image, output, |image| Ok((step_8(image)?, None)));
        }
        ("time-instructions", [image, output]) => {
            return convert(image, output, |image| Ok((time_instructions(image)?, None)));
        }
        ("song-times-with-caches", [image, output, code, data, interrupt]) => {
            return convert(image, output, |image| {
                song_times(measure_songs_in_time(
                    image,
                    chip_model(code, data, interrupt)?,
                )?)
            });
        }
        ("record-songs", [image, output, code, data, interrupt, start]) => {
            return convert(image, output, |image| {
                let start = u32::from_str_radix(start, 16).map_err(|error| error.to_string())?;
                let words = record_songs(image, chip_model(code, data, interrupt)?, start)?;
                Ok(lines_of_code(&words, output))
            });
        }
        ("record-scenes", [image, output, code, data, interrupt]) => {
            return convert(image, output, |image| {
                let words = record_scenes(image, chip_model(code, data, interrupt)?)?;
                Ok(lines_of_code(&words, output))
            });
        }
        (check, [image, code, data, interrupt]) if IN_TIME.contains(&check) => {
            return sound_in_time(image, chip_model(code, data, interrupt), check);
        }
        ("ram-timing-estimate", [program, output]) => {
            return convert(program, output, |program| {
                let summary = format!("wrote the lowest estimate to {output}");
                Ok((lowest_estimate(program)?, Some(summary)))
            });
        }
        ("ram-timing-executed", [program, output]) => return convert(program, output, executed),
        ("ram-timing-arguments", []) => {
            writeln!(io::stdout(), "{}", ram_timing_arguments())?;
            return Ok(ExitCode::SUCCESS);
        }
        (
            "package"
            | "emulator-package"
            | "song-times"
            | "step-8"
            | "time-instructions"
            | "song-times-with-caches"
            | "record-songs"
            | "record-scenes"
            | "ram-timing-estimate"
            | "ram-timing-executed"
            | "ram-timing-arguments",
            _,
        ) => return usage(),
        _ if IN_TIME.contains(&check.as_str()) => return usage(),
        _ => {}
    }
    let mut images = Vec::new();
    for path in &paths {
        match fs::read(path) {
            Ok(image) => images.push(image),
            Err(error) => return file_error(path, &error),
        }
    }
    let outcome = match (check.as_str(), images.as_slice()) {
        ("sound", [image]) => sound(image),
        ("sound-with-log", [image]) => sound_with_log(image),
        ("silence", [image]) => silence(image),
        ("results", [image]) => results(image),
        ("cost", [image]) => cost(image),
        ("cost-table", [image]) => cost_table(image),
        ("drawing-cost", [image]) => drawing_cost(image),
        ("prototype", [image]) => prototype(image),
        ("store", [image]) => store(image),
        ("saving", [image]) => saving(image),
        (name, [release, test]) if recovery_check(name).is_some() => recovery(name, release, test),
        ("recovery-block", [release, test, core]) => recovery_block(release, test, core),
        ("ram-reader", [program]) => ram_reader(program),
        ("ram-timing", [program]) => check_ram_timing(program)
            .map(|check| ram_timing(&check))
            .map_err(|error| error.to_string()),
        ("ram-timing-report", [program, results]) => ram_timing_report(program, results),
        _ => return usage(),
    };
    report(&paths.join(" "), outcome)
}

fn saving(image: &[u8]) -> Result<String, String> {
    let (scenarios, cuts) = check_saving(image)?;
    Ok(format!(
        "saves and loads projects in {scenarios} scenarios and after {cuts} power cuts"
    ))
}

fn prototype(image: &[u8]) -> Result<String, String> {
    check_prototype(image).map_err(|error| error.to_string())?;
    Ok("answers its keys and plays in time".to_owned())
}

fn store(image: &[u8]) -> Result<String, String> {
    check_store(image).map_err(|error| error.to_string())?;
    Ok("saves projects, and writes nothing but the store".to_owned())
}

fn report(names: &str, outcome: Result<String, String>) -> io::Result<ExitCode> {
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

fn file_error(path: &str, error: &io::Error) -> io::Result<ExitCode> {
    writeln!(io::stderr(), "{path}: {error}")?;
    Ok(ExitCode::from(2))
}

/// The contents of a file to write, and what to print about them.
type Converted = Result<(Vec<u8>, Option<String>), String>;

/// Writes what `of` makes of the file at `path` to `output`. A write that fails leaves what was
/// there.
fn convert(path: &str, output: &str, of: impl FnOnce(&[u8]) -> Converted) -> io::Result<ExitCode> {
    let input = match fs::read(path) {
        Ok(input) => input,
        Err(error) => return file_error(path, &error),
    };
    let (contents, summary) = match of(&input) {
        Ok(converted) => converted,
        Err(reason) => return report(path, Err(reason)),
    };
    let part = format!("{output}.{}.part", process::id());
    let written = fs::write(&part, contents).and_then(|()| fs::rename(&part, output));
    if let Err(error) = written {
        drop(fs::remove_file(&part));
        return file_error(output, &error);
    }
    summary.map_or(Ok(ExitCode::SUCCESS), |summary| report(path, Ok(summary)))
}

fn unpack(file: &[u8]) -> Converted {
    let package = Package::parse(file).map_err(|error| error.to_string())?;
    let written = package.written();
    let summary = format!(
        "{}, writes {:#07x}..{:#07x} of the flash, with an application of {} bytes",
        package.identity(),
        written.start,
        written.end,
        package.application().len()
    );
    Ok((package.application().to_vec(), Some(summary)))
}

/// Reads the shape of a cache, unless it is shared, and the cycles of a miss.
fn cache(text: &str) -> Result<(Option<CacheShape>, MissCycles), String> {
    let (shape, cycles) = text
        .rsplit_once(':')
        .ok_or_else(|| format!("expected the cycles of a miss after the last colon of {text}"))?;
    let (apart, in_order) = cycles.split_once('/').unwrap_or((cycles, cycles));
    let miss = MissCycles {
        apart: number(apart)?,
        in_order: number(in_order)?,
    };
    let shape = (shape != "shared").then(|| shape.parse()).transpose()?;
    Ok((shape, miss))
}

fn number(text: &str) -> Result<u32, String> {
    text.parse()
        .map_err(|error| format!("{text} is no number: {error}"))
}

fn chip_model(code: &str, data: &str, interrupt: &str) -> Result<ChipModel, String> {
    let (Some(code), code_miss) = cache(code)? else {
        return Err("the cache for the instructions needs a shape".to_owned());
    };
    let (data, data_miss) = cache(data)?;
    let (tenths, lines) = interrupt
        .split_once(':')
        .ok_or_else(|| format!("expected TENTHS:LINES, found {interrupt}"))?;
    Ok(ChipModel {
        code,
        data,
        code_miss,
        data_miss,
        interrupt: InterruptModel {
            tenths: number(tenths)?,
            lines: number(lines)?,
        },
    })
}

fn song_times(reports: Vec<SongReport>) -> Converted {
    let mut lines = Vec::new();
    for report in reports {
        writeln!(lines, "{report}").map_err(|error| error.to_string())?;
    }
    Ok((
        lines,
        Some("times the songs and reports every part".to_owned()),
    ))
}

/// Returns the contents of a recording, and what to print about it.
fn lines_of_code(words: &[u32], output: &str) -> (Vec<u8>, Option<String>) {
    let bytes = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    (bytes, Some(format!("wrote the lines of code to {output}")))
}

fn sound_in_time(
    path: &str,
    model: Result<ChipModel, String>,
    check: &str,
) -> io::Result<ExitCode> {
    let setup = match check {
        "effects-in-time" => SceneSetup::Effects,
        "modulation-in-time" => SceneSetup::Modulators,
        "everything-in-time" => SceneSetup::Everything,
        "costliest-in-time" | "limit-in-time" => SceneSetup::Costliest,
        _ => SceneSetup::Plain,
    };
    let numbers = if check == "limit-in-time" {
        SLOWEST_SCENES
    } else {
        ALL_SCENES
    };
    let image = match fs::read(path) {
        Ok(image) => image,
        Err(error) => return file_error(path, &error),
    };
    let scenes = model.and_then(|model| check_scenes(&image, model, setup, numbers));
    let line = |scene: &SceneLoad| format!("\n  {scene}");
    let summary = scenes.map(|scenes| {
        let lines: String = scenes.iter().map(line).collect();
        format!("plays each of these scenes without a late block in the time of the model{lines}")
    });
    report(path, summary)
}

fn ram_timing_arguments() -> String {
    let calls: Vec<String> = zip(CASES, FIRST_COMMAND..)
        .flat_map(|(case, command)| {
            iter::repeat_n(format!("--call {command:04X}"), case.commands() as usize)
        })
        .collect();
    format!(
        "--addr 0x{IMAGE_START:08X} {} --read 0x{RESULTS_START:08X}:{}",
        calls.join(" "),
        4 * RESULT_WORDS
    )
}

fn executed(program: &[u8]) -> Converted {
    let check = check_ram_timing(program).map_err(|error| error.to_string())?;
    let mut lines = Vec::new();
    for address in check.executed() {
        writeln!(lines, "{address:#010x}").map_err(|error| error.to_string())?;
    }
    Ok((lines, Some(ram_timing(&check))))
}

fn lowest_estimate(program: &[u8]) -> Result<Vec<u8>, String> {
    let check = check_ram_timing(program).map_err(|error| error.to_string())?;
    let [low, _, _] = check.estimates();
    Ok(low.to_bytes().to_vec())
}

fn recovery_check(name: &str) -> Option<(&str, Option<Build>, Option<Part>)> {
    RECOVERY.into_iter().find(|(known, _, _)| *known == name)
}

fn recovery(check: &str, release: &[u8], test: &[u8]) -> Result<String, String> {
    let (_, only, part) = recovery_check(check).ok_or("no recovery check has this name")?;
    let scenarios = check_recovery(release, test, only, part).map_err(|error| error.to_string())?;
    Ok(format!("{scenarios} recovery scenarios went as expected"))
}

fn recovery_block(release: &[u8], test: &[u8], core: &[u8]) -> Result<String, String> {
    check_block(release, test, core).map_err(|error| error.to_string())?;
    Ok(format!(
        "the same recovery core of {} bytes, with the parameters of each build",
        core.len()
    ))
}

fn ram_reader(program: &[u8]) -> Result<String, String> {
    let commands = check_ram_reader(program).map_err(|error| error.to_string())?;
    Ok(format!("{commands} commands went as expected"))
}

fn ram_timing(check: &RamTimingCheck) -> String {
    let [longest, load] = [check.longest_command(), check.longest_command_of_load()];
    format!(
        "every command went as expected, the longest takes {} cycles by the high estimate and {} by the calibrated one, the longest of a load {} and {}, all of them together at most {:.1} s at 48 MHz, and {} bytes of the stack are used",
        longest.high,
        longest.calibrated,
        load.high,
        load.calibrated,
        check.seconds(),
        check.stack_bytes()
    )
}

fn ram_timing_report(program: &[u8], results: &[u8]) -> Result<String, String> {
    let check = check_ram_timing(program).map_err(|error| error.to_string())?;
    let results = Results::parse(results).ok_or("the results have another layout")?;
    let report = report_ram_timing(&results, check.estimates());
    if report.problems().is_empty() {
        Ok(format!("\n{report}"))
    } else {
        Err(format!("{}\n{report}", report.problems().join(", ")))
    }
}

fn sound(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err(HOLDS_LOG_REGISTER.to_owned());
    }
    instrument(image, Output::Audible, b"")
}

fn sound_with_log(image: &[u8]) -> Result<String, String> {
    instrument(image, Output::Audible, START_LOG)
}

fn silence(image: &[u8]) -> Result<String, String> {
    if holds_log_register(image) {
        return Err(HOLDS_LOG_REGISTER.to_owned());
    }
    instrument(image, Output::Silent, b"")
}

fn instrument(image: &[u8], output: Output, log: &'static [u8]) -> Result<String, String> {
    check_instrument(image, output, log)
        .map(|report| report.to_string())
        .map_err(|error| error.to_string())
}

/// The cycles of a block of 128 frames and those of a thirtieth of a second, at 320 MHz.
const CYCLES_PER_BLOCK: u64 = 928_798;
const CYCLES_PER_PICTURE: u64 = 320_000_000 / 30;
/// The most that a step of a picture may need, in thousandths of a block.
const STEP_LIMIT: u64 = 200;

fn drawing_cost(image: &[u8]) -> Result<String, String> {
    let screens = measure_drawing(image, DRAWING_LIMIT_MS).map_err(|error| error.to_string())?;
    let percent = |part: u64, whole: u64| part * 1_000 / whole;
    let tenths = |value: u64| format!("{}.{} %", value / 10, value % 10);
    let mut lines = vec![format!(
        "calibrated cycles of a picture, without the transfer to the display and without misses of the caches\n{:<42} {:>10} {:>9} {:>6} {:>10} {:>9} {:>6} {:>6} {:>9} {:>9}",
        "screen",
        "full",
        "of 1/30 s",
        "tiles",
        "later",
        "of 1/30 s",
        "tiles",
        "steps",
        "step",
        "of block"
    )];
    let mut largest = None;
    for screen in &screens {
        let Drawn {
            full,
            full_tiles,
            later,
            later_tiles,
            later_steps,
            step,
        } = Drawn::of(screen)?;
        largest = largest.max(Some(step));
        lines.push(format!(
            "{:<42} {:>10} {:>9} {:>6} {:>10} {:>9} {:>6} {:>6} {:>9} {:>9}",
            screen.name,
            full,
            tenths(percent(full, CYCLES_PER_PICTURE)),
            full_tiles,
            later,
            tenths(percent(later, CYCLES_PER_PICTURE)),
            later_tiles,
            later_steps,
            step,
            tenths(percent(step, CYCLES_PER_BLOCK)),
        ));
    }
    let largest = largest.ok_or("the image has drawn no screen")?;
    let (largest_text, limit) = (
        tenths(percent(largest, CYCLES_PER_BLOCK)),
        tenths(STEP_LIMIT),
    );
    lines.push(format!(
        "the slowest step needs {largest_text} of a block, and the limit is {limit}"
    ));
    let table = lines.join("\n");
    if largest * 1_000 > STEP_LIMIT * CYCLES_PER_BLOCK {
        return Err(table);
    }
    Ok(table)
}

/// What the pictures of a screen cost, in calibrated cycles.
struct Drawn {
    /// The first picture, which is whole.
    full: u64,
    full_tiles: usize,
    /// The most that any later picture took, or 0 without one.
    later: u64,
    later_tiles: usize,
    later_steps: usize,
    /// The slowest step of all pictures.
    step: u64,
}

impl Drawn {
    fn of(screen: &ScreenCost) -> Result<Self, String> {
        let cycles = |step: &Step| step.cost.calibrated_cycles();
        let picture = |steps: &Vec<Step>| -> (u64, usize) {
            let tiles = steps.iter().map(|step| step.tiles).sum();
            (steps.iter().map(cycles).sum(), tiles)
        };
        let missing = |what: &str| format!("the screen {} has no {what}", screen.name);
        let (full, later) = screen
            .pictures
            .split_first()
            .ok_or_else(|| missing("picture"))?;
        let slowest = screen.pictures.iter().flatten().map(cycles).max();
        let (full, full_tiles) = picture(full);
        Ok(Self {
            full,
            full_tiles,
            later: later
                .iter()
                .map(|steps| picture(steps).0)
                .max()
                .unwrap_or(0),
            later_tiles: later
                .iter()
                .map(|steps| picture(steps).1)
                .max()
                .unwrap_or(0),
            later_steps: later.iter().map(Vec::len).max().unwrap_or(0),
            step: slowest.ok_or_else(|| missing("step"))?,
        })
    }
}

fn cost(image: &[u8]) -> Result<String, String> {
    let costs = measure_cost(image, LIMIT_MS).map_err(|error| error.to_string())?;
    let calibrated = |block: &BlockCost| block.total().calibrated_cycles();
    let mut lines = vec![format!(
        "estimated cycles of the slowest block of 128 frames, and the largest calibrated ones of each stage in any block\n{:<26} {:>12} {:>9} {:>9} {:>10} {:>9} {:>7} {:>8} {:>7} {:>6} {:>10}",
        "kernel",
        "instructions",
        "low",
        "high",
        "calibrated",
        "of jumps",
        "waits",
        "branches",
        "calls",
        "lines",
        "largest"
    )];
    for (name, blocks) in costs.loads() {
        let Some(slowest) = blocks.iter().max_by_key(|block| calibrated(block)) else {
            continue;
        };
        let largest = largest_stages(blocks.iter().map(BlockCost::stages));
        if largest.len() < 2 {
            lines.push(block_line(name, slowest));
            continue;
        }
        let sum: u64 = largest.iter().map(|(_, cycles)| cycles).sum();
        lines.push(format!("{} {sum:>10}", block_line(name, slowest)));
        lines.extend(stages(slowest, &largest));
        if let Some(fastest) = blocks.iter().min_by_key(|block| calibrated(block)) {
            lines.push(block_line("  (fastest block)", fastest));
        }
    }
    lines.extend(decoders(&costs)?);
    lines.extend(store_calls(&costs));
    Ok(lines.join("\n"))
}

/// Compares the costs with which the engine plans a block with those of the image.
fn cost_table(image: &[u8]) -> Result<String, String> {
    let costs = measure_cost(image, LIMIT_MS).map_err(|error| error.to_string())?;
    let figures = compare_cost_table(&costs.cycles()).map_err(|error| error.to_string())?;
    let mut lines = vec![format!(
        "cycles of a block in the table of the engine, and by the calibrated estimate\n{:<36} {:>7} {:>8}  {:>18}",
        "part", "table", "estimate", "allowed"
    )];
    lines.extend(figures.iter().map(ToString::to_string));
    let text = lines.join("\n");
    if figures.iter().all(CostFigure::is_right) {
        Ok(text)
    } else {
        Err(text)
    }
}

/// Describes what the functions of the project store take in each of its kernels.
fn store_calls(costs: &ImageCost) -> Vec<String> {
    let title =
        "estimated cycles and stack of the project store, with the stack in bytes below the caller";
    let header = format!(
        "\n{title}\n{:<26} {:>6} {:>12} {:>12} {:>12} {:>6}",
        "kernel and function", "calls", "slowest low", "calibrated", "all calls", "stack"
    );
    let lines = costs.calls().iter().map(|call| {
        let [low, _] = call.slowest().cycles();
        format!(
            "{:<26} {:>6} {low:>12} {:>12} {:>12} {:>6}",
            format!("{} {:?}", call.kernel(), call.function()),
            call.calls(),
            call.slowest().calibrated_cycles(),
            call.total().calibrated_cycles(),
            call.stack()
        )
    });
    [header].into_iter().chain(lines).collect()
}

/// Describes what a decoder takes for each frame of a median block, in which it does not
/// start anew. `empty` shows what the input and the results take.
fn decoders(costs: &ImageCost) -> Result<Vec<String>, String> {
    let median = |kernel: &str| {
        let mut kernels = costs.kernels().iter();
        let blocks = kernels.find(|(name, _)| *name == kernel);
        let mut blocks = blocks.map_or_else(Vec::new, |(_, blocks)| blocks.clone());
        blocks.sort_by_key(Cost::calibrated_cycles);
        let median = blocks.get(blocks.len() / 2);
        let median = median.ok_or_else(|| format!("the image has no blocks of {kernel}"))?;
        let [low, high] = median.cycles();
        Ok::<_, String>([low, high, median.calibrated_cycles()])
    };
    let empty = median("empty")?;
    let title = "estimated cycles of a decoder for each frame, without the start of a sound";
    let header = format!(
        "\n{title}\n{:<26} {:>12} {:>9} {:>10}",
        "kernel", "low", "high", "calibrated"
    );
    let decoders = [
        "decoder-slow",
        "decoder-3-bit-slow",
        "decoder",
        "decoder-3-bit",
    ];
    let lines = decoders.iter().map(|name| {
        let cycles = median(name)?;
        let [low, high, calibrated] = [0, 1, 2].map(|figure| {
            let tenths = cycles[figure].saturating_sub(empty[figure]) * 10 / BLOCK_FRAMES as u64;
            format!("{}.{}", tenths / 10, tenths % 10)
        });
        Ok(format!("{name:<26} {low:>12} {high:>9} {calibrated:>10}"))
    });
    iter::once(Ok(header)).chain(lines).collect()
}

/// Describes the stages of a block, each with its largest cost in any block.
fn stages(block: &BlockCost, largest: &[(Stage, u64)]) -> Vec<String> {
    let describe = |(stage, cycles): &(Stage, u64)| {
        let mut stages = block.stages().iter();
        let cost = stages.find(|(known, _)| known == stage);
        let cost = cost.map_or_else(Cost::default, |(_, cost)| *cost);
        format!(
            "{} {:>6} {cycles:>10}",
            line(&format!("  {stage:?}"), &cost),
            ""
        )
    };
    largest.iter().map(describe).collect()
}

fn block_line(name: &str, block: &BlockCost) -> String {
    format!("{} {:>6}", line(name, &block.total()), block.code_lines())
}

fn line(name: &str, cost: &Cost) -> String {
    let [low, high] = cost.cycles();
    format!(
        "{name:<26} {:>12} {low:>9} {high:>9} {:>10} {:>9} {:>7} {:>8} {:>7}",
        cost.instructions(),
        cost.calibrated_cycles(),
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

#[cfg(test)]
mod tests {
    use vave_emulator_runner::{Build, Part};

    use super::recovery_check;

    #[test]
    fn the_name_of_a_recovery_check_tells_its_build_and_part() {
        for (name, build) in [
            ("recovery", None),
            ("recovery-release", Some(Build::Release)),
            ("recovery-test", Some(Build::Test)),
        ] {
            assert_eq!(recovery_check(name), Some((name, build, None)));
        }
        for (prefix, build) in [("recovery", None), ("recovery-test", Some(Build::Test))] {
            for (number, part) in [(1, Part::First), (2, Part::Second)] {
                let name = format!("{prefix}-{number}");
                let expected = Some((name.as_str(), build, Some(part)));
                assert_eq!(recovery_check(&name), expected);
            }
        }
        assert_eq!(recovery_check("recovery-3"), None);
        assert_eq!(recovery_check("recovery-release-1"), None);
    }
}
