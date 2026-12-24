use crate::canvas::{Area, Colour, ROWS, WIDTH};

/// The width of a tile in pixels. Its height is that of a strip.
pub(crate) const TILE_WIDTH: usize = 30;
pub(crate) const TILES: usize = WIDTH / TILE_WIDTH;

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
pub(crate) type Keys = [u32; TILES];

/// The kinds of shapes, which tell apart shapes with the same numbers.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Shape {
    Clear,
    Rounded,
    Frame,
    Fine,
    Picture,
}

/// Returns the tiles that these columns of the display touch.
fn tiles(first: i16, end: i16) -> core::ops::Range<i16> {
    let last = i16::try_from(TILES).unwrap_or(i16::MAX);
    let first = (first / COLUMNS).clamp(0, last);
    first..(end.max(0).saturating_add(COLUMNS - 1) / COLUMNS).clamp(first, last)
}

/// Adds words to the key of a tile.
///
/// Each step maps different keys to different keys, and different words too. So a
/// change of a single word always changes the key.
fn add(keys: &mut Keys, tile: i16, words: [u32; 4]) {
    let key = usize::try_from(tile)
        .ok()
        .and_then(|tile| keys.get_mut(tile));
    if let Some(key) = key {
        *key = words.into_iter().fold(*key, |sum, word| {
            (sum.rotate_left(5) ^ word).wrapping_mul(0x9e37_79b1)
        });
    }
}

const fn pair(high: i16, low: i16) -> u32 {
    (high.cast_unsigned() as u32) << 16 | low.cast_unsigned() as u32
}

/// Adds a shape to the keys of the tiles that it touches.
///
/// `scale` is the number of units in a pixel. An edge that is more than `reach` units
/// away from a tile does not change how the tile looks, so it does not count. A bar
/// that grows changes only the tiles at its end.
pub(crate) fn add_area(
    keys: &mut Keys,
    top: i16,
    (shape, colour): (Shape, Colour),
    area: Area,
    (scale, reach): (i16, i16),
) {
    let near = |start: i16, size: i16, tile: i16, tile_size: i16| {
        let first = start.max(tile * scale - reach);
        let end = (start + size).min((tile + tile_size) * scale + reach);
        (first, end)
    };
    let (upper, lower) = near(area.y, area.height, top, HEIGHT);
    if area.y >= (top + HEIGHT) * scale || area.y + area.height <= top * scale {
        return;
    }
    let end = area.x + area.width + scale - 1;
    for tile in tiles(area.x.div_euclid(scale), end.div_euclid(scale)) {
        let (left, right) = near(area.x, area.width, tile * COLUMNS, COLUMNS);
        let words = [
            colour.bits() << 8 | (shape as u32) << 5 | u32::from(reach.cast_unsigned()),
            pair(left, right),
            pair(upper, lower),
            0,
        ];
        add(keys, tile, words);
    }
}

/// Adds a picture to the keys of the tiles that it touches. Its data stays the same as
/// long as the program runs, so its address stands for its content.
pub(crate) fn add_picture(keys: &mut Keys, colour: Colour, area: Area, coverage: &'static [u8]) {
    let address = coverage.as_ptr().addr();
    let address = u32::try_from(address & 0xffff_ffff).unwrap_or_default();
    for tile in tiles(area.x, area.x + area.width) {
        let words = [
            colour.bits() << 8 | (Shape::Picture as u32) << 5,
            pair(area.x, area.y),
            pair(area.width, area.height),
            address,
        ];
        add(keys, tile, words);
    }
}

/// Adds a number to the key of the tile that holds a column.
pub(crate) fn add_number(keys: &mut Keys, tile: usize, number: u32) {
    if let Ok(tile) = i16::try_from(tile) {
        add(keys, tile, [number, 0, 0, 0]);
    }
}
