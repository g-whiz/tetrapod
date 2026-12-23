/// A number of cycles, with the fraction in units of 2 to the power of -32.
///
/// All arithmetic wraps around and uses 32-bit words only, because 64-bit
/// multiplies among loads are not reliable on the device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cycles {
    pub(crate) whole: u32,
    pub(crate) fraction: u32,
}

impl Cycles {
    pub(crate) const ZERO: Self = Self {
        whole: 0,
        fraction: 0,
    };

    #[expect(
        clippy::cast_precision_loss,
        reason = "the shift leaves 24 bits, which an f32 holds exactly"
    )]
    pub(crate) fn fraction_of(units: u32) -> f32 {
        (units >> 8) as f32 / 16_777_216.0
    }

    pub(crate) const fn plus(self, fraction: u32) -> Self {
        let (fraction, carry) = self.fraction.overflowing_add(fraction);
        Self {
            whole: self.whole.wrapping_add(if carry { 1 } else { 0 }),
            fraction,
        }
    }

    pub(crate) const fn since(self, origin: Self) -> Self {
        let (fraction, borrow) = self.fraction.overflowing_sub(origin.fraction);
        Self {
            whole: self
                .whole
                .wrapping_sub(origin.whole)
                .wrapping_sub(if borrow { 1 } else { 0 }),
            fraction,
        }
    }

    pub(crate) const fn scaled(self, ratio: Ratio) -> Self {
        let low = (self.fraction & 0xffff) * ratio.factor;
        let high = (self.fraction >> 16) * ratio.factor + (low >> 16);
        let fraction = high << 16 | low & 0xffff;
        let whole = self
            .whole
            .wrapping_mul(ratio.factor)
            .wrapping_add(high >> 16);
        Self {
            whole: whole >> ratio.shift,
            fraction: whole.unbounded_shl(32 - ratio.shift) | fraction >> ratio.shift,
        }
    }
}

/// The cycles in a quarter note, as `factor` divided by 2 to the power of
/// `shift`. The factor is at most 8 and the shift at most 4.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ratio {
    pub(crate) factor: u32,
    pub(crate) shift: u32,
}

/// The time since the start of the song, in quarter notes.
///
/// It goes on at the current tempo while the sequencer is stopped, so that
/// synchronized modulators do not stand still.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SongPosition(pub(crate) Cycles);

impl SongPosition {
    /// The start of the song.
    pub const START: Self = Self(Cycles::ZERO);

    /// Creates a position from whole quarter notes and a fraction in units of 2
    /// to the power of -32.
    #[must_use]
    pub const fn new(quarter_notes: u32, fraction: u32) -> Self {
        Self(Cycles {
            whole: quarter_notes,
            fraction,
        })
    }

    /// Returns the number of whole quarter notes.
    #[must_use]
    pub const fn quarter_notes(self) -> u32 {
        self.0.whole
    }

    /// Returns the part of a quarter note after the whole ones, in units of 2 to
    /// the power of -32.
    #[must_use]
    pub const fn fraction(self) -> u32 {
        self.0.fraction
    }

    /// Returns the position after a further `fraction` of a quarter note, in
    /// units of 2 to the power of -32.
    #[must_use]
    pub const fn advanced(self, fraction: u32) -> Self {
        Self(self.0.plus(fraction))
    }
}
