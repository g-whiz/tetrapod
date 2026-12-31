/// A word of the chip that the driver may use.
///
/// The constants are the only values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Register(u32);

impl Register {
    /// The controller that shows the flash in the window.
    pub const FLASH_CONTROL: Self = Self(0x4_0200);
    /// The flash address at which the window begins.
    pub const FLASH_BASE: Self = Self(0x4_020c);
    /// The descrambling of the window, one byte.
    pub const DESCRAMBLING: Self = Self(0x4_0300);
    /// The last address of the window that is not descrambled.
    pub const PLAIN_LAST: Self = Self(0x4_0308);
    /// The first address of the window that is not descrambled.
    pub const PLAIN_FIRST: Self = Self(0x4_030c);
    /// The control of the memory-copy unit.
    pub const COPY_CONTROL: Self = Self(0x4_1300);
    /// The output of port D, whose first bit selects the flash chip.
    pub const PORT_D_OUTPUT: Self = Self(0x5_00c0);
    /// The direction of port D, with 0 for an output.
    pub const PORT_D_DIRECTION: Self = Self(0x5_00c8);
    /// The unit that uses each pin.
    pub const PIN_OWNER: Self = Self(0x5_101c);
    /// The reset of the cores.
    pub const CORE_RESET: Self = Self(0x1_0000);
    /// The count of the crystal.
    pub const TIMER4_COUNT: Self = Self(0x1_0804);
    /// The control of SPI0.
    pub const SPI_CONTROL: Self = Self(0x1_1c00);
    /// The speed of SPI0.
    pub const SPI_SPEED: Self = Self(0x1_1c04);
    /// The byte that SPI0 sends or has received.
    pub const SPI_DATA: Self = Self(0x1_1c08);
    /// The control of the audio output.
    pub const AUDIO_CONTROL: Self = Self(0x1_2e00);
    /// The address of the audio buffer.
    pub const AUDIO_BUFFER: Self = Self(0x1_2e1c);
    /// The number of words in a half of the audio buffer.
    pub const AUDIO_HALF: Self = Self(0x1_2e20);
    /// The entry of exceptions, a word in RAM.
    pub const EXCEPTION_ENTRY: Self = Self(0x01c7_fe04);
    /// The control of the second processor.
    pub const CPU1_CONTROL: Self = Self(0x01ee_e004);
    /// The state of the cache of the window.
    pub const CACHE: Self = Self(0x01ee_e008);

    const ALL: [Self; 20] = [
        Self::FLASH_CONTROL,
        Self::FLASH_BASE,
        Self::DESCRAMBLING,
        Self::PLAIN_LAST,
        Self::PLAIN_FIRST,
        Self::COPY_CONTROL,
        Self::PORT_D_OUTPUT,
        Self::PORT_D_DIRECTION,
        Self::PIN_OWNER,
        Self::CORE_RESET,
        Self::TIMER4_COUNT,
        Self::SPI_CONTROL,
        Self::SPI_SPEED,
        Self::SPI_DATA,
        Self::AUDIO_CONTROL,
        Self::AUDIO_BUFFER,
        Self::AUDIO_HALF,
        Self::EXCEPTION_ENTRY,
        Self::CPU1_CONTROL,
        Self::CACHE,
    ];

    /// Returns the register at an address, and fails while compiling if there is none.
    #[expect(
        clippy::panic,
        reason = "each caller is a constant, so the panic is an error of the compiler"
    )]
    pub(crate) const fn at(address: u32) -> Self {
        let mut rest: &[Self] = &Self::ALL;
        while let [register, others @ ..] = rest {
            if register.0 == address {
                return *register;
            }
            rest = others;
        }
        panic!("no register has this address")
    }

    /// Returns the address.
    #[inline(always)]
    #[must_use]
    pub const fn address(self) -> u32 {
        self.0
    }
}

/// The address of an aligned word in the RAM that both processors use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RamWord(u32);

