use core::ops::Range;

use crate::{
    curves::{Curves, Layer, Marks, Name, POINTS, Rows},
    keys::{self, Keys, Shape},
    packed::{self, Frame, Unpacked},
};

/// The width of the display in pixels.
pub const WIDTH: usize = 240;
/// The number of rows that a [`Canvas`] holds.
pub const ROWS: usize = 8;

/// The pixels of a [`Canvas`], row by row, each as 5 bits of red, 6 of green, and 5
/// of blue.
pub type Pixels = [[u16; WIDTH]; ROWS];

/// The weight that covers a pixel fully.
const SOLID: u16 = 256;

/// A colour with 8 bits for each of red, green, and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour {
    red: u8,
    green: u8,
    blue: u8,
}

impl Colour {
    /// Creates a colour.
    #[must_use]
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Returns this colour with a part of another one, from 0 to 256 for all of it.
    #[must_use]
    pub const fn mixed(self, other: Self, part: u16) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a mean of two bytes is a byte"
        )]
        const fn mix(from: u8, to: u8, part: u16) -> u8 {
            let part = if part > SOLID { SOLID } else { part };
            let sum = from as u32 * (SOLID - part) as u32 + to as u32 * part as u32;
            (sum >> 8) as u8
        }
        Self {
            red: mix(self.red, other.red, part),
            green: mix(self.green, other.green, part),
            blue: mix(self.blue, other.blue, part),
        }
    }

    /// Returns 5 bits of red, 6 bits of green, and 5 bits of blue.
    pub(crate) const fn to_pixel(self) -> u16 {
        const fn nearest(channel: u8, steps: u16) -> u16 {
            (channel as u16 * steps + 127) / 255
        }
        nearest(self.red, 31) << 11 | nearest(self.green, 63) << 5 | nearest(self.blue, 31)
    }

    /// Returns the three channels as one number of 24 bits.
    pub(crate) const fn bits(self) -> u32 {
        (self.red as u32) << 16 | (self.green as u32) << 8 | self.blue as u32
    }

    pub(crate) const fn from_pixel(pixel: u16) -> Self {
        let red = (pixel >> 11) as u8;
        let green = (pixel >> 5 & 0x3f) as u8;
        let blue = (pixel & 0x1f) as u8;
        Self {
            red: red << 3 | red >> 2,
            green: green << 2 | green >> 4,
            blue: blue << 3 | blue >> 2,
        }
    }
}

/// A rectangle, which may reach past the edges of the display.
#[expect(
    clippy::exhaustive_structs,
    reason = "a rectangle has no other properties"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The column of the left edge.
    pub x: i16,
    /// The row of the upper edge.
    pub y: i16,
    /// The number of columns.
    pub width: i16,
    /// The number of rows.
    pub height: i16,
}

impl Area {
    /// Creates an area.
    #[must_use]
    pub const fn new(x: i16, y: i16, width: i16, height: i16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns the area without a border of this thickness.
    #[must_use]
    pub const fn inset(self, border: i16) -> Self {
        Self::new(
            self.x + border,
            self.y + border,
            self.width - 2 * border,
            self.height - 2 * border,
        )
    }
}

/// The largest radius of a corner.
const MOST_RADIUS: i16 = 20;

/// The weights of the pixels of a corner for each radius from 1 on, row by row. The largest
/// number stands for [`SOLID`].
static CORNERS: [u8; corner_start(MOST_RADIUS + 1)] = {
    let mut corners = [0; corner_start(MOST_RADIUS + 1)];
    let mut radius = 1;
    while radius <= MOST_RADIUS {
        let mut place = 0;
        while place < radius * radius {
            let start = corner_start(radius);
            corners[start + place.unsigned_abs() as usize] =
                corner_weight(radius, place % radius, place / radius);
            place += 1;
        }
        radius += 1;
    }
    corners
};

/// The place of the first weight for each radius. A division by 6 at run time would take a
/// product of 64 bits, which can fail on the chip.
static CORNER_STARTS: [usize; MOST_RADIUS.unsigned_abs() as usize + 1] = {
    let mut starts = [0; MOST_RADIUS.unsigned_abs() as usize + 1];
    let mut radius = 1;
    while radius <= MOST_RADIUS {
        starts[radius.unsigned_abs() as usize] = corner_start(radius);
        radius += 1;
    }
    starts
};

/// Computes the place of the first weight for a radius above 0.
const fn corner_start(radius: i16) -> usize {
    let radius = radius.unsigned_abs() as usize;
    (radius - 1) * radius * (2 * radius - 1) / 6
}

/// Computes how much of a pixel lies inside a corner. `x` and `y` are its distances from the
/// edges, which are less than the radius.
const fn corner_weight(radius: i16, x: i16, y: i16) -> u8 {
    const fn distance(radius: i16, place: i16) -> u32 {
        (2 * (radius - place) - 1).unsigned_abs() as u32 * 128
    }
    let (x, y) = (distance(radius, x), distance(radius, y));
    let from_centre = x * x + y * y;
    let end = radius.unsigned_abs() as u32 * 256 + 128;
    let inside = end.saturating_sub(from_centre.isqrt());
    if from_centre >= end * end {
        0
    } else if inside >= u8::MAX as u32 {
        u8::MAX
    } else {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the branch above takes the larger numbers"
        )]
        let weight = inside as u8;
        weight
    }
}

