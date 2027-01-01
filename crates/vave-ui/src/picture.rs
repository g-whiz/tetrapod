use core::ops::Range;

use vave_canvas::{Keys, TILE_WIDTH, TILES};

use crate::{
    canvas::{Canvas, Curves, Pixels, ROWS, Unpacked, WIDTH},
    shown::{Shown, Strips},
    spectrum::Bars,
};

/// The width and the height of the display in pixels.
pub const SIZE: u16 = 240;

const STRIPS: usize = WIDTH / ROWS;
/// The most tiles that are drawn at once, which limits how long a step takes.
const PART: usize = 4;
/// The estimated cycles after which a step begins no further shape. The shapes that it only
/// counts come on top.
const CYCLES: u32 = 80_000;
/// The estimated cycles to go once through a content beside its shapes.
const PASS_CYCLES: u32 = 10_000;
/// The estimated cycles that have to be left before a step goes through the content again.
const ENOUGH_CYCLES: u32 = 40_000;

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
    /// The icons and characters that were drawn last.
    shapes: Unpacked,
    /// The curves of what the last step drew from.
    curves: Curves,
    bytes: [u8; WIDTH * ROWS * 2],
    /// The key of what each tile shows. A tile without one is drawn when its strip is
    /// looked at again, because its content changed between the search and the drawing.
    keys: [[Option<u32>; TILES]; STRIPS],
    /// What the last step drew from.
    shown: Option<Shown>,
    /// The strips in which a change is still to be looked for.
    waiting: Strips,
    /// The waiting strips in which only the spectrum behind an equalizer has moved. The columns
    /// from the first to the last bar that has moved are drawn without a search.
    plotted: Strips,
    moved_bars: Bars,
    /// The columns to draw if the strip of `found` is one of them.
    plotted_columns: Option<Range<usize>>,
    /// The strips in which decoration has moved.
    decorated: Strips,
    /// Whether the last step was in the middle of these.
    is_decoration: bool,
    /// The strip and the tile of the decoration at which a picture has interrupted it, so that
    /// short breaks reach all tiles in turn.
    interrupted: (usize, usize),
    /// The strip at which a picture goes on that has stopped for the decoration.
    paused: Option<usize>,
    /// The strip and the tile at which the next step goes on.
    next: (usize, usize),
    /// The first tile of the region that the next step goes on with. A picture passes the parts
    /// of a strip on together, because each transfer to the display makes a later step wait.
    begun: usize,
    /// The new keys of this strip, if a change was found and is not drawn yet.
    found: Option<[Option<u32>; TILES]>,
    /// The keys of the shapes that the search in this strip has gone through.
    searched: Keys,
    /// The first shape that the search or the drawing has not reached yet. Above 0, the next
    /// step goes on with the same strip or region.
    shape: u32,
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
            shapes: const { Unpacked::new() },
            curves: const { Curves::new() },
            bytes: [0; WIDTH * ROWS * 2],
            keys: [[None; TILES]; STRIPS],
            shown: None,
            waiting: Strips::ALL,
            plotted: Strips::NONE,
            moved_bars: Bars::NONE,
            plotted_columns: None,
            decorated: Strips::NONE,
            is_decoration: false,
            interrupted: (0, 0),
            paused: None,
            next: (0, 0),
            begun: 0,
            found: None,
            searched: [0; TILES],
            shape: 0,
        }
    }

    /// Sends the whole display again in the next round, for example after a transfer
    /// to the display failed. A caller that opens another [`Session`](crate::Session)
    /// needs it too, because the changes of each session are counted from 0.
    pub fn forget(&mut self) {
        self.keys = [[None; TILES]; STRIPS];
        self.waiting = Strips::ALL;
        self.curves.forget();
        self.found = None;
        self.shape = 0;
    }

    /// Goes one step on, from the top of the display to the bottom. Returns `true` when
    /// nothing more changed below, and the next step starts at the top.
    ///
    /// A step looks for changes in one strip of 8 rows after the other, and draws one region
    /// of those that it finds, which it passes to `show`. When nothing changed since the last
    /// round, it only compares `shown`. A strip or a region with many shapes takes several
    /// steps, and begins anew when its content changes meanwhile.
    ///
    /// It leaves out decoration that moves by itself, for which there is
    /// [`decorate_next`](Self::decorate_next).
    ///
    /// When another screen opens, the step starts at the top, so the display changes once
    /// from the top to the bottom.
    ///
    /// `shown` stands for what `draw` puts on the canvas, which is everything that the
    /// display shows, starting with [`Canvas::clear`]. A step can call `draw` several times.
    pub fn draw_next(
        &mut self,
        shown: Shown,
        draw: impl Fn(&mut Canvas<'_>),
        show: impl FnOnce(Region<'_>),
    ) -> bool {
        self.take(shown);
        self.put_decoration_off();
        if let Some(strip) = self.paused.take() {
            self.next = (strip, 0);
        }
        self.go_on(draw, show)
    }

    /// Goes one step on with the decoration that moves by itself, such as the water on the
    /// overview. Returns `true` when none is left, or when a picture is not finished.
    ///
    /// Decoration must not delay anything else, so a caller uses this function only between
    /// two pictures, after [`draw_next`](Self::draw_next) has returned `true`. That function can
    /// be called again at any time. The decoration then stands still, and goes on after the
    /// next picture.
    pub fn decorate_next(
        &mut self,
        shown: Shown,
        draw: impl Fn(&mut Canvas<'_>),
        show: impl FnOnce(Region<'_>),
    ) -> bool {
        self.take(shown);
        if !self.is_decoration && (self.next != (0, 0) || self.has_begun()) {
            return true;
        }
        if self.is_decoration && self.waiting.contains(self.next.0) {
            self.put_decoration_off();
        }
        self.decorated.remove_all(self.waiting);
        if !self.is_decoration {
            self.is_decoration = true;
            self.next = core::mem::take(&mut self.interrupted);
        }
        let is_complete = self.go_on(draw, show);
        self.is_decoration = !is_complete;
        is_complete
    }

    /// Stops in the middle of a picture, so that [`decorate_next`](Self::decorate_next) can
    /// draw the decoration. The next call of [`draw_next`](Self::draw_next) goes on with the
    /// same strip, and looks for its changes again.
    pub(crate) const fn pause(&mut self) {
        if !self.is_decoration && self.paused.is_none() {
            self.waiting.add(Strips::only(self.next.0));
            self.paused = Some(self.next.0);
            self.begin_at_the_top();
        }
    }

    /// Notes what the display is to show, and finds the strips that can differ from it.
    fn take(&mut self, shown: Shown) {
        let old = self.shown.replace(shown);
        if old.is_some_and(|old| shown.is_other_view(&old)) {
            self.decorated = Strips::NONE;
            self.is_decoration = false;
            self.paused = None;
            self.begin_at_the_top();
        }
        let (changed, decorated) = old.map_or((Strips::ALL, Strips::NONE), |old| {
            (shown.changed_since(&old), shown.decoration_since(&old))
        });
        let bars = old.map_or(Bars::NONE, |old| shown.spectrum_since(&old));
        let mut moved = bars.strips();
        if changed == Strips::ALL || !shown.has_spectrum() {
            self.plotted = Strips::NONE;
            self.moved_bars = Bars::NONE;
        } else {
            let mut plotted = moved;
            plotted.remove_all(self.waiting);
            self.plotted.add(plotted);
            self.moved_bars.add(&bars, self.plotted);
            let mut others = self.plotted;
            others.keep(changed);
            self.moved_bars.add(&Bars::ALL, others);
        }
        moved.add(changed);
        self.waiting.add(moved);
        self.decorated.add(decorated);
        if !old.is_some_and(|old| shown.has_same_curves(&old)) {
            self.curves.forget();
        }
        if moved.contains(self.next.0) || decorated.contains(self.next.0) {
            self.shape = 0;
        }
    }

    const fn has_begun(&self) -> bool {
        self.found.is_some() || self.shape > 0
    }

    const fn begin_at_the_top(&mut self) {
        self.next = (0, 0);
        self.found = None;
        self.shape = 0;
    }

    /// Stops in the middle of the decoration, if a step has begun it.
    const fn put_decoration_off(&mut self) {
        if self.is_decoration {
            self.decorated.add(Strips::only(self.next.0));
            self.interrupted = self.next;
            self.is_decoration = false;
            self.begin_at_the_top();
        }
    }

    /// Returns the next strip to look at, from `first` on. The decoration goes on from the
    /// top, because it can begin in the middle.
    fn strip_from(&self, first: usize) -> Option<usize> {
        if self.is_decoration {
            let strips = self.decorated;
            strips.next(first).or_else(|| strips.next(0))
        } else {
            self.waiting.next(first)
        }
    }

    /// Goes on until the cycles of a step are used up. A picture can interrupt the decoration
    /// after each step, and the search is lost then. A step of the decoration that has found
    /// something therefore also draws it.
    fn go_on(&mut self, draw: impl Fn(&mut Canvas<'_>), show: impl FnOnce(Region<'_>)) -> bool {
        let mut cycles = CYCLES;
        let mut show = Some(show);
        loop {
            let is_complete = match self.found {
                Some(_) if show.is_none() => return false,
                Some(new) => self.draw_found(new, &draw, &mut show, &mut cycles),
                None => self.find_change(&draw, &mut cycles),
            };
            if is_complete || self.shape > 0 {
                return is_complete;
            }
            if cycles < ENOUGH_CYCLES {
                if !self.is_decoration || self.found.is_none() || show.is_none() {
                    return false;
                }
                cycles = CYCLES;
            }
        }
    }

    fn find_change(&mut self, draw: &impl Fn(&mut Canvas<'_>), cycles: &mut u32) -> bool {
        if self.shape == 0 {
            let Some(strip) = self.strip_from(self.next.0) else {
                self.next = (0, 0);
                return true;
            };
            if strip != self.next.0 {
                self.next = (strip, 0);
            }
            self.waiting.remove(strip);
            self.decorated.remove(strip);
            self.searched = [0; TILES];
            self.plotted_columns = None;
            if self.plotted.contains(strip) && !self.is_decoration {
                self.plotted.remove(strip);
                let columns = self.moved_bars.take(strip);
                self.plotted_columns = Some(columns);
                self.found = Some([None; TILES]);
                return false;
            }
        }
        let (strip, first) = self.next;
        let canvas = Canvas::keys(&mut self.searched, top_of(strip).cast_signed());
        let mut canvas = canvas
            .limited(self.shape, *cycles)
            .with_curves(&mut self.curves);
        draw(&mut canvas);
        *cycles = canvas.cycles_left().saturating_sub(PASS_CYCLES);
        self.shape = canvas.rest().unwrap_or(0);
        if self.shape > 0 {
            return false;
        }
        let new = self.searched.map(Some);
        let old = self.keys.get(strip);
        let tile = |first| old.and_then(|old| changed_tile(old, &new, first));
        let Some(tile) = tile(first).or_else(|| tile(0)) else {
            return self.leave_strip();
        };
        self.next = (strip, tile);
        self.begun = tile;
        self.found = Some(new);
        false
    }

    /// Draws the next region of a strip whose keys are known. The decoration can begin in the
    /// middle of a strip. What changed before that waits until the other strips had their turn.
    ///
    /// Of a strip in which only the spectrum has moved, this draws the columns of its bars. The
    /// next search there finds a change in each tile, because no keys belong to what the display
    /// shows then.
    fn draw_found(
        &mut self,
        new: [Option<u32>; TILES],
        draw: &impl Fn(&mut Canvas<'_>),
        show: &mut Option<impl FnOnce(Region<'_>)>,
        cycles: &mut u32,
    ) -> bool {
        let (strip, start) = self.next;
        let Some(old) = self.keys.get_mut(strip) else {
            return self.leave_strip();
        };
        let end = end_of_part(old, &new, start);
        let top = top_of(strip);
        let plotted = self.plotted_columns.clone();
        let part = plotted
            .clone()
            .unwrap_or(start * TILE_WIDTH..end * TILE_WIDTH);
        let columns = coordinate(part.start)..coordinate(part.end);
        let mut canvas = Canvas::part(
            &mut self.pixels,
            &mut self.shapes,
            top.cast_signed(),
            (columns.start.cast_signed(), columns.end.cast_signed()),
        )
        .limited(self.shape, *cycles)
        .with_curves(&mut self.curves);
        draw(&mut canvas);
        *cycles = canvas.cycles_left().saturating_sub(PASS_CYCLES);
        self.shape = canvas.rest().unwrap_or(0);
        if self.shape > 0 {
            return false;
        }
        let next = changed_tile(old, &new, end);
        let goes_on = |end| !self.is_decoration && changed_tile(old, &new, end) == Some(end);
        let mut end_of_region = end;
        while plotted.is_none() && goes_on(end_of_region) {
            end_of_region = end_of_part(old, &new, end_of_region);
        }
        let region = plotted
            .clone()
            .unwrap_or(self.begun * TILE_WIDTH..end_of_region * TILE_WIDTH);
        copy(&self.pixels, part, &region, &mut self.bytes);
        if plotted.is_none() && end < end_of_region {
            self.next = (strip, end);
            *cycles = 0;
            return false;
        }
        let start = self.begun;
        if let Some(show) = show.take() {
            show(Region {
                x: coordinate(region.start),
                y: top,
                width: coordinate(region.len()),
                bytes: self
                    .bytes
                    .get(..region.len() * ROWS * 2)
                    .unwrap_or_default(),
            });
        }
        if plotted.is_some() {
            *old = [None; TILES];
            return self.leave_strip();
        }
        let is_current = !self.waiting.contains(strip) && !self.decorated.contains(strip);
        for (old, new) in old.iter_mut().zip(new).take(end).skip(start) {
            *old = new.filter(|_| is_current);
        }
        if let Some(tile) = next {
            self.next = (strip, tile);
            self.begun = tile;
            return false;
        }
        if self.is_decoration && changed_tile(old, &new, 0).is_some() {
            self.decorated.add(Strips::only(strip));
        }
        self.leave_strip()
    }

    fn leave_strip(&mut self) -> bool {
        self.found = None;
        let next = self.strip_from(self.next.0 + 1);
        self.next = (next.unwrap_or(0), 0);
        next.is_none()
    }
}

fn coordinate(pixels: usize) -> u16 {
    u16::try_from(pixels).unwrap_or(SIZE)
}

fn top_of(strip: usize) -> u16 {
    coordinate(strip * ROWS)
}

/// Returns the first tile from `first` on whose key is another one.
fn changed_tile(
    old: &[Option<u32>; TILES],
    new: &[Option<u32>; TILES],
    first: usize,
) -> Option<usize> {
    let mut tiles = old.iter().zip(new).enumerate().skip(first);
    tiles
        .find(|(_, (old, new))| old != new)
        .map(|(tile, _)| tile)
}

/// Returns the end of the part of a strip that a step draws from the tile `start` on.
fn end_of_part(old: &[Option<u32>; TILES], new: &[Option<u32>; TILES], start: usize) -> usize {
    (start..TILES.min(start + PART))
        .rfind(|tile| old.get(*tile) != new.get(*tile))
        .map_or(start + 1, |last| last + 1)
}

/// Copies some columns to their place in the bytes of a region that holds them.
fn copy(pixels: &Pixels, columns: Range<usize>, region: &Range<usize>, bytes: &mut [u8]) {
    let (places, _) = bytes.as_chunks_mut::<2>();
    let first = columns.start - region.start;
    for (row, places) in pixels
        .iter()
        .zip(places.chunks_exact_mut(region.len().max(1)))
    {
        let row = row.get(columns.clone()).unwrap_or_default();
        for (pixel, place) in row.iter().zip(places.iter_mut().skip(first)) {
            *place = pixel.to_be_bytes();
        }
    }
}
