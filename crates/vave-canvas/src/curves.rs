use crate::Area;

/// The columns of the widest curve, with one more on each side.
pub const POINTS: usize = 214;
/// The number of curves that are kept. A page of a sound has at most four.
const KEPT: usize = 4;

/// The rows of a curve in sixteenths of a pixel, from the column before its area to the one
/// after it.
pub type Rows = [i16; POINTS];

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

    pub(crate) fn get(&self, name: Name) -> Option<&Rows> {
        let place = self.names.iter().position(|kept| *kept == Some(name))?;
        self.rows.get(place)
    }

    pub(crate) fn keep(&mut self, name: Name, rows: &Rows) {
        if let (Some(kept), Some(place)) =
            (self.names.get_mut(self.next), self.rows.get_mut(self.next))
        {
            *kept = Some(name);
            *place = *rows;
            self.next = (self.next + 1) % KEPT;
        }
    }
}