/// The weights of a row of pixels that begins at an edge.
#[derive(Clone, Copy, Debug)]
struct CornerRow(&'static [u8]);

impl CornerRow {
    /// Returns the row of a corner with this distance from the upper or the lower edge. It is
    /// empty behind the corner.
    fn new(radius: i16, from_edge: i16) -> Self {
        if from_edge < 0 || from_edge >= radius {
            return Self(&[]);
        }
        let width = usize::from(radius.unsigned_abs());
        let start = CORNER_STARTS.get(width).copied().unwrap_or_default()
            + usize::from((from_edge * radius).unsigned_abs());
        Self(CORNERS.get(start..start + width).unwrap_or_default())
    }

    /// Returns how much of a pixel lies inside, from 0 to [`SOLID`]. `place` is its distance
    /// from the edge at which the row begins.
    fn weight(self, place: i16) -> u16 {
        match self.0.get(usize::from(place.unsigned_abs())) {
            None | Some(&u8::MAX) => SOLID,
            Some(weight) => (*weight).into(),
        }
    }
}

/// A shape with 4 bits of coverage for each pixel, which is one of [`shapes`](crate::shapes).
#[derive(Debug)]
pub struct Icon {
    shape: u16,
}

impl Icon {
    pub(crate) const fn new(shape: u16) -> Self {
        Self { shape }
    }

    #[cfg(test)]
    pub(crate) const fn shape(&self) -> u16 {
        self.shape
    }
}

/// The colours of a [`Sprite`], of which each pixel has one.
#[derive(Debug)]
pub struct Palette([u16; 16]);

impl Palette {
    /// Creates a palette. The pixels with the number 1 get the first colour, and those with
    /// the number 0 are transparent. More than 15 colours do not compile.
    #[must_use]
    pub const fn new<const COLOURS: usize>(colours: &[Colour; COLOURS]) -> Self {
        const { assert!(COLOURS < 16, "a number has 4 bits") };
        let mut pixels = [0; 16];
        let mut number = 1;
        while number <= colours.len() {
            pixels[number] = colours[number - 1].to_pixel();
            number += 1;
        }
        Self(pixels)
    }
}

/// A picture with 4 bits for each pixel, which are the number of its colour.
#[derive(Debug)]
pub struct Sprite {
    width: usize,
    palette: &'static Palette,
    numbers: &'static [u8],
}

impl Sprite {
    /// Creates a picture.
    ///
    /// A byte holds two pixels, with the left one in the higher bits, and each row
    /// starts with a new byte.
    ///
    /// # Panics
    ///
    /// Panics if `width` is 0 or the last row is not complete. In a static, this is an error
    /// of the compiler.
    #[must_use]
    pub const fn new(width: usize, palette: &'static Palette, numbers: &'static [u8]) -> Self {
        assert!(
            width > 0 && numbers.len().is_multiple_of(width.div_ceil(2)),
            "each row has as many bytes as its pixels need"
        );
        Self {
            width,
            palette,
            numbers,
        }
    }
}

/// The characters of one size, which follow each other in ASCII and in
/// [`shapes`](crate::shapes).
#[derive(Debug)]
pub struct Font {
    first: u8,
    shape: u16,
    count: u8,
}

impl Font {
    /// Creates a font whose first character has the ASCII code `first` and the number `shape`.
    pub(crate) const fn new(first: u8, shape: u16, count: u8) -> Self {
        Self {
            first,
            shape,
            count,
        }
    }

    /// Returns the width of a text in pixels.
    #[must_use]
    pub fn width(&self, text: &str) -> i16 {
        self.shapes_of(text)
            .map(|shape| Frame::of_shape(shape).advance)
            .sum()
    }

    /// Returns the characters of a text without those that the font does not have.
    fn shapes_of(&self, text: &str) -> impl Iterator<Item = u16> {
        let Self {
            first,
            shape,
            count,
        } = *self;
        text.bytes()
            .filter_map(move |byte| byte.checked_sub(first).filter(|place| *place < count))
            .map(move |place| shape + u16::from(place))
    }
}

/// What a [`Canvas`] does with a shape.
#[derive(Debug)]
enum Target<'target> {
    /// Draws it, with the unpacked shapes for icons and characters.
    Pixels(&'target mut Pixels, &'target mut Unpacked),
    /// Only adds it to the keys of the tiles that it touches.
    Keys(&'target mut Keys),
}

/// The shapes that a canvas takes, so that a long picture can be drawn in parts.
#[derive(Clone, Copy, Debug)]
struct Limit {
    /// The place of the next shape: the number of its part in the higher 16 bits, and its
    /// number in the part. Only shapes that touch the canvas count.
    next: u32,
    /// The place of the first shape that is drawn.
    first: u32,
    /// The estimated cycles that are left. The shape that begins last can exceed them.
    cycles: u32,
    /// Whether [`next`](Self::next) lies after [`first`](Self::first), so that the canvas
    /// may stop.
    has_progress: bool,
    /// Whether a shape found no cycles left. All later ones are left out too.
    is_full: bool,
    /// Whether another canvas goes on with the shapes that this one leaves out.
    is_set: bool,
}

impl Limit {
    const NONE: Self = Self {
        next: 0,
        first: 0,
        cycles: u32::MAX,
        has_progress: false,
        is_full: false,
        is_set: false,
    };
    /// The distance between the places of two parts.
    const PART: u32 = 1 << 16;
}

/// The estimated cycles of a shape for a row, and for each of its pixels.
type Effort = (u32, u32);

/// Whole rows get one colour.
const COPIED: Effort = (60, 2);
/// Rows are blended with one weight.
const EVEN: Effort = (1_500, 10);
/// Each pixel has a weight of its own.
const SINGLE: Effort = (200, 45);
/// Each pixel has a colour of its own.
const COLOURED: Effort = (100, 12);

/// Eight rows of the display. Each function draws the part of its shape that lies in
/// them.
///
/// Whoever draws calls the same functions in the same order for the same content, because
/// a picture first lets them find the parts that changed.
#[derive(Debug)]
pub struct Canvas<'pixels> {
    target: Target<'pixels>,
    top: i16,
    /// The first column that is drawn, and the one after the last.
    columns: (i16, i16),
    limit: Limit,
    curves: Option<&'pixels mut Curves>,
    /// The last curve that the content asked for.
    curve: Option<Name>,
}

impl<'pixels> Canvas<'pixels> {
    /// The number of rows, as a coordinate.
    pub const HEIGHT: i16 = 8;

    /// Creates a canvas whose first row is the row `top` of the display.
    #[must_use]
    pub const fn new(pixels: &'pixels mut Pixels, shapes: &'pixels mut Unpacked, top: i16) -> Self {
        Self::part(pixels, shapes, top, (0, 240))
    }

    /// Creates a canvas that changes only the columns from the first one up to the
    /// second.
    #[must_use]
    pub const fn part(
        pixels: &'pixels mut Pixels,
        shapes: &'pixels mut Unpacked,
        top: i16,
        columns: (i16, i16),
    ) -> Self {
        Self {
            target: Target::Pixels(pixels, shapes),
            top,
            columns,
            limit: Limit::NONE,
            curves: None,
            curve: None,
        }
    }

    /// Creates a canvas that draws nothing and adds each shape to the keys of its tiles.
    #[must_use]
    pub const fn keys(keys: &'pixels mut Keys, top: i16) -> Self {
        Self {
            target: Target::Keys(keys),
            top,
            columns: (0, 240),
            limit: Limit::NONE,
            curves: None,
            curve: None,
        }
    }

    /// Leaves out the shapes before the place `first`, and those after this many cycles,
    /// which are an estimate. The place 0 is the beginning.
    ///
    /// The same calls on canvases with the same rows and columns, each of which begins with
    /// the [`rest`](Self::rest) of the one before, draw the whole content.
    #[must_use]
    pub const fn limited(mut self, first: u32, cycles: u32) -> Self {
        self.limit = Limit {
            next: 0,
            first,
            cycles,
            has_progress: false,
            is_full: false,
            is_set: true,
        };
        self
    }

