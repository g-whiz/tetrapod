use vave_mod::{Amount, Norm};

pub(crate) struct Random(u32);

impl Random {
    pub(crate) const fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    pub(crate) const fn word(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    pub(crate) const fn below(&mut self, limit: u32) -> u32 {
        (self.word() >> 8) % limit
    }

    pub(crate) fn byte_below(&mut self, limit: usize) -> u8 {
        let limit = u32::try_from(limit).unwrap();
        u8::try_from(self.below(limit)).unwrap()
    }

    pub(crate) fn norm(&mut self) -> Norm {
        let steps = match self.below(8) {
            0 => 0,
            1 => 32_768,
            _ => self.below(32_769),
        };
        Norm::new(u16::try_from(steps).unwrap()).unwrap()
    }

    pub(crate) fn amount(&mut self) -> Amount {
        let steps = match self.below(8) {
            0 => 0,
            1 => 32_768,
            _ => self.below(32_769),
        };
        Amount::new(i16::try_from(i32::try_from(steps).unwrap() - 16_384).unwrap()).unwrap()
    }
}
