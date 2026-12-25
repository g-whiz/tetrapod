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
    was_open: bool,
    enabled: u32,
    written_at: u64,
}

impl HoldWatch {
    /// Notes a read of the control register. The first one that shows a processor
    /// that is not held begins the hold, which has to restore what it finds then.
    pub(crate) fn note_read(&mut self, soc: &mut Soc, access_is_open: bool) {
        if self.step == Step::None && visible_control(soc) & CPU1_HOLD == 0 {
            self.step = Step::Begun;
            self.was_open = access_is_open;
            self.enabled = soc.read32(FAULTS_ENABLE);
        }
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
    /// has begun.
    pub(crate) fn expect_end(&self) -> Result<(), String> {
        match self.step {
            Step::None | Step::Done => Ok(()),
            step => Err(format!(
                "the hold of the second processor ended after {step:?}"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCESS_TOGGLE, HoldWatch, Step};

    const fn after(step: Step) -> HoldWatch {
        HoldWatch {
            step,
            was_open: false,
            enabled: 0,
            written_at: 0,
        }
    }

    #[test]
    fn the_right_key_closes_the_access_at_the_end_of_the_hold() {
        let mut watch = after(Step::FaultsRestored);
        assert_eq!(watch.toggle_access(true, ACCESS_TOGGLE), Ok(()));
        assert_eq!(watch.expect_end(), Ok(()));
    }

    #[test]
    fn another_key_leaves_the_access_open_and_is_an_error() {
        let mut watch = after(Step::FaultsRestored);
        let error = watch.toggle_access(true, ACCESS_TOGGLE ^ 1).unwrap_err();
        assert!(error.contains("the wrong key 0xe6"), "{error}");
        assert!(watch.expect_end().is_err());
    }

    #[test]
    fn the_access_stays_as_it_is_while_the_hold_goes_on() {
        for step in [
            Step::Masked,
            Step::HoldSet,
            Step::RunCleared,
            Step::FaultsCleared,
        ] {
            assert!(after(step).toggle_access(true, ACCESS_TOGGLE).is_err());
            assert!(after(step).expect_end().is_err());
        }
    }
}