    /// Takes the curves that the content has in common with an earlier canvas from `curves`,
    /// and adds the others to them.
    #[must_use]
    pub const fn with_curves(mut self, curves: &'pixels mut Curves) -> Self {
        self.curves = Some(curves);
        self
    }

    /// Draws a curve in an area as a part of its own, with its layers above each other.
    ///
    /// `compute` takes this many cycles. It has to give the rows for the whole area, because
    /// other strips use them too. Curves with the same area follow each other directly, or a
    /// later one would get the rows of the first.
    pub fn curve(
        &mut self,
        area: Area,
        layers: &[Layer],
        cycles: u32,
        compute: impl FnOnce(&mut Rows),
    ) {
        if self.begin_curve(area, layers, cycles) {
            let mut rows = [0; POINTS];
            compute(&mut rows);
            self.end_curve(area, &rows, layers, cycles);
        }
    }

    /// Does the first half of [`curve`](Self::curve). Returns whether the caller has to compute
    /// the rows and to give them to [`end_curve`](Self::end_curve) before it draws anything
    /// else. The two halves save space where many pictures compute curves.
    #[inline(never)]
    pub fn begin_curve(&mut self, area: Area, layers: &[Layer], cycles: u32) -> bool {
        let Some((name, is_known)) = self.find_curve(area, layers, cycles) else {
            return false;
        };
        let mut curves = self.curves.take();
        if let Some(rows) = curves.as_mut().filter(|_| is_known) {
            self.layers(area, rows.place(name), layers);
        }
        self.curves = curves;
        !is_known
    }

    /// Keeps the rows of a curve that [`begin_curve`](Self::begin_curve) asked for, and draws
    /// it with the same layers. After a long one, the step ends, and the next one draws it.
    #[inline(never)]
    pub fn end_curve(&mut self, area: Area, rows: &Rows, layers: &[Layer], cycles: u32) {
        /// The estimated cycles from which a curve is long.
        const LONG: u32 = 50_000;
        if let (Some(curves), Some(name)) = (&mut self.curves, self.curve) {
            *curves.place(name) = *rows;
            if cycles >= LONG && self.limit.is_set {
                self.limit.is_full = true;
                return;
            }
        }
        self.layers(area, rows, layers);
    }

    /// Counts a curve and gives it a part. Returns its name and whether its rows are known, or
    /// `None` if this canvas does not draw the curve.
    fn find_curve(&mut self, area: Area, layers: &[Layer], cycles: u32) -> Option<(Name, bool)> {
        /// The estimated cycles to take a curve that is known.
        const KNOWN: u32 = 1_000;
        let number = match self.curve {
            Some((last, number)) if last == area => number.wrapping_add(1),
            _ => 0,
        };
        let name = (area, number);
        self.curve = Some(name);
        let whole = (area.y * 16, (area.y + area.height) * 16);
        let mut reaches = layers.iter().map(|layer| layer.reach(area, whole));
        if !reaches.any(|reach| self.touches(reach)) {
            return None;
        }
        let is_known = self.curves.as_ref().is_some_and(|curves| curves.has(name));
        self.begin_part(if is_known { KNOWN } else { cycles })
            .then_some((name, is_known))
    }

    /// Begins a part with marks on a curve, and returns their places. `compute` takes this many
    /// cycles, and only the first canvas that shares the curves calls it. A content has such a
    /// part once at most.
    pub fn marks(&mut self, cycles: u32, compute: impl FnOnce() -> Marks) -> Option<Marks> {
        /// The estimated cycles to take marks that are known.
        const KNOWN: u32 = 500;
        let known = self.curves.as_ref().and_then(|curves| curves.marks);
        if !self.begin_part(if known.is_some() { KNOWN } else { cycles }) {
            return None;
        }
        let marks = known.unwrap_or_else(compute);
        if let Some(curves) = &mut self.curves {
            curves.marks = Some(marks);
        }
        Some(marks)
    }

    #[inline(never)]
    fn layers(&mut self, area: Area, rows: &Rows, layers: &[Layer]) {
        /// The estimated cycles of a column that is only counted, and of one that is drawn.
        const COLUMN: (u32, u32) = (40, 120);
        /// The estimated cycles of a layer for a row, and for each of its pixels.
        const FILLED: Effort = (100, 8);
        const LINE: Effort = (100, 2);
        let columns = self.columns_of(area.x..area.x + area.width);
        let first = usize::from((columns.start - area.x).unsigned_abs());
        let near = rows.get(first..).unwrap_or_default();
        let near = near.get(..columns.len() + 2).unwrap_or(near);
        let ends = near
            .iter()
            .fold((i16::MAX, i16::MIN), |(highest, lowest), row| {
                (highest.min(*row), lowest.max(*row))
            });
        let drawn = Area::new(
            columns.start,
            area.y,
            columns.end - columns.start,
            area.height,
        );
        if near.len() < 3 {
            return;
        }
        for layer in layers {
            let effort = match layer {
                Layer::Below(_) | Layer::BothSides(_) => FILLED,
                Layer::Line(..) => LINE,
            };
            if !self.takes(layer.reach(drawn, ends), effort) {
                continue;
            }
            let bottom = (area.y + area.height) * 16;
            let (x, top, colour) = (columns.start, self.top, layer.colour());
            let lines = near.array_windows();
            match *layer {
                Layer::Below(_) | Layer::BothSides(_) => {
                    let mirrored = i16::from(matches!(layer, Layer::BothSides(_)));
                    let lines = lines.map(|[_, row, _]| {
                        in_strip((*row, bottom + mirrored * (bottom - row)), top)
                    });
                    self.draw_lines(x, lines, colour);
                }
                Layer::Line(half, _) => {
                    let (above, below) = (top * 16 - half, (top + Self::HEIGHT) * 16 + half);
                    let first = near.first().copied().unwrap_or_default();
                    let mut pairs = near.array_windows().map(|[left, right]| {
                        if left < right {
                            (*left, *right)
                        } else {
                            (*right, *left)
                        }
                    });
                    let (mut upper, mut lower) = pairs.next().unwrap_or((first, first));
                    let lines = pairs.map(|(next_upper, next_lower)| {
                        let ends = (upper.min(next_upper), lower.max(next_lower));
                        (upper, lower) = (next_upper, next_lower);
                        if ends.0 >= below || ends.1 <= above {
                            return (0, 0);
                        }
                        in_strip((ends.0 - half, ends.1 + half), top)
                    });
                    self.draw_lines(x, lines, colour);
                }
            }
            let cycles = match self.target {
                Target::Keys(_) => COLUMN.0,
                Target::Pixels(..) => COLUMN.1,
            };
            self.spend(cycles * u32::from(drawn.width.unsigned_abs()));
        }
    }

