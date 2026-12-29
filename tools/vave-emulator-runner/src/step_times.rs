use alloc::rc::Rc;
use core::{cell::RefCell, time::Duration};
use std::{
    ffi::OsString,
    io::{self, ErrorKind, Read, Write},
    path::PathBuf,
};

use vave_unit::{Computer, DownloadDevice, MidiDevice};

use crate::{
    cpu1::Rules,
    recovery::{Images, QUICK_TO_CLEAR},
    second_core::RULES,
    unit::Unit,
};

/// The time in which the build runs all rounds of the instruction cases.
const INSTRUCTION_TIME: Duration = Duration::from_secs(6);
/// The status requests that fetch every report of the instruction cases.
const INSTRUCTION_REPORTS: usize = 7;

/// Lets `vave-unit` carry out step 8 of the test of the second processor with a test build in
/// the emulator, and returns what it prints.
///
/// The emulator lets every instruction take one cycle and knows no caches, so the times are no
/// times of the chip.
///
/// # Errors
///
/// Returns why the step did not pass, or what the emulator refused.
pub fn step_8(image: &[u8]) -> Result<Vec<u8>, String> {
    let host = Host::new(image)?;
    host.run(&["step", "8"])
}

/// Does the same for the times of the single instructions: sends their test command, waits,
/// and asks for the status until every report has come.
///
/// # Errors
///
/// Returns a description as [`step_8`] does.
pub fn time_instructions(image: &[u8]) -> Result<Vec<u8>, String> {
    let host = Host::new(image)?;
    host.run(&["test", "time-instructions"])?;
    host.sleep(INSTRUCTION_TIME);
    let mut output = Vec::new();
    for _ in 0..INSTRUCTION_REPORTS {
        output.append(&mut host.run(&["status"])?);
    }
    Ok(output)
}

/// A computer whose only USB device is a unit in the emulator. Its clock is that of the unit.
struct Host(Rc<RefCell<State>>);

struct State {
    unit: Unit,
    sent: Vec<u8>,
    received: Vec<u8>,
    /// What the emulator refused, which no command of the program can report.
    failure: Option<String>,
    /// How long the program has slept since then. Without this time, its limits would never end.
    slept: Duration,
}

impl Host {
    /// Starts the image. Time then passes evenly also while the first processor waits for the
    /// second one, which the emulator would otherwise shorten.
    fn new(image: &[u8]) -> Result<Self, String> {
        let images = Images {
            release: image,
            test: image,
        };
        let mut unit = images.connected(QUICK_TO_CLEAR)?;
        unit.bus().cpu1_rules = Rules {
            work_shares_ram: true,
            ..RULES
        };
        unit.reach_main_loop()?;
        unit.bus().soc.periph.skip_idle = false;
        Ok(Self(Rc::new(RefCell::new(State {
            unit,
            sent: Vec::new(),
            received: Vec::new(),
            failure: None,
            slept: Duration::ZERO,
        }))))
    }

    fn run(&self, arguments: &[&str]) -> Result<Vec<u8>, String> {
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let mut output = Vec::new();
        let result = vave_unit::run(&arguments, self, &mut output);
        if let Some(failure) = self.0.borrow_mut().failure.take() {
            return Err(failure);
        }
        match result {
            Ok(_) => Ok(output),
            Err(error) => Err(format!(
                "vave-unit says that {error}, after {}",
                String::from_utf8_lossy(&output)
            )),
        }
    }
}

impl Computer for Host {
    type Port = Port;

    fn midi_devices(&self) -> io::Result<Vec<MidiDevice>> {
        let state = &mut *self.0.borrow_mut();
        let name = state.unit.bus().soc.usb.product().map(str::to_owned);
        let device = |name| MidiDevice::new(name, PathBuf::new());
        Ok(name.map(device).into_iter().collect())
    }

    fn download_devices(&self) -> io::Result<Vec<DownloadDevice>> {
        Ok(Vec::new())
    }

    fn open(&self, _: &MidiDevice) -> io::Result<Port> {
        Ok(Port(Rc::clone(&self.0)))
    }

    fn unix_time(&self) -> io::Result<u64> {
        Ok(self.elapsed().as_secs())
    }

    fn elapsed(&self) -> Duration {
        let state = self.0.borrow();
        Duration::from_millis(state.unit.ms()) + state.slept
    }

    fn sleep(&self, time: Duration) {
        let state = &mut *self.0.borrow_mut();
        let millis = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        if state.failure.is_some() {
            state.slept += time;
            return;
        }
        if let Err(failure) = state.unit.run_through_resets(millis) {
            state.failure = Some(failure);
        }
        state.received.extend(state.unit.take_messages().concat());
    }

    fn store_status(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
}

/// The open MIDI device of a [`Host`].
struct Port(Rc<RefCell<State>>);

impl Port {
    fn check(state: &mut State) -> io::Result<()> {
        if state.failure.is_none() && state.unit.bus().soc.usb.product().is_some() {
            Ok(())
        } else {
            Err(ErrorKind::NotConnected.into())
        }
    }
}

impl Read for Port {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let state = &mut *self.0.borrow_mut();
        Self::check(state)?;
        if state.received.is_empty() {
            return Err(ErrorKind::WouldBlock.into());
        }
        let count = state.received.len().min(buffer.len());
        for (place, byte) in buffer.iter_mut().zip(state.received.drain(..count)) {
            *place = byte;
        }
        Ok(count)
    }
}

impl Write for Port {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let state = &mut *self.0.borrow_mut();
        Self::check(state)?;
        state.sent.extend_from_slice(bytes);
        if state.sent.ends_with(&[0xf7]) {
            let message = core::mem::take(&mut state.sent);
            state.unit.send(&message);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
