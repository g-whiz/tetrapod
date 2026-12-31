use crate::shapes::{ACROSS, BITS, CHANCES, CODE, EQUAL, LENGTHS, PIXELS, RECORDS, SIDES};

/// The number of shapes.
const SHAPES: usize = RECORDS.len();
/// The bytes for unpacked shapes. Those of the fullest screen take 6,872. With twice as many, a
/// screen that opens again often finds its shapes still there.
const KEPT: usize = 16 * 1024;
/// The places of a line. The first two and at least the last two are outside of the shape. The
/// number is a power of 2, so that a mask keeps each place inside.
const LINE: usize = 128;
/// What stands for a pixel that is outside of a shape or not known yet.
const OUTSIDE: u8 = 16;
/// What a pixel outside of a shape adds to the odds of others.
const OUTER: [i16; 8] = PIXELS[OUTSIDE as usize];
/// The full coverage of a pixel.
pub(crate) const FULL: u8 = 15;

const _: () = {
    let mut shape = 0;
    while shape < SHAPES {
        let frame = Frame::of(RECORDS[shape]);
        assert!(frame.width as usize + 4 <= LINE && frame.height as usize + 4 <= LINE);
        assert!(frame.bytes() <= KEPT);
        shape += 1;
    }
};

/// The place of a shape relative to where it is drawn, its size, and the way to the next one in
/// a text.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub(crate) x: i16,
    pub(crate) y: i16,
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) advance: i16,
    /// In which order the pixels are packed: 1 from the right, 2 from below, and 4 by columns.
    turn: u32,
}

impl Frame {
    const EMPTY: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        advance: 0,
        turn: 0,
    };

    #[expect(
        clippy::cast_possible_truncation,
        reason = "each part has at most 7 bits"
    )]
    const fn of(record: u32) -> Self {
        const fn part(record: u32, shift: u32, bits: u32) -> u16 {
            (record >> shift & ((1 << bits) - 1)) as u16
        }
        Self {
            x: part(record, 28, 4).cast_signed() - 8,
            y: part(record, 22, 6).cast_signed() - 32,
            width: part(record, 15, 7),
            height: part(record, 8, 7),
            turn: record >> 5 & 7,
            advance: part(record, 0, 5).cast_signed(),
        }
    }

    /// Returns the frame of a shape, or an empty one if there is no such shape.
    pub(crate) fn of_shape(shape: u16) -> Self {
        RECORDS
            .get(usize::from(shape))
            .map_or(Self::EMPTY, |record| Self::of(*record))
    }

    /// Returns the bytes of an unpacked row. Each holds two pixels, the left one in the higher
    /// bits.
    pub(crate) const fn row_bytes(self) -> usize {
        self.width.div_ceil(2) as usize
    }

    const fn bytes(self) -> usize {
        self.row_bytes() * self.height as usize
    }
}

/// The way through the unpacked pixels of a shape in the order in which they are packed.
#[derive(Clone, Copy, Debug)]
struct Path {
    /// The number of pixels in a line, and the number of lines.
    width: usize,
    lines: usize,
    /// The place of the first pixel.
    first: usize,
    /// The distance to the next pixel, and to the next line. Those to the left and upwards are
    /// negative numbers that wrap around.
    step: usize,
    line: usize,
}

impl Path {
    fn of(frame: Frame) -> Self {
        let row = 2 * frame.row_bytes();
        let (mut width, mut lines) = (usize::from(frame.width), usize::from(frame.height));
        let (mut step, mut line) = (1, row);
        if frame.turn & 4 != 0 {
            (width, lines) = (lines, width);
            (step, line) = (line, step);
        }
        let mut first = 0;
        if frame.turn & 1 != 0 {
            first += step * width.saturating_sub(1);
            step = step.wrapping_neg();
        }
        if frame.turn & 2 != 0 {
            first += line * lines.saturating_sub(1);
            line = line.wrapping_neg();
        }
        Self {
            width,
            lines,
            first,
            step,
            line,
        }
    }