    /// Draws vertical lines side by side from the column `x` on, whose ends are in sixteenths
    /// of a pixel below the top of the strip.
    fn draw_lines(&mut self, x: i16, lines: impl Iterator<Item = (i16, i16)>, colour: Colour) {
        match &mut self.target {
            Target::Keys(keys) => keys::add_lines(keys, x, lines, colour),
            Target::Pixels(pixels, _) => draw_lines(pixels, x, lines, colour),
        }
    }

    /// Begins a part of the content, which takes this many cycles beside its shapes.
    /// Returns whether any shape before the next part is still to be drawn. Otherwise the
    /// caller can leave out the work for the part, as long as no other part begins in it.
    ///
    /// The part is left for later if it would take all cycles that are left. So the first
    /// shape of a part that begins is always drawn, and the work for it is not lost.
    pub const fn begin_part(&mut self, cycles: u32) -> bool {
        let limit = &mut self.limit;
        if limit.is_full {
            return false;
        }
        limit.next = (limit.next / Limit::PART + 1) * Limit::PART;
        if limit.next / Limit::PART < limit.first / Limit::PART {
            return false;
        }
        limit.has_progress |= limit.next > limit.first;
        limit.is_full = limit.cycles <= cycles && limit.has_progress;
        limit.cycles = limit.cycles.saturating_sub(cycles);
        !limit.is_full
    }

    /// Returns the place of the first shape for which no cycles were left, or `None` if there
    /// is none.
    #[must_use]
    pub const fn rest(&self) -> Option<u32> {
        if self.limit.is_full {
            Some(self.limit.next)
        } else {
            None
        }
    }

    /// Returns whether all further shapes are left out, so the caller need not compute
    /// them.
    #[must_use]
    pub const fn is_full(&self) -> bool {
        self.limit.is_full
    }

    /// Returns the estimated cycles that are left.
    #[must_use]
    pub const fn cycles_left(&self) -> u32 {
        self.limit.cycles
    }

    /// Takes estimated cycles off as [`spend`](Self::spend) does: the first number if the canvas only
    /// finds keys, and the second one if it draws.
    pub const fn spend_either(&mut self, (to_search, to_draw): (u32, u32)) {
        self.spend(match self.target {
            Target::Keys(_) => to_search,
            Target::Pixels(..) => to_draw,
        });
    }

    /// Takes estimated cycles off for work beside the shapes. The next shape may then be
    /// left for later.
    pub const fn spend(&mut self, cycles: u32) {
        self.limit.cycles = self.limit.cycles.saturating_sub(cycles);
    }

    /// Counts a shape that touches the canvas. Returns whether it is drawn now.
    fn takes(&mut self, area: Area, effort: Effort) -> bool {
        const FIXED: u32 = 900;
        const KEY_COLUMN: u32 = 5;
        if self.limit.is_full || !self.touches(area) {
            return false;
        }
        if self.limit.next < self.limit.first {
            self.limit.next += 1;
            return false;
        }
        if self.limit.cycles == 0 && self.limit.has_progress {
            self.limit.is_full = true;
            return false;
        }
        self.limit.has_progress = true;
        self.limit.next += 1;
        let size = |range: Range<i16>| u32::try_from(range.len()).unwrap_or_default();
        let width = size(self.columns_of(area.x..area.x + area.width));
        let cycles = match self.target {
            Target::Pixels(..) => {
                let (row, pixel) = effort;
                size(self.rows_of(area)) * (row + width * pixel)
            }
            Target::Keys(_) => width * KEY_COLUMN,
        };
        self.limit.cycles = self.limit.cycles.saturating_sub(FIXED + cycles);
        true
    }

    /// Adds the soft corners of a shape to its effort, if they lie on the canvas.
    fn with_corners(&self, area: Area, radius: i16, (row, pixel): Effort) -> Effort {
        const CORNER_PIXEL: u32 = 120;
        let has_corners =
            self.shows(area.y, radius) || self.shows(area.y + area.height - radius, radius);
        let corners = if has_corners {
            radius.unsigned_abs().into()
        } else {
            0
        };
        (row + CORNER_PIXEL * corners, pixel)
    }

    /// Returns the first row of the display that lies on the canvas.
    #[must_use]
    pub const fn top(&self) -> i16 {
        self.top
    }

    /// Returns whether the canvas has only columns of an area, and rows of it.
    #[must_use]
    pub const fn is_inside(&self, area: Area) -> bool {
        self.columns.0 >= area.x
            && self.columns.1 <= area.x + area.width
            && self.shows(area.y, area.height)
    }

    /// Returns whether any of `height` rows from `y` on lies on the canvas.
    #[must_use]
    pub const fn shows(&self, y: i16, height: i16) -> bool {
        y < self.top + Self::HEIGHT && y + height > self.top
    }

    /// Returns whether any pixel of an area lies in the rows and the columns that are
    /// drawn.
    #[must_use]
    pub const fn touches(&self, area: Area) -> bool {
        self.shows(area.y, area.height)
            && area.x < self.columns.1
            && area.x + area.width > self.columns.0
    }

    /// Fills the whole canvas.
    pub fn clear(&mut self, colour: Colour) {
        let area = Area::new(0, self.top, 240, Self::HEIGHT);
        if !self.takes(area, COPIED) {
            return;
        }
        match &mut self.target {
            Target::Pixels(..) => self.fill_pixels(area, colour),
            Target::Keys(keys) => {
                keys::add_area(keys, self.top, (Shape::Clear, colour), area, (1, 0, 0));
            }
        }
    }

    /// Fills a rectangle with sharp corners.
    pub fn fill(&mut self, area: Area, colour: Colour) {
        if !self.takes(area, COPIED) {
            return;
        }
        match &mut self.target {
            Target::Pixels(..) => self.fill_pixels(area, colour),
            Target::Keys(keys) => {
                keys::add_area(keys, self.top, (Shape::Rounded, colour), area, (1, 0, 0));
            }
        }
    }

