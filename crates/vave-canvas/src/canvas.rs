use core::ops::Range;

use crate::{
    curves::{self, Curves, Layer, POINTS, Rows},
    keys::{self, Keys, Shape, TILE_WIDTH, TILES},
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
    const fn to_pixel(self) -> u16 {
        const fn nearest(channel: u8, steps: u16) -> u16 {
            (channel as u16 * steps + 127) / 255
        }
        nearest(self.red, 31) << 11 | nearest(self.green, 63) << 5 | nearest(self.blue, 31)
    }

    /// Returns the three channels as one number of 24 bits.
    pub(crate) const fn bits(self) -> u32 {
        (self.red as u32) << 16 | (self.green as u32) << 8 | self.blue as u32
    }

    const fn from_pixel(pixel: u16) -> Self {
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

    /// Returns how much of a pixel lies inside the area with corners of this
    /// radius, from 0 to [`SOLID`].
    fn coverage(self, radius: i16, x: i16, y: i16) -> u16 {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return 0;
        }
        let from_edge = |place: i16, size: i16| place.min(size - 1 - place);
        let (x, y) = (from_edge(x, self.width), from_edge(y, self.height));
        if x >= radius || y >= radius {
            return SOLID;
        }
        let distance = |place: i16| u32::from((2 * (radius - place) - 1).unsigned_abs()) * 128;
        let (x, y) = (distance(x), distance(y));
        let from_centre = x * x + y * y;
        let end = u32::from(radius.unsigned_abs()) * 256 + 128;
        let solid = end - u32::from(SOLID);
        if from_centre >= end * end {
            0
        } else if from_centre <= solid * solid {
            SOLID
        } else {
            let inside = end.saturating_sub(from_centre.isqrt());
            u16::try_from(inside).map_or(SOLID, |inside| inside.min(SOLID))
        }
    }
}

/// A shape with 4 bits of coverage for each pixel.
#[derive(Debug)]
pub struct Icon {
    x: i16,
    y: i16,
    width: usize,
    coverage: &'static [u8],
}

impl Icon {
    /// Creates an icon that is drawn `x` and `y` pixels away from its place.
    ///
    /// A byte holds two pixels, with the left one in the higher bits, and each row
    /// starts with a new byte.
    #[must_use]
    pub const fn new(x: i16, y: i16, width: usize, coverage: &'static [u8]) -> Self {
        Self {
            x,
            y,
            width,
            coverage,
        }
    }
}

/// A character of a [`Font`].
#[derive(Debug)]
pub struct Glyph {
    advance: i16,
    shape: Icon,
}

impl Glyph {
    /// Creates a character after which the next one follows `advance` pixels to the
    /// right. The place of `shape` is relative to the left edge and to the middle of
    /// the capitals.
    #[must_use]
    pub const fn new(advance: i16, shape: Icon) -> Self {
        Self { advance, shape }
    }
}

/// The characters of one size.
#[derive(Debug)]
pub struct Font {
    first: u8,
    glyphs: &'static [Glyph],
}

impl Font {
    /// Creates a font whose first character has the ASCII code `first`.
    #[must_use]
    pub const fn new(first: u8, glyphs: &'static [Glyph]) -> Self {
        Self { first, glyphs }
    }

    /// Returns the width of a text in pixels.
    #[must_use]
    pub fn width(&self, text: &str) -> i16 {
        self.glyphs_of(text).map(|glyph| glyph.advance).sum()
    }

    /// Returns the characters of a text without those that the font does not have.
    fn glyphs_of(&self, text: &str) -> impl Iterator<Item = &'static Glyph> {
        let (first, glyphs) = (self.first, self.glyphs);
        text.bytes()
            .filter_map(move |byte| glyphs.get(usize::from(byte.checked_sub(first)?)))
    }
}

/// What a [`Canvas`] does with a shape.
#[derive(Debug)]
enum Target<'target> {
    /// Draws it.
    Pixels(&'target mut Pixels),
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
}

