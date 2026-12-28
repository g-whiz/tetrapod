use core::ptr::with_exposed_provenance_mut;

use vave_recovery::{Mailbox, Record, SecondCoreStart, interface::BOOT_RECORD_ADDRESS};

pub(crate) const CORE_RESET: Word = Word::new(0x1_0000);
pub(crate) const SYSTEM_RESET_CAUSE: Word = Word::new(0x1_00c0);
pub(crate) const TIMER4_CONTROL: Word = Word::new(0x1_0800);
pub(crate) const TIMER4_COUNT: Word = Word::new(0x1_0804);
pub(crate) const TIMER4_PERIOD: Word = Word::new(0x1_0808);
pub(crate) const USB_CONTROL_0: Word = Word::new(0x1_1800);
pub(crate) const USB_CONTROL_1: Word = Word::new(0x1_1804);
pub(crate) const AUDIO_CONTROL: Word = Word::new(0x1_2e00);
pub(crate) const P33_CONTROL: Word = Word::new(0x1_3e08);
pub(crate) const P33_DATA: Word = Word::new(0x1_3e0c);
pub(crate) const PORT_A_OUTPUT: Word = Word::new(0x5_0000);
pub(crate) const PORT_A_INPUT: Word = Word::new(0x5_0004);
pub(crate) const PORT_A_DIRECTION: Word = Word::new(0x5_0008);
pub(crate) const PORT_A_DIGITAL_INPUT: Word = Word::new(0x5_000c);
pub(crate) const PORT_A_PULL_UP: Word = Word::new(0x5_0010);
pub(crate) const PORT_A_PULL_DOWN: Word = Word::new(0x5_0014);
pub(crate) const USB_PADS: Word = Word::new(0x5_1000);
pub(crate) const CPU1_CONTROL: Word = Word::new(0x01ee_e004);
pub(crate) const ACCESS_KEY: Word = Word::new(0x01ee_e240);
pub(crate) const FAULTS: Word = Word::new(0x01ee_e244);
pub(crate) const FAULTS_CLEAR: Word = Word::new(0x01ee_e248);
pub(crate) const FAULTS_ENABLE: Word = Word::new(0x01ee_e340);
pub(crate) const WRITE_LIMIT: Word = Word::new(0x01ee_e348);

pub(crate) const BOOT_RECORD: [Word; Record::WORDS] = Word::array(BOOT_RECORD_ADDRESS);
pub(crate) const SECOND_CORE_START: [Word; SecondCoreStart::WORDS] =
    Word::array(SecondCoreStart::ADDRESS);
pub(crate) const MAILBOX_COUNTER: Word = Word::new(Mailbox::COUNTER);
pub(crate) const ROM_REQUEST: [Word; 4] = Word::array(0x01c7_fd80);

/// A word at a fixed address outside the memory that Rust manages: a register,
/// or RAM that keeps its contents over a reset.
///
/// The constants above are its only values.
#[derive(Clone, Copy)]
pub(crate) struct Word(usize);

impl Word {
    const fn new(address: usize) -> Self {
        assert!(address.is_multiple_of(4));
        Self(address)
    }

    const fn array<const N: usize>(address: usize) -> [Self; N] {
        let mut words = [Self::new(address); N];
        let mut index = 0;
        while index < N {
            words[index] = Self::new(address + 4 * index);
            index += 1;
        }
        words
    }

    #[expect(
        unsafe_code,
        reason = "a word outside the memory of Rust needs volatile access"
    )]
    pub(crate) fn read(self) -> u32 {
        if cfg!(target_os = "none") {
            // SAFETY: Every value of this type is a constant above, which names
            // an aligned and readable word of the chip outside all memory that
            // Rust manages. On the host the condition above keeps this from
            // running.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).read_volatile() }
        } else {
            0
        }
    }

    #[expect(
        unsafe_code,
        reason = "a word outside the memory of Rust needs volatile access"
    )]
    pub(crate) fn write(self, value: u32) {
        if cfg!(target_os = "none") {
            // SAFETY: As for `read`. No write to one of these words changes
            // memory that Rust manages.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).write_volatile(value) };
        }
    }

    pub(crate) fn set(self, bits: u32) {
        self.write(self.read() | bits);
    }

    pub(crate) fn clear(self, bits: u32) {
        self.write(self.read() & !bits);
    }
}
