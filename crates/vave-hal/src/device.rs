//! The registers and the memory of the device.

#![expect(
    unsafe_code,
    reason = "registers, the flash window, and code that is copied to RAM need it"
)]

use core::{
    arch::asm,
    ptr::{read_volatile, with_exposed_provenance, with_exposed_provenance_mut},
    sync::atomic::AtomicU32,
};

use vave_project::{FlashPlace, PLACE_BYTES};

use crate::{
    HEADER_WORDS, Hardware, Refusal,
    registers::{RamWord, Register, Registers},
    routine::{self, Facts, Job, Look},
    store_range::{place_address, window_address},
};

/// Both gates of the interrupts in the register `icfg`. The first one alone lets interrupts of
/// the highest priority through.
const GATES: u32 = 0x300;
const DATA_ADDRESS: u32 = Register::SPI_DATA.address();
const HEADER: usize = 0x0200_0004;

/// The flash controller, the flash chip, and what the driver has to know about the rest of the
/// device.
#[derive(Debug)]
pub struct Device(());

impl Device {
    /// Takes the device.
    ///
    /// # Safety
    ///
    /// - The function is called once, by the first processor.
    /// - The entry of exceptions that the driver is told of lies in RAM, uses no stack and
    ///   nothing in flash, and does not return.
    /// - While the driver works, no DMA reads from the flash window. The memory-copy unit is
    ///   started only by the first processor.
    /// - Nothing else uses SPI0, the pins of the flash chip, or the flash controller.
    #[must_use]
    pub const unsafe fn take() -> Self {
        Self(())
    }
}

/// The access to the registers. It is private, because safe code could stop the device with
/// it.
struct Direct;

impl Registers for Direct {
    #[inline(always)]
    fn read(&mut self, register: Register) -> u32 {
        let address = with_exposed_provenance::<u32>(register.address() as usize);
        // SAFETY: Each register is an aligned, readable word outside all memory that Rust
        // manages.
        unsafe { read_volatile(address) }
    }

    #[inline(always)]
    fn write(&mut self, register: Register, value: u32) {
        let address = with_exposed_provenance_mut::<u32>(register.address() as usize);
        // SAFETY: As for `read`. The one owner of the device has promised that the routines may
        // use the flash controller, SPI0, and the pins of the chip, and what they write there
        // reaches no memory that Rust manages.
        unsafe { address.write_volatile(value) };
    }

    #[inline(always)]
    fn descrambling(&mut self) -> u8 {
        let address = with_exposed_provenance::<u8>(Register::DESCRAMBLING.address() as usize);
        // SAFETY: The register is a readable byte outside all memory that Rust manages.
        unsafe { read_volatile(address) }
    }

    #[inline(always)]
    fn set_descrambling(&mut self, value: u8) {
        let address = with_exposed_provenance_mut::<u8>(Register::DESCRAMBLING.address() as usize);
        // SAFETY: As for `descrambling`. The routine leaves the descrambling on for everything
        // but the store, which holds no code.
        unsafe { address.write_volatile(value) };
    }

    #[inline(always)]
    fn read_ram(&mut self, word: RamWord) -> u32 {
        let address = with_exposed_provenance::<u32>(word.address() as usize);
        // SAFETY: The word is aligned and lies in RAM, which is always readable. Its value is
        // only compared, and a volatile read of bytes that something else writes gives some
        // value.
        unsafe { read_volatile(address) }
    }

    #[inline(always)]
    fn read_window(&mut self, flash: u32) -> u8 {
        let address = with_exposed_provenance::<u8>(window_address(flash) as usize);
        // SAFETY: The byte lies in the flash window, which is always readable while the
        // controller is on, and the routine calls this only then.
        unsafe { read_volatile(address) }
    }

    #[inline(always)]
    fn sync(&mut self) {
        // SAFETY: The instruction only orders memory accesses.
        unsafe { asm!("csync", options(nostack)) };
    }

    #[inline(always)]
    fn close_gates(&mut self) -> u32 {
        let setting: u32;
        // SAFETY: The instruction only copies a register.
        unsafe { asm!("{} = icfg", out(reg) setting, options(nostack)) };
        // SAFETY: Closed gates only delay the interrupts.
        unsafe { asm!("icfg = {}", "csync", in(reg) setting & !GATES, options(nostack)) };
        setting
    }

