//! Finds the recordings in the file with the breaks of the firmware.

use vave_dsp::three_bit::{BLOCK_BYTES, BLOCK_SAMPLES};
use vave_engine::{Recording, SampleFormat};

/// The number of recordings in the file.
pub(crate) const COUNT: usize = 7;

/// The columns are the bars, the samples, the rate in hertz, and the name of each
/// recording, in the order of the file.
const TABLE: &str = include_str!("../../../assets/breaks/breaks.tsv");

/// Returns the recordings, or `None` if `data` does not match the table.
pub(crate) fn read(data: &[u8]) -> Option<[Recording<'_>; COUNT]> {
    let mut rest = data;
    let mut lines = TABLE.lines().skip(1);
    let recordings = [(); COUNT].map(|()| {
        let mut fields = lines.next()?.split('\t');
        let bars = fields.next()?.parse().ok()?;
        let samples = read_count(fields.next()?)?;
        let rate = read_rate(fields.next()?)?;
        let blocks = usize::try_from(samples).ok()?.div_ceil(BLOCK_SAMPLES);
        let (data, after) = rest.split_at_checked(blocks * BLOCK_BYTES)?;
        rest = after;
        Recording::new(SampleFormat::ThreeBit, data, rate, samples, bars).ok()
    });
    let [first, second, third, fourth, fifth, sixth, seventh] = recordings;
    let recordings = [first?, second?, third?, fourth?, fifth?, sixth?, seventh?];
    rest.is_empty().then_some(recordings)
}

/// Reads a number of up to 9 digits. The parser of `core` for a `u32` would take a product
/// of 64 bits, which can fail on the chip.
fn read_count(text: &str) -> Option<u32> {
    if !(1..=9).contains(&text.len()) {
        return None;
    }
    text.bytes().try_fold(0, |number, byte| {
        let digit = byte.is_ascii_digit().then(|| byte - b'0')?;
        Some(number * 10 + u32::from(digit))
    })
}

/// Reads a number with three decimals. The parser of `core` for an `f32` would take about
/// 16 KB of the flash.
fn read_rate(text: &str) -> Option<f32> {
    let (whole, thousandths) = text.split_once('.')?;
    let whole: u16 = whole.parse().ok()?;
    let thousandths: u16 = thousandths
        .parse()
        .ok()
        .filter(|_| thousandths.len() == 3)?;
    Some(f32::from(whole) + f32::from(thousandths) / 1_000.0)
}
