//! What the core writes while it holds the second processor.

use fm1_core::Bus as _;
use fm1_soc::Soc;

use crate::cpu1::{CPU1_HOLD, CPU1_RUN, visible_control};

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
            _ => {
                return Err(
                    "the image wrote to the control of the second processor before it masked the bus faults"
                        .to_owned(),
                );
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

    /// Judges a write of the access key, before it arrives.
    pub(crate) fn toggle_access(&mut self, access_is_open: bool) -> Result<(), String> {
        match self.step {
            Step::None | Step::Begun | Step::Done => Ok(()),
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