    /// Returns the place of the first pixel of a line.
    fn start_of(self, number: usize) -> usize {
        self.first.wrapping_add(self.line.wrapping_mul(number))
    }
}

/// Turns bytes into answers to questions with a known chance.
#[derive(Clone, Copy, Debug)]
struct Decoder {
    code: u32,
    size: u32,
    next: usize,
}

impl Decoder {
    fn new(first: usize) -> Self {
        let mut decoder = Self {
            code: 0,
            size: u32::MAX,
            next: first,
        };
        for _ in 0..4 {
            decoder.shift();
        }
        decoder
    }

    fn shift(&mut self) {
        let byte = CODE.get(self.next).copied().unwrap_or_default();
        self.code = self.code << 8 | u32::from(byte);
        self.next += 1;
    }

    /// Answers a question. `odds` is the natural logarithm of the odds of a yes, times 4.
    #[inline(always)]
    fn ask(&mut self, odds: i16) -> bool {
        const MIDDLE: i16 = 32;
        let place = odds.clamp(-MIDDLE, MIDDLE - 1) + MIDDLE;
        let chance = u32::from(entry(&CHANCES, place.unsigned_abs().into()));
        let bound = (self.size >> 12) * chance;
        let answer = self.code < bound;
        if answer {
            self.size = bound;
        } else {
            self.code -= bound;
            self.size -= bound;
        }
        while self.size < 1 << 24 {
            self.size <<= 8;
            self.shift();
        }
        answer
    }

    /// Returns a pixel that is neither empty nor full. Each guess comes with the pixel that had
    /// the same place relative to an earlier one.
    #[inline(never)]
    fn grey(&mut self, guesses: [(u8, u8); 4], seen: &mut [u8; 4], kinds: usize) -> u8 {
        let mut tried = 1_u32 | 1 << FULL | 1 << OUTSIDE;
        for ((kind, (guess, other)), seen) in (0..).step_by(8).zip(guesses).zip(seen) {
            if tried >> guess & 1 != 0 {
                continue;
            }
            tried |= 1 << guess;
            let place = kind + usize::from(*seen) * 2 + usize::from(guess == other);
            let is_right = self.ask(entry(&EQUAL, place).into());
            *seen = (*seen << 1 | u8::from(is_right)) & 3;
            if is_right {
                return guess;
            }
        }
        let mut value = 1;
        while value < 16 {
            let odds = entry(&BITS, kinds * 16 + usize::from(value));
            value = value << 1 | u8::from(self.ask(odds.into()));
        }
        value & 15
    }
}

/// Returns 0 for an empty pixel or one outside, 2 for a full one, and 1 for the others.
fn kind(pixel: u8) -> usize {
    let pixel = usize::from(pixel & 15);
    pixel.div_ceil(16) + (pixel + 1) / 16
}

/// Returns an entry of a table of the model. All pixels have one, so the 0 is never used.
fn entry<Entry: Copy + Default>(table: &[Entry], number: usize) -> Entry {
    table.get(number).copied().unwrap_or_default()
}

/// Returns a pixel of unpacked bytes.
pub(crate) fn pixel(coverage: &[u8], place: usize) -> u8 {
    let pair = entry(coverage, place / 2);
    if place.is_multiple_of(2) {
        pair >> 4
    } else {
        pair & 15
    }
}

/// Writes a pixel over an empty one of unpacked bytes.
fn put(coverage: &mut [u8], place: usize, pixel: u8) {
    if let Some(pair) = coverage.get_mut(place / 2) {
        let is_left = place.is_multiple_of(2);
        *pair |= if is_left { pixel << 4 } else { pixel };
    }
}

/// Something for each pixel of a line.
type Line<Entry> = [Entry; LINE];

