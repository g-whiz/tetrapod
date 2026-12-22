//! An emulated unit that runs over resets, and the state that it is in when it
//! asks for download mode.

use core::ops::RangeInclusive;

use fm1_core::Bus as _;
use fm1_soc::{Action, Soc, p33::P33};

use crate::{
    board::{Board, Stop},
    bridge::Bridge,
    bus::{BoardBus, DOWNLOAD_MODE, State, Words},
};

/// The processor clock of the scenarios. The recovery core takes its time from
/// the crystal, so a slow processor changes nothing but the time that the
/// emulation takes.
const MHZ: u64 = 24;
const INSTRUCTIONS_PER_STEP: u32 = 2_400;

const RECORD_MARKER: u32 = u32::from_le_bytes(*b"VBBR");
const RECORD_VERSION: u32 = 1;
const RETAINED_WORDS: core::ops::Range<u32> = 0x01c7_c000 / 4..0x01c7_fd00 / 4;

const TIMER4_CONTROL: u32 = 0x1_0800;
/// The core waits for 100 ms before it tries the second reset.
const SECOND_RESET: RangeInclusive<u64> = 99..=102;

pub(crate) const WATCHDOG_RESET: u8 = 1 << 2;
/// The cause that the emulator gives a reset through the power domain. The chip
/// resets its cores first, and what it shows then is unknown.
const SOFTWARE_RESET: u8 = 1 << 6;

const REC_KEY: u8 = 13;

/// How often a bridge that is busy at the start of the image reads busy.
const PRESELECTED_BUSY_READS: u32 = 500;

const KEEP_ALIVE: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x01, 0xf7];
const DOWNLOAD: [u8; 6] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

/// The words of a boot record, computed apart from the code of the firmware.
pub(crate) fn record_words(count: u32, reason: u32) -> Words {
    let mix = |state: u32, word: u32| {
        let product = (state ^ word).wrapping_mul(0x9e37_79b1);
        product ^ (product >> 15)
    };
    let mut check = 0x5aa5_c33c;
    for word in [RECORD_MARKER, RECORD_VERSION, count, reason] {
        check = mix(check, word);
    }
    [RECORD_MARKER, RECORD_VERSION, count, reason, check]
}

/// What an answer to a keep-alive message says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) cause: u8,
    pub(crate) system_cause: u8,
    pub(crate) count: u8,
    pub(crate) reason: u8,
    pub(crate) failures: u8,
}

/// What ended a run early.
#[derive(Clone, Debug)]
enum Event {
    /// The image asked for a reset of the cores, which has no effect here.
    CoreReset {
        state: State,
        interrupts_enabled: bool,
    },
    /// The chip was reset, for the cause with these bits.
    Reset { cause: u8 },
}

pub(crate) struct Unit(Board);

impl Unit {
    /// Switches a unit on. The bootloader has left the key matrix off, and the
    /// watchdog in the mode in which its expiry resets nothing.
    pub(crate) fn new(image: &[u8]) -> Self {
        let mut unit = Self(Board::power_on(image, MHZ));
        unit.bus().disable_matrix();
        unit.bus().set_expiry_keeps_running();
        unit
    }

    pub(crate) const fn bus(&mut self) -> &mut BoardBus {
        self.0.bus()
    }

    const fn soc(&mut self) -> &mut Soc {
        &mut self.bus().soc
    }

    /// Fills the RAM above the memory of the image with values that no record
    /// has.
    pub(crate) fn fill_retained_ram(&mut self, seed: u32) {
        let mut word = seed;
        for index in RETAINED_WORDS {
            word ^= word << 13;
            word ^= word >> 17;
            word ^= word << 5;
            self.soc().write32(4 * index, word);
        }
    }

    pub(crate) fn expect_record(&mut self, count: u32, reason: u32) -> Result<(), String> {
        let (found, expected) = (self.bus().record(), record_words(count, reason));
        if found == expected {
            Ok(())
        } else {
            Err(format!(
                "the boot record is {found:08x?}, expected count {count} and reason {reason}, {expected:08x?}"
            ))
        }
    }

    /// Presses REC when the unit has run for `ms`.
    pub(crate) fn press_rec_at(&mut self, ms: u64) {
        self.schedule_rec(ms, true);
    }

    /// Releases REC when the unit has run for `ms`.
    pub(crate) fn release_rec_at(&mut self, ms: u64) {
        self.schedule_rec(ms, false);
    }

