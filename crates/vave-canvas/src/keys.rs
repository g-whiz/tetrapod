use core::ops::Range;

use crate::canvas::{Area, Colour, ROWS, WIDTH};

/// The width of a tile in pixels. Its height is that of a strip.
pub const TILE_WIDTH: usize = 30;
/// The number of tiles in a strip.
pub const TILES: usize = WIDTH / TILE_WIDTH;

const COLUMNS: i16 = 30;
const HEIGHT: i16 = 8;
const _: () = assert!(
    TILE_WIDTH == 30 && ROWS == 8,
    "the coordinates are the same numbers"
);

/// A checksum for each tile of a strip, of the shapes that touch it and of their order.
///
/// Two tiles with the same shapes in the same order have the same pixels, so a tile
/// whose key stays the same need not be drawn.
pub type Keys = [u32; TILES];

/// The kinds of shapes, which tell apart shapes with the same numbers.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Shape {
    Clear,
    Rounded,
    Frame,
    Fine,
    Picture,
    Line,
    Sprite,
    Ground,
}

/// Returns the tiles that these columns of the display touch.
pub(crate) fn tiles(first: i16, end: i16) -> Range<usize> {
    let place = |column: i16| usize::try_from(column).unwrap_or(0);
    let first = (place(first) / TILE_WIDTH).min(TILES);
    first..place(end).div_ceil(TILE_WIDTH).clamp(first, TILES)
}

/// Adds words to the key of a tile.
///
/// Each step maps different keys to different keys, and different words too. So a
/// change of a single word always changes the key.
fn add<const WORDS: usize>(keys: &mut Keys, tile: usize, words: [u32; WORDS]) {
    if let Some(key) = keys.get_mut(tile) {
        *key = words.into_iter().fold(*key, |sum, word| {
            (sum.rotate_left(5) ^ word).wrapping_mul(0x9e37_79b1)
        });
    }
}

pub(crate) const fn pair(high: i16, low: i16) -> u32 {
    (high.cast_unsigned() as u32) << 16 | low.cast_unsigned() as u32
}

/// Adds a shape to the keys of the tiles that it touches.
///
/// `scale` is the number of units in a pixel. An edge that is more than `reach` units
/// away from a tile does not change how the tile looks, so it does not count. A bar
/// that grows changes only the tiles at its end. `detail` holds the other numbers of the
/// shape, and `reach` follows from them.
pub(crate) fn add_area(
    keys: &mut Keys,
    top: i16,
    (shape, colour): (Shape, Colour),
    area: Area,
    (scale, reach, detail): (i16, i16, u32),
) {
    let near = |start: i16, size: i16, tile: i16, tile_size: i16| {
        let first = start.max(tile * scale - reach);
        let end = (start + size).min((tile + tile_size) * scale + reach);
        (first, end)
    };
    let (upper, lower) = near(area.y, area.height, top, HEIGHT);
    let end = area.x + area.width + scale - 1;
    for tile in tiles(area.x.div_euclid(scale), end.div_euclid(scale)) {
        let start = i16::try_from(tile).unwrap_or(0) * COLUMNS;
        let (left, right) = near(area.x, area.width, start, COLUMNS);
        let words = [
            colour.bits() << 8 | shape as u32,
            pair(left, right),
            pair(upper, lower),
            detail,
        ];
        add(keys, tile, words);
    }
}

/// Adds vertical lines side by side from the column `x` on to the keys of their tiles. The
/// ends are in sixteenths of a pixel below the top of the strip, from 0 to 128, and equal for
/// a column without a line.
///
/// Only the columns at which the ends change count, so an even area takes one word pair for
/// each tile.
pub(crate) fn add_lines(
    keys: &mut Keys,
    x: i16,
    lines: impl Iterator<Item = (i16, i16)>,
    colour: Colour,
) {
    const NONE: (i16, i16) = (0, 0);
    let kind = colour.bits() << 8 | Shape::Line as u32;
    let first = usize::from(x.unsigned_abs());
    let (mut tile, mut column) = (first / TILE_WIDTH, first % TILE_WIDTH);
    let mut last = NONE;
    for (place, ends) in (x..).zip(lines.chain([NONE])) {
        if ends != last {
            let ends = pair(place, ends.0 << 8 | ends.1);
            add(keys, tile, [kind, ends]);
        }
        last = ends;
        column += 1;
        if column == TILE_WIDTH {
            (tile, column, last) = (tile + 1, 0, NONE);
        }
    }
}

/// Adds a picture to the keys of the tiles that it touches. Its data stays the same as
/// long as the program runs, so its address stands for its content.
pub(crate) fn add_picture(keys: &mut Keys, colour: Colour, area: Area, coverage: &'static [u8]) {
    let address = coverage.as_ptr().addr();
    let address = u32::try_from(address & 0xffff_ffff).unwrap_or_default();
    for tile in tiles(area.x, area.x + area.width) {
        let words = [
            colour.bits() << 8 | Shape::Picture as u32,
            pair(area.x, area.y),
            pair(area.width, area.height),
            address,
        ];
        add(keys, tile, words);
    }
}

/// Adds a picture with its own colours to the keys of the tiles that it touches. As in
/// [`add_picture`], its address stands for its content.
pub(crate) fn add_sprite(
    keys: &mut Keys,
    area: Area,
    top: i16,
    is_mirrored: bool,
    numbers: &'static [u8],
) {
    let address = numbers.as_ptr().addr();
    let address = u32::try_from(address & 0xffff_ffff).unwrap_or_default();
    for tile in tiles(area.x, area.x + area.width) {
        let words = [
            u32::from(is_mirrored) << 8 | Shape::Sprite as u32,
            pair(area.x, area.y - top),
            address,
        ];
        add(keys, tile, words);
    }
}

/// Adds columns that reach down to an edge to the keys of their tiles. `surface` has the upper
/// row of each column. `top` is the first row of the strip, and `end` the edge below it.
///
/// Beside the end of the columns, only those at which the surface changes in the strip count.
pub(crate) fn add_ground(
    keys: &mut Keys,
    columns: Range<i16>,
    (top, end): (i16, i16),
    surface: &[u8],
    (crest, colour): (Colour, Colour),
) {
    let kind = colour.bits() << 8 | Shape::Ground as u32;
    let first = usize::from(columns.start.unsigned_abs());
    let (mut tile, mut column) = (first / TILE_WIDTH, first % TILE_WIDTH);
    let mut last = None;
    for (place, row) in columns.clone().zip(surface) {
        let row = (i16::from(*row) - top).clamp(-1, end);
        if last != Some(row) {
            let ends = [pair(place, columns.end), pair(row, end)];
            add(keys, tile, [kind, crest.bits(), ends[0], ends[1]]);
        }
        last = Some(row);
        column += 1;
        if column == TILE_WIDTH {
            (tile, column, last) = (tile + 1, 0, None);
        }
    }
}

/// Adds how far the border of an area reaches in a tile. The place where a part begins
/// depends on the whole area, so the key holds all of it.
pub(crate) fn add_part(keys: &mut Keys, tile: usize, area: Area, reached: [u32; 3]) {
    let [first, second, third] = reached;
    let words = [
        first,
        second,
        third,
        pair(area.x, area.y),
        pair(area.width, area.height),
    ];
    add(keys, tile, words);
}