    /// Fills a rectangle with vertical stripes from the left to the right. Each one ends
    /// before its column, but at the end of the one before or later, and in the rectangle.
    ///
    /// This is one shape, so it takes less time than a [`fill`](Self::fill) for each stripe.
    /// The number of stripes is limited before the multiplication, because a saturating one
    /// would take a product of 64 bits, which can fail on the chip.
    pub fn stripes(&mut self, area: Area, stripes: &[(i16, Colour)]) {
        const STRIPE: u32 = 250;
        let count = u32::try_from(stripes.len()).unwrap_or(u32::MAX);
        if !self.takes(area, COPIED) {
            return;
        }
        self.spend(count.min(const { u32::MAX / STRIPE }) * STRIPE);
        let mut left = area.x;
        let rows = self.rows_of(area);
        let first = Area::new(area.x, rows.start, area.width, 1);
        for (end, colour) in stripes {
            let end = (*end).min(area.x + area.width).max(left);
            match &mut self.target {
                Target::Pixels(..) => {
                    self.fill_pixels(
                        Area {
                            x: left,
                            width: end - left,
                            ..first
                        },
                        *colour,
                    );
                }
                Target::Keys(keys) => {
                    let area = Area {
                        x: left,
                        width: end - left,
                        ..area
                    };
                    keys::add_area(keys, self.top, (Shape::Rounded, *colour), area, (1, 0, 0));
                }
            }
            left = end;
        }
        let columns = places::<WIDTH>(self.columns_of(area.x..left));
        let rows = places::<ROWS>(rows.start - self.top..rows.end - self.top);
        if let Target::Pixels(pixels, _) = &mut self.target
            && let Some([first, others @ ..]) = pixels.get_mut(rows)
            && let Some(first) = first.get(columns.clone())
        {
            for row in others {
                if let Some(row) = row.get_mut(columns.clone()) {
                    row.copy_from_slice(first);
                }
            }
        }
    }

    fn fill_pixels(&mut self, area: Area, colour: Colour) {
        let rows = self.rows_of(area);
        let columns = self.columns_of(area.x..area.x + area.width);
        let Target::Pixels(pixels, _) = &mut self.target else {
            return;
        };
        let rows = places::<ROWS>(rows.start - self.top..rows.end - self.top);
        let columns = places::<WIDTH>(columns);
        let pixel = colour.to_pixel();
        for row in pixels.get_mut(rows).unwrap_or_default() {
            fill(row.get_mut(columns.clone()).unwrap_or_default(), pixel);
        }
    }

    /// Fills a rectangle whose corners have this radius, which is at most 20 pixels.
    pub fn rounded(&mut self, area: Area, radius: i16, colour: Colour) {
        let most = MOST_RADIUS.min(area.width / 2).min(area.height / 2);
        let radius = radius.min(most);
        if !self.takes(area, self.with_corners(area, radius, COPIED)) {
            return;
        }
        if let Target::Keys(keys) = &mut self.target {
            keys::add_area(
                keys,
                self.top,
                (Shape::Rounded, colour),
                area,
                (1, radius, keys::pair(radius, 0)),
            );
            return;
        }
        self.fill_pixels(
            Area::new(
                area.x,
                area.y + radius,
                area.width,
                area.height - 2 * radius,
            ),
            colour,
        );
        let bottom = area.y + area.height;
        let ends = [area.y..area.y + radius, bottom - radius..bottom];
        for y in ends.into_iter().flatten() {
            if !self.shows(y, 1) {
                continue;
            }
            let row = CornerRow::new(radius, (y - area.y).min(bottom - 1 - y));
            let mut soft = 0;
            loop {
                let weight = row.weight(soft);
                if weight == SOLID {
                    break;
                }
                self.blend(area.x + soft, y, colour, weight);
                self.blend(area.x + area.width - 1 - soft, y, colour, weight);
                soft += 1;
            }
            self.fill_pixels(
                Area::new(area.x + soft, y, area.width - 2 * soft, 1),
                colour,
            );
        }
    }

    /// Draws a border inside an area whose corners have this radius, which is at most 20
    /// pixels.
    pub fn frame(&mut self, area: Area, radius: i16, border: i16, colour: Colour) {
        let radius = radius.min(MOST_RADIUS);
        if !self.takes(area, self.with_corners(area, radius, EVEN)) {
            return;
        }
        if let Target::Keys(keys) = &mut self.target {
            add_frame(keys, self.top, area, (radius, border), colour);
            return;
        }
        self.border(area, (radius, border), colour, i16::MAX);
    }

    /// Draws a part of a border, which starts at the top middle and goes clockwise.
    /// Its length is `drawn` pixels.
    pub fn frame_part(
        &mut self,
        area: Area,
        (radius, border): (i16, i16),
        colour: Colour,
        drawn: i16,
    ) {
        let radius = radius.min(MOST_RADIUS);
        if !self.takes(area, self.with_corners(area, radius, SINGLE)) {
            return;
        }
        if let Target::Keys(keys) = &mut self.target {
            add_frame(keys, self.top, area, (radius, border), colour);
            add_drawn(keys, self.top, area, (radius.max(border), border), drawn);
            return;
        }
        self.border(area, (radius, border), colour, drawn);
    }

    /// Draws the first `drawn` pixels of a border.
    fn border(&mut self, area: Area, (radius, border): (i16, i16), colour: Colour, drawn: i16) {
        let Area { width, height, .. } = area;
        let way = Way::around(area);
        for y in self.rows_of(area) {
            let row = y - area.y;
            let from_edge = row.min(height - 1 - row);
            let corner = if from_edge < radius { radius } else { border };
            let corner = corner.max(border).min(width / 2);
            if from_edge < border {
                let ends = if row <= height - 1 - row {
                    way.top(drawn)
                } else {
                    way.bottom(drawn)
                };
                for (first, end) in ends {
                    let (first, end) = (first.max(corner), end.min(width - corner));
                    let columns = self.columns_of(area.x + first..area.x + end.max(first));
                    self.blend_row((columns, y), colour, SOLID);
                }
            }
            let outer = CornerRow::new(radius, from_edge);
            let inner = CornerRow::new(radius - border, from_edge - border);
            for place in 0..corner {
                let mut weight = outer.weight(place);
                if from_edge >= border && place >= border {
                    weight = weight.saturating_sub(inner.weight(place - border));
                }
                if weight == 0 {
                    continue;
                }
                for column in [place, width - 1 - place] {
                    if way.of(column, row) < drawn {
                        self.blend(area.x + column, y, colour, weight);
                    }
                }
            }
        }
    }

