use crate::{Area, Colour};

/// The columns of the widest curve, with one more on each side.
pub const POINTS: usize = 214;
/// The number of curves that are kept. A new one replaces the oldest, so with more than this
/// many curves side by side each strip would compute all of them again.
const KEPT: usize = 7;

/// The rows of a curve in sixteenths of a pixel, from the column before its area to the one
/// after it.
pub type Rows = [i16; POINTS];

/// A part of the picture of a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Layer {
    /// Fills what lies between the curve and the lower edge of its area.
    Below(Colour),
    /// Fills what lies between the curve and its reflection at the lower edge.
    BothSides(Colour),
    /// Draws the curve. The number is half of the width of the line, in sixteenths of a pixel.
    Line(i16, Colour),
}

impl Layer {
    pub(crate) const fn colour(self) -> Colour {
        match self {
            Self::Below(colour) | Self::BothSides(colour) | Self::Line(_, colour) => colour,
        }
    }

    /// Returns the ends of the layer in a column. `near` is the row of the curve there, with
    /// those of its neighbours, and `bottom` that of the lower edge.
    pub(crate) fn ends(self, near: [i16; 3], bottom: i16) -> (i16, i16) {
        let [left, row, right] = near;
        match self {
            Self::Below(_) => (row, bottom),
            Self::BothSides(_) => (row, 2 * bottom - row),
            Self::Line(half, _) => (
                row.min(left).min(right) - half,
                row.max(left).max(right) + half,
            ),
        }
    }

    /// Returns the part of an area that the layer of a curve between two rows can reach.
    pub(crate) fn reach(self, area: Area, (highest, lowest): (i16, i16)) -> Area {
        let bottom = (area.y + area.height) * 16;
        let [first, second] = [highest, lowest].map(|row| self.ends([row; 3], bottom));
        let upper = first.0.min(second.0).div_euclid(16);
        let lower = first.1.max(second.1).div_euclid(16) + 1;
        Area::new(area.x, upper, area.width, lower - upper)
    }
}

/// Which curve of a content is meant: its area, and how many curves with the same area came
/// directly before it.
pub(crate) type Name = (Area, u8);

/// The last curves that a canvas asked for. The steps that draw the same content share them,
/// so that each curve is computed once.
#[derive(Clone, Debug)]
pub struct Curves {
    names: [Option<Name>; KEPT],
    rows: [Rows; KEPT],
    /// The place of the next curve, which replaces the oldest one.
    next: usize,
}

impl Default for Curves {
    fn default() -> Self {
        Self::new()
    }
}

impl Curves {
    /// Creates an empty memory.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            names: [None; KEPT],
            rows: [[0; POINTS]; KEPT],
            next: 0,
        }
    }

    /// Forgets all curves. Whoever draws another content does this first.
    pub const fn forget(&mut self) {
        self.names = [None; KEPT];
        self.next = 0;
    }

    pub(crate) fn has(&self, name: Name) -> bool {
        self.names.contains(&Some(name))
    }

    /// Returns the rows of a curve. A new one takes the place of the oldest, and its rows are
    /// those of the old curve until the caller has computed them.
    pub(crate) fn place(&mut self, name: Name) -> &mut Rows {
        let known = self.names.iter().position(|kept| *kept == Some(name));
        let place = known.unwrap_or_else(|| {
            let place = self.next % KEPT;
            self.names[place] = Some(name);
            self.next = (place + 1) % KEPT;
            place
        });
        &mut self.rows[place % KEPT]
    }
}

#[cfg(test)]
mod tests {
    use super::{Curves, KEPT, Name, POINTS};
    use crate::Area;

    #[test]
    fn a_new_curve_replaces_the_oldest_one() {
        let name = |number: i16| -> Name { (Area::new(number, 0, 10, 10), 0) };
        let kept = i16::try_from(KEPT).unwrap();
        let mut curves = Curves::new();
        for number in 0..3 * kept {
            *curves.place(name(number)) = [number; POINTS];
            for old in 0..=number {
                let is_kept = old + kept > number;
                assert_eq!(curves.has(name(old)), is_kept, "curve {old} after {number}");
                if is_kept {
                    assert_eq!(curves.place(name(old))[POINTS - 1], old);
                }
            }
        }
    }
}
