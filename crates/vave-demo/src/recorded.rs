//! Finds the recordings in the file with the breaks of the firmware.

use vave_dsp::three_bit::{BLOCK_BYTES, BLOCK_SAMPLES};
use vave_engine::{Recording, SampleFormat};

/// The number of recordings in the file.
pub(crate) const COUNT: usize = 7;

/// The columns are the bars, the samples, the rate in hertz, and the name of each
/// recording, in the order of the file.
const TABLE: &str = include_str!("../../../assets/breaks/breaks.tsv");

/// The table in numbers. The compiler reads it, so the image holds no text of it, and a table
/// that it cannot read stops the build.
const ENTRIES: [Entry; COUNT] = entries(TABLE.as_bytes());

/// A row of the table without the name.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    bars: u8,
    samples: u32,
    rate: f32,
}

/// Returns the recordings, or `None` if `data` does not match the table.
pub(crate) fn read(data: &[u8]) -> Option<[Recording<'_>; COUNT]> {
    let mut rest = data;
    let recordings = ENTRIES.map(|entry| {
        let blocks = usize::try_from(entry.samples).ok()?.div_ceil(BLOCK_SAMPLES);
        let (data, after) = rest.split_at_checked(blocks * BLOCK_BYTES)?;
        rest = after;
        let Entry {
            bars,
            samples,
            rate,
        } = entry;
        Recording::new(SampleFormat::ThreeBit, data, rate, samples, bars).ok()
    });
    let [first, second, third, fourth, fifth, sixth, seventh] = recordings;
    let recordings = [first?, second?, third?, fourth?, fifth?, sixth?, seventh?];
    rest.is_empty().then_some(recordings)
}

/// Reads the rows below the title.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the assertions limit the bars to 8 bits and the parts of the rate to 16 bits"
)]
const fn entries(table: &[u8]) -> [Entry; COUNT] {
    let mut entries = [Entry {
        bars: 0,
        samples: 0,
        rate: 0.0,
    }; COUNT];
    let mut place = after(table, 0, b'\n');
    let mut row = 0;
    while row < COUNT {
        let bars;
        let samples;
        let whole;
        let thousandths;
        (bars, place) = number(table, place, b'\t');
        (samples, place) = number(table, place, b'\t');
        (whole, place) = number(table, place, b'.');
        let first = place;
        (thousandths, place) = number(table, place, b'\t');
        assert!(
            place - first == 4,
            "the rate of a break does not have three decimals"
        );
        assert!(
            bars <= u8::MAX as u32 && whole <= u16::MAX as u32,
            "a number in the table of the breaks is too large"
        );
        entries[row] = Entry {
            bars: bars as u8,
            samples,
            rate: whole as f32 + thousandths as f32 / 1_000.0,
        };
        place = after(table, place, b'\n');
        row += 1;
    }
    assert!(
        place == table.len(),
        "the table of the breaks has too many rows"
    );
    entries
}

/// Returns the place after the next `end`.
const fn after(table: &[u8], mut place: usize, end: u8) -> usize {
    while table[place] != end {
        place += 1;
    }
    place + 1
}

/// Reads a whole number that `end` follows, and returns it with the place after `end`.
const fn number(table: &[u8], first: usize, end: u8) -> (u32, usize) {
    let mut number: u32 = 0;
    let mut place = first;
    while table[place] != end {
        assert!(
            table[place].is_ascii_digit(),
            "the table of the breaks holds something else in place of a digit"
        );
        number = number * 10 + (table[place] - b'0') as u32;
        place += 1;
    }
    assert!(
        place > first,
        "a number in the table of the breaks is empty"
    );
    (number, place + 1)
}

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::vec::Vec;

    use super::{ENTRIES, Entry, TABLE};

    #[test]
    fn the_compiler_reads_the_numbers_of_the_table() {
        let rows = TABLE.lines().skip(1).map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            Entry {
                bars: fields[0].parse().unwrap(),
                samples: fields[1].parse().unwrap(),
                rate: fields[2].parse().unwrap(),
            }
        });
        assert_eq!(rows.collect::<Vec<_>>(), ENTRIES);
    }
}
