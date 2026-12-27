use vave_recovery::STATUS_BYTES;

const START: u8 = 0xf0;
const END: u8 = 0xf7;

/// The length of the longest answer, with its first and last byte.
const LONGEST: usize = STATUS_BYTES;

/// Finds the `SysEx` messages in the bytes that a MIDI device sends.
///
/// Realtime bytes may come at any point of a message, and any other status byte
/// ends it early. A message that is longer than every answer is followed to its
/// end and dropped, so it cannot fill the memory.
#[derive(Debug, Default)]
pub(crate) struct MessageReader {
    message: Vec<u8>,
}

impl MessageReader {
    /// Takes the next byte, and returns the message that it completes.
    pub(crate) fn push(&mut self, byte: u8) -> Option<Vec<u8>> {
        match byte {
            0xf8..=0xff => None,
            START => {
                self.message = vec![START];
                None
            }
            END => {
                let mut message = core::mem::take(&mut self.message);
                message.push(END);
                (3..=LONGEST).contains(&message.len()).then_some(message)
            }
            0x80..=0xf7 => {
                self.message.clear();
                None
            }
            0x00..=0x7f => {
                if !self.message.is_empty() && self.message.len() <= LONGEST {
                    self.message.push(byte);
                }
                None
            }
        }
    }
}
