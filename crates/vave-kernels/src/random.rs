use core::hint::black_box;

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
}
