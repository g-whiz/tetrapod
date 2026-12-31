//! What the core writes while it holds the second processor.

use fm1_core::Bus as _;
use fm1_soc::Soc;

use crate::{
    bus::ACCESS_TOGGLE,
    cpu1::{CPU1_HOLD, CPU1_RUN, visible_control},
};

const FAULTS_CLEAR: u32 = 0x01ee_e248;
pub(crate) const FAULTS_ENABLE: u32 = 0x01ee_e340;
/// The faults that a cut-off bus access of the second processor can raise.
const BUS_FAULTS: u32 = 0x003f_0030;
/// The enabled faults that the hold finds: those of the bus, and two others that
/// it must leave alone.
pub(crate) const ENABLED_FAULTS: u32 = BUS_FAULTS | 0x0101;

/// The core waits this long after the hold before it reads it back.
const WAIT_US: u64 = 10;

/// The last step of the hold that the image has taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    None,
    /// The image has read that the processor is not held.
    Begun,
    Masked,
    HoldSet,
    RunCleared,
    FaultsCleared,
    /// The enabled faults are restored, but the access is still open.
    FaultsRestored,
    Done,
}

/// Follows the hold of the second processor and checks the order of its writes,
/// their values, and that they leave the debug registers as they were.
#[derive(Debug, Default)]
pub(crate) struct HoldWatch {
    step: Step,
    /// Whether an earlier hold has come to its end.
    has_ended: bool,
    was_open: bool,
    enabled: u32,
    /// When the last hold began.
    begun_at: u64,
    written_at: u64,
}

impl HoldWatch {
    /// Notes a read of the control register. The last one that shows a processor that is not
    /// held, before the first write, begins the hold, which has to restore what it finds then.
    /// An image can also only look whether the processor runs. After a hold without an effect,
    /// such a read can begin another one.
    pub(crate) fn note_read(&mut self, soc: &mut Soc, access_is_open: bool) {
        let is_idle = matches!(self.step, Step::None | Step::Begun | Step::Done);
        if is_idle && visible_control(soc) & CPU1_HOLD == 0 {
            self.has_ended |= self.step == Step::Done;
            self.step = Step::Begun;
            self.begun_at = soc.periph.cycles;
            self.was_open = access_is_open;
            self.enabled = soc.read32(FAULTS_ENABLE);
        }
    }

    /// Returns whether the last hold began at most `ms` milliseconds ago.
    pub(crate) fn has_begun_within(&self, soc: &Soc, ms: u64) -> bool {
        self.step != Step::None && soc.periph.cycles - self.begun_at <= soc.periph.hz / 1_000 * ms
    }

    /// Judges a write of the control register, before it arrives.
    pub(crate) fn write_control(&mut self, soc: &mut Soc, value: u32) -> Result<(), String> {
        let old = visible_control(soc);
        let expected = match self.step {
            Step::Masked | Step::RunCleared if old & CPU1_HOLD != 0 => {
                return Err("the image held the second processor, which was held".to_owned());
            }
            Step::Masked | Step::RunCleared => {
                self.step = Step::HoldSet;
                old | CPU1_HOLD
            }
            Step::HoldSet => {
                self.step = Step::RunCleared;
                old & !CPU1_RUN
            }
            Step::None | Step::Begun => {
                return Err(
                    "the image wrote to the control of the second processor before it masked the bus faults"
                        .to_owned(),
                );
            }
            Step::FaultsCleared | Step::FaultsRestored | Step::Done => {
                return Err(format!(
                    "the image wrote to the control of the second processor after {:?}",
                    self.step
                ));
            }
        };
        self.written_at = soc.periph.cycles;
        if value == expected {
            Ok(())
        } else {
            Err(format!(
                "the image wrote {value:#010x} to the control of the second processor, expected {expected:#010x}"
            ))
        }
    }

