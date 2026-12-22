//! The serial bridge to the power domain, which holds the watchdog, the reset
//! cause, and the reset bit.

use crate::{
    cpu,
    registers::{P33_CONTROL, P33_DATA},
};

const SELECT: u32 = 1;
const BUSY: u32 = 1 << 1;
const START: u32 = 1 << 4;
const RTC: u32 = 1 << 8;
const POLLS: u32 = 1024;

const RESET_CAUSE: u8 = 0x12;
const WATCHDOG_MODE: u8 = 0x17;
const EXPIRY_KEEPS_RUNNING: u8 = 1 << 6;
const WATCHDOG: u8 = 0x80;
const PERIOD: u8 = 0x0f;
const PERIOD_8_S: u8 = 0x0d;
const ENABLE: u8 = 1 << 4;
const CLEAR: u8 = 1 << 6;
const POWER: u8 = 0xa0;
const CHIP_RESET: u8 = 1 << 4;

const ATTEMPTS: usize = 3;

/// The bridge was in use, did not answer, or did not do what it was told.
pub(crate) struct NoAnswer;

#[derive(Clone, Copy)]
enum Command {
    Write = 0x00,
    Or = 0x20,
    And = 0x40,
    Read = 0x80,
}

pub(crate) fn is_idle() -> bool {
    P33_CONTROL.read() & (SELECT | BUSY) == 0
}

fn wait_ready() -> Result<(), NoAnswer> {
    (0..POLLS)
        .any(|_| P33_CONTROL.read() & BUSY == 0)
        .then_some(())
        .ok_or(NoAnswer)
}

fn transfer(command: Command, address: u8, data: u8) -> Result<u8, NoAnswer> {
    let idle = P33_CONTROL.read() & !START;
    if idle & (SELECT | BUSY) != 0 {
        return Err(NoAnswer);
    }
    let selected = (idle & !RTC) | SELECT;
    P33_CONTROL.write(selected);
    let done = [command as u8, address, data]
        .into_iter()
        .try_for_each(|byte| {
            P33_DATA.write(u32::from(byte));
            P33_CONTROL.write(selected | START);
            // The read lets the posted write arrive before BUSY is tested.
            P33_CONTROL.read();
            wait_ready()
        });
    let answer = P33_DATA.read().to_le_bytes()[0];
    P33_CONTROL.write(idle);
    done.map(|()| answer)
}

/// Ends the transfer that other code may have left open, once the bridge is
/// ready or has had its time.
fn take_over() {
    drop(wait_ready());
    P33_CONTROL.clear(SELECT | START);
    cpu::synchronize();
}

/// Takes the bridge over and carries out `action`, up to three times.
fn retry(action: impl Fn() -> Result<u8, NoAnswer>) -> Result<u8, NoAnswer> {
    (0..ATTEMPTS)
        .find_map(|_| {
            take_over();
            action().ok()
        })
        .ok_or(NoAnswer)
}

/// Returns the cause bits of the last reset, or 0 when the bridge does not
/// answer.
pub(crate) fn reset_cause() -> u8 {
    retry(|| transfer(Command::Read, RESET_CAUSE, 0)).unwrap_or(0)
}

/// Starts the watchdog, which resets the chip 8 s after the last feed, and reads
/// back that it runs and that its expiry resets the chip.
pub(crate) fn start_watchdog() -> Result<(), NoAnswer> {
    retry(|| {
        transfer(Command::Write, WATCHDOG, 0)?;
        transfer(Command::And, WATCHDOG_MODE, !EXPIRY_KEEPS_RUNNING)?;
        transfer(Command::Write, WATCHDOG, PERIOD_8_S | CLEAR)?;
        transfer(Command::Or, WATCHDOG, ENABLE)?;
        let control = transfer(Command::Read, WATCHDOG, 0)?;
        let mode = transfer(Command::Read, WATCHDOG_MODE, 0)?;
        let runs = control & (ENABLE | PERIOD) == ENABLE | PERIOD_8_S;
        (runs && mode & EXPIRY_KEEPS_RUNNING == 0)
            .then_some(control)
            .ok_or(NoAnswer)
    })
    .map(drop)
}

/// Restarts the period of the watchdog. A feed that fails is made up for by the
/// next one.
pub(crate) fn feed_watchdog() {
    drop(transfer(Command::Or, WATCHDOG, CLEAR));
}

/// Stops the watchdog, also in the middle of a transfer of other code, and reads
/// back that it stopped. The caller goes on in either case, because a watchdog
/// that still runs only ends download mode early.
pub(crate) fn stop_watchdog() {
    drop(retry(|| {
        transfer(Command::Write, WATCHDOG, 0)?;
        let control = transfer(Command::Read, WATCHDOG, 0)?;
        (control & ENABLE == 0).then_some(control).ok_or(NoAnswer)
    }));
}

/// Asks for a reset of the whole chip.
pub(crate) fn reset_chip() {
    drop(retry(|| transfer(Command::Or, POWER, CHIP_RESET)));
}