    #[inline(always)]
    fn restore_gates(&mut self, setting: u32) {
        // SAFETY: The setting comes from `close_gates` on the same processor.
        unsafe { asm!("icfg = {}", "csync", in(reg) setting, options(nostack)) };
    }

    #[inline(always)]
    fn processor(&mut self) -> u32 {
        let number: u32;
        // SAFETY: The instruction only copies a register.
        unsafe { asm!("{} = cnum", out(reg) number, options(nostack)) };
        number
    }

    #[inline(always)]
    fn discard(&mut self, line: u32) {
        // SAFETY: The instruction makes the cache forget a line of the window, which nothing
        // writes through the cache.
        unsafe { asm!("csync", "flushinv [{}]", in(reg) line, options(nostack)) };
    }

    #[inline(always)]
    fn hold(&mut self, address: u32, inverse: u32) -> (u32, u32) {
        let (mut held, mut held_inverse) = (address, inverse);
        // SAFETY: The assembly holds no instruction. It only notes its address in a section that
        // is not loaded.
        unsafe {
            asm!(
                "/* {held} {held_inverse} */",
                "1:",
                ".pushsection .vave_address_marks, \"\", @progbits",
                ".long 1b, 0",
                ".popsection",
                held = inout(reg) held,
                held_inverse = inout(reg) held_inverse,
                options(nostack),
            );
        };
        (held, held_inverse)
    }

    #[inline(always)]
    fn hold_all(&mut self, [address, inverse, byte, step]: [u32; 4]) -> [u32; 4] {
        let [mut held, mut held_inverse, mut held_byte, mut held_step] =
            [address, inverse, byte, step];
        // SAFETY: As in `hold`.
        unsafe {
            asm!(
                "/* {held} {held_inverse} {held_byte} {held_step} */",
                "1:",
                ".pushsection .vave_address_marks, \"\", @progbits",
                ".long 1b, 0",
                ".popsection",
                held = inout(reg) held,
                held_inverse = inout(reg) held_inverse,
                held_byte = inout(reg) held_byte,
                held_step = inout(reg) held_step,
                options(nostack),
            );
        };
        [held, held_inverse, held_byte, held_step]
    }

