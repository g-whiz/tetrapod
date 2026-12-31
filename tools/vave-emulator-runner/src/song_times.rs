use core::{fmt, ops::Range};

use crate::{
    chip_model::{ChipModel, ChipTime},
    machine::power_on_firmware,
    prototype::Script,
    unit::Load,
};

/// The message for the test command `play-demo`.
const PLAY_DEMO: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x17, 0xf7];
/// The reports of the instrument, which come in turn. Each one has a number and 5 values.
const REPORTS: u8 = 109;
/// The bits of a value in the slowest time. The mean time holds the ones above them.
const HALF_BITS: u32 = 14;
const START_MILLIS: u64 = 2_000;
/// The time for several rounds of the measurement.
const MEASURED_MILLIS: u64 = 1_500;

/// The same with the time of the chip, in which a round takes about 0.5 s.
const MEASURED_CHIP_MILLIS: u64 = 1_800;
const START_CHIP_MILLIS: u64 = 100;
/// The time for an answer, which waits until the image has played its block.
const ANSWER_MILLIS: u64 = 30;

/// One report of a build that times the songs.
///
/// It is displayed as the lines in which `vave-unit` prints the status message that held it.
/// Such a build uses every number of the message for its results, whatever their names say.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SongReport {
    /// The number of the report, from 0.
    pub number: u8,
    /// The finished rounds.
    pub rounds: u32,
    /// The values, of which the last one has 28 bits.
    pub values: [u32; 5],
}

impl SongReport {
    const fn of(load: &Load) -> Self {
        let [numbers, first, second, third] = load.values;
        let last = (load.mean as u32) << HALF_BITS | load.slowest as u32;
        Self {
            number: numbers.to_le_bytes()[0],
            rounds: numbers >> 8,
            values: [first, second, third, load.blocks, last],
        }
    }
}

impl fmt::Display for SongReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [first, second, third, fourth, last] = self.values;
        let numbers = self.rounds << 8 | u32::from(self.number);
        writeln!(f, "block_mean_permille = {}", last >> HALF_BITS)?;
        writeln!(
            f,
            "block_slowest_permille = {}",
            last & ((1 << HALF_BITS) - 1)
        )?;
        writeln!(f, "blocks = {fourth}")?;
        write!(f, "values = {numbers} {first} {second} {third}")
    }
}

/// Lets a test build time the songs of the real engine, and returns the reports, whose
/// times are in ticks of the emulated crystal.
///
/// The emulator lets every instruction take one cycle of 240 MHz, so a tick stands for 10
/// instructions and not for a time on the chip.
///
/// # Errors
///
/// Returns a description of the first thing that is wrong: the image faults, plays a
/// sample, or shows a light while it measures, an answer is missing, or the reports do not come in their order.
pub fn measure_songs(image: &[u8]) -> Result<Vec<SongReport>, String> {
    let mut script = start(image)?;
    play_demo(&mut script);
    wait(&mut script, MEASURED_MILLIS)?;
    script.board.bus().soc.periph.led_take();
    wait(&mut script, 100)?;
    let lights = script.board.bus().soc.periph.led_take();
    if lights.iter().any(|light| *light > 0.0) {
        return Err(format!("the panel is not dark: {lights:?}"));
    }
    collect(&mut script, wait)
}

/// Does the same as [`measure_songs`] in the time that the chip needs by a model, so a tick
/// stands for 1/24 us as on the chip.
///
/// # Errors
///
/// Returns a description as [`measure_songs`] does, or of an instruction whose cost no
/// source gives.
pub fn measure_songs_in_time(image: &[u8], model: ChipModel) -> Result<Vec<SongReport>, String> {
    let mut script = start(image)?;
    let mut time = ChipTime::new(model);
    let mut wait = |script: &mut Script, millis| {
        let end = script.board.soc().periph.ms() + millis;
        while script.board.soc().periph.ms() < end {
            script.board.step_in_time(&mut time)?;
        }
        Ok(())
    };
    wait(&mut script, START_CHIP_MILLIS)?;
    play_demo(&mut script);
    wait(&mut script, MEASURED_CHIP_MILLIS)?;
    collect(&mut script, wait)
}