    /// Judges a write of the access key, before it arrives. Only [`ACCESS_TOGGLE`] opens or
    /// closes the access.
    pub(crate) fn toggle_access(&mut self, access_is_open: bool, key: u32) -> Result<(), String> {
        match self.step {
            Step::None | Step::Begun | Step::Done => Ok(()),
            step if key != ACCESS_TOGGLE => Err(format!(
                "the image wrote the wrong key {key:#x} for the access to the debug registers, after {step:?}"
            )),
            Step::FaultsRestored if access_is_open => {
                self.step = Step::Done;
                Ok(())
            }
            step => Err(format!(
                "the image changed the access to the debug registers during the hold, after {step:?}"
            )),
        }
    }

    /// Judges a write of another debug register, before it arrives.
    pub(crate) fn write_debug(
        &mut self,
        soc: &Soc,
        access_is_open: bool,
        address: u32,
        value: u32,
    ) -> Result<(), String> {
        let expected = match (self.step, address) {
            (Step::Begun, FAULTS_ENABLE) => {
                self.step = Step::Masked;
                self.enabled & !BUS_FAULTS
            }
            (Step::RunCleared, FAULTS_CLEAR) => {
                if soc.periph.cycles - self.written_at < soc.periph.hz / 1_000_000 * WAIT_US {
                    return Err("the image did not wait for the hold to take effect".to_owned());
                }
                self.step = Step::FaultsCleared;
                BUS_FAULTS
            }
            (Step::FaultsCleared, FAULTS_ENABLE) => {
                self.step = if self.was_open {
                    Step::Done
                } else {
                    Step::FaultsRestored
                };
                self.enabled
            }
            (Step::None, _) => return Ok(()),
            (_, FAULTS_CLEAR | FAULTS_ENABLE) => {
                return Err(format!(
                    "the image wrote to the fault register {address:#010x} after {:?}",
                    self.step
                ));
            }
            _ => return Ok(()),
        };
        if !access_is_open {
            return Err(format!(
                "the image wrote to the locked fault register {address:#010x}"
            ));
        }
        if value == expected {
            Ok(())
        } else {
            Err(format!(
                "the image wrote {value:#010x} to the fault register {address:#010x}, expected {expected:#010x}"
            ))
        }
    }

