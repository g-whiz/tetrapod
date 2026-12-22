//! The key REC, in the matrix that two shift registers select.

use vave_recovery::{Contact, HoldState, RecHold};

use crate::{
    registers::{
        PORT_A_DIGITAL_INPUT, PORT_A_DIRECTION, PORT_A_INPUT, PORT_A_OUTPUT, PORT_A_PULL_DOWN,
        PORT_A_PULL_UP,
    },
    timer,
};

const LATCH: u32 = 1 << 1;
const MATRIX_ENABLE: u32 = 1 << 2;
const CLOCK: u32 = 1 << 3;
const DATA: u32 = 1 << 4;
const ROW: u32 = 1 << 6;
const OUTPUTS: u32 = LATCH | MATRIX_ENABLE | CLOCK | DATA;

const REC_COLUMN: u16 = 0xff7f;
const NO_COLUMN: u16 = 0xffff;
const SETTLE_US: u32 = 10;

/// Returns whether the key stays pressed for one second. A released key costs
/// only two readings.
pub(crate) fn is_held() -> bool {
    set_up_pins();
    shift(REC_COLUMN);
    timer::wait_us(SETTLE_US);
    let mut hold = RecHold::new(timer::now());
    let was_held = loop {
        match hold.read(contact(), timer::now()) {
            HoldState::Undecided => {}
            HoldState::Released => break false,
            HoldState::Held => break true,
        }
    };
    shift(NO_COLUMN);
    was_held
}

fn set_up_pins() {
    // The matrix reads no key unless its enable line is driven low.
    PORT_A_OUTPUT.clear(OUTPUTS);
    PORT_A_DIRECTION.clear(OUTPUTS);
    PORT_A_DIGITAL_INPUT.set(ROW);
    PORT_A_DIRECTION.set(ROW);
    PORT_A_PULL_DOWN.clear(ROW);
    PORT_A_PULL_UP.set(ROW);
}

fn contact() -> Contact {
    // A closed key pulls the row low.
    if PORT_A_INPUT.read() & ROW == 0 {
        Contact::Closed
    } else {
        Contact::Open
    }
}

/// Each edge is a read and a write of the port, because edges from writes alone
/// were too short for the shift register and selected a neighbouring column.
fn shift(word: u16) {
    for bit in (0..16).rev() {
        if word & (1 << bit) == 0 {
            PORT_A_OUTPUT.clear(DATA);
        } else {
            PORT_A_OUTPUT.set(DATA);
        }
        PORT_A_OUTPUT.set(CLOCK);
        PORT_A_OUTPUT.clear(CLOCK);
    }
    PORT_A_OUTPUT.set(LATCH);
    PORT_A_OUTPUT.clear(LATCH);
}
