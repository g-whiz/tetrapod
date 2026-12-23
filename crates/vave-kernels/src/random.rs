use core::hint::black_box;

use vave_mod::Norm;

#[derive(Debug)]
pub(crate) struct Random(u32);

impl Random {
    pub(crate) fn new() -> Self {
        Self(black_box(0x2545_f491))
    }

    pub(crate) fn word(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the shift leaves 24 bits, which an f32 holds exactly"
    )]
    pub(crate) fn sample(&mut self) -> f32 {
        (self.word().cast_signed() >> 8) as f32 / 8_388_608.0
    }

    /// Returns a number below `limit`, which is not 0.
    pub(crate) fn below(&mut self, limit: u8) -> u8 {
        let [.., last] = self.word().to_le_bytes();
        last % limit
    }

    pub(crate) fn norm(&mut self) -> Norm {
        let [low, high, ..] = self.word().to_le_bytes();
        Norm::saturating(u16::from_le_bytes([low, high & 0x7f]))
    }
}
