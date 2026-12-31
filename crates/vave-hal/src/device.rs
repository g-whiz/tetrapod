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
    registers::{RamWord, Register, Registers, Since},
    routine::{
        self, ERASE_SECTOR, Facts, Job, Look, PROGRAM_PAGE, RESET_CORES, SPI_ENABLE, SPI_FINISHED,
    },
    step::{COMMAND, ON_ITS_WAY},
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

/// Returns the small number that stands for a step in a comparison, whose instruction cannot
/// hold the word. The numbers are further apart than a byte.
const fn mark(step: u32) -> i32 {
    ((step >> 24 & 0xf).cast_signed() - 8) * 260 + 130
}

/// Returns what turns a step into its [`mark`].
const fn to_mark(step: u32) -> u32 {
    mark(step).cast_unsigned().wrapping_sub(step)
}

/// Returns what turns a number that was compared into the address of the data register.
const fn to_data(compared: i32) -> u32 {
    DATA_ADDRESS.wrapping_sub(compared.cast_unsigned())
}

/// Returns what turns a number into the step `next` for a byte that is on its way. A jump may
/// take it for the control register of SPI0, where it must not show the end of the byte.
const fn to_next(number: i32, next: u32) -> u32 {
    let distance = next
        .wrapping_add(ON_ITS_WAY)
        .wrapping_sub(number.cast_unsigned());
    assert!(
        distance & SPI_FINISHED == 0,
        "the step behind a byte looks like its end"
    );
    distance
}

/// Takes the step to r12, and goes to the label 5 if SPI0 is off or shows the end of a byte.
macro_rules! take_step {
    ($label:literal) => {
        concat!(
            "r12 = [{step}+0]\n",
            "r11 = {control}\n",
            "r11 = [r11+0]\n",
            "if ((r11 & {finished}) != 0) goto 5f\n",
            $label
        )
    };
}

/// Sends a byte with the instructions `$send` if the step in r12 fits, and stores the next step.
/// It adds what `$compared` adds before the comparison, and what `$next` adds to the next step.
/// In the end, r12 is 0 if the byte was sent.
macro_rules! send_by_step {
    ($compared:literal, $send:literal, $next:literal) => {
        concat!(
            "r11 = {to_mark}\n",
            "r12 += r11\n",
            $compared,
            "if (r12 != {here}) goto 3f\n",
            "r11 = 0\n",
            "[{step}+0] = r11\n",
            "r11 = {to_data}\n",
            "r12 += r11\n",
            $send,
            "r12 -= r11\n",
            "r11 = {to_next}\n",
            "r12 += r11\n",
            $next,
            "[{step}+0] = r12\n",
            "r12 = 0\n",
            "r11 = 0\n",
            "3:"
        )
    };
}

