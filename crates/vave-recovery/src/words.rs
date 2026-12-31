use core::iter::zip;

use crate::{
    MESSAGE_HEADER, STATUS_BYTES,
    sysex::{join, split},
};

/// The words in a message that is as long as the answer to a status request.
pub(crate) const WORDS: usize = 7;
const WORD_BYTES: usize = 5;

/// Returns the message with some bytes of 7 bits after the header and the words after them.
/// Zeros fill the rest.
pub(crate) fn message_of<const HEAD: usize>(
    head: [u8; HEAD],
    words: impl IntoIterator<Item = u32>,
) -> [u8; STATUS_BYTES] {
    const {
        assert!(MESSAGE_HEADER.len() + HEAD + WORDS * WORD_BYTES < STATUS_BYTES);
    }
    let words = words.into_iter().take(WORDS);
    let bytes = MESSAGE_HEADER
        .into_iter()
        .chain(head)
        .chain(words.flat_map(split::<WORD_BYTES>));
    let mut message = [0; STATUS_BYTES];
    let [rest @ .., end] = &mut message;
    *end = 0xf7;
    for (place, byte) in zip(rest, bytes) {
        *place = byte;
    }
    message
}

/// Returns the bytes after the header and the words of any message. The caller compares the
/// message with the one that [`message_of`] makes of what it has read.
pub(crate) fn parts_of<const HEAD: usize>(
    message: &[u8; STATUS_BYTES],
) -> ([u8; HEAD], [u32; WORDS]) {
    let (_, body) = message.split_at(MESSAGE_HEADER.len());
    let (first, body) = body.split_at(HEAD);
    let mut head = [0; HEAD];
    head.copy_from_slice(first);
    let mut words = [0; WORDS];
    for (word, bytes) in zip(&mut words, body.as_chunks::<WORD_BYTES>().0) {
        *word = join(*bytes);
    }
    (head, words)
}