/// Returns the lines of code that a test build runs while it times the songs, in the time that
/// the chip needs by a model.
///
/// Each word is the address of a line of 64 bytes divided by 64, with bit 31 set in an
/// interrupt, once for each time that the processor comes to it from another line. A word of
/// all ones stands before each block, which starts at the address `start`. At the end stands the
/// address of each instruction that ran, once, divided by 2 and with bit 29 set.
///
/// # Errors
///
/// Returns a description as [`measure_songs_in_time`] does.
pub fn record_songs(
    image: &[u8],
    model: ChipModel,
    start_of_block: u32,
) -> Result<Vec<u32>, String> {
    let mut script = start(image)?;
    let mut time = ChipTime::new(model);
    let mut words = Vec::new();
    let mut executed = Executed::new();
    let mut run = |script: &mut Script, millis| {
        let end = script.board.soc().periph.ms() + millis;
        while script.board.soc().periph.ms() < end {
            script.board.step_in_time(&mut time)?;
            let Some((address, is_interrupted)) = script.board.last_step() else {
                continue;
            };
            if address == start_of_block {
                words.push(u32::MAX);
            }
            let word = (address / 64) | (u32::from(is_interrupted) << 31);
            if words.is_empty() {
                continue;
            }
            executed.insert(address);
            if words.last() != Some(&word) {
                words.push(word);
            }
        }
        Ok::<_, String>(())
    };
    run(&mut script, START_CHIP_MILLIS)?;
    play_demo(&mut script);
    run(&mut script, MEASURED_CHIP_MILLIS)?;
    words.extend(executed.words());
    Ok(words)
}

/// The instructions that ran, by their addresses, each of which is even. A set would make the
/// emulator much slower, because every step adds to it.
pub(crate) struct Executed(Vec<bool>);

impl Executed {
    /// The RAM and the flash lie between these addresses.
    const PLACES: Range<u32> = 0x01c0_0000..0x0240_0000;

    pub(crate) fn new() -> Self {
        Self(vec![false; Self::PLACES.len() / 2])
    }

    pub(crate) fn insert(&mut self, address: u32) {
        let place = address.wrapping_sub(Self::PLACES.start) / 2;
        if let Some(has_run) = usize::try_from(place)
            .ok()
            .and_then(|place| self.0.get_mut(place))
        {
            *has_run = true;
        }
    }

    pub(crate) fn add(&mut self, other: &Self) {
        for (has_run, other) in self.0.iter_mut().zip(&other.0) {
            *has_run |= other;
        }
    }

    /// Returns the word of a recording for each instruction that ran.
    pub(crate) fn words(&self) -> impl Iterator<Item = u32> {
        Self::PLACES
            .step_by(2)
            .zip(&self.0)
            .filter(|(_, has_run)| **has_run)
            .map(|(address, _)| (address / 2) | (1 << 29))
    }
}

/// Returns a board on which the image has started and plays the demonstration.
fn start(image: &[u8]) -> Result<Script, String> {
    let mut board = power_on_firmware(image);
    board.bus().cpu1_rules.never_starts = true;
    let mut script = Script::new(board, b"");
    script.board.bus().soc.usb_plug();
    wait(&mut script, START_MILLIS)?;
    play_demo(&mut script);
    wait(&mut script, 100)?;
    Ok(script)
}

fn play_demo(script: &mut Script) {
    script.board.bus().soc.usb.midi_send(&PLAY_DEMO);
}

fn wait(script: &mut Script, millis: u64) -> Result<(), String> {
    match script.wait(millis) {
        Ok(0) => Ok(()),
        Ok(level) => Err(format!("the image played a sample of {level}")),
        Err(error) => Err(error.to_string()),
    }
}

/// Asks for every report, and lets time pass with `wait`.
fn collect(
    script: &mut Script,
    mut wait: impl FnMut(&mut Script, u64) -> Result<(), String>,
) -> Result<Vec<SongReport>, String> {
    let mut reports = Vec::new();
    for number in 0..REPORTS {
        script.request_status();
        wait(script, ANSWER_MILLIS)?;
        let report = SongReport::of(&script.take_status()?.load);
        if report.number != number || report.rounds == 0 {
            return Err(format!("expected the report {number}, found {report:?}"));
        }
        reports.push(report);
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::SongReport;
    use crate::unit::Load;

    #[test]
    fn a_report_is_displayed_with_the_numbers_of_its_message() {
        let load = Load {
            mean: 3,
            slowest: 5,
            late: 0,
            pictures: 0,
            has_display: true,
            blocks: 7,
            values: [2 << 8 | 0x6c, 11, 13, 17],
        };
        let report = SongReport::of(&load);
        assert_eq!((report.number, report.rounds), (108, 2));
        assert_eq!(report.values, [11, 13, 17, 7, 3 << 14 | 5]);
        assert_eq!(
            report.to_string(),
            "block_mean_permille = 3\nblock_slowest_permille = 5\nblocks = 7\nvalues = 620 11 13 17"
        );
    }
}