impl Registers for Direct {
    #[inline(always)]
    fn read(&mut self, register: Register) -> u32 {
        if register == Register::TIMER4_COUNT {
            let count;
            // SAFETY: The assembly reads the register as below. It loads the address for each look,
            // so that a wait into which the processor jumps ends, too.
            unsafe {
                asm!(
                    "r1 = {timer}",
                    "{count} = [r1+0]",
                    timer = const Register::TIMER4_COUNT.address(),
                    count = out(reg) count,
                    out("r1") _,
                    options(nostack),
                );
            };
            return count;
        }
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
    fn time_and_limit<const TICKS: u32>(&mut self) -> (u32, u32) {
        let now = self.read(Register::TIMER4_COUNT);
        let limit;
        // SAFETY: The assembly only loads a number.
        unsafe {
            asm!(
                "{limit} = {ticks}",
                limit = out(reg) limit,
                ticks = const TICKS,
                options(nomem, nostack, preserves_flags),
            );
        };
        (now, limit)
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
        // SAFETY: Closed gates only delay the interrupts.
        unsafe {
            asm!(
                "{setting} = icfg",
                "r1 = {setting} & {closed}",
                "icfg = r1",
                "csync",
                setting = out(reg) setting,
                closed = const !GATES,
                out("r1") _,
                options(nostack),
            );
        };
        setting
    }

    #[inline(always)]
    fn restore_gates(&mut self, setting: u32) {
        // SAFETY: The setting comes from `close_gates` on the same processor.
        unsafe { asm!("icfg = {}", "csync", in(reg) setting, options(nostack)) };
    }

    #[inline(always)]
    fn restore_gates_with_window(&mut self, setting: u32) {
        // SAFETY: The assembly reads the control of the window and copies its first bit to all
        // others. The setting comes from `close_gates` on the same processor, and without the
        // window its gates are closed.
        unsafe {
            asm!(
                "r12 = {control}",
                "r1 = [r12+0]",
                "r1 = r1 << 31",
                "r1 = r1 >>> 31",
                "r12 = r12 >> 9",
                "if (r12 == {block}) goto 1f",
                "r1 = 0",
                "1:",
                "r1 = r1 & {setting}",
                "icfg = r1",
                "csync",
                control = const Register::FLASH_CONTROL.address(),
                block = const Register::FLASH_CONTROL.address() >> 9,
                setting = in(reg) setting,
                out("r12") _,
                out("r1") _,
                options(nostack),
            );
        };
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
    fn is_step<const HERE: u32>(&mut self, step: &u32) -> bool {
        let is_here: u32;
        // SAFETY: The assembly only reads the word.
        unsafe {
            asm!(
                "r12 = [{step}+0]",
                "r11 = {to_mark}",
                "r12 += r11",
                "r11 = 0",
                "if (r12 != {here}) goto 3f",
                "r11 = 1",
                "3:",
                "r12 = 0",
                step = in(reg) step,
                out("r12") _,
                out("r11") is_here,
                to_mark = const to_mark(HERE),
                here = const mark(HERE),
                options(nostack),
            );
        };
        is_here != 0
    }

    #[inline(always)]
    fn move_step(&mut self, step: &mut u32, distance: u32) {
        // SAFETY: The assembly changes only the word.
        unsafe {
            asm!(
                "r11 = [{step}+0]",
                "r11 += r13",
                "[{step}+0] = r11",
                "r11 = 0",
                "r13 = 0",
                step = in(reg) step,
                out("r11") _,
                inout("r13") distance => _,
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn send<const HERE: u32, const NEXT: u32, const VALUE: u8>(&mut self, step: &mut u32) -> bool {
        let refused: u32;
        if matches!(VALUE, ERASE_SECTOR | PROGRAM_PAGE) {
            // SAFETY: Besides the word, the assembly writes only the data register of SPI0, as
            // `write` does, and the word before it, the speed of SPI0, if the processor comes
            // here by itself with the address of a byte that was just sent.
            unsafe {
                asm!(
                    take_step!("if ((r11 & {enable}) == 0) goto 5f"),
                    send_by_step!("r12 += r13\n", "[r12++=-4] = r13\n", ""),
                "goto 4f","5:","r12 = 1","4:",
                    step = in(reg) step,
                    control = const Register::SPI_CONTROL.address(),
                    finished = const SPI_FINISHED,
                    enable = const SPI_ENABLE,
                    out("r12") refused,
                    out("r11") _,
                    in("r13") u32::from(VALUE),
                    to_mark = const to_mark(HERE),
                    here = const mark(HERE) + VALUE as i32,
                    to_data = const to_data(mark(HERE) + VALUE as i32),
                    to_next = const to_next(mark(HERE) + VALUE as i32 - 4, NEXT),
                    options(nostack),
                );
            };
        } else {
            // SAFETY: As above. The instruction itself holds the byte, so that a changed register
            // cannot make another command of it. A jump back can send it twice, which only an
            // erase and a program must not do. A jump to another transfer finds it in r13.
            unsafe {
                asm!(
                    take_step!("if ((r11 & {enable}) == 0) goto 5f"),
                    send_by_step!("", "[r12+0] = {value}\n", ""),
                "goto 4f","5:","r12 = 1","4:",
                    step = in(reg) step,
                    control = const Register::SPI_CONTROL.address(),
                    finished = const SPI_FINISHED,
                    enable = const SPI_ENABLE,
                    out("r12") refused,
                    out("r11") _,
                    in("r13") u32::from(VALUE),
                    value = const VALUE,
                    to_mark = const to_mark(HERE),
                    here = const mark(HERE),
                    to_data = const to_data(mark(HERE)),
                    to_next = const to_next(mark(HERE), NEXT),
                    options(nostack),
                );
            };
        }
        refused == 0
    }

    #[inline(always)]
    fn send_any<const HERE: u32>(&mut self, step: &mut u32, byte: u32) -> bool {
        let refused: u32;
        // SAFETY: As in `send`.
        unsafe {
            asm!(
                take_step!("if ((r11 & {enable}) == 0) goto 5f"),
                send_by_step!("", "[r12++=-4] = r13\n", ""),
            "goto 4f","5:","r12 = 1","4:",
                step = in(reg) step,
                control = const Register::SPI_CONTROL.address(),
                finished = const SPI_FINISHED,
                enable = const SPI_ENABLE,
                out("r12") refused,
                out("r11") _,
                in("r13") byte,
                to_mark = const to_mark(HERE),
                here = const mark(HERE),
                to_data = const to_data(mark(HERE)),
                to_next = const to_next(mark(HERE) - 4, HERE),
                options(nostack),
            );
        };
        refused == 0
    }

    #[inline(always)]
    fn take_step(&mut self, step: &u32) -> u32 {
        let taken: u32;
        // SAFETY: The assembly only reads the word and the control register of SPI0.
        unsafe {
            asm!(
                take_step!("if ((r11 & {enable}) != 0) goto 4f"),
                "5:",
                "r12 = 0",
                "4:",
                step = in(reg) step,
                control = const Register::SPI_CONTROL.address(),
                finished = const SPI_FINISHED,
                enable = const SPI_ENABLE,
                out("r12") taken,
                out("r11") _,
                options(nostack),
            );
        };
        taken
    }

    #[inline(always)]
    fn send_held_counted<const HERE: u32, const NEXT: u32>(
        &mut self,
        step: &mut u32,
        taken: u32,
        before: u32,
        byte: u32,
    ) -> bool {
        let refused: u32;
        // SAFETY: As in `send`, with the note of `send_held`.
        unsafe {
            asm!(
                "r12 -= r11",
                send_by_step!(
                    "",
                    "[r12++=-4] = r13\n1:\n.pushsection .vave_address_marks, \"\", @progbits\n.long 1b, 1\n.popsection\n",
                    "r12 += r13\n"
                ),
                step = in(reg) step,
                inout("r12") taken => refused,
                inout("r11") before => _,
                in("r13") byte,
                to_mark = const to_mark(HERE),
                here = const mark(HERE),
                to_data = const to_data(mark(HERE)),
                to_next = const to_next(mark(HERE) - 4, NEXT),
                options(nostack),
            );
        };
        refused == 0
    }

    #[inline(always)]
    fn finish_step(&mut self, step: &mut u32) {
        // SAFETY: The assembly changes only the word.
        unsafe {
            asm!(
                "r11 = [{step}+0]",
                "r12 = {control}",
                "r12 = [r12+0]",
                "r12 = uextra(r12, p:15, l:1)",
                "r12 = r12 << 15",
                "r11 += r12",
                "r12 = {arrives}",
                "r11 += r12",
                "[{step}+0] = r11",
                "r11 = 0",
                step = in(reg) step,
                control = const Register::SPI_CONTROL.address(),
                out("r12") _,
                out("r11") _,
                arrives = const 0_u32.wrapping_sub(ON_ITS_WAY + SPI_FINISHED),
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn forget_byte<const HERE: u32>(&mut self, step: &mut u32) {
        // SAFETY: The assembly changes only the word.
        unsafe {
            asm!(
                "r11 = [{step}+0]",
                "r12 = {here}",
                "r11 -= r12",
                "r11 = r11 >> 8",
                "r11 += r12",
                "[{step}+0] = r11",
                "r11 = 0",
                step = in(reg) step,
                out("r12") _,
                out("r11") _,
                here = const HERE,
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn end_command<const HERE: u32, const NEXT: u32>(&mut self, step: &mut u32) {
        // SAFETY: The assembly changes only the word.
        unsafe {
            asm!(
                "r11 = [{step}+0]",
                "r12 = {output}",
                "r12 = [r12+0]",
                "r12 = uextra(r12, p:0, l:1)",
                "r11 += r12",
                "r12 = {to_mark}",
                "r11 += r12",
                "if (r11 != {here}) goto 3f",
                "r12 = {to_end}",
                "r11 += r12",
                "[{step}+0] = r11",
                "3:",
                "r11 = 0",
                step = in(reg) step,
                output = const Register::PORT_D_OUTPUT.address(),
                out("r12") _,
                out("r11") _,
                to_mark = const to_mark(HERE).wrapping_sub(1),
                here = const mark(HERE),
                to_end = const NEXT.wrapping_sub(mark(HERE).cast_unsigned()),
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn begin_steps(&mut self, step: &mut u32) {
        // SAFETY: The assembly reads the control of the window and changes only the word.
        unsafe {
            asm!(
                "r12 = {control}",
                "r12 = [r12+0]",
                "r12 = uextra(r12, p:0, l:1)",
                "r11 = {before}",
                "r11 += r12",
                "[{step}+0] = r11",
                "r11 = 0",
                step = in(reg) step,
                out("r12") _,
                out("r11") _,
                control = const Register::FLASH_CONTROL.address(),
                before = const COMMAND - 1,
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn reset_after<const TICKS: u32>(&mut self, since: &Since) -> bool {
        const PAST: u32 = 1 << 26;
        // SAFETY: The assembly writes the reset of the cores, as `write` does, or nothing. After a
        // jump from a wait, r1 has the address of the timer, which gives no other address here.
        unsafe {
            asm!(
                "r12 = [{since}+0]",
                "r1 = {timer}",
                "r1 = [r1+0]",
                "r1 -= r12",
                "r11 = [{since}+4]",
                "r12 += r11",
                "r12 += 1",
                "r12 = r12 << 27",
                "r1 += r12",
                "r12 = {to_past}",
                "r1 += r12",
                "r12 = 0",
                "r1 = r1 >> 26",
                "r1 = r1 << 16",
                "if (r1 != {reset}) goto 3f",
                "[r1+0] |= {cores}",
                "csync",
                "3:",
                "r1 = 0",
                "r11 = 0",
                since = in(reg) since,
                out("r12") _,
                out("r11") _,
                out("r1") _,
                timer = const Register::TIMER4_COUNT.address(),
                to_past = const PAST - TICKS,
                reset = const Register::CORE_RESET.address(),
                cores = const RESET_CORES,
                options(nostack),
            );
        };
        false
    }

    #[inline(always)]
    fn read_at<const ADDRESS: u32>(&mut self) -> u32 {
        let word;
        // SAFETY: The assembly reads a register, as `read` does.
        unsafe {
            asm!(
                "r13 = {address}",
                "{word} = [r13+0]",
                "r13 = 0",
                address = const Register::at(ADDRESS).address(),
                word = out(reg) word,
                out("r13") _,
                options(nostack),
            );
        };
        word
    }

    #[inline(always)]
    fn write_at<const ADDRESS: u32>(&mut self, word: u32) {
        // SAFETY: The assembly writes a register, as `write` does.
        unsafe {
            asm!(
                "r11 = {address}",
                "[r11+0] = {word}",
                "r11 = 0",
                address = const Register::at(ADDRESS).address(),
                word = in(reg) word,
                out("r11") _,
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn hide_window(&mut self) {
        // SAFETY: The assembly writes the control of the window, as `write` does.
        unsafe {
            asm!(
                "r11 = {control}",
                "[r11+0] = 0",
                "r11 = 0",
                control = const Register::FLASH_CONTROL.address(),
                out("r11") _,
                options(nostack),
            );
        };
    }

    #[inline(always)]
    fn show_window<const HERE: u32>(&mut self, step: &u32, setting: u32) {
        // SAFETY: The assembly writes only the control of the window, as `write` does, or
        // nothing.
        unsafe {
            asm!(
                "r12 = [{step}+0]",
                "r11 = {to_mark}",
                "r12 += r11",
                "if (r12 != {here}) goto 3f",
                "r11 = {to_control}",
                "r12 += r11",
                "[r12+0] = r13",
                "3:",
                "r12 = 0",
                step = in(reg) step,
                out("r12") _,
                out("r11") _,
                in("r13") setting,
                to_mark = const to_mark(HERE),
                here = const mark(HERE),
                to_control = const Register::FLASH_CONTROL
                    .address()
                    .wrapping_sub(mark(HERE).cast_unsigned()),
                options(nostack),
            );
        };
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
        routine::with_closed_gates(&mut Direct, |_| entry(job))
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
