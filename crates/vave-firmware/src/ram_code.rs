//! The copy of the busiest functions of the sound engine into RAM, which `ram-code.txt`
//! lists. The recovery core and the watchdog run before it, and the service interrupt
//! during it, so a copy that fails or never ends leads to a reset.

use vave_recovery::CodeWindows;

/// The proof that every function of the list is in RAM. Nothing that calls the engine
/// starts without it.
#[derive(Debug)]
pub(crate) struct Loaded(());

/// Copies the functions and compares the copy with the flash. Stops the main loop if they
/// differ. The interrupt then still answers the host, until the recovery core misses the
/// main loop and lets the watchdog reset the image.
///
/// It first stores the windows of addresses from which the processor may run code in a
/// record in RAM.
///
/// # Errors
///
/// Returns the windows if none of them holds the functions. It then copies nothing, and the
/// image has to run without the engine, because the first call would raise an exception.
///
/// `check-ram-code` finds the function by its name.
#[inline(never)]
#[cfg_attr(
    not(all(target_os = "none", feature = "recovery-test")),
    expect(
        clippy::unnecessary_wraps,
        reason = "only the test build for the device can be refused"
    )
)]
pub(crate) fn load() -> Result<Loaded, CodeWindows> {
    #[cfg(all(target_os = "none", feature = "recovery-test"))]
    {
        let found = windows();
        crate::retained::CODE_WINDOWS.write(found.to_words());
        if !found.allow_code() {
            return Err(found);
        }
        if !section::copy() {
            crate::stop::halt();
        }
    }
    Ok(Loaded(()))
}

#[cfg(target_os = "none")]
pub(crate) use section::{WINDOWS, windows};

/// Stands for windows that hold nothing.
#[cfg(all(not(target_os = "none"), feature = "recovery-test"))]
pub(crate) const fn windows() -> CodeWindows {
    CodeWindows {
        windows: [[0; 2]; 2],
        code: [0; 2],
    }
}

#[cfg(target_os = "none")]
mod section {
    #![expect(
        unsafe_code,
        reason = "the copy of the section, the registers of the windows, and the barrier have no safe interface"
    )]

    use core::ptr::with_exposed_provenance;
    #[cfg(feature = "recovery-test")]
    use core::{arch::asm, ptr::with_exposed_provenance_mut};

    use vave_recovery::CodeWindows;

    /// The first and the last address of each window.
    pub(crate) const WINDOWS: [[usize; 2]; 2] =
        [[0x01ee_e384, 0x01ee_e380], [0x01ee_e38c, 0x01ee_e388]];

    #[cfg(feature = "recovery-test")]
    unsafe extern "C" {
        /// The section in RAM, and its place in the flash.
        safe static __ram_code_start: [u32; 0];
        safe static __ram_code_end: [u32; 0];
        safe static __ram_code_load: [u32; 0];
    }

    /// Returns the windows of addresses from which the processor may run code, and where the
    /// functions in RAM lie.
    pub(crate) fn windows() -> CodeWindows {
        // SAFETY: Each address is an aligned register of the processor, and reading it
        // changes nothing.
        let read = |address| unsafe { with_exposed_provenance::<u32>(address).read_volatile() };
        CodeWindows {
            windows: WINDOWS.map(|window| window.map(read)),
            code: code(),
        }
    }

    #[cfg(feature = "recovery-test")]
    fn code() -> [u32; 2] {
        [
            (&raw const __ram_code_start).expose_provenance() as u32,
            (&raw const __ram_code_end).expose_provenance() as u32,
        ]
    }

    /// Stands for the section that only a test build has, by an empty range at the start of RAM.
    #[cfg(not(feature = "recovery-test"))]
    const fn code() -> [u32; 2] {
        [0x01c0_0000; 2]
    }

    /// Returns whether the section holds the same words as the flash.
    ///
    /// A reset leaves the contents of RAM, so without the comparison an old copy could hide
    /// that this one has failed.
    #[cfg(feature = "recovery-test")]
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