impl Limit {
    const NONE: Self = Self {
        next: 0,
        first: 0,
        cycles: u32::MAX,
        has_progress: false,
        is_full: false,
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
    curve: Option<curves::Name>,
}

impl<'pixels> Canvas<'pixels> {
    /// The number of rows, as a coordinate.
    pub const HEIGHT: i16 = 8;

    /// Creates a canvas whose first row is the row `top` of the display.
    #[must_use]
    pub const fn new(pixels: &'pixels mut Pixels, top: i16) -> Self {
        Self::part(pixels, top, (0, 240))
    }

    /// Creates a canvas that changes only the columns from the first one up to the
    /// second.
    #[must_use]
    pub const fn part(pixels: &'pixels mut Pixels, top: i16, columns: (i16, i16)) -> Self {
        Self {
            target: Target::Pixels(pixels),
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
        /// The estimated cycles to take a curve that is known.
        const KNOWN: u32 = 1_000;
        let number = match self.curve {
            Some((last, number)) if last == area => number.wrapping_add(1),
            _ => 0,
        };
        let name = (area, number);
        self.curve = Some(name);
        let whole = (area.y * 16, (area.y + area.height) * 16);
        if !layers
            .iter()
            .any(|layer| self.touches(layer.reach(area, whole)))
        {
            return;
        }
        let known = self
            .curves
            .as_ref()
            .and_then(|curves| curves.get(name).copied());
        if !self.begin_part(if known.is_some() { KNOWN } else { cycles }) {
            return;
        }
        let rows = known.unwrap_or_else(|| {
            let mut rows = [0; POINTS];
            compute(&mut rows);
            if let Some(curves) = &mut self.curves {
                curves.keep(name, &rows);
            }
            rows
        });
        self.layers(area, &rows, layers);
    }

    fn layers(&mut self, area: Area, rows: &Rows, layers: &[Layer]) {
        /// The estimated cycles of a column that is only counted, and of one that is drawn.
        const COLUMN: (u32, u32) = (30, 120);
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
            let top = self.top;
            let lines = near.array_windows();
            let lines = lines.map(|near| in_strip(layer.ends(*near, bottom), top));
            self.draw_lines(columns.start, lines, layer.colour());
            let cycles = match self.target {
                Target::Keys(_) => COLUMN.0,
                Target::Pixels(_) => COLUMN.1,
            };
            self.spend(cycles * u32::from(drawn.width.unsigned_abs()));
        }
    }