    /// Checks at the request for a reset that the hold has come to its end, if it
    /// has begun. A processor that waits in RAM is not held, and the image only reads that.
    pub(crate) fn expect_end(&self, is_waiting: bool) -> Result<(), String> {
        match self.step {
            Step::None | Step::Done => Ok(()),
            Step::Begun if self.has_ended || is_waiting => Ok(()),
            step => Err(format!(
                "the hold of the second processor ended after {step:?}"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use fm1_core::Bus as _;
    use fm1_soc::Soc;

    use super::{
        ACCESS_TOGGLE, BUS_FAULTS, ENABLED_FAULTS, FAULTS_CLEAR, FAULTS_ENABLE, HoldWatch, WAIT_US,
        visible_control,
    };
    use crate::cpu1::{CPU1_CONTROL, CPU1_HOLD, CPU1_RUN};

    /// What the image does next.
    #[derive(Clone, Copy)]
    enum Act {
        Toggle(u32),
        Enable(u32),
        Clear(u32),
        /// Writes the control register with these bits set and those cleared.
        Control(u32, u32),
        Wait(u64),
    }

    const HOLD: [Act; 8] = [
        Act::Toggle(ACCESS_TOGGLE),
        Act::Enable(ENABLED_FAULTS & !BUS_FAULTS),
        Act::Control(CPU1_HOLD, 0),
        Act::Control(0, CPU1_RUN),
        Act::Wait(WAIT_US),
        Act::Clear(BUS_FAULTS),
        Act::Enable(ENABLED_FAULTS),
        Act::Toggle(ACCESS_TOGGLE),
    ];

    /// Lets the watch judge the acts one after the other, and then a request for a reset.
    fn judge(acts: &[Act]) -> Result<(), String> {
        let mut soc = Soc::new(0, Vec::new());
        soc.periph.hz = 320_000_000;
        soc.write32(CPU1_CONTROL, CPU1_RUN);
        soc.write32(FAULTS_ENABLE, ENABLED_FAULTS);
        let mut watch = HoldWatch::default();
        let mut is_open = false;
        watch.note_read(&mut soc, is_open);
        for act in acts {
            match *act {
                Act::Toggle(key) => {
                    watch.toggle_access(is_open, key)?;
                    is_open ^= key == ACCESS_TOGGLE;
                }
                Act::Enable(value) => {
                    watch.write_debug(&soc, is_open, FAULTS_ENABLE, value)?;
                    soc.write32(FAULTS_ENABLE, value);
                }
                Act::Clear(value) => watch.write_debug(&soc, is_open, FAULTS_CLEAR, value)?,
                Act::Control(set, cleared) => {
                    let value = (visible_control(&mut soc) | set) & !cleared;
                    watch.write_control(&mut soc, value)?;
                    soc.write32(CPU1_CONTROL, value);
                }
                Act::Wait(us) => soc.periph.cycles += soc.periph.hz / 1_000_000 * us,
            }
        }
        watch.expect_end(false)
    }

    /// Checks the reason for the hold with one act replaced.
    fn expect(place: usize, act: Act, reason: &str) {
        let mut acts = HOLD;
        acts[place] = act;
        let error = judge(&acts).unwrap_err();
        assert!(
            error.contains(reason),
            "expected {reason:?}, found {error:?}"
        );
    }

    #[test]
    fn the_hold_of_the_core_is_accepted() {
        assert_eq!(judge(&HOLD), Ok(()));
    }

    #[test]
    fn a_held_processor_is_not_held_again() {
        let mut acts = HOLD.to_vec();
        acts.splice(4..4, HOLD[2..4].iter().copied());
        let error = judge(&acts).unwrap_err();
        assert!(
            error.contains("the second processor, which was held"),
            "{error}"
        );
    }

    #[test]
    fn each_write_of_the_hold_needs_its_value() {
        expect(
            1,
            Act::Enable(0),
            "0x00000000 to the fault register 0x01eee340",
        );
        expect(
            2,
            Act::Control(0, CPU1_RUN),
            "to the control of the second processor, expected",
        );
        expect(
            3,
            Act::Control(CPU1_RUN, 0),
            "to the control of the second processor, expected",
        );
        expect(
            5,
            Act::Clear(0),
            "0x00000000 to the fault register 0x01eee248",
        );
        expect(
            6,
            Act::Enable(BUS_FAULTS),
            "0x003f0030 to the fault register 0x01eee340",
        );
    }

    #[test]
    fn the_writes_of_the_hold_keep_their_order() {
        expect(1, Act::Wait(0), "before it masked the bus faults");
        expect(
            2,
            Act::Clear(BUS_FAULTS),
            "the fault register 0x01eee248 after Masked",
        );
        expect(
            6,
            Act::Control(CPU1_HOLD, 0),
            "the second processor after FaultsCleared",
        );
    }

    #[test]
    fn the_faults_are_cleared_only_once_the_hold_has_taken_effect() {
        expect(
            4,
            Act::Wait(WAIT_US - 1),
            "did not wait for the hold to take effect",
        );
    }

    #[test]
    fn a_locked_register_is_not_written() {
        expect(0, Act::Wait(0), "the locked fault register 0x01eee340");
    }

    #[test]
    fn the_right_key_closes_the_access_at_the_end_of_the_hold() {
        expect(7, Act::Toggle(ACCESS_TOGGLE ^ 1), "the wrong key 0xe6");
        expect(7, Act::Wait(0), "ended after FaultsRestored");
    }

    #[test]
    fn the_access_stays_as_it_is_while_the_hold_goes_on() {
        for place in 2..7 {
            expect(place, Act::Toggle(ACCESS_TOGGLE), "during the hold, after");
        }
    }

    #[test]
    fn the_hold_comes_to_its_end() {
        for length in 2..HOLD.len() {
            let error = judge(&HOLD[..length]).unwrap_err();
            assert!(
                error.contains("the hold of the second processor ended"),
                "{error}"
            );
        }
    }
}
