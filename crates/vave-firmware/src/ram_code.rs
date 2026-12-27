//! The copy of the busiest functions of the sound engine into RAM, which `ram-code.txt`
//! lists. The recovery core and the watchdog run before it, and the service interrupt
//! during it, so a copy that fails or never ends leads to a reset.

/// The proof that every function of the list is in RAM. Nothing that calls the engine
/// starts without it.
#[derive(Debug)]
pub(crate) struct Loaded(());

/// Copies the functions and compares the copy with the flash. Stops the main loop if they
/// differ. The interrupt then still answers the host, until the recovery core misses the
/// main loop and lets the watchdog reset the image.
///
/// `check-ram-code` finds the function by its name.
#[inline(never)]
pub(crate) fn load() -> Loaded {
    #[cfg(all(target_os = "none", feature = "recovery-test"))]
    if !section::copy() {
        crate::stop::halt();
    }
    Loaded(())
}

#[cfg(all(target_os = "none", feature = "recovery-test"))]
mod section {
    #![expect(
        unsafe_code,
        reason = "the section lies outside of what Rust sees as memory"
    )]

    use core::{
        arch::asm,
        ptr::{with_exposed_provenance, with_exposed_provenance_mut},
    };

    unsafe extern "C" {
        /// The section in RAM, and its place in the flash.
        safe static __ram_code_start: [u32; 0];
        safe static __ram_code_end: [u32; 0];
        safe static __ram_code_load: [u32; 0];
    }

    /// Returns whether the section holds the same words as the flash.
    ///
    /// A reset leaves the contents of RAM, so without the comparison an old copy could hide
    /// that this one has failed.
    pub(super) fn copy() -> bool {
        let start = (&raw const __ram_code_start).expose_provenance();
        let end = (&raw const __ram_code_end).expose_provenance();
        let load = (&raw const __ram_code_load).expose_provenance();
        for address in (start..end).step_by(4) {
            let source = with_exposed_provenance::<u32>(load + (address - start));
            // SAFETY: The linker script aligns both places to words, gives them the same
            // size, and keeps them apart from everything else. No function in RAM has run
            // yet, because `load` runs before every caller of the engine.
            unsafe { with_exposed_provenance_mut::<u32>(address).write_volatile(source.read()) };
        }
        // SAFETY: The instruction only orders the writes before what follows.
        unsafe { asm!("csync") };
        (start..end).step_by(4).all(|address| {
            let source = with_exposed_provenance::<u32>(load + (address - start));
            let copied = with_exposed_provenance::<u32>(address);
            // SAFETY: As above.
            unsafe { copied.read_volatile() == source.read() }
        })
    }
}