    /// Draws vertical lines side by side from the column `x` on, whose ends are in sixteenths
    /// of a pixel below the top of the strip.
    fn draw_lines(&mut self, x: i16, lines: impl Iterator<Item = (i16, i16)>, colour: Colour) {
        match &mut self.target {
            Target::Keys(keys) => keys::add_lines(keys, x, lines, colour),
            Target::Pixels(pixels) => draw_lines(pixels, x, lines, colour),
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
            Target::Pixels(_) => {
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
        const CORNER_PIXEL: u32 = 400;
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
            Target::Pixels(_) => self.fill_pixels(area, colour),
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
            Target::Pixels(_) => self.fill_pixels(area, colour),
            Target::Keys(keys) => {
                keys::add_area(keys, self.top, (Shape::Rounded, colour), area, (1, 0, 0));
            }
        }
    }

    /// Fills a rectangle with vertical stripes from the left to the right. Each one ends
    /// before its column, but at the end of the one before or later, and in the rectangle.
    ///
    /// This is one shape, so it takes less time than a [`fill`](Self::fill) for each stripe.
    pub fn stripes(&mut self, area: Area, stripes: &[(i16, Colour)]) {
        const STRIPE: u32 = 250;
        let count = u32::try_from(stripes.len()).unwrap_or(u32::MAX);
        if !self.takes(area, COPIED) {
            return;
        }
        self.spend(count.saturating_mul(STRIPE));
        let mut left = area.x;
        let rows = self.rows_of(area);
        let first = Area::new(area.x, rows.start, area.width, 1);
        for (end, colour) in stripes {
            let end = (*end).min(area.x + area.width).max(left);
            match &mut self.target {
                Target::Pixels(_) => {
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
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let columns = self.columns_of(area.x..left);
        let columns = place(columns.start)..place(columns.end);
        let rows = place(rows.start - self.top)..place(rows.end - self.top);
        if let Target::Pixels(pixels) = &mut self.target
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
        let Target::Pixels(pixels) = &mut self.target else {
            return;
        };
        let place = |coordinate: i16| usize::try_from(coordinate).unwrap_or(0);
        let rows = place(rows.start - self.top)..place(rows.end - self.top);
        let columns = place(columns.start)..place(columns.end);
        let pixel = colour.to_pixel();
        for row in pixels.get_mut(rows).unwrap_or_default() {
            row.get_mut(columns.clone()).unwrap_or_default().fill(pixel);
        }
    }

    /// Fills a rectangle whose corners have this radius.
    pub fn rounded(&mut self, area: Area, radius: i16, colour: Colour) {
        let radius = radius.min(area.width / 2).min(area.height / 2);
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
            self.fill_pixels(
                Area::new(area.x + radius, y, area.width - 2 * radius, 1),
                colour,
            );
            let right = area.x + area.width;
            let corners = [area.x..area.x + radius, right - radius..right];
            let corners = corners.map(|corner| self.columns_of(corner));
            for x in corners.into_iter().flatten() {
                self.blend(x, y, colour, area.coverage(radius, x, y));
            }
        }
    }

    /// Draws a border inside an area whose corners have this radius.
    pub fn frame(&mut self, area: Area, radius: i16, border: i16, colour: Colour) {
        if !self.takes(area, self.with_corners(area, radius, EVEN)) {
            return;
        }
        if let Target::Keys(keys) = &mut self.target {
            add_frame(keys, self.top, area, (radius, border), colour);
            return;
        }
        self.border(area, radius, border, colour, |_, _| true);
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
        if !self.takes(area, self.with_corners(area, radius, SINGLE)) {
            return;
        }
        let Area { width, height, .. } = area;
        let around = 2 * (width + height);
        let half = width / 2;
        let is_drawn = |x: i16, y: i16| {
            let (from_right, from_bottom) = (width - 1 - x, height - 1 - y);
            let nearest = x.min(from_right).min(y).min(from_bottom);
            let way = if y == nearest {
                (x - half).rem_euclid(around)
            } else if from_right == nearest {
                half + y
            } else if from_bottom == nearest {
                half + height + from_right
            } else {
                half + height + width + from_bottom
            };
            way < drawn
        };
        if let Target::Keys(keys) = &mut self.target {
            add_frame(keys, self.top, area, (radius, border), colour);
            add_drawn(keys, self.top, area, radius.max(border), is_drawn);
            return;
        }
        self.border(area, radius, border, colour, is_drawn);
    }

    /// Draws the pixels of a border for which `is_drawn` returns `true`. It gets
    /// their place inside the area.
    fn border(
        &mut self,
        area: Area,
        radius: i16,
        border: i16,
        colour: Colour,
        is_drawn: impl Fn(i16, i16) -> bool,
    ) {
        let (inner, inner_radius) = (area.inset(border), (radius - border).max(0));
        for y in self.rows_of(area) {
            let from_edge = (y - area.y).min(area.y + area.height - 1 - y);
            let is_line = from_edge < border;
            let corner = if from_edge < radius { radius } else { border };
            let corner = corner.max(border).min(area.width / 2);
            let straight = area.x + corner..area.x + area.width - corner;
            for x in self.columns_of(area.x..area.x + area.width) {
                let is_straight = straight.contains(&x);
                if is_straight && !is_line || !is_drawn(x - area.x, y - area.y) {
                    continue;
                }
                let weight = if is_straight || from_edge >= radius {
                    SOLID
                } else {
                    let outside = area.coverage(radius, x, y);
                    outside.saturating_sub(inner.coverage(inner_radius, x, y))
                };
                self.blend(x, y, colour, weight);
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
        /// The estimated cycles to compute the ends of a line.
        const COLUMN: u32 = 60;
        if !self.takes(area, SINGLE) {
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
    pub fn icon(&mut self, icon: &'static Icon, (x, y): (i16, i16), colour: Colour) {
        let (x, y) = (x + icon.x, y + icon.y);
        let bytes = icon.width.div_ceil(2).max(1);
        let coordinate = |pixels: usize| i16::try_from(pixels).unwrap_or(i16::MAX);
        let width = coordinate(icon.width);
        let area = Area::new(x, y, width, coordinate(icon.coverage.len() / bytes));
        if !self.takes(area, SINGLE) {
            return;
        }
        if let Target::Keys(keys) = &mut self.target {
            keys::add_picture(
                keys,
                colour,
                Area::new(x, y - self.top, width, 0),
                icon.coverage,
            );
            return;
        }
        for (y, row) in (y..).zip(icon.coverage.chunks_exact(bytes)) {
            if !self.shows(y, 1) {
                continue;
            }
            let weight = |steps: u8| u16::from(steps) * SOLID / 15;
            let weights = row
                .iter()
                .flat_map(|byte| [weight(byte >> 4), weight(byte & 15)]);
            for (x, weight) in (x..).zip(weights.take(icon.width)) {
                self.blend(x, y, colour, weight);
            }
        }
    }

    /// Writes a text from `x` on to the right. The row `y` is the middle of its
    /// capitals.
    pub fn text(&mut self, font: &Font, text: &str, (x, y): (i16, i16), colour: Colour) {
        let mut x = x;
        for glyph in font.glyphs_of(text) {
            self.icon(&glyph.shape, (x, y), colour);
            x += glyph.advance;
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
        let Target::Pixels(pixels) = &mut self.target else {
            return;
        };
        let row = pixels
            .get_mut(place(y - self.top))
            .map_or(&mut [][..], |row| &mut row[..]);
        let mut last = None;
        for pixel in row
            .get_mut(place(columns.start)..place(columns.end))
            .unwrap_or_default()
        {
            let blended = match last {
                Some((below, blended)) if below == *pixel => blended,
                _ if weight >= SOLID => colour.to_pixel(),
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
        let Target::Pixels(pixels) = &mut self.target else {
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
    let place = |row: i16| usize::from(row.unsigned_abs());
    let rows = place(upper / 16)..place((lower + 15) / 16);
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
            row.fill(full);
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

/// Adds to the key of each tile how many places near the edge of an area are drawn.
/// Longer parts of a border hold the shorter ones, so the number tells the part. A tile
/// without any such place gets a 0, which tells it apart from one with a whole border.
fn add_drawn(
    keys: &mut Keys,
    top: i16,
    area: Area,
    reach: i16,
    is_drawn: impl Fn(i16, i16) -> bool,
) {
    let rows = (top - area.y).max(0)..(top - area.y + Canvas::HEIGHT).min(area.height);
    if rows.is_empty() {
        return;
    }
    let mut counts = [0; TILES];
    for y in rows {
        let is_line = y.min(area.height - 1 - y) < reach;
        let sides = if is_line {
            [0..area.width, 0..0]
        } else {
            [0..reach, area.width - reach..area.width]
        };
        for x in sides.into_iter().flatten().filter(|x| is_drawn(*x, y)) {
            let tile = usize::try_from(area.x + x).unwrap_or_default() / TILE_WIDTH;
            if let Some(count) = counts.get_mut(tile) {
                *count += 1;
            }
        }
    }
    let touched = keys::tiles(area.x, area.x + area.width);
    for (tile, count) in counts.into_iter().enumerate() {
        if touched.contains(&tile) {
            keys::add_part(keys, tile, area, count);
        }
    }
}