    /// Fills a rectangle whose place and size are in sixteenths of a pixel. Pixels at
    /// its edges are covered partly.
    pub fn fine(&mut self, area: Area, colour: Colour) {
        let pixels = |start: i16, size: i16| {
            let end = start + size;
            start.div_euclid(16)..end.div_euclid(16) + i16::from(end.rem_euclid(16) > 0)
        };
        let (columns, rows) = (pixels(area.x, area.width), pixels(area.y, area.height));
        let touched = Area::new(
            columns.start,
            rows.start,
            columns.end - columns.start,
            rows.end - rows.start,
        );
        if !self.takes(touched, EVEN) {
            return;
        }
        if let Target::Keys(keys) = &mut self.target {
            keys::add_area(keys, self.top, (Shape::Fine, colour), area, (16, 0, 0));
            return;
        }
        let covered = |pixel: i16, start: i16, size: i16| {
            let (first, end) = (start.max(pixel * 16), (start + size).min(pixel * 16 + 16));
            (end - first).max(0).unsigned_abs()
        };
        let columns = self.columns_of(columns);
        for y in self.rows_of_range(rows) {
            let row = covered(y, area.y, area.height);
            let mut cover = |columns: Range<i16>, weight: u16| {
                self.blend_row((columns, y), colour, row * weight);
            };
            if columns.len() < 3 {
                for x in columns.clone() {
                    cover(x..x + 1, covered(x, area.x, area.width));
                }
            } else {
                let (first, last) = (columns.start, columns.end - 1);
                cover(first..first + 1, covered(first, area.x, area.width));
                cover(first + 1..last, 16);
                cover(last..last + 1, covered(last, area.x, area.width));
            }
        }
    }

    /// Draws vertical lines side by side, each one pixel wide, from the left edge of `area`
    /// on. Lines or parts of them outside its rows may be left out.
    ///
    /// Each line has an upper and a lower end in sixteenths of a pixel. Pixels at the ends
    /// are covered partly.
    pub fn lines(&mut self, area: Area, lines: impl Iterator<Item = (i16, i16)>, colour: Colour) {
        /// The estimated cycles to compute the ends of a line and to find or draw it.
        const COLUMN: u32 = 130;
        /// Lines next to each other with other ends are drawn one by one.
        const LINES: Effort = (200, 60);
        if !self.takes(area, LINES) {
            return;
        }
        let first = area.x.max(self.columns.0);
        let skipped = usize::from((first - area.x).unsigned_abs());
        let count = usize::try_from(self.columns.1 - first).unwrap_or_default();
        let top = self.top;
        let lines = lines.skip(skipped).take(count);
        self.draw_lines(first, lines.map(|ends| in_strip(ends, top)), colour);
        self.spend(COLUMN * u32::from(area.width.unsigned_abs()));
    }

    /// Draws an icon.
    pub fn icon(&mut self, icon: &Icon, place: (i16, i16), colour: Colour) {
        self.shape(icon.shape, Frame::of_shape(icon.shape), place, colour);
    }

    /// Draws a shape, and unpacks it first if it is new. When the cycles run out on the way, the
    /// next step goes on with the same shape.
    fn shape(&mut self, shape: u16, frame: Frame, (x, y): (i16, i16), colour: Colour) {
        let (x, y) = (x + frame.x, y + frame.y);
        let (width, height) = (frame.width.cast_signed(), frame.height.cast_signed());
        let area = Area::new(x, y, width, height);
        if !self.takes(area, SINGLE) {
            return;
        }
        let (rows, columns) = (self.rows_of(area), self.columns_of(x..x + width));
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let (pixels, shapes) = match &mut self.target {
            Target::Pixels(pixels, shapes) => (pixels, shapes),
            Target::Keys(keys) => {
                keys::add_picture(keys, colour, (x, y - self.top), width, shape);
                return;
            }
        };
        let limit = &mut self.limit;
        let can_wait = limit.is_set && limit.next > 1;
        let cycles = if can_wait { limit.cycles } else { u32::MAX };
        let (is_complete, cycles) = shapes.unpack(shape, frame, cycles);
        limit.cycles = cycles;
        if !is_complete {
            limit.next -= 1;
            limit.is_full = true;
            return;
        }
        let full = colour.to_pixel();
        let bytes = frame.row_bytes().max(1);
        let covered = shapes.rows(shape, frame).chunks_exact(bytes);
        let covered = covered.skip(place(rows.start - y));
        let first = place(rows.start - self.top);
        for (row, covered) in pixels.iter_mut().skip(first).take(rows.len()).zip(covered) {
            let row = row.get_mut(place(columns.start)..place(columns.end));
            let first = place(columns.start - x);
            for (pixel, column) in row.unwrap_or_default().iter_mut().zip(first..) {
                let steps = packed::pixel(covered, column);
                if steps == packed::FULL {
                    *pixel = full;
                } else if steps > 0 {
                    let below = Colour::from_pixel(*pixel);
                    *pixel = below.mixed(colour, u16::from(steps) * 17).to_pixel();
                }
            }
        }
    }

    /// Draws a picture whose upper left corner is at this place. `is_mirrored` turns its left
    /// side to the right.
    ///
    /// The rows above the strip are cut off and not skipped in the iterator, because that
    /// would take a product of 64 bits, which can fail on the chip.
    pub fn sprite(&mut self, sprite: &'static Sprite, (x, y): (i16, i16), is_mirrored: bool) {
        let bytes = sprite.width.div_ceil(2);
        let coordinate = |pixels: usize| i16::try_from(pixels).unwrap_or(i16::MAX);
        let area = Area::new(
            x,
            y,
            coordinate(sprite.width),
            coordinate(sprite.numbers.len() / bytes),
        );
        if !self.takes(area, COLOURED) {
            return;
        }
        let (rows, columns) = (self.rows_of(area), self.columns_of(x..x + area.width));
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let pixels = match &mut self.target {
            Target::Pixels(pixels, _) => pixels,
            Target::Keys(keys) => {
                keys::add_sprite(keys, area, self.top, is_mirrored, sprite);
                return;
            }
        };
        let numbers = sprite
            .numbers
            .get(place(rows.start - y) * bytes..)
            .unwrap_or_default()
            .chunks_exact(bytes);
        let first = place(rows.start - self.top);
        let drawn = places::<WIDTH>(columns.clone());
        for (row, numbers) in pixels.iter_mut().skip(first).take(rows.len()).zip(numbers) {
            let row = row.get_mut(drawn.clone());
            for (pixel, column) in row.unwrap_or_default().iter_mut().zip(columns.start - x..) {
                let column = place(column);
                let column = if is_mirrored {
                    sprite.width - 1 - column
                } else {
                    column
                };
                let pair = numbers[column / 2];
                let number = if column.is_multiple_of(2) {
                    pair >> 4
                } else {
                    pair & 15
                };
                if number > 0 {
                    *pixel = sprite.palette.0[usize::from(number)];
                }
            }
        }
    }

