//! The counters of the cycles in which the processor waits for its memory.

use vave_app::Misses;

/// The waits for code, for reads, and for writes, and all cycles.
pub(crate) const COUNTERS: usize = 4;

/// Runs `work` while the counters count, with interrupts masked for less than a millisecond.
/// Returns the setting of the counters before and meanwhile, and what each one counted.
#[cfg(target_os = "none")]
pub(crate) fn count(work: Misses) -> ([u32; 2], [u32; COUNTERS]) {
    #![expect(
        unsafe_code,
        reason = "no safe function reaches these registers or masks interrupts"
    )]

    use core::{
        arch::asm,
        ptr::{with_exposed_provenance, with_exposed_provenance_mut},
    };

    const COUNTS: [usize; COUNTERS] = [0x01ee_e200, 0x01ee_e208, 0x01ee_e210, 0x01ee_e218];
    const ACCESS_KEY: usize = 0x01ee_e240;
    const ACCESS_TOGGLE: u32 = 0xe7;
    const CONTROL: usize = 0x01ee_e344;
    const COUNT: u32 = 0b111;
    /// This bit would arm the exception for code outside of its windows again.
    const ARM: u32 = 1 << 18;

    fn read(address: usize) -> u32 {
        // SAFETY: Each caller passes one of the aligned registers above, and reading them
        // changes nothing.
        unsafe { with_exposed_provenance::<u32>(address).read_volatile() }
    }

    fn write(address: usize, value: u32) {
        // SAFETY: Each caller passes the access key or the setting of the counters, and
        // neither changes memory. The instruction only orders the write.
        unsafe {
            with_exposed_provenance_mut::<u32>(address).write_volatile(value);
            asm!("csync");
        }
    }

    // SAFETY: The instructions only change the interrupt state. The main loop runs with
    // interrupts on, and the end of this function restores that. The recovery core uses the
    // same key in an interrupt, so none may come between.
    unsafe { asm!("cli", "csync") };
    let is_closed = read(ACCESS_KEY) & 1 == 0;
    if is_closed {
        write(ACCESS_KEY, ACCESS_TOGGLE);
    }
    let before = read(CONTROL);
    write(CONTROL, (before | COUNT) & !ARM);
    let meanwhile = read(CONTROL);
    let mut counts = [0; COUNTERS];
    work.run(|| {
        for (count, address) in counts.iter_mut().zip(COUNTS) {
            // The first call subtracts the start, and the second one adds the end.
            *count = read(address).wrapping_sub(*count);
        }
    });
    write(CONTROL, before & !ARM);
    if is_closed {
        write(ACCESS_KEY, ACCESS_TOGGLE);
    }
    // SAFETY: As above.
    unsafe { asm!("sti", "csync") };
    ([before, meanwhile], counts)
}

#[cfg(not(target_os = "none"))]
pub(crate) fn count(work: Misses) -> ([u32; 2], [u32; COUNTERS]) {
    work.run(|| {});
    ([0; 2], [0; COUNTERS])
}