impl RamWord {
    /// Returns the word at an address, or `None` when the address is not aligned or lies
    /// outside the RAM.
    #[inline(always)]
    #[must_use]
    pub const fn new(address: u32) -> Option<Self> {
        if is_in_ram(address) && address.is_multiple_of(4) {
            Some(Self(address))
        } else {
            None
        }
    }

    /// Returns the address.
    #[inline(always)]
    #[must_use]
    pub const fn address(self) -> u32 {
        self.0
    }
}

/// Returns whether an address lies in the RAM that keeps working while the window is off.
#[inline(always)]
#[must_use]
pub(crate) const fn is_in_ram(address: u32) -> bool {
    address >= 0x01c0_0000 && address < 0x01c8_0000
}

/// A time of TIMER4 with its inverse. Zeros and other words of RAM are none.
#[derive(Debug)]
#[repr(C)]
#[expect(
    clippy::exhaustive_structs,
    reason = "a simulated device reads both words"
)]
pub struct Since {
    /// The count.
    pub count: u32,
    /// Its inverse.
    pub inverse: u32,
}

/// What the routines of the driver do to the chip.
///
/// The driver runs with the registers of the device, and its tests run with simulated ones.
pub trait Registers {
    /// Reads a register.
    fn read(&mut self, register: Register) -> u32;
    /// Writes a register.
    fn write(&mut self, register: Register, value: u32);
    /// Returns the count of TIMER4 and `TICKS`. The device loads the number for each call, so that
    /// a wait ends even if a jump left another one in a register.
    fn time_and_limit<const TICKS: u32>(&mut self) -> (u32, u32) {
        (self.read(Register::TIMER4_COUNT), TICKS)
    }
    /// Reads [`Register::DESCRAMBLING`].
    fn descrambling(&mut self) -> u8;
    /// Writes [`Register::DESCRAMBLING`].
    fn set_descrambling(&mut self, value: u8);
    /// Reads a word of RAM that a peripheral may read at the same time.
    fn read_ram(&mut self, word: RamWord) -> u32;
    /// Waits until the writes before this call have arrived.
    fn sync(&mut self);
    /// Reads a byte that the window shows, by its address in flash. The caller passes only
    /// addresses of the application.
    fn read_window(&mut self, flash: u32) -> u8;
    /// Closes both gates of the interrupts of this processor, and returns the setting before.
    fn close_gates(&mut self) -> u32;
    /// Brings back a setting that [`close_gates`](Self::close_gates) returned.
    fn restore_gates(&mut self, setting: u32);
    /// Does the same if [`Register::FLASH_CONTROL`] shows the window. Otherwise the gates stay
    /// closed, because the handlers need the window. On the device, the setting is calculated
    /// from that register.
    fn restore_gates_with_window(&mut self, setting: u32);
    /// Returns the number of this processor.
    fn processor(&mut self) -> u32;
    /// Discards the 32 bytes at an address of the window from the cache.
    fn discard(&mut self, line: u32);
    /// Returns an address divided by 4,096. The device does it in one instruction that the
    /// compiler does not merge with the checks around it, which would need more registers.
    fn sector(&mut self, address: u32) -> u32;
    /// Takes both copies of an address into registers of the processor. The code between this
    /// call and [`send_held`](Self::send_held) checks them and reads no memory, which a check
    /// of the linked code confirms.
    fn hold(&mut self, address: u32, inverse: u32) -> (u32, u32);
    /// Does the same as [`hold`](Self::hold) with both copies of an address, a byte of it, and
    /// what [`take_step`](Self::take_step) returned.
    fn hold_all(&mut self, words: [u32; 4]) -> [u32; 4];
    /// Gives SPI0 a byte of an address that [`hold`](Self::hold) has returned.
    fn send_held(&mut self, byte: u32);
    /// Reads a word of the caller from RAM, and not from a register of the processor.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the word has to stay in RAM"
    )]
    fn load(&mut self, word: &u32) -> u32;
    /// Writes a word of the caller to RAM.
    fn store(&mut self, word: &mut u32, value: u32);
    /// Returns whether the step is `HERE`.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the word has to stay in RAM"
    )]
    fn is_step<const HERE: u32>(&mut self, step: &u32) -> bool;
    /// Adds a number to the step.
    fn move_step(&mut self, step: &mut u32, distance: u32);
    /// Gives SPI0 the byte `VALUE` if the step is `HERE`, SPI0 is on, and it does not show the
    /// end of an earlier byte. The step is then `NEXT` for a byte that is on its way, and
    /// otherwise nothing happens. Returns whether the byte was sent.
    ///
    /// The device calculates the address of the data register from the step, and the next step
    /// from that address behind the byte. Neither thus happens without the other, wherever the
    /// processor jumps to. It compares the sum of the step and the byte, because a jump can
    /// leave another byte in the register.
    fn send<const HERE: u32, const NEXT: u32, const VALUE: u8>(&mut self, step: &mut u32) -> bool;
    /// Does the same with any byte, and `NEXT` is the same as `HERE`.
    fn send_any<const HERE: u32>(&mut self, step: &mut u32, byte: u32) -> bool;
    /// Returns the step for [`send_held_counted`](Self::send_held_counted), or 0 if SPI0 is off
    /// or shows the end of an earlier byte.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the word has to stay in RAM"
    )]
    fn take_step(&mut self, step: &u32) -> u32;
    /// Does the same as [`send`](Self::send) with a byte of an address that
    /// [`hold`](Self::hold) has returned. The step that was `taken` has to be the sum of `HERE`
    /// and the byte `before`, and `byte` is added to the next one.
    fn send_held_counted<const HERE: u32, const NEXT: u32>(
        &mut self,
        step: &mut u32,
        taken: u32,
        before: u32,
        byte: u32,
    ) -> bool;
    /// Notes that the byte on its way has ended, if SPI0 shows it. Otherwise the step fits
    /// nothing any more.
    fn finish_step(&mut self, step: &mut u32);
    /// Takes the last byte of an address out of a step that is the sum of `HERE` and a byte.
    /// Another step fits nothing any more.
    fn forget_byte<const HERE: u32>(&mut self, step: &mut u32);
    /// Changes the step from `HERE` to `NEXT`, if chip select is high.
    fn end_command<const HERE: u32, const NEXT: u32>(&mut self, step: &mut u32);
    /// Stores the step in front of a command if [`Register::FLASH_CONTROL`] shows the window, and
    /// otherwise one that fits nothing. The device calculates it from that register.
    fn begin_steps(&mut self, step: &mut u32);
    /// Resets the cores if TIMER4 has counted at least `TICKS` since a time. The device
    /// calculates the address of the reset from the count and from both copies of the time, so
    /// that a jump finds none before. Returns whether it did, which only a simulated chip can.
    fn reset_after<const TICKS: u32>(&mut self, since: &Since) -> bool;
    /// Reads the register at an address. On the device, the address stays in no register of the
    /// processor, where a jump could change it or use it for a write.
    fn read_at<const ADDRESS: u32>(&mut self) -> u32;
    /// Writes the register at an address, which stays in no register of the processor either.
    fn write_at<const ADDRESS: u32>(&mut self, word: u32);
    /// Writes 0 to [`Register::FLASH_CONTROL`]. On the device, no register of the processor holds
    /// the 0, where a jump could leave another number.
    fn hide_window(&mut self);
    /// Writes the setting of [`Register::FLASH_CONTROL`] if the step is `HERE`, and otherwise
    /// nothing. The device calculates the address of the register from the step.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the word has to stay in RAM"
    )]
    fn show_window<const HERE: u32>(&mut self, step: &u32, setting: u32);
    /// Waits for the reset of the cores. On the device, the function does not return.
    fn await_reset(&mut self);
}
