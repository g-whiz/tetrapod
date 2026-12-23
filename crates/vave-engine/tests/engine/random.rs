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

    pub(crate) fn byte_below(&mut self, limit: u32) -> u8 {
        u8::try_from(self.below(limit)).unwrap()
    }
}
