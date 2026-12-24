use vave_canvas::{Keys, TILE_WIDTH, TILES};

use crate::{
    canvas::{Canvas, Pixels, ROWS, WIDTH},
    shown::{Shown, Strips},
};

/// The width and the height of the display in pixels.
pub const SIZE: u16 = 240;

const STRIPS: usize = WIDTH / ROWS;
/// The most tiles that are drawn at once, which limits how long a step takes.
const PART: usize = 4;

/// A rectangle of the display with its new pixels.
#[derive(Clone, Copy, Debug)]
pub struct Region<'pixels> {
    x: u16,
    y: u16,
    width: u16,
    bytes: &'pixels [u8],
}

impl<'pixels> Region<'pixels> {
    /// Returns the column of the left edge.
    #[must_use]
    pub const fn x(&self) -> u16 {
        self.x
    }

    /// Returns the row of the upper edge.
    #[must_use]
    pub const fn y(&self) -> u16 {
        self.y
    }

    /// Returns the width in pixels.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Returns the pixels, [`ROWS`] rows from the left to the right, as 5 bits of red, 6 of green,
    /// and 5 of blue, with the higher byte first.
    #[must_use]
    pub const fn bytes(&self) -> &'pixels [u8] {
        self.bytes
    }
}

/// Finds the parts of the display that changed, and draws only these.
///
/// A [`Shown`] tells the strips that can look different. For these, a key for each tile
/// of 30 x 8 pixels tells whether it does. The key is a checksum of the shapes that touch
/// the tile. Two different tiles have the same key with a chance of about 1 in 4 billion,
/// and then the old one stays until it changes again.
#[derive(Clone, Debug)]
pub struct Picture {
    pixels: Pixels,
    bytes: [u8; PART * TILE_WIDTH * ROWS * 2],
    keys: [[Option<u32>; TILES]; STRIPS],
    /// What the last step drew from.
    shown: Option<Shown>,
    /// The strips in which a change is still to be looked for.
    waiting: Strips,
    /// The strip and the tile at which the next step goes on.
    next: (usize, usize),
}

impl Default for Picture {
    fn default() -> Self {
        Self::new()
    }
}

impl Picture {
    /// Creates a picture for a display that shows something unknown.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pixels: [[0; WIDTH]; ROWS],
            bytes: [0; PART * TILE_WIDTH * ROWS * 2],
            keys: [[None; TILES]; STRIPS],
            shown: None,
            waiting: Strips::ALL,
            next: (0, 0),
        }
    }

    /// Sends the whole display again in the next round, for example after a transfer
    /// to the display failed. A caller that opens another [`Session`](crate::Session)
    /// needs it too, because the changes of each session are counted from 0.
    pub fn forget(&mut self) {
        self.keys = [[None; TILES]; STRIPS];
        self.waiting = Strips::ALL;
    }

    /// Goes one step on, from the top of the display to the bottom. Returns `true` when
    /// nothing more changed below, and the next step starts at the top.
    ///
    /// A step looks for a change in one strip of 8 rows. If it finds one, it draws a
    /// region of at most half the width of the display and passes it to `show`. When
    /// nothing changed since the last round, it only compares `shown`.
    ///
    /// When another screen opens, the step starts at the top, so the display changes once
    /// from the top to the bottom.
    ///
    /// `shown` stands for what `draw` puts on the canvas, which is everything that the
    /// display shows, starting with [`Canvas::clear`]. A step calls `draw` once to find
    /// the change and once to draw it, so `draw` does the same both times.
    pub fn draw_next(
        &mut self,
        shown: Shown,
        draw: impl Fn(&mut Canvas<'_>),
        show: impl FnOnce(Region<'_>),
    ) -> bool {
        let old = self.shown.replace(shown);
        if old.is_some_and(|old| shown.is_other_view(&old)) {
            self.next = (0, 0);
        }
        let changed = old.map_or(Strips::ALL, |old| shown.changed_since(&old));
        self.waiting.add(changed);
        if self.next.1 == 0 {
            let Some(strip) = self.waiting.next(self.next.0) else {
                self.next = (0, 0);
                return true;
            };
            self.next = (strip, 0);
            self.waiting.remove(strip);
        }

        let (strip, first) = self.next;
        let coordinate = |pixels: usize| u16::try_from(pixels).unwrap_or(SIZE);
        let top = coordinate(strip * ROWS);
        let mut new: Keys = [0; TILES];
        draw(&mut Canvas::keys(&mut new, top.cast_signed()));
        let new = new.map(Some);
        let Some(old) = self.keys.get_mut(strip) else {
            return self.leave_strip();
        };
        let has_changed = |old: &[Option<u32>; TILES], tile: usize| old.get(tile) != new.get(tile);
        let Some(start) = (first..TILES).find(|tile| has_changed(old, *tile)) else {
            return self.leave_strip();
        };
        let end = TILES.min(start + PART);
        let end = (start..end)
            .find(|tile| !has_changed(old, *tile))
            .unwrap_or(end);
        let columns = coordinate(start * TILE_WIDTH)..coordinate(end * TILE_WIDTH);
        draw(&mut Canvas::part(
            &mut self.pixels,
            top.cast_signed(),
            (columns.start.cast_signed(), columns.end.cast_signed()),
        ));
        show(Region {
            x: columns.start,
            y: top,
            width: columns.end - columns.start,
            bytes: copy(
                &self.pixels,
                start * TILE_WIDTH..end * TILE_WIDTH,
                &mut self.bytes,
            ),
        });
        for (old, new) in old.iter_mut().zip(new).take(end).skip(start) {
            *old = new;
        }
        if (end..TILES).any(|tile| has_changed(old, tile)) {
            self.next = (strip, end);
            return false;
        }
        self.leave_strip()
    }

    const fn leave_strip(&mut self) -> bool {
        self.next = match self.waiting.next(self.next.0 + 1) {
            Some(strip) => (strip, 0),
            None => (0, 0),
        };
        self.next.0 == 0
    }
}

fn copy<'bytes>(
    pixels: &Pixels,
    columns: core::ops::Range<usize>,
    bytes: &'bytes mut [u8],
) -> &'bytes [u8] {
    let width = columns.len();
    let (places, _) = bytes.as_chunks_mut::<2>();
    for (row, places) in pixels.iter().zip(places.chunks_exact_mut(width.max(1))) {
        let row = row.get(columns.clone()).unwrap_or_default();
        for (pixel, place) in row.iter().zip(places) {
            *place = pixel.to_be_bytes();
        }
    }
    bytes.get(..width * ROWS * 2).unwrap_or_default()
}
