//! The counters of the cycles in which the processor waits for its memory.

#[cfg(not(target_os = "none"))]
use vave_app::Misses;

/// The waits for code, for reads, and for writes, and all cycles.
pub(crate) const COUNTERS: usize = 4;

#[cfg(target_os = "none")]
pub(crate) use device::{count, setting_at_start};

#[cfg(target_os = "none")]
mod device {
    #![expect(
        unsafe_code,
        reason = "no safe function reaches these registers or masks interrupts"
    )]

    use core::{
        arch::asm,
        ptr::{with_exposed_provenance, with_exposed_provenance_mut},
    };

    use vave_app::Misses;

    use super::COUNTERS;
    use crate::recovery;

    const COUNTS: [usize; COUNTERS] = [0x01ee_e200, 0x01ee_e208, 0x01ee_e210, 0x01ee_e218];
    const CONTROL: usize = 0x01ee_e344;
    const COUNT: u32 = 0b111;
    /// This bit would arm the exception for code outside of its windows again.
    const ARM: u32 = 1 << 18;

    fn read(address: usize) -> u32 {
        // SAFETY: Each caller passes one of the aligned registers above, and reading them
        // changes nothing.
        unsafe { with_exposed_provenance::<u32>(address).read_volatile() }
    }

    fn write_control(value: u32) {
        // SAFETY: The setting of the counters changes no memory. The instruction only orders
        // the write.
        unsafe {
            with_exposed_provenance_mut::<u32>(CONTROL).write_volatile(value);
            asm!("csync");
        }
    }

    /// Masks interrupts and opens the access to the registers, which the recovery core
    /// changes in an interrupt too. Returns whether the access was open.
    fn mask() -> bool {
        // SAFETY: The instructions only change the interrupt state, and `unmask` restores it.
        unsafe { asm!("cli", "csync") };
        recovery::set_debug_access(true)
    }

    /// Ends what [`mask`] began. The main loop, which alone calls both, runs with interrupts
    /// on.
    fn unmask(access: bool) {
        recovery::set_debug_access(access);
        // SAFETY: As for `mask`.
        unsafe { asm!("sti", "csync") };
    }

    /// Returns the setting of the counters that the last reset has left. The caller has masked
    /// interrupts.
    pub(crate) fn setting_at_start() -> u32 {
        let access = recovery::set_debug_access(true);
        let setting = read(CONTROL);
        recovery::set_debug_access(access);
        setting
    }

    /// Runs `work` while the counters count, with interrupts masked for less than a
    /// millisecond at a time. Returns the setting of the counters before and meanwhile, and
    /// what each one counted.
    pub(crate) fn count(work: Misses) -> ([u32; 2], [u32; COUNTERS]) {
        let access = mask();
        let before = read(CONTROL);
        write_control((before | COUNT) & !ARM);
        let meanwhile = read(CONTROL);
        unmask(access);
        let mut counts = [0; COUNTERS];
        let mut held = None;
        work.run(|| {
            // The work fills the caches before the first call, which takes longer than
            // interrupts may wait.
            let access = held.take();
            let start = access.is_none().then(mask);
            for (count, address) in counts.iter_mut().zip(COUNTS) {
                // The first call subtracts the start, and the second one adds the end.
                *count = read(address).wrapping_sub(*count);
            }
            held = start;
            if let Some(access) = access {
                unmask(access);
            }
        });
        let access = mask();
        write_control(before & !(COUNT | ARM));
        unmask(access);
        ([before, meanwhile], counts)
    }
}

#[cfg(not(target_os = "none"))]
pub(crate) const fn setting_at_start() -> u32 {
    0
}

#[cfg(not(target_os = "none"))]
pub(crate) fn count(work: Misses) -> ([u32; 2], [u32; COUNTERS]) {
    work.run(|| {});
    ([0; 2], [0; COUNTERS])
}
