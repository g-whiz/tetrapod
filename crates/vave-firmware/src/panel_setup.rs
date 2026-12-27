//! The start of the display, with the settings of its supplies, gate, and colours that
//! the driver of the board support crate leaves out.

use fm1::{
    display::{Display, DisplayPort},
    time::{Timers, cycles},
};
use vave_panel::{START_UP, Step, Steps};

const TICKS_PER_MS: u32 = Timers::CRYSTAL_HZ / 1000;
/// The driver of the display gives up after the same time.
const TIMEOUT_TICKS: u32 = 50 * TICKS_PER_MS;

/// Sets the display up, or returns `None` when it does not answer.
///
/// The call takes about 740 ms, most of which are waits that the display needs.
pub(crate) fn start(port: DisplayPort) -> Option<Display> {
    let mut display = port.init().ok()?;
    send_all(&mut display, START_UP)?;
    Some(display)
}

/// Sends a start-up while the borrowed driver, which has no transfer under way and has
/// set up the pins and the clock, does nothing.
fn send_all(_: &mut Display, stream: &[u8]) -> Option<()> {
    for step in Steps::new(stream) {
        match step {
            Step::Wait(millis) => wait(u32::from(millis) * TICKS_PER_MS),
            Step::Send { command, data } => {
                send(Kind::Command, &[command])?;
                send(Kind::Data, data)?;
            }
        }
    }
    Some(())
}

fn send(kind: Kind, bytes: &[u8]) -> Option<()> {
    if bytes.is_empty() {
        return Some(());
    }
    registers::select(kind);
    let result = bytes.iter().try_for_each(|&byte| send_byte(byte));
    if result.is_none() {
        registers::switch_off();
    }
    registers::deselect();
    result
}

fn send_byte(byte: u8) -> Option<()> {
    registers::start_byte(byte);
    let start = cycles();
    while !registers::is_done() {
        if cycles().wrapping_sub(start) >= TIMEOUT_TICKS {
            return None;
        }
    }
    registers::acknowledge();
    Some(())
}

fn wait(ticks: u32) {
    let start = cycles();
    while cycles().wrapping_sub(start) < ticks {
        core::hint::spin_loop();
    }
}

/// What the display takes a byte for.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Command,
    Data,
}

mod registers {
    #![expect(
        unsafe_code,
        reason = "register access needs volatile reads and writes"
    )]

    use core::ptr::with_exposed_provenance_mut;

    use super::Kind;

    const CONTROL: Register = Register(0x1_1d00);
    const BYTE: Register = Register(0x1_1d08);
    const PORT_C_OUTPUT: Register = Register(0x5_0080);

    const ENABLE: u32 = 1;
    const ACKNOWLEDGE: u32 = 1 << 14;
    const DONE: u32 = 1 << 15;
    const CHIP_SELECT: u32 = 1 << 7;
    const DATA: u32 = 1 << 8;

    /// A register of SPI1 or of port C. The constants above are the only values.
    struct Register(usize);

    impl Register {
        fn read(&self) -> u32 {
            // SAFETY: The constants are aligned registers of the chip, and reading them
            // changes nothing.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).read_volatile() }
        }

        fn write(&self, value: u32) {
            // SAFETY: As for `read`. The functions below change only bits of SPI1 and the
            // two pins of the display, and start no transfer by DMA, so no memory is
            // written. Only the main loop writes to these registers, so no change of an
            // interrupt is lost.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).write_volatile(value) };
        }
    }

    pub(super) fn select(kind: Kind) {
        let port = PORT_C_OUTPUT.read();
        let port = match kind {
            Kind::Command => port & !DATA,
            Kind::Data => port | DATA,
        };
        PORT_C_OUTPUT.write(port);
        PORT_C_OUTPUT.write(port & !CHIP_SELECT);
    }

    pub(super) fn deselect() {
        PORT_C_OUTPUT.write(PORT_C_OUTPUT.read() | CHIP_SELECT);
    }

    pub(super) fn acknowledge() {
        CONTROL.write(CONTROL.read() & !DONE | ACKNOWLEDGE);
    }

    pub(super) fn start_byte(byte: u8) {
        acknowledge();
        BYTE.write(byte.into());
    }

    pub(super) fn is_done() -> bool {
        CONTROL.read() & DONE != 0
    }

    pub(super) fn switch_off() {
        CONTROL.write(CONTROL.read() & !(DONE | ENABLE));
    }
}
