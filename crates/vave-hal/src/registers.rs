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

/// What the routines of the driver do to the chip.
///
/// The driver runs with the registers of the device, and its tests run with simulated ones.
pub trait Registers {
    /// Reads a register.
    fn read(&mut self, register: Register) -> u32;
    /// Writes a register.
    fn write(&mut self, register: Register, value: u32);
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
    /// Returns the number of this processor.
    fn processor(&mut self) -> u32;
    /// Discards the 32 bytes at an address of the window from the cache.
    fn discard(&mut self, line: u32);
    /// Takes both copies of an address into registers of the processor. The code between this
    /// call and [`send_held`](Self::send_held) checks them and reads no memory, which a check
    /// of the linked code confirms.
    fn hold(&mut self, address: u32, inverse: u32) -> (u32, u32);
    /// Gives SPI0 a byte of an address that [`hold`](Self::hold) has returned.
    fn send_held(&mut self, byte: u32);
    /// Waits for the reset of the cores. On the device, the function does not return.
    fn await_reset(&mut self);
}
