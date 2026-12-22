//! The boot record in RAM that keeps its contents over a reset.

use vave_recovery::Record;

use crate::{
    cpu,
    registers::{BOOT_RECORD, Word},
};

/// The record did not read back as it was written.
pub(crate) struct NotWritten;

fn words() -> [u32; Record::WORDS] {
    BOOT_RECORD.map(Word::read)
}

pub(crate) fn read() -> Option<Record> {
    Record::from_words(words())
}

pub(crate) fn write(record: Record) -> Result<(), NotWritten> {
    let expected = record.to_words();
    for (word, value) in BOOT_RECORD.into_iter().zip(expected) {
        word.write(value);
    }
    cpu::synchronize();
    if words() == expected {
        Ok(())
    } else {
        Err(NotWritten)
    }
}
