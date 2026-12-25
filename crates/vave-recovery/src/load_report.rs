const SEVEN_BITS: u16 = 0x7f;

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
}

impl LoadReport {
    /// The length of the report in a message.
    pub const BYTES: usize = 8;

    /// Returns the report in bytes of 7 bits, with the higher ones first. Each number
    /// that is too large becomes the largest one that fits.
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
    /// assert_eq!(report.to_bytes(), [3, 16, 0, 0, 127, 127, 0, 0]);
    /// ```
    #[must_use]
    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let [mean_high, mean_low] = split(self.mean_permille);
        let [slowest_high, slowest_low] = split(self.slowest_permille);
        let [late_high, late_low] = split(self.late_blocks);
        [
            mean_high,
            mean_low,
            slowest_high,
            slowest_low,
            late_high,
            late_low,
            self.pictures.min(0x7f),
            self.has_display.into(),
        ]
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
        ] = bytes
        else {
            return None;
        };
        let join = |high: u8, low: u8| u16::from(high) << 7 | u16::from(low);
        Some(Self {
            mean_permille: join(mean_high, mean_low),
            slowest_permille: join(slowest_high, slowest_low),
            late_blocks: join(late_high, late_low),
            pictures,
            has_display: display == 1,
        })
    }
}

fn split(number: u16) -> [u8; 2] {
    let number = number.min(SEVEN_BITS << 7 | SEVEN_BITS);
    [number >> 7, number & SEVEN_BITS].map(|part| part.to_le_bytes()[0])
}