    fn schedule_rec(&mut self, ms: u64, down: bool) {
        let action = Action::Key { id: REC_KEY, down };
        self.soc().periph.schedule(ms * MHZ * 1000, action);
    }

    pub(crate) fn stop_timer4(&mut self) {
        self.soc().write32(TIMER4_CONTROL, 0);
    }

    /// Leaves the causes of exceptions behind, as the bootloader may.
    pub(crate) fn leave_exception_causes(&mut self) {
        self.soc().emu_cause = u32::MAX;
    }

    pub(crate) fn expect_no_exception_causes(&mut self) -> Result<(), String> {
        match self.soc().emu_cause {
            0 => Ok(()),
            causes => Err(format!("the exception causes {causes:#x} are still set")),
        }
    }

    pub(crate) fn raise_exception(&mut self) {
        self.soc().illegal(0);
    }

    /// Leaves a transfer open on the bridge to the power domain, once the core
    /// does not use it.
    pub(crate) fn open_transfer(&mut self) -> Result<(), String> {
        while Bridge::is_selected(self.soc()) {
            if let Some(event) = self.step()? {
                return Err(format!("unexpected {event:?}"));
            }
        }
        let bus = self.bus();
        bus.bridge.open_transfer(&mut bus.soc, 0);
        Ok(())
    }

    /// Hands the bridge to the image as busy, with a transfer open.
    pub(crate) fn preselect_bridge(&mut self) {
        let bus = self.bus();
        bus.bridge
            .open_transfer(&mut bus.soc, PRESELECTED_BUSY_READS);
    }

    /// Ends the open transfer, and checks that the core has waited for this and
    /// feeds the watchdog at once.
    pub(crate) fn close_transfer(&mut self, open_ms: u64) -> Result<(), String> {
        let before = self.bus().bridge.feeds;
        self.expect_no_reset(open_ms)?;
        let during = self.bus().bridge.feeds;
        let bus = self.bus();
        bus.bridge.close_transfer(&mut bus.soc);
        self.expect_no_reset(2)?;
        let after = self.bus().bridge.feeds;
        if (during, after) == (before, before + 1) {
            Ok(())
        } else {
            Err(format!(
                "the watchdog was fed {} times during an open transfer and {} times right after it",
                during - before,
                after - during
            ))
        }
    }

    fn ms(&self) -> u64 {
        self.0.soc().periph.cycles / (MHZ * 1000)
    }

    fn step(&mut self) -> Result<Option<Event>, String> {
        Ok(match self.0.run(INSTRUCTIONS_PER_STEP)? {
            Stop::Budget => None,
            Stop::CoreReset {
                state,
                interrupts_enabled,
            } => Some(Event::CoreReset {
                state,
                interrupts_enabled,
            }),
            Stop::ResetDue => {
                self.0.reset();
                let cause = self.soc().p33.reg(P33::RST_SRC, false);
                Some(Event::Reset { cause })
            }
        })
    }

    /// Runs until the time `end` or until something happens, whichever comes
    /// first.
    fn run_until(&mut self, end: u64) -> Result<Option<Event>, String> {
        while self.ms() < end {
            if let Some(event) = self.step()? {
                return Ok(Some(event));
            }
        }
        Ok(None)
    }

    /// Runs for `ms` and fails if the unit resets.
    pub(crate) fn expect_no_reset(&mut self, ms: u64) -> Result<(), String> {
        let start = self.ms();
        match self.run_until(start + ms)? {
            None => Ok(()),
            Some(event) => Err(format!(
                "unexpected reset after {} ms, {event:?}",
                self.ms() - start
            )),
        }
    }

    fn expect_reset(&mut self, cause: u8, ms: RangeInclusive<u64>) -> Result<(), String> {
        let start = self.ms();
        let event = self.run_until(start + ms.end())?;
        let after = self.ms() - start;
        match event {
            Some(Event::Reset { cause: found }) if found == cause && ms.contains(&after) => Ok(()),
            Some(event) => Err(format!(
                "expected a reset with cause {cause:#04x} after {ms:?} ms, found {event:?} after {after} ms"
            )),
            None => Err(format!(
                "no reset with cause {cause:#04x} within {} ms",
                ms.end()
            )),
        }
    }

    pub(crate) fn expect_watchdog_reset(&mut self, ms: RangeInclusive<u64>) -> Result<(), String> {
        self.expect_reset(WATCHDOG_RESET, ms)
    }

