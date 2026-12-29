/// The length of every message that the recovery core and its test commands
/// use, with its first and last byte.
pub const MESSAGE_BYTES: usize = 6;

/// The bytes that start each `SysEx` message of this project. A command follows
/// them.
pub const MESSAGE_HEADER: [u8; 4] = [0xf0, 0x7d, 0x56, 0x42];

const START: u8 = 0xf0;
const END: u8 = 0xf7;

/// Returns the bytes of a USB MIDI event packet that carries `SysEx` data or a
/// single byte, and none for any other packet.
///
/// # Examples
///
/// ```
/// use vave_recovery::sysex_bytes;
///
/// assert_eq!(sysex_bytes(&[0x04, 0xf0, 0x22, 0x24]), [0xf0, 0x22, 0x24]);
/// assert_eq!(sysex_bytes(&[0x09, 0x90, 60, 100]), []);
/// ```
#[must_use]
pub fn sysex_bytes(packet: &[u8; 4]) -> &[u8] {
    let [header, bytes @ ..] = packet;
    match header & 0x0f {
        0x4 | 0x7 => bytes,
        0x6 => &bytes[..2],
        0x5 | 0xf => &bytes[..1],
        _ => &[],
    }
}

/// Finds `SysEx` messages of [`MESSAGE_BYTES`] bytes in a stream of MIDI bytes.
///
/// It keeps at most that many bytes. A longer message is followed to its end
/// and dropped.
#[derive(Clone, Copy, Debug, Default)]
pub struct SysExReader {
    message: [u8; MESSAGE_BYTES],
    length: usize,
}

impl SysExReader {
    /// Creates a reader that waits for the start of a message.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            message: [0; MESSAGE_BYTES],
            length: 0,
        }
    }

    /// Takes the next byte, and returns the message that it completes.
    ///
    /// Realtime bytes may come at any point of a message. Any other status byte
    /// ends it early.
    pub fn push(&mut self, byte: u8) -> Option<[u8; MESSAGE_BYTES]> {
        match byte {
            0xf8..=0xff => None,
            START => {
                self.length = 0;
                self.store(byte);
                None
            }
            END if self.length > 0 => {
                self.store(byte);
                let complete = self.length == MESSAGE_BYTES;
                self.length = 0;
                complete.then_some(self.message)
            }
            0x80..=0xf7 => {
                self.length = 0;
                None
            }
            0x00..=0x7f => {
                if self.length > 0 {
                    self.store(byte);
                }
                None
            }
        }
    }

    fn store(&mut self, byte: u8) {
        if let Some(slot) = self.message.get_mut(self.length) {
            *slot = byte;
            self.length += 1;
        } else {
            self.length = MESSAGE_BYTES + 1;
        }
    }
}

/// Returns `number` in `N` bytes of 7 bits, with the higher ones first. A number that is too
/// large becomes the largest one that fits.
pub(crate) fn split<const N: usize>(number: u32) -> [u8; N] {
    let is_too_large = 7 * N < 32 && number >> (7 * N) != 0;
    let mut rest = if is_too_large { u32::MAX } else { number };
    let mut bytes = [0; N];
    for byte in bytes.iter_mut().rev() {
        *byte = rest.to_le_bytes()[0] & 0x7f;
        rest >>= 7;
    }
    bytes
}

/// Returns the number that [`split`] put into two bytes.
pub(crate) fn join_pair([high, low]: [u8; 2]) -> u16 {
    u16::from(high) << 7 | u16::from(low)
}

/// Returns the number that [`split`] put into at most five bytes, without those that are 0
/// at the start.
pub(crate) fn join<const N: usize>(bytes: [u8; N]) -> u32 {
    bytes
        .into_iter()
        .fold(0, |number, byte| number << 7 | u32::from(byte))
}
