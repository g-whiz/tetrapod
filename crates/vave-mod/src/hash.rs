const fn mixed(word: u32) -> u32 {
    let word = (word ^ word >> 16).wrapping_mul(0x85eb_ca6b);
    let word = (word ^ word >> 13).wrapping_mul(0xc2b2_ae35);
    word ^ word >> 16
}

/// What a random value depends on, besides its place in the sequence.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RandomKey {
    pub(crate) seed: u32,
    pub(crate) stream: u8,
    pub(crate) note: u32,
}

impl RandomKey {
    /// Returns a value from -1 to 1.
    ///
    /// Stored projects depend on the result, so it stays the same for ever.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the shift leaves 24 bits, which an f32 holds exactly"
    )]
    pub(crate) fn value(self, index: u32) -> f32 {
        let hash = [u32::from(self.stream), self.note, index]
            .into_iter()
            .fold(self.seed, |hash, word| {
                mixed(hash.wrapping_add(0x9e37_79b9) ^ word)
            });
        (hash.cast_signed() >> 8) as f32 / 8_388_608.0
    }
}
