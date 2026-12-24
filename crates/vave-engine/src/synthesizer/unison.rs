/// What one of the voices that play a note together has to itself.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    index: u8,
    /// The place between the outer voices, from -1 to 1.
    place: f32,
    gain: f32,
}

impl Part {
    /// Describes the voice `index` of `count`, which is at least 1.
    pub(super) fn new(index: u8, count: u8) -> Self {
        let last = f32::from(count.saturating_sub(1));
        Self {
            index,
            place: if last > 0.0 {
                2.0 * f32::from(index) / last - 1.0
            } else {
                0.0
            },
            gain: match count {
                0 | 1 => 1.0,
                2 => 0.707_106_77,
                3 => 0.577_350_26,
                _ => 0.5,
            },
        }
    }

    pub(super) const fn place(self) -> f32 {
        self.place
    }

    /// Returns the gain that keeps the power of the note, whatever the number of voices.
    pub(super) const fn gain(self) -> f32 {
        self.gain
    }

    /// Returns where the two oscillators of the voice start in their cycle.
    ///
    /// The distances are multiples of the golden section of a cycle, which keeps any number
    /// of phases apart.
    pub(super) const fn phases(self) -> [u32; 2] {
        const GOLDEN: u32 = 0x9e37_79b9;
        let voice = (self.index as u32) * 2;
        if self.index == 0 {
            [0, 0]
        } else {
            [voice.wrapping_mul(GOLDEN), (voice + 1).wrapping_mul(GOLDEN)]
        }
    }
}
