//! The second processor, CPU1, which renders a part of each block.
//!
//! The ROM of the chip starts CPU1 only once after a reset and only early, so the image starts
//! it before the board. If it does not start, or fails later, it is held until the next reset
//! and CPU0 plays on alone.

#[cfg(target_os = "none")]
mod device;
#[cfg(not(target_os = "none"))]
#[path = "second_core/host.rs"]
mod device;
#[cfg(feature = "recovery-test")]
mod steps;

use fm1::time::cycles;
use vave_app::{Cores, Job};
use vave_recovery::{StepOutcome, TICKS_PER_MS};

use crate::{recovery::hold_second_core, retained, stop::halt_masked};

#[cfg(feature = "recovery-test")]
pub(crate) use {
    device::synchronize,
    steps::{SecondCore, answer, is_told, run_step_if_told},
};

/// The time in which a CPU1 that runs shows it.
const LOOK_TICKS: u32 = TICKS_PER_MS;
/// The longest time that CPU0 waits for its part of a block, which lasts 2.9 ms.
const BLOCK_TICKS: u32 = 20 * TICKS_PER_MS;

/// Waits by the crystal, and gives up after enough polls if its counter stands still.
fn wait(ticks: u32, mut is_done: impl FnMut() -> bool) -> bool {
    let start = cycles();
    // A poll takes more than one cycle, and a tick takes 13.
    for _ in 0..ticks.saturating_mul(14) {
        if is_done() {
            return true;
        }
        if cycles().wrapping_sub(start) >= ticks {
            break;
        }
    }
    false
}

#[cfg(any(target_os = "none", feature = "recovery-test"))]
fn has_fault() -> bool {
    let [marker, ..] = retained::FAULT.read();
    marker == vave_recovery::Mailbox::FAULT_MARKER
}

/// Returns the causes, the address, and the shared causes of the fault, and whether the
/// watchdog has reset the chip after it.
#[cfg(feature = "recovery-test")]
fn fault_values(is_after_reset: bool) -> [u32; 4] {
    let [_, causes, address, shared] = retained::FAULT.read();
    [causes, address, shared, is_after_reset.into()]
}

/// Holds a CPU1 that stopped by itself, and returns how that ended. The caller has masked
/// interrupts.
fn hold_stopped() -> StepOutcome {
    if hold_second_core() {
        StepOutcome::StoppedByItself
    } else {
        StepOutcome::HoldLost
    }
}

/// CPU1 with the program that waits for work.
#[derive(Debug)]
struct Worker {
    /// The number of the last piece of work.
    requests: u32,
}

impl Worker {
    /// Starts CPU1. If it does not answer, it is held, or the outcome says that the hold has
    /// failed.
    ///
    /// Interrupts are masked, the watchdog runs, and the clock has its final speed.
    fn start() -> Result<Self, StepOutcome> {
        if !device::may_run() {
            return Err(StepOutcome::NoWindow);
        }
        retained::FAULT.write([0; _]);
        device::prepare_stacks();
        device::release(device::worker_entry(), device::is_ready)?;
        let mut worker = Self { requests: 0 };
        // An empty piece of work shows that CPU1 still runs after the start has restored
        // everything.
        worker.submit(device::Work::Nothing);
        if wait(LOOK_TICKS, || worker.is_done()) {
            Ok(worker)
        } else {
            Err(hold_stopped())
        }
    }

    fn submit(&mut self, work: device::Work) {
        self.requests = self.requests.wrapping_add(1);
        device::submit(self.requests, work);
    }

    fn is_done(&self) -> bool {
        device::finished() == self.requests
    }

    /// Runs `here` on CPU0 and `there` on CPU1. Returns only when CPU1 no longer uses what
    /// the job borrows: it has finished, or it is held for good after an error.
    ///
    /// Calls `note_loss` and stops the image if a hold fails while CPU1 may still write to the
    /// memory that it was lent.
    fn join(
        &mut self,
        ticks: u32,
        here: impl FnOnce(),
        there: &mut Job<'_, '_>,
        note_loss: impl FnOnce(),
    ) -> Result<(), StepOutcome> {
        self.requests = self.requests.wrapping_add(1);
        if !device::run_beside(self.requests, ticks, there, here, note_loss) {
            return Err(StepOutcome::Late);
        }
        if device::stack_is_whole() {
            return Ok(());
        }
        // CPU1 has finished the job, so it borrows nothing even if the hold fails.
        if device::hold_beside_interrupts() {
            Err(StepOutcome::StackDamaged)
        } else {
            Err(StepOutcome::HoldLost)
        }
    }
}

/// CPU1 while the instrument plays, or its absence.
#[derive(Debug)]
pub(crate) struct Player(Option<Worker>);

impl Player {
    /// Stands for a CPU1 that is held or does something else until the next reset.
    #[cfg(feature = "recovery-test")]
    pub(crate) const ABSENT: Self = Self(None);

    /// Starts CPU1. Stops the image if CPU1 fails and cannot be held.
    ///
    /// Interrupts are masked, the watchdog runs, and the clock has its final speed.
    pub(crate) fn start() -> Self {
        match Worker::start() {
            Ok(worker) => Self(Some(worker)),
            Err(StepOutcome::HoldLost) => halt_masked(),
            Err(_) => Self(None),
        }
    }
}

impl Cores for Player {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_, '_>) -> bool {
        let Some(worker) = &mut self.0 else {
            here();
            return false;
        };
        match worker.join(BLOCK_TICKS, here, there, || {}) {
            Ok(()) => true,
            Err(StepOutcome::HoldLost) => halt_masked(),
            Err(_) => {
                self.0 = None;
                false
            }
        }
    }
}