/// A shape that is not complete.
///
/// Each pixel depends on nine others: on five in the two lines before, on two in its own line,
/// and on the ones at the same distance from the other end of its line and of the shape. Each
/// pixel therefore adds what it says to the odds of later ones, and an empty one adds nothing.
#[derive(Clone, Debug)]
struct Open {
    /// The place after the number of the shape, or 0 if there is none.
    shape: usize,
    /// Where its pixels begin.
    start: usize,
    /// The number of lines that are done.
    lines: usize,
    decoder: Decoder,
    /// The pixels of the last line and of the one before it. A new line takes the place of the
    /// older one, pixel by pixel.
    pixels: [Line<u8>; 2],
    /// What the pixels so far add to the odds of the next line and of the one after it.
    odds: [Line<i16>; 2],
    /// Whether the last two guesses of each kind were right, one bit for each.
    seen: [u8; 4],
}

impl Open {
    /// Holds only zeros, so that a static picture takes no space in the flash.
    const NONE: Self = Self {
        shape: 0,
        start: 0,
        lines: 0,
        decoder: Decoder {
            code: 0,
            size: 0,
            next: 0,
        },
        pixels: [[0; LINE]; 2],
        odds: [[0; LINE]; 2],
        seen: [0; 4],
    };

    fn begin(&mut self, shape: usize, start: usize, width: usize) {
        let before = LENGTHS.iter().take(shape);
        self.shape = shape + 1;
        self.start = start;
        self.lines = 0;
        self.decoder = Decoder::new(before.map(|length| usize::from(*length)).sum());
        self.seen = [0; 4];
        for line in &mut self.pixels {
            line.fill(OUTSIDE);
        }
        let [
            below,
            below_right,
            below_left,
            far_left,
            second,
            ..,
            unknown,
        ] = OUTER;
        let first = [below, below_right, below_left, far_left, second];
        let first = first.into_iter().fold(0, i16::wrapping_add);
        for (line, odds) in self.odds.iter_mut().zip([first, second]) {
            for (place, sum) in line.iter_mut().enumerate() {
                let is_known = width + 3 < 2 * place;
                *sum = odds.wrapping_add(if is_known { 0 } else { unknown });
            }
        }
    }

    /// Unpacks the next line of a shape whose pixels are empty so far.
    #[inline(never)]
    fn unpack_line(&mut self, path: Path, coverage: &mut [u8]) {
        let [mut pixels, mut above] = self.pixels.each_mut();
        let [mut this, mut next] = self.odds.each_mut();
        if !self.lines.is_multiple_of(2) {
            (pixels, above, this, next) = (above, pixels, next, this);
        }
        let width = path.width.min(LINE - 4);
        let target = path.start_of(self.lines);
        let opposite = path.lines.saturating_sub(1 + self.lines);
        let has_opposite = opposite < self.lines;
        let opposite = path.start_of(opposite);
        let across = |x: usize, coverage: &[u8]| {
            let place = opposite.wrapping_add(path.step.wrapping_mul(x));
            pixel(coverage, place)
        };
        if has_opposite {
            for (x, sum) in this.iter_mut().skip(2).take(width).enumerate() {
                *sum = sum.wrapping_add(entry(&ACROSS, across(x, coverage).into()));
            }
        }
        let [
            _,
            below_right,
            below_left,
            far_left,
            _,
            right,
            far_right,
            unknown,
        ] = OUTER;
        let mut decoder = self.decoder;
        let (mut from_left, mut later) = (right.wrapping_add(far_right), far_right);
        let (mut left, mut left_kind) = (OUTSIDE, 0);
        let mut right_kind = kind(above[2]);
        for place in 2..width + 2 {
            let mirrored = width + 3 - place;
            let is_known = mirrored < place;
            let over_kind = right_kind;
            right_kind = kind(above[place + 1]);
            let kinds = left_kind * 3 + over_kind;
            let odds = this[place]
                .wrapping_add(from_left)
                .wrapping_add(entry(&SIDES, kinds * 3 + right_kind));
            (from_left, later) = (later, 0);
            this[place] = if is_known { 0 } else { unknown };
            let [empty, _] = odds.to_le_bytes();
            let empty = i16::from(empty.cast_signed());
            if decoder.ask(empty) {
                pixels[place] = 0;
                (left, left_kind) = (0, 0);
                continue;
            }
            let value = if decoder.ask(odds.wrapping_sub(empty) >> 8) {
                FULL
            } else {
                let [mirrored, across] = [
                    if is_known {
                        pixels[mirrored % LINE]
                    } else {
                        OUTSIDE
                    },
                    if has_opposite {
                        across(place - 2, coverage)
                    } else {
                        OUTSIDE
                    },
                ];
                let guesses = [
                    (above[place], pixels[place]),
                    (mirrored, left),
                    (across, left),
                    (left, above[place - 1]),
                ];
                let mut copy = decoder;
                let value = copy.grey(guesses, &mut self.seen, kinds);
                decoder = copy;
                value
            };
            let said = entry(&PIXELS, value.into());
            let mut add = |place: usize, odds: i16| next[place] = next[place].wrapping_add(odds);
            add(place, said[0]);
            add(place + 1, said[1]);
            add(place - 1, said[2]);
            add(place - 2, said[3]);
            this[place] = this[place].wrapping_add(said[4]);
            from_left = from_left.wrapping_add(said[5]);
            later = said[6];
            if mirrored > place {
                this[mirrored % LINE] = this[mirrored % LINE].wrapping_add(said[7]);
            }
            pixels[place] = value;
            (left, left_kind) = (value, kind(value));
            let target = target.wrapping_add(path.step.wrapping_mul(place - 2));
            put(coverage, target, value);
        }
        let mut add = |place: usize, odds: i16| next[place] = next[place].wrapping_add(odds);
        add(2, below_right);
        add(width + 1, below_left.wrapping_add(far_left));
        add(width, far_left);
        self.decoder = decoder;
        self.lines += 1;
    }
}

