use crate::{
    machine::power_on,
    prototype::Script,
    unit::{STATUS, read_status},
};

/// The message for the test command `play-demo`.
const PLAY_DEMO: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x17, 0xf7];
/// The reports of the instrument, which come in turn.
const REPORTS: usize = 54;
const START_MILLIS: u64 = 2_000;
/// The time for several rounds of the measurement.
const MEASURED_MILLIS: u64 = 3_000;

/// Lets a test build time the songs of the real engine, and returns the four values of each
/// report in the ticks of the emulated crystal.
///
/// The emulator lets every instruction take one cycle of 240 MHz, so a tick stands for 10
/// instructions and not for a time on the chip.
///
/// # Errors
///
/// Returns a description of the first thing that is wrong: the image faults or plays a
/// sample, an answer is missing, or the reports do not come in their order.
pub fn measure_songs(image: &[u8]) -> Result<Vec<[u32; 4]>, String> {
    let mut script = Script::new(power_on(image), b"");
    script.board.bus().soc.usb_plug();
    let wait = |millis, script: &mut Script| match script.wait(millis) {
        Ok(0) => Ok(()),
        Ok(level) => Err(format!("the image played a sample of {level}")),
        Err(error) => Err(error.to_string()),
    };
    wait(START_MILLIS, &mut script)?;
    for _ in 0..2 {
        script.board.bus().soc.usb.midi_send(&PLAY_DEMO);
        wait(100, &mut script)?;
    }
    wait(MEASURED_MILLIS, &mut script)?;
    let mut reports = Vec::new();
    for number in 0..REPORTS {
        let usb = &mut script.board.bus().soc.usb;
        usb.midi_take();
        usb.midi_send(&STATUS);
        wait(50, &mut script)?;
        let messages = script.board.bus().soc.usb.midi_take();
        let [message] = messages.as_slice() else {
            return Err(format!("expected one status, found {messages:02x?}"));
        };
        read_status(message)?;
        let values = values(message);
        let [first, ..] = values;
        if usize::try_from(first & 0xff) != Ok(number) || first >> 8 == 0 {
            return Err(format!("expected the report {number}, found {values:?}"));
        }
        reports.push(values);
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