    #[inline(always)]
    fn send_held(&mut self, byte: u32) {
        self.write(Register::SPI_DATA, byte);
        // SAFETY: As in `hold`.
        unsafe {
            asm!(
                "1:",
                ".pushsection .vave_address_marks, \"\", @progbits",
                ".long 1b, 1",
                ".popsection",
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn load(&mut self, word: &u32) -> u32 {
        // SAFETY: The reference is valid. The volatile read keeps the compiler from using a
        // copy in a register.
        unsafe { read_volatile(word) }
    }

    #[inline(always)]
    fn store(&mut self, word: &mut u32, value: u32) {
        // SAFETY: The reference is valid and the only one.
        unsafe { (&raw mut *word).write_volatile(value) };
    }

    #[inline(always)]
    fn send<const HERE: i32, const NEXT: i32, const VALUE: u8>(&mut self, step: u32) -> u32 {
        let mut step = step;
        // SAFETY: The assembly writes only the data register of SPI0, as `write` does, and the
        // word before it, the speed of SPI0, if the processor comes here by itself with the
        // step of a byte that was just sent.
        unsafe {
            asm!(
                "r11 = {way}",
                "r12 += r13",
                "if (r12 != {here}) goto 3f",
                "r12 += r11",
                "[r12++=-4] = r13",
                "r12 -= r11",
                "r12 = r12 + {on}",
                "goto 4f",
                "3:",
                "r12 = 0",
                "4:",
                inout("r12") step,
                out("r11") _,
                way = const DATA_ADDRESS.wrapping_sub((HERE + VALUE as i32).cast_unsigned()),
                in("r13") u32::from(VALUE),
                here = const HERE + VALUE as i32,
                on = const NEXT - HERE - VALUE as i32 + 4,
                options(nostack),
            );
        };
        step
    }

    #[inline(always)]
    fn send_any<const HERE: i32>(&mut self, step: u32, byte: u32) -> u32 {
        let mut step = step;
        // SAFETY: As in `send`.
        unsafe {
            asm!(
                "r11 = {way}",
                "if (r12 != {here}) goto 3f",
                "r12 += r11",
                "[r12++=-4] = r13",
                "r12 -= r11",
                "r12 = r12 + 4",
                "goto 4f",
                "3:",
                "r12 = 0",
                "4:",
                inout("r12") step,
                out("r11") _,
                way = const DATA_ADDRESS.wrapping_sub(HERE.cast_unsigned()),
                in("r13") byte,
                here = const HERE,
                options(nostack),
            );
        };
        step
    }

    #[inline(always)]
    fn sector(&mut self, address: u32) -> u32 {
        let sector;
        // SAFETY: The assembly only calculates.
        unsafe {
            asm!(
                "{sector} = {address} >> 12",
                sector = lateout(reg) sector,
                address = in(reg) address,
                options(nomem, nostack, preserves_flags, pure),
            );
        };
        sector
    }

    #[inline(always)]
    fn send_held_counted<const HERE: i32, const NEXT: i32>(
        &mut self,
        step: u32,
        before: u32,
        byte: u32,
    ) -> u32 {
        let mut step = step;
        // SAFETY: As in `send`, with the note of `send_held`.
        unsafe {
            asm!(
                "r12 -= r11",
                "r11 = {way}",
                "if (r12 != {here}) goto 3f",
                "r12 += r11",
                "[r12++=-4] = r13",
                "1:",
                ".pushsection .vave_address_marks, \"\", @progbits",
                ".long 1b, 1",
                ".popsection",
                "r12 -= r11",
                "r12 += r13",
                "r12 = r12 + {on}",
                "goto 4f",
                "3:",
                "r12 = 0",
                "4:",
                inout("r12") step,
                inout("r11") before => _,
                way = const DATA_ADDRESS.wrapping_sub(HERE.cast_unsigned()),
                in("r13") byte,
                here = const HERE,
                on = const NEXT - HERE + 4,
                options(nostack),
            );
        };
        step
    }

    #[inline(always)]
    fn await_reset(&mut self) {
        loop {
            core::hint::spin_loop();
        }
    }
}

unsafe extern "C" {
    static mut __vave_look_start: u32;
    static __vave_look_end: u32;
    static __vave_look_load: u32;
}

#[cfg(feature = "flash-sector")]
unsafe extern "C" {
    static mut __vave_write_start: u32;
    static __vave_write_end: u32;
    static __vave_write_load: u32;
}

/// The reading routine. The linker gives it an address in RAM.
#[unsafe(link_section = ".vave_look")]
#[unsafe(export_name = "vave_store_look")]
#[inline(never)]
extern "C" fn look_from_ram(look: &mut Look) -> u32 {
    routine::look(&mut Direct, look)
}

/// The writing routine, the only code of the project that erases and programs flash. The
/// linker gives it an address in RAM.
#[cfg(feature = "flash-sector")]
#[unsafe(link_section = ".vave_write")]
#[unsafe(export_name = "vave_store_write")]
#[inline(never)]
extern "C" fn write_from_ram(job: &mut Job<'_>) -> u32 {
    routine::write(&mut Direct, job)
}

/// The place of a routine in RAM and its original in flash.
#[derive(Clone, Copy)]
struct Overlay {
    start: *mut u32,
    original: *const u32,
    words: usize,
}

impl Overlay {
    fn look() -> Self {
        let (start, end) = (&raw mut __vave_look_start, &raw const __vave_look_end);
        Self {
            start,
            original: &raw const __vave_look_load,
            words: (end.addr() - start.addr()) / size_of::<u32>(),
        }
    }

    #[cfg(feature = "flash-sector")]
    fn write() -> Self {
        let (start, end) = (&raw mut __vave_write_start, &raw const __vave_write_end);
        Self {
            start,
            original: &raw const __vave_write_load,
            words: (end.addr() - start.addr()) / size_of::<u32>(),
        }
    }

    fn word(self, index: usize) -> u32 {
        // SAFETY: `index` is below the number of words, so the word lies in the section of the
        // original, which the linker has placed in flash.
        unsafe { read_volatile(self.original.wrapping_add(index)) }
    }

    fn fill(self, value: impl Fn(usize) -> u32) {
        for index in 0..self.words {
            // SAFETY: `index` is below the number of words, so the word lies in the part of RAM
            // that the linker has kept free for this routine. The routine does not run, because
            // its caller waits for its end.
            unsafe { self.start.wrapping_add(index).write_volatile(value(index)) };
        }
        Direct.sync();
    }

    fn load(self) {
        self.fill(|index| self.word(index));
    }

    fn is_intact(self) -> bool {
        (0..self.words).all(|index| {
            // SAFETY: As in `fill`. `load`, `remove`, or the one before the first use has
            // written the word, or it holds whatever RAM holds, which a volatile read accepts.
            let copy = unsafe { read_volatile(self.start.wrapping_add(index)) };
            copy == self.word(index)
        })
    }

    fn remove(self) {
        self.fill(|_| 0);
    }
}

impl Hardware for Device {
    fn ticks(&mut self) -> u32 {
        Direct.read(Register::TIMER4_COUNT)
    }

    fn check_before_write(&mut self, facts: &Facts, last_feed: &AtomicU32) -> Result<(), Refusal> {
        routine::check_before_write(&mut Direct, facts, last_feed)
    }

    #[inline(never)]
    fn look(&mut self, look: &mut Look) -> u32 {
        let overlay = Overlay::look();
        overlay.load();
        let code = if overlay.is_intact() {
            let entry: extern "C" fn(&mut Look) -> u32 = look_from_ram;
            // SAFETY: The pointer is a local variable. The volatile read keeps the compiler from
            // calling the routine directly, which does not reach from flash to RAM.
            let entry = unsafe { read_volatile(&raw const entry) };
            entry(look)
        } else {
            Refusal::Routine as u32
        };
        overlay.remove();
        code
    }

    #[cfg(feature = "flash-sector")]
    fn load_writer(&mut self) {
        Overlay::write().load();
    }

    #[cfg(feature = "flash-sector")]
    fn has_writer(&mut self) -> bool {
        Overlay::write().is_intact()
    }

    #[cfg(feature = "flash-sector")]
    #[inline(never)]
    fn write(&mut self, job: &mut Job<'_>) -> u32 {
        if !self.has_writer() {
            return Refusal::Routine as u32;
        }
        let entry: extern "C" fn(&mut Job<'_>) -> u32 = write_from_ram;
        // SAFETY: As in `look`.
        let entry = unsafe { read_volatile(&raw const entry) };
        entry(job)
    }

    #[cfg(feature = "flash-sector")]
    fn remove_writer(&mut self) {
        Overlay::write().remove();
    }

    #[cfg(not(feature = "flash-sector"))]
    fn load_writer(&mut self) {}

    #[cfg(not(feature = "flash-sector"))]
    fn has_writer(&mut self) -> bool {
        false
    }

    #[cfg(not(feature = "flash-sector"))]
    fn write(&mut self, _: &mut Job<'_>) -> u32 {
        Refusal::Routine as u32
    }

    #[cfg(not(feature = "flash-sector"))]
    fn remove_writer(&mut self) {}

    fn application_header(&mut self) -> [u32; HEADER_WORDS] {
        let words = with_exposed_provenance::<[u32; HEADER_WORDS]>(HEADER);
        // SAFETY: The header is aligned and lies at the start of the flash window, which is
        // always readable while the driver does not work.
        unsafe { read_volatile(words) }
    }

    fn window(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let address = window_address(place_address(place)) as usize;
        // SAFETY: The place lies in the flash window, whose bytes are always initialized. Only
        // the writing routine changes them, through the driver, which owns the device and
        // borrows it as mutable for that. The reference cannot outlive that borrow.
        unsafe { &*with_exposed_provenance::<[u8; PLACE_BYTES]>(address) }
    }

    fn discard(&mut self, place: FlashPlace) {
        const LINE: usize = routine::LINE as usize;
        let start = window_address(place_address(place));
        for line in (start..).step_by(LINE).take(PLACE_BYTES / LINE) {
            Direct.discard(line);
        }
    }
}
