use core::f32::consts::{FRAC_1_SQRT_2, SQRT_2};

use super::{EdgeType, GROUP_LENGTH, Numbers};
use crate::square_root;

/// The parts of a filter that its output adds to its input.
#[derive(Clone, Copy)]
pub(super) struct Shares {
    /// The share of twice the band-pass, which has the angle as a factor.
    pub(super) band: f32,
    /// The share of what the [`Side`](super::Side) of the band adds.
    pub(super) side: f32,
}

impl Shares {
    #[inline]
    pub(super) fn after(self, step: Self) -> Self {
        Self {
            band: self.band + step.band,
            side: self.side + step.side,
        }
    }

    /// Returns the shares in the first frame of a group from those in its last frame.
    #[inline]
    pub(super) fn at_start(self, step: Self) -> Self {
        Self {
            band: self.band - (GROUP_LENGTH - 1.0) * step.band,
            side: self.side - (GROUP_LENGTH - 1.0) * step.side,
        }
    }
}

/// What makes a filter.
pub(super) struct Section {
    pub(super) angle: f32,
    pub(super) damping: f32,
    /// The share of the band-pass is multiplied by the angle.
    pub(super) shares: Shares,
}

/// How the filter of a shelf or a cut follows from the numbers of its band. A cut is a shelf
/// whose gain is 0, so both share their formulas.
#[derive(Clone, Copy)]
pub(super) struct Edge {
    /// Half the damping.
    half: f32,
    band: f32,
}

/// Half the dampings of a Butterworth filter with four poles.
const FOUR_POLES: [f32; 2] = [0.923_879_5, 0.382_683_43];

impl Edge {
    /// Returns a filter of the lowest band, by its place there. A cut with 6 dB per octave has two
    /// poles too, and a zero hides one of them.
    #[inline]
    pub(super) const fn below(kind: EdgeType, place: usize) -> Self {
        let half = match kind {
            EdgeType::Shelf | EdgeType::Cut12 => FRAC_1_SQRT_2,
            EdgeType::Cut6 => {
                return Self {
                    half: 1.0,
                    band: 0.5,
                };
            }
            EdgeType::Cut24 => FOUR_POLES[place & 1],
        };
        Self { half, band: half }
    }

    /// Returns a filter of the highest band, as [`below`](Self::below) does.
    #[inline]
    pub(super) const fn above(kind: EdgeType, place: usize) -> Self {
        let (half, band) = match kind {
            EdgeType::Shelf | EdgeType::Cut12 => (FRAC_1_SQRT_2, 0.0),
            EdgeType::Cut6 => (1.0, 0.5),
            EdgeType::Cut24 => (FOUR_POLES[place & 1], 0.0),
        };
        Self { half, band }
    }

    /// Returns the filter of the lowest band.
    #[inline]
    pub(super) fn low_section(self, [angle, gain, ..]: &Numbers) -> Section {
        let side = gain * gain - 1.0;
        Section {
            angle: *angle,
            damping: 2.0 * self.half,
            shares: Shares {
                band: self.band * (gain - 1.0) + 0.5 * side * angle,
                side,
            },
        }
    }

    /// Returns the filter of the highest band.
    #[inline]
    pub(super) fn high_section(self, [angle, gain, ..]: &Numbers) -> Section {
        let side = gain * gain - 1.0;
        Section {
            angle: *angle,
            damping: 2.0 * self.half,
            shares: Shares {
                band: self.half * gain * (1.0 - gain) + self.band - 0.5 * side * angle,
                side,
            },
        }
    }
}

/// Returns the filter of a bell or a notch with 6 dB per octave.
#[inline]
pub(super) fn bell_section([angle, boost, cut, ..]: &Numbers) -> Section {
    Section {
        angle: *angle,
        damping: *cut,
        shares: Shares {
            band: 0.5 * (boost - cut),
            side: 0.0,
        },
    }
}

/// The numbers of a bell or a notch with 12 dB per octave, which runs two filters.
///
/// Their frequencies lie at the same distance above and below that of the band, and they share
/// their damping. The output adds the same share of both band-passes to the input. The second
/// filter hears the input with a share of the first band-pass, which makes the product of both.
///
/// `angle` belongs to the frequency of the band, and `boost` and `cut` are the widths of its
/// numerator and of its denominator. The result holds the angles of both filters, their
/// damping, and half the shares for the output and for the second filter.
pub(super) fn split_band(angle: f32, boost: f32, cut: f32) -> Numbers {
    let [ratio, sum] = pair(cut);
    let damping = SQRT_2 * cut / sum;
    [
        angle * ratio,
        angle / ratio,
        damping,
        FRAC_1_SQRT_2 * (boost - cut) / sum,
        0.5 * FRAC_1_SQRT_2 * (boost + cut) * sum - damping,
    ]
}

/// Returns the ratio r and the sum r + 1 / r with which the product of s^2 + d r s + r^2 and
/// s^2 + d / r s + 1 / r^2 is (s^2 + 1)^2 + sqrt(2) w s (s^2 + 1) + w^2 s^2, for the width w and
/// for d = sqrt(2) w / (r + 1 / r).
fn pair(width: f32) -> [f32; 2] {
    let square = width * width;
    let root = square_root(16.0 + square * square);
    let sum = square_root(0.5 * (4.0 + square + root));
    let difference = square_root(0.5 * square + 0.5 * square * square / (4.0 + root));
    [0.5 * sum + 0.5 * difference, sum]
}
