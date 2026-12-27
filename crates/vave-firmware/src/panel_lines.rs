//! The lines of the matrix of the panel, and the converter that reads MASTER and the
//! battery.
//!
//! Only the service interrupt uses these registers once it runs. Nothing on CPU0 interrupts
//! it, so it changes them without a lock.

use vave_panel::Shift;

use registers::{
    CONVERTER, CONVERTER_RESULT, PORT_A_INPUT, PORT_A_OUTPUT, PORT_B_INPUT, PORT_H_OUTPUT,
};

const LATCH: u32 = 1 << 1;
const CLOCK: u32 = 1 << 3;
const DATA: u32 = 1 << 4;
/// The lights of rows 1 and 2.
const PORT_A_LIGHTS: u32 = 1 << 9 | 1 << 10;
/// The lights of rows 3 and 4.
const PORT_H_LIGHTS: u32 = 1 << 6 | 1 << 9;

/// Switches the lights of all rows off.
pub(crate) fn blank() {
    PORT_A_OUTPUT.change(PORT_A_LIGHTS, 0);
    PORT_H_OUTPUT.change(PORT_H_LIGHTS, 0);
}

/// Switches the lights of these rows on, which are in bits 1 to 4.
pub(crate) fn light(rows: u8) {
    let rows = u32::from(rows);
    PORT_A_OUTPUT.change(0, rows << 8 & PORT_A_LIGHTS);
    PORT_H_OUTPUT.change(0, (rows << 3 & 1 << 6) | (rows << 5 & 1 << 9));
}

/// Returns the closed contacts of the selected column, with row 0 in bit 0.
pub(crate) fn closed_rows() -> u8 {
    // A closed contact pulls its row low.
    let (a, b) = (!PORT_A_INPUT.read(), !PORT_B_INPUT.read());
    let [rows, ..] = (a & 1 | a >> 4 & 0b1_1110 | b >> 2 & 0b10_0000).to_le_bytes();
    rows
}

/// Selects a column.
///
/// Each edge is a read and a write of the port, because edges from writes alone were too
/// short for the shift registers and selected a neighbouring column.
pub(crate) fn select(shift: Shift) {
    for bit in (0..shift.bits).rev() {
        if shift.word >> bit & 1 == 0 {
            PORT_A_OUTPUT.change(DATA, 0);
        } else {
            PORT_A_OUTPUT.change(0, DATA);
        }
        PORT_A_OUTPUT.change(0, CLOCK);
        PORT_A_OUTPUT.change(CLOCK, 0);
    }
    PORT_A_OUTPUT.change(0, LATCH);
    PORT_A_OUTPUT.change(LATCH, 0);
}

/// What the converter reads.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Channel {
    Master,
    Battery,
}

/// Bit 3 is set in every source, and no source says what it does.
const CONVERTER_FIXED: u32 = 1 << 3;
const CONVERTER_ENABLE: u32 = 1 << 4;
/// Starts a conversion, and forgets the end of the last one.
const CONVERTER_START: u32 = 1 << 6;
const CONVERTER_DONE: u32 = 1 << 7;

/// Starts a conversion, in place of one that may be under way.
pub(crate) fn start_conversion(channel: Channel) {
    // The delay before the start, then the channel, and then the divider of the clock.
    let settings = match channel {
        Channel::Master => 15 << 12 | 4 << 8 | 6,
        Channel::Battery => 2 << 12 | 3 << 8 | 7,
    };
    CONVERTER.write(CONVERTER_START);
    CONVERTER.write(0);
    CONVERTER.write(settings | CONVERTER_FIXED | CONVERTER_START);
    CONVERTER.change(0, CONVERTER_ENABLE);
    CONVERTER.change(0, CONVERTER_START);
}

/// Returns the result of 10 bits, or nothing before the end of the conversion.
pub(crate) fn conversion() -> Option<u16> {
    if CONVERTER.read() & CONVERTER_DONE == 0 {
        return None;
    }
    u16::try_from(CONVERTER_RESULT.read() & 0x3ff).ok()
}

mod registers {
    #![expect(
        unsafe_code,
        reason = "register access needs volatile reads and writes"
    )]

    use core::ptr::with_exposed_provenance_mut;

    pub(super) const PORT_A_OUTPUT: Register = Register(0x5_0000);
    pub(super) const PORT_A_INPUT: Register = Register(0x5_0004);
    pub(super) const PORT_B_INPUT: Register = Register(0x5_0044);
    pub(super) const PORT_H_OUTPUT: Register = Register(0x5_01c0);
    pub(super) const CONVERTER: Register = Register(0x1_3100);
    pub(super) const CONVERTER_RESULT: Register = Register(0x1_3104);

    /// A register of a port or of the converter. The constants above are the only values.
    pub(super) struct Register(usize);

    impl Register {
        pub(super) fn read(&self) -> u32 {
            // SAFETY: The constants are aligned registers of the chip, and reading them
            // changes nothing.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).read_volatile() }
        }

        pub(super) fn write(&self, value: u32) {
            // SAFETY: As for `read`. The functions above change only pins that `Controls` of
            // the board support crate has set up as outputs for the panel, and the converter,
            // so no memory is written.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).write_volatile(value) };
        }

        pub(super) fn change(&self, clear: u32, set: u32) {
            self.write(self.read() & !clear | set);
        }
    }
}
