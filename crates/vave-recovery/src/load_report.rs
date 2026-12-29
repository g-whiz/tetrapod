use crate::sysex::{join, join_pair, split};

/// How busy the main loop of the firmware is, as the answer to a status request
/// tells it.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware fills every field, and another set needs another version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// The mean time to render a block of audio in the last whole second, in
    /// thousandths of the time that the block lasts.
    pub mean_permille: u16,
    /// The longest time to render a block since the last report, in the same unit.
    pub slowest_permille: u16,
    /// The blocks that came too late since the start.
    pub late_blocks: u16,
    /// The pictures that were finished in the last whole second.
    pub pictures: u8,
    /// Whether the display works. The firmware runs on without it after a failure.
    pub has_display: bool,
    /// The blocks that were rendered since the start.
    pub blocks: u32,
    /// Numbers whose meaning the instrument chooses. The other parts of the firmware pass
    /// them on.
    pub values: [u32; 4],
}

impl LoadReport {
    /// The values that [`with_values`](Self::with_values) puts into one report.
    pub const VALUES: usize = 5;

    /// Returns the report with other values, for an image that measures something and has no
    /// load of its own.
    ///
    /// The first of the four numbers holds `number` in its lower 8 bits, and above them the
    /// finished `rounds`. The first three values are in the other numbers, the fourth is in the
    /// blocks, and the lower 28 bits of the last one are in the mean and the slowest time, which
    /// hold 14 bits each with the higher ones first.
    #[must_use]
    pub const fn with_values(self, rounds: u32, number: u8, values: [u32; Self::VALUES]) -> Self {
        const HALF_BITS: u32 = 14;
        const HALF: u32 = (1 << HALF_BITS) - 1;
        let [first, second, third, blocks, last] = values;
        Self {
            mean_permille: (last >> HALF_BITS & HALF) as u16,
            slowest_permille: (last & HALF) as u16,
            blocks,
            values: [rounds << 8 | number as u32, first, second, third],
            ..self
        }
    }

    /// The length of the report in a message.
    pub const BYTES: usize = 28;

    /// Returns the report in bytes of 7 bits, with the higher ones first. Each number
    /// that is too large becomes the largest one that fits, which has 28 bits for the
    /// blocks and the values, 14 for the times and the late blocks, and 7 for the
    /// pictures.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::LoadReport;
    ///
    /// let report = LoadReport {
    ///     mean_permille: 400,
    ///     late_blocks: 20_000,
    ///     ..LoadReport::default()
    /// };
    /// let bytes = report.to_bytes();
    /// assert_eq!(bytes[..8], [3, 16, 0, 0, 127, 127, 0, 0]);
    /// assert_eq!(LoadReport::from_bytes(bytes).map(|report| report.late_blocks), Some(16_383));
    /// ```
    #[must_use]
    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let [mean_high, mean_low] = split(self.mean_permille.into());
        let [slowest_high, slowest_low] = split(self.slowest_permille.into());
        let [late_high, late_low] = split(self.late_blocks.into());
        let mut bytes = [0; Self::BYTES];
        let head = [
            mean_high,
            mean_low,
            slowest_high,
            slowest_low,
            late_high,
            late_low,
            self.pictures.min(0x7f),
            self.has_display.into(),
        ];
        let [first, second, third, fourth] = self.values;
        let numbers = [self.blocks, first, second, third, fourth];
        let rest = numbers.into_iter().flat_map(split::<4>);
        for (place, byte) in bytes.iter_mut().zip(head.into_iter().chain(rest)) {
            *place = byte;
        }
        bytes
    }

    /// Returns the report that [`to_bytes`](Self::to_bytes) gave, or nothing for bytes
    /// that it never gives.
    #[must_use]
    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Option<Self> {
        if !bytes.iter().all(u8::is_ascii) {
            return None;
        }
        let [
            mean_high,
            mean_low,
            slowest_high,
            slowest_low,
            late_high,
            late_low,
            pictures,
            display @ 0..=1,
            ref numbers @ ..,
        ] = bytes
        else {
            return None;
        };
        let (numbers, _) = numbers.as_chunks::<4>();
        let &[blocks, first, second, third, fourth] = numbers else {
            return None;
        };
        Some(Self {
            mean_permille: join_pair([mean_high, mean_low]),
            slowest_permille: join_pair([slowest_high, slowest_low]),
            late_blocks: join_pair([late_high, late_low]),
            pictures,
            has_display: display == 1,
            blocks: join(blocks),
            values: [first, second, third, fourth].map(join),
        })
    }
}