    /// Fills the columns of an area, each from a row of its own down to the lower edge.
    ///
    /// `surface` has the upper row of each column. The uppermost pixel gets the colour
    /// `crest`, and those below it get `colour`. No column begins above the area.
    pub fn ground(&mut self, area: Area, surface: &[u8], crest: Colour, colour: Colour) {
        if !self.takes(area, COLOURED) {
            return;
        }
        let columns = self.columns_of(area.x..area.x + area.width);
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let surface = surface
            .get(place(columns.start - area.x)..)
            .unwrap_or_default();
        let rows = self.rows_of(area);
        let pixels = match &mut self.target {
            Target::Pixels(pixels, _) => pixels,
            Target::Keys(keys) => {
                let rows = (self.top, rows.end - self.top);
                keys::add_ground(keys, columns, rows, surface, (crest, colour));
                return;
            }
        };
        let (crest, below) = (crest.to_pixel(), colour.to_pixel());
        let first = place(rows.start - self.top);
        let columns = places::<WIDTH>(columns);
        for (row, pixels) in rows.zip(pixels.iter_mut().skip(first)) {
            let pixels = pixels.get_mut(columns.clone());
            for (pixel, surface) in pixels.unwrap_or_default().iter_mut().zip(surface) {
                let surface = i16::from(*surface);
                if row > surface {
                    *pixel = below;
                } else if row == surface {
                    *pixel = crest;
                }
            }
        }
    }

    /// Fills bars of 4 columns side by side, each from its upper row down to the lower edge of the
    /// area.
    ///
    /// The upper row of a bar has the colour `crest`. A bar whose upper row is below the area is
    /// empty.
    pub fn bars(&mut self, area: Area, tops: &[u8], (crest, colour): (Colour, Colour)) {
        const BAR: i16 = 4;
        const COLUMNS: usize = BAR as usize;
        const BARS: Effort = (100, 2);
        if !self.takes(area, BARS) {
            return;
        }
        let top = self.top;
        let (rows, columns) = (
            self.rows_of(area),
            self.columns_of(area.x..area.x + area.width),
        );
        let pixels = match &mut self.target {
            Target::Pixels(pixels, _) => pixels,
            Target::Keys(keys) => {
                let rows = (top, rows.end - top);
                keys::add_bars(keys, (area.x, BAR), rows, tops, (crest, colour));
                return;
            }
        };
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let (crest, colour) = (crest.to_pixel(), colour.to_pixel());
        let left_out = place(columns.start - area.x);
        let (first_row, columns) = (place(rows.start - top), places::<WIDTH>(columns));
        for (row, pixels) in rows.zip(pixels.iter_mut().skip(first_row)) {
            let pixels = pixels.get_mut(columns.clone()).unwrap_or_default();
            let mut tops = tops
                .iter()
                .map(|top| i16::from(*top))
                .skip(left_out / COLUMNS);
            let mut fill = |bar: &mut [u16]| {
                if let Some(top) = tops.next()
                    && row >= top
                {
                    bar.fill(if row == top { crest } else { colour });
                }
            };
            let part = left_out.next_multiple_of(COLUMNS) - left_out;
            let (start, rest) = pixels.split_at_mut(part.min(pixels.len()));
            if !start.is_empty() {
                fill(start);
            }
            let (bars, end) = rest.as_chunks_mut::<COLUMNS>();
            for bar in bars {
                fill(bar);
            }
            if !end.is_empty() {
                fill(end);
            }
        }
    }

    /// Writes a text from `x` on to the right. The row `y` is the middle of its
    /// capitals. The font needs every character of the text, because the text would say
    /// something else without the missing ones.
    ///
    /// # Panics
    ///
    /// Panics in a debug build if the font lacks a character.
    pub fn text(&mut self, font: &Font, text: &str, (x, y): (i16, i16), colour: Colour) {
        debug_assert_eq!(
            font.shapes_of(text).count(),
            text.len(),
            "the font lacks a character of {text:?}"
        );
        let mut x = x;
        for shape in font.shapes_of(text) {
            let frame = Frame::of_shape(shape);
            self.shape(shape, frame, (x, y), colour);
            x += frame.advance;
        }
    }

    /// Returns the part of these columns that is drawn.
    fn columns_of(&self, columns: Range<i16>) -> Range<i16> {
        let first = columns.start.max(self.columns.0);
        first..columns.end.min(self.columns.1).max(first)
    }

    fn rows_of(&self, area: Area) -> Range<i16> {
        self.rows_of_range(area.y..area.y + area.height)
    }

    fn rows_of_range(&self, rows: Range<i16>) -> Range<i16> {
        let first = rows.start.max(self.top);
        first..rows.end.min(self.top + Self::HEIGHT).max(first)
    }

    /// Blends a colour over a part of a row that is drawn, with the same weight
    /// everywhere. Neighbours are often equal, so the last result is used again.
    fn blend_row(&mut self, (columns, y): (Range<i16>, i16), colour: Colour, weight: u16) {
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let Target::Pixels(pixels, _) = &mut self.target else {
            return;
        };
        let row = pixels
            .get_mut(place(y - self.top))
            .map_or(&mut [][..], |row| &mut row[..]);
        let row = row.get_mut(places::<WIDTH>(columns)).unwrap_or_default();
        if weight >= SOLID {
            fill(row, colour.to_pixel());
            return;
        }
        let mut last = None;
        for pixel in row {
            let blended = match last {
                Some((below, blended)) if below == *pixel => blended,
                _ => Colour::from_pixel(*pixel).mixed(colour, weight).to_pixel(),
            };
            last = Some((*pixel, blended));
            *pixel = blended;
        }
    }

    fn blend(&mut self, x: i16, y: i16, colour: Colour, weight: u16) {
        if x < self.columns.0 || x >= self.columns.1 {
            return;
        }
        let (Ok(x), Ok(row)) = (usize::try_from(x), usize::try_from(y - self.top)) else {
            return;
        };
        let Target::Pixels(pixels, _) = &mut self.target else {
            return;
        };
        let pixel = pixels.get_mut(row).and_then(|row| row.get_mut(x));
        if let Some(pixel) = pixel.filter(|_| weight > 0) {
            *pixel = if weight >= SOLID {
                colour.to_pixel()
            } else {
                let below = Colour::from_pixel(*pixel);
                below.mixed(colour, weight).to_pixel()
            };
        }
    }
}

/// Returns the places of these rows or columns among `COUNT` of them. The limits show the
/// compiler that a slice with these places needs no check.
#[inline]
fn places<const COUNT: usize>(range: Range<i16>) -> Range<usize> {
    let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
    let end = place(range.end).min(COUNT);
    place(range.start).min(end)..end
}

/// Gives all pixels of a row the same value.
fn fill(row: &mut [u16], pixel: u16) {
    let (groups, rest) = row.as_chunks_mut::<8>();
    for group in groups {
        *group = [pixel; 8];
    }
    for place in rest {
        *place = pixel;
    }
}