/// The shapes that were drawn last, with 4 bits of coverage for each pixel.
///
/// The shapes are packed so tightly that each pixel depends on all of those before it. Whoever
/// draws keeps this memory from one step to the next, so that a shape is unpacked once and not
/// for each strip.
#[derive(Clone, Debug)]
pub struct Unpacked {
    /// The place after the first pixel of each shape, or 0 for one that is not there.
    places: [u16; SHAPES],
    coverage: [u8; KEPT],
    /// The number of bytes that are used.
    end: usize,
    /// The shape that is not complete yet.
    open: Open,
}

impl Default for Unpacked {
    fn default() -> Self {
        Self::new()
    }
}

impl Unpacked {
    /// The estimated cycles to begin a shape, and to unpack a line and each pixel of it.
    const BEGIN: u32 = 4_000;
    const LINE: u32 = 1_200;
    const PIXEL: u32 = 280;

    /// Creates an empty memory.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            places: [0; SHAPES],
            coverage: [0; KEPT],
            end: 0,
            open: Open::NONE,
        }
    }

    /// Unpacks at least a line of a shape if it is not there yet, and goes on until it is complete
    /// or until this many cycles are used up. Returns whether it is complete, and the cycles that are left.
    #[inline(never)]
    pub(crate) fn unpack(&mut self, shape: u16, frame: Frame, mut cycles: u32) -> (bool, u32) {
        if self
            .places
            .get(usize::from(shape))
            .is_none_or(|place| *place > 0)
        {
            return (true, cycles);
        }
        let path = Path::of(frame);
        if self.open.shape != usize::from(shape) + 1 {
            self.begin(shape, frame.bytes(), path.width);
            cycles = cycles.saturating_sub(Self::BEGIN);
        }
        let open = &mut self.open;
        let coverage = self.coverage.get_mut(open.start..).unwrap_or_default();
        let width = u32::try_from(path.width).unwrap_or_default();
        let line = Self::LINE + Self::PIXEL * width;
        while open.lines < path.lines {
            open.unpack_line(path, coverage);
            cycles = cycles.saturating_sub(line);
            if cycles == 0 && open.lines < path.lines {
                return (false, 0);
            }
        }
        if let Some(place) = self.places.get_mut(usize::from(shape)) {
            *place = u16::try_from(open.start + 1).unwrap_or_default();
        }
        open.shape = 0;
        (true, cycles)
    }

    /// Makes room for a shape. If there is not enough, all others go.
    fn begin(&mut self, shape: u16, bytes: usize, width: usize) {
        if self.end + bytes > KEPT {
            self.places = [0; SHAPES];
            self.end = 0;
        }
        let start = self.end;
        self.end += bytes;
        if let Some(coverage) = self.coverage.get_mut(start..self.end) {
            coverage.fill(0);
        }
        self.open.begin(shape.into(), start, width);
    }

    /// Returns the rows of a shape from its first one on, or nothing if it is not complete.
    pub(crate) fn rows(&self, shape: u16, frame: Frame) -> &[u8] {
        let place = self.places.get(usize::from(shape)).copied();
        let start = place.and_then(|place| usize::from(place).checked_sub(1));
        start
            .and_then(|start| self.coverage.get(start..start + frame.bytes()))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::{boxed::Box, vec::Vec};

    use super::{Frame, KEPT, SHAPES, Unpacked, pixel};
    use crate::{
        Area, Canvas, Colour, Font, Icon, ROWS, WIDTH,
        shapes::{BOLT, CHECKSUMS, LARGE, NARROW, SMALL},
    };

    const FRONT: Colour = Colour::new(255, 255, 255);

    fn shapes() -> impl Iterator<Item = (u16, Frame)> {
        (0..u16::try_from(SHAPES).unwrap()).map(|shape| (shape, Frame::of_shape(shape)))
    }

    /// Returns the unpacked rows of a shape, one byte for each pixel.
    fn unpacked(memory: &mut Unpacked, shape: u16, frame: Frame) -> Vec<Vec<u8>> {
        assert!(memory.unpack(shape, frame, u32::MAX).0, "shape {shape}");
        let row = |row: &[u8]| {
            let pixels = (0..usize::from(frame.width)).map(|x| pixel(row, x));
            pixels.collect()
        };
        let rows = memory.rows(shape, frame);
        rows.chunks(frame.row_bytes().max(1)).map(row).collect()
    }

    fn checksum(rows: &[Vec<u8>]) -> u32 {
        let start = u32::try_from(rows.len()).unwrap();
        rows.iter().flatten().fold(start, |sum, pixel| {
            sum.wrapping_mul(31).wrapping_add((*pixel).into())
        })
    }

    #[test]
    fn every_shape_is_the_one_that_was_packed() {
        let mut memory = Box::new(Unpacked::new());
        for ((shape, frame), expected) in shapes().zip(CHECKSUMS) {
            let rows = unpacked(&mut memory, shape, frame);
            assert_eq!(rows.len(), usize::from(frame.height), "shape {shape}");
            assert_eq!(checksum(&rows), expected, "shape {shape}");
        }
    }

    #[test]
    fn a_shape_can_be_unpacked_in_steps_and_is_not_unpacked_again() {
        let mut memory = Box::new(Unpacked::new());
        for ((shape, frame), expected) in shapes().zip(CHECKSUMS) {
            let mut steps = 1;
            while !memory.unpack(shape, frame, 4_100).0 {
                assert!(memory.rows(shape, frame).is_empty(), "shape {shape}");
                steps += 1;
            }
            assert!(steps > 1 || frame.height < 2, "shape {shape}");
            assert_eq!(memory.unpack(shape, frame, 7), (true, 7));
            assert_eq!(checksum(&unpacked(&mut memory, shape, frame)), expected);
        }
    }

    #[test]
    fn another_shape_can_come_between_two_steps() {
        let mut memory = Box::new(Unpacked::new());
        for ((shape, frame), expected) in shapes().zip(CHECKSUMS) {
            let _ = memory.unpack(shape, frame, 1);
            let other = shape ^ 1;
            unpacked(&mut memory, other, Frame::of_shape(other));
            assert_eq!(checksum(&unpacked(&mut memory, shape, frame)), expected);
        }
    }

    #[test]
    fn wrong_bytes_give_a_wrong_picture_and_nothing_worse() {
        let mut memory = Box::new(Unpacked::new());
        let all: Vec<_> = shapes().map(|(_, frame)| frame).collect();
        for shape in (0..u16::MAX).step_by(29).chain(0..400) {
            for frame in all.iter().skip(usize::from(shape % 7)).step_by(7) {
                memory.places.fill(0);
                memory.open.shape = 0;
                memory.unpack(shape, *frame, u32::MAX);
                assert!(memory.rows(shape, *frame).len() <= KEPT);
            }
        }
    }

    /// Draws one shape at a place and compares each pixel with what it has to be.
    fn check_place(memory: &mut Unpacked, icon: &Icon, frame: Frame, place: (i16, i16)) {
        let below = Colour::new(99, 40, 180);
        let columns = (3, 236);
        let rows = unpacked(memory, icon.shape(), frame);
        for top in (0..240).step_by(ROWS) {
            let mut pixels = [[below.to_pixel(); WIDTH]; ROWS];
            let area = Area::new(
                place.0 + frame.x,
                place.1 + frame.y,
                frame.width.cast_signed(),
                frame.height.cast_signed(),
            );
            let mut canvas = Canvas::part(&mut pixels, memory, top, columns);
            canvas.icon(icon, place, FRONT);
            for (y, row) in (top..).zip(pixels) {
                for (x, shown) in (0..).zip(row) {
                    let steps = usize::try_from(y - area.y)
                        .ok()
                        .and_then(|row| rows.get(row))
                        .and_then(|row| row.get(usize::try_from(x - area.x).ok()?))
                        .filter(|_| (columns.0..columns.1).contains(&x))
                        .map_or(0, |steps| u16::from(*steps));
                    let below = Colour::from_pixel(below.to_pixel());
                    let expected = below.mixed(FRONT, steps * 256 / 15).to_pixel();
                    assert_eq!(shown, expected, "{icon:?} at {place:?}, pixel {x}, {y}");
                }
            }
        }
    }

    #[test]
    fn a_shape_is_cut_off_at_each_edge() {
        let mut memory = Box::new(Unpacked::new());
        let mut places = [(100, 101), (0, 90), (230, 90), (90, 0), (90, 236)].to_vec();
        places.extend([
            (-300, 90),
            (300, 90),
            (90, -300),
            (90, 300),
            (-5, -5),
            (231, 235),
        ]);
        for (shape, frame) in shapes() {
            let icon = Icon::new(shape);
            let is_extreme = frame.width > 40 || frame.width < 4;
            let near = if is_extreme {
                &places[..]
            } else {
                &places[..5]
            };
            for place in near {
                check_place(&mut memory, &icon, frame, *place);
            }
        }
    }

    #[test]
    fn a_step_without_cycles_goes_on_with_the_same_shape() {
        let draw = |canvas: &mut Canvas<'_>| {
            canvas.clear(Colour::new(0, 0, 0));
            canvas.icon(&BOLT, (20, 0), FRONT);
            canvas.text(&LARGE, "Ag", (40, 5), FRONT);
        };
        let mut memory = Box::new(Unpacked::new());
        let mut whole = [[0; WIDTH]; ROWS];
        draw(&mut Canvas::new(&mut whole, &mut memory, 0));

        *memory = Unpacked::new();
        let mut pixels = [[0; WIDTH]; ROWS];
        let (mut first, mut steps) = (0, 0);
        loop {
            let mut canvas = Canvas::new(&mut pixels, &mut memory, 0).limited(first, 3_500);
            draw(&mut canvas);
            steps += 1;
            assert!(steps < 100, "the steps do not come to an end");
            match canvas.rest() {
                Some(rest) => first = rest,
                None => break,
            }
        }
        assert!(steps > 5, "{steps} steps");
        assert_eq!(pixels, whole);
    }

    #[test]
    fn each_font_has_its_own_characters() {
        let width = |font: &Font, text| font.width(text);
        assert_eq!(
            [&SMALL, &NARROW, &LARGE].map(|font| width(font, "A")),
            [9, 7, 15]
        );
        assert_eq!(width(&LARGE, "A "), width(&LARGE, "A"));
        assert_eq!(width(&SMALL, "\u{7f}"), 0);
    }
}
