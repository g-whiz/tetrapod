use crate::{
    chip_model::{ChipModel, ChipTime},
    machine::power_on,
    prototype::Script,
    unit::{STATUS, read_status},
};

/// The message for the test command `play-demo`.
const PLAY_DEMO: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x17, 0xf7];
/// The reports of the instrument, which come in turn. Each one has a number and 5 values.
const REPORTS: usize = 109;
const START_MILLIS: u64 = 2_000;
/// The time for several rounds of the measurement.
const MEASURED_MILLIS: u64 = 1_500;

/// The same with the time of the chip, in which a round takes about 0.5 s.
const MEASURED_CHIP_MILLIS: u64 = 1_800;
const START_CHIP_MILLIS: u64 = 100;
/// The time for an answer, which waits until the image has played its block.
const ANSWER_MILLIS: u64 = 30;

/// One answer of a build that times the songs. The names are those of the status message, of
/// which such a build uses every number for its results.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct SongReport {
    /// The mean time, which holds the upper 14 bits of the last value.
    pub mean: u16,
    /// The slowest time, which holds the lower 14 bits of the last value.
    pub slowest: u16,
    /// The fourth value.
    pub blocks: u32,
    /// The number of the report below the finished rounds, and the first three values.
    pub values: [u32; 4],
}

/// Lets a test build time the songs of the real engine, and returns the reports, whose
/// times are in ticks of the emulated crystal.
///
/// The emulator lets every instruction take one cycle of 240 MHz, so a tick stands for 10
/// instructions and not for a time on the chip.
///
/// # Errors
///
/// Returns a description of the first thing that is wrong: the image faults or plays a
/// sample, an answer is missing, or the reports do not come in their order.
pub fn measure_songs(image: &[u8]) -> Result<Vec<SongReport>, String> {
    let mut script = start(image)?;
    play_demo(&mut script);
    wait(&mut script, MEASURED_MILLIS)?;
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

/// Returns a board on which the image has started and plays the demonstration.
fn start(image: &[u8]) -> Result<Script, String> {
    let mut script = Script::new(power_on(image), b"");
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
        let usb = &mut script.board.bus().soc.usb;
        usb.midi_take();
        usb.midi_send(&STATUS);
        wait(script, ANSWER_MILLIS)?;
        let messages = script.board.bus().soc.usb.midi_take();
        let [message] = messages.as_slice() else {
            return Err(format!("expected one status, found {messages:02x?}"));
        };
        let load = read_status(message)?.load;
        let values = values(message);
        let [first, ..] = values;
        if usize::try_from(first & 0xff) != Ok(number) || first >> 8 == 0 {
            return Err(format!("expected the report {number}, found {values:?}"));
        }
        reports.push(SongReport {
            mean: load.mean,
            slowest: load.slowest,
            blocks: load.blocks,
            values,
        });
    }
    Ok(reports)
}

/// Returns the last four numbers of a status, of 28 bits each, with the higher bits first.
fn values(message: &[u8]) -> [u32; 4] {
    let digits = message.split_last().map_or(message, |(_, rest)| rest);
    let numbers = digits.rchunks(4).map(|digits| {
        let join = |number, digit: &u8| number << 7 | u32::from(*digit);
        digits.iter().fold(0, join)
    });
    let mut values = [0; 4];
    for (place, number) in values.iter_mut().rev().zip(numbers) {
        *place = number;
    }
    values
}

#[cfg(test)]
mod tests {
    use super::values;

    #[test]
    fn the_values_are_the_last_numbers_of_a_message() {
        let mut message = vec![0xf0, 1, 2, 3];
        message.extend([0, 0, 2, 5, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0xf7]);
        assert_eq!(values(&message), [261, 1, 1 << 21, 128]);
    }
}