/// Returns the ends of a vertical line below the top of a strip, from 0 to 128, or twice 0 if
/// the line does not touch it. All ends are in sixteenths of a pixel.
fn in_strip((upper, lower): (i16, i16), top: i16) -> (i16, i16) {
    let (upper, lower) = (upper - top * 16, lower - top * 16);
    let (upper, lower) = (upper.max(0), lower.min(Canvas::HEIGHT * 16));
    if upper < lower {
        (upper, lower)
    } else {
        (0, 0)
    }
}

/// Draws vertical lines side by side from the column `x` on, which lies on the display. The
/// ends are in sixteenths of a pixel below the top of the strip, from 0 to 128. Neighbours with
/// the same ends are drawn together.
fn draw_lines(
    pixels: &mut Pixels,
    x: i16,
    lines: impl Iterator<Item = (i16, i16)>,
    colour: Colour,
) {
    let first = usize::from(x.unsigned_abs());
    let (mut start, mut end, mut last) = (first, first, (0, 0));
    for ends in lines {
        if ends != last {
            draw_bar(pixels, start..end, last, colour);
            (start, last) = (end, ends);
        }
        end += 1;
    }
    draw_bar(pixels, start..end, last, colour);
}

/// Draws a bar between an upper and a lower end in sixteenths of a pixel.
fn draw_bar(
    pixels: &mut Pixels,
    columns: Range<usize>,
    (upper, lower): (i16, i16),
    colour: Colour,
) {
    if upper >= lower {
        return;
    }
    let full = colour.to_pixel();
    let rows = places::<ROWS>(upper / 16..(lower + 15) / 16);
    let end = columns.end.min(WIDTH);
    let columns = columns.start.min(end)..end;
    let tops = (upper / 16 * 16..).step_by(16);
    for (row, top) in pixels
        .get_mut(rows)
        .unwrap_or_default()
        .iter_mut()
        .zip(tops)
    {
        let covered = lower.min(top + 16) - upper.max(top);
        let row = row.get_mut(columns.clone()).unwrap_or_default();
        if covered == 16 {
            fill(row, full);
            continue;
        }
        let weight = covered.unsigned_abs() * (SOLID / 16);
        for pixel in row {
            *pixel = Colour::from_pixel(*pixel).mixed(colour, weight).to_pixel();
        }
    }
}

/// Adds a border to the keys. In a narrow area, a corner ends in the middle, so an edge
/// counts up to twice the radius away.
fn add_frame(keys: &mut Keys, top: i16, area: Area, (radius, border): (i16, i16), colour: Colour) {
    let reach = 2 * radius.max(border);
    let detail = keys::pair(radius, border);
    keys::add_area(keys, top, (Shape::Frame, colour), area, (1, reach, detail));
}

/// Adds to the key of each tile how far a border of this length reaches in it.
///
/// The border passes a tile at most once on each half of an upper or a lower edge, and once
/// on each side. For each of these passes, the key holds the length, but no less than where
/// the pass begins and no more than where it ends.
fn add_drawn(keys: &mut Keys, top: i16, area: Area, (rows, border): (i16, i16), drawn: i16) {
    const COLUMNS: i16 = 30;
    let Area { width, height, .. } = area;
    let (first, end) = (
        (top - area.y).max(0),
        (top - area.y + Canvas::HEIGHT).min(height),
    );
    if first >= end {
        return;
    }
    let way = Way::around(area);
    let half = way.half;
    let corner = rows.min(half);
    let reached = |(start, end): (i16, i16)| {
        if start < end {
            drawn.clamp(start, end)
        } else {
            0
        }
    };
    let has_corners = first < rows || end > height - rows;
    let side = if has_corners { corner } else { border };
    for tile in keys::tiles(area.x, area.x + width) {
        let start = i16::try_from(tile).unwrap_or_default() * COLUMNS - area.x;
        let (left, right) = (start.max(0), (start + COLUMNS).min(width));
        let halves = |from_edge: i16| {
            if from_edge < border {
                ((left, right.min(half)), (left.max(half), right))
            } else if from_edge < rows {
                ((left, right.min(corner)), (left.max(width - corner), right))
            } else {
                ((0, 0), (0, 0))
            }
        };
        let (upper_left, upper_right) = halves(first);
        let (lower_left, lower_right) = halves(height - end);
        let upper = |(first, end): (i16, i16), start: i16| reached((start + first, start + end));
        let lower = |(first, end): (i16, i16)| reached((way.left - end, way.left - first));
        let on_left = if left < side {
            reached((way.left + height - end, way.left + height - first))
        } else {
            0
        };
        let on_right = if right > width - side {
            reached((half + first, half + end))
        } else {
            0
        };
        let words = [
            keys::pair(upper(upper_left, way.end - half), upper(upper_right, -half)),
            keys::pair(lower(lower_left), lower(lower_right)),
            keys::pair(on_left, on_right),
        ];
        keys::add_part(keys, tile, area, words);
    }
}

/// The way along the border of an area, which starts at the top middle and goes clockwise.
#[derive(Clone, Copy, Debug)]
struct Way {
    width: i16,
    height: i16,
    /// The column at which it starts, and the length of the first part.
    half: i16,
    /// Where it leaves the lower edge.
    left: i16,
    /// Its length.
    end: i16,
}

impl Way {
    const fn around(Area { width, height, .. }: Area) -> Self {
        let half = width / 2;
        Self {
            width,
            height,
            half,
            left: half + height + width,
            end: 2 * (width + height),
        }
    }

    /// Returns how far a pixel of the border lies from the start.
    fn of(self, x: i16, y: i16) -> i16 {
        let (from_right, from_bottom) = (self.width - 1 - x, self.height - 1 - y);
        let nearest = x.min(from_right).min(y).min(from_bottom);
        if y == nearest {
            let start = if x < self.half { self.end } else { 0 };
            start + x - self.half
        } else if from_right == nearest {
            self.half + y
        } else if from_bottom == nearest {
            self.left - 1 - x
        } else {
            self.left + from_bottom
        }
    }

    /// Returns the columns of the upper edge, each with an end, that a border of this length
    /// reaches.
    fn top(self, drawn: i16) -> [(i16, i16); 2] {
        let right = drawn.min(self.width - self.half);
        let left = drawn.min(self.end) - (self.end - self.half);
        [(0, left.max(0)), (self.half, self.half + right)]
    }

    /// Returns the same for the lower edge, which has only one part.
    fn bottom(self, drawn: i16) -> [(i16, i16); 2] {
        let first = self.left - drawn.min(self.left);
        [(first, self.width), (0, 0)]
    }
}