    /// Runs until the image asks for the first of its two resets, and checks the
    /// state that the ROM would find. The boot record is checked against
    /// `reason`, unless it is `None`.
    pub(crate) fn expect_download_request(
        &mut self,
        ms: RangeInclusive<u64>,
        reason: Option<u32>,
    ) -> Result<(), String> {
        let start = self.ms();
        let event = self.run_until(start + ms.end())?;
        let after = self.ms() - start;
        let (state, interrupts_enabled) = match event {
            Some(Event::CoreReset {
                state,
                interrupts_enabled,
            }) => (state, interrupts_enabled),
            Some(event) => return Err(format!("expected download mode, found {event:?}")),
            None => return Err(format!("no download mode within {} ms", ms.end())),
        };
        if !ms.contains(&after) {
            return Err(format!(
                "download mode after {after} ms, expected it after {ms:?} ms"
            ));
        }
        if state.text != *DOWNLOAD_MODE {
            return Err(format!(
                "the ROM would read \"{}\" and not the request for download mode",
                state.text.escape_ascii()
            ));
        }
        if state.watchdog_stopped_early {
            return Err(
                "the watchdog was stopped before the request for download mode was in RAM"
                    .to_owned(),
            );
        }
        if !state.still_on.is_empty() {
            return Err(format!(
                "still on at the request for download mode: {}",
                state.still_on.join(", ")
            ));
        }
        if interrupts_enabled {
            return Err("interrupts are not masked at the request for download mode".to_owned());
        }
        if let Some(reason) = reason
            && state.record != record_words(0, reason)
        {
            return Err(format!(
                "the boot record is {:08x?} in download mode, expected count 0 and reason {reason}",
                state.record
            ));
        }
        Ok(())
    }

    /// Checks the first request like
    /// [`expect_download_request`](Self::expect_download_request), and then that
    /// the image resets the chip in the other way, because the first request had
    /// no effect.
    pub(crate) fn expect_download_mode(
        &mut self,
        ms: RangeInclusive<u64>,
        reason: Option<u32>,
    ) -> Result<(), String> {
        self.expect_download_request(ms, reason)?;
        self.expect_reset(SOFTWARE_RESET, SECOND_RESET)
    }

    /// Plugs the cable in, or waits for the host after a reset.
    pub(crate) fn connect(&mut self) -> Result<(), String> {
        if !self.soc().usb.cable {
            self.soc().usb_plug();
        }
        for _ in 0..1000 {
            if self.soc().usb.product().is_some() {
                return Ok(());
            }
            self.expect_no_reset(1)?;
        }
        Err(format!(
            "the host found no USB device within 1,000 ms, {:?}",
            self.soc().usb.events
        ))
    }

    pub(crate) fn send(&mut self, message: &[u8]) {
        self.soc().usb.midi_send(message);
    }

    pub(crate) fn send_command(&mut self, command: u8) {
        self.send(&[0xf0, 0x7d, 0x56, 0x42, command, 0xf7]);
    }

    pub(crate) fn send_download(&mut self) {
        self.send(&DOWNLOAD);
    }

    pub(crate) fn expect_silent_host_side(&mut self) -> Result<(), String> {
        let messages = self.soc().usb.midi_take();
        if messages.is_empty() {
            Ok(())
        } else {
            Err(format!("unexpected messages {messages:02x?}"))
        }
    }

    /// Sends a keep-alive message and returns the one answer.
    pub(crate) fn exchange(&mut self) -> Result<Answer, String> {
        self.expect_silent_host_side()?;
        self.send(&KEEP_ALIVE);
        self.expect_no_reset(20)?;
        let messages = self.soc().usb.midi_take();
        let [message] = messages.as_slice() else {
            return Err(format!("expected one answer, found {messages:02x?}"));
        };
        let [
            0xf0,
            0x7d,
            0x56,
            0x42,
            0x02,
            1,
            cause,
            system_cause,
            count,
            reason,
            failures,
            0xf7,
        ] = message[..]
        else {
            return Err(format!(
                "expected an answer of version 1, found {message:02x?}"
            ));
        };
        Ok(Answer {
            cause,
            system_cause,
            count,
            reason,
            failures,
        })
    }

    pub(crate) fn expect_answer(&mut self, expected: Answer) -> Result<(), String> {
        let answer = self.exchange()?;
        if answer == expected {
            Ok(())
        } else {
            Err(format!("the answer is {answer:?}, expected {expected:?}"))
        }
    }

    pub(crate) fn expect_unchanged_flash(&self) -> Result<(), String> {
        if self.0.flash_has_changed() {
            Err("the image wrote to flash".to_owned())
        } else {
            Ok(())
        }
    }
}
