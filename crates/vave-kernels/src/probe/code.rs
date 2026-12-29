use core::hint::black_box;

/// The functions, of about 1 KiB each, which lie in the flash one after another.
const LEAVES: usize = 40;
/// The parts of a leaf, of about 64 bytes each.
const CHUNKS: usize = 16;

/// A way through some of the leaves.
#[derive(Clone, Copy)]
pub(super) struct Walk {
    start: usize,
    leaves: usize,
    /// The distance from the start of a leaf to that of the next one, in leaves.
    stride: usize,
    /// The parts that run in each leaf.
    chunks: usize,
    is_backwards: bool,
}

impl Walk {
    /// The leaves after the first 8, for other code in the cache.
    pub(super) const REST: Self = Self {
        start: 8,
        ..Self::whole(LEAVES - 8)
    };

    pub(super) const fn whole(leaves: usize) -> Self {
        Self {
            start: 0,
            leaves,
            stride: 1,
            chunks: CHUNKS,
            is_backwards: false,
        }
    }

    /// Returns whether it runs all of the first `leaves` leaves in order.
    pub(super) const fn is_whole(self, leaves: usize) -> bool {
        let is_in_order = self.start == 0 && self.stride == 1 && !self.is_backwards;
        is_in_order && self.leaves == leaves && self.chunks == CHUNKS
    }

    pub(super) const fn entries(leaves: usize, stride: usize) -> Self {
        Self {
            stride,
            ..Self::whole(leaves).with_chunks(1)
        }
    }

    pub(super) const fn with_chunks(self, chunks: usize) -> Self {
        Self { chunks, ..self }
    }

    /// The same leaves from the last one to the first.
    pub(super) const fn backwards(self) -> Self {
        Self {
            is_backwards: true,
            ..self
        }
    }

    /// As many leaves after these.
    pub(super) const fn after_leaves(self) -> Self {
        Self {
            start: self.start + self.leaves,
            ..self
        }
    }

    pub(super) fn run(self) {
        let mut value = black_box(1);
        for place in 0..self.leaves {
            let place = if self.is_backwards {
                self.leaves - 1 - place
            } else {
                place
            };
            value = call(self.start + place * self.stride, value, self.chunks);
        }
        black_box(value);
    }
}

/// Changes `value` in a way that no compiler shortens, in the first `chunks` parts, of which
/// there is at least one. The last part is shorter, which gives a leaf exactly 1 KiB on the
/// device.
#[inline(never)]
fn leaf<const NUMBER: u32>(mut value: u32, chunks: usize) -> u32 {
    macro_rules! mix {
        ($chunk:literal: $($step:literal)*) => {
            $(value = value.wrapping_add(value << $step) ^ (0x5a00_0001 + NUMBER * 0x1_0000 + $chunk * 0x100 + $step);)*
        };
    }
    macro_rules! chunks {
        ($($chunk:literal)*) => {
            $(
                if chunks == $chunk {
                    return value;
                }
                mix!($chunk: 1 2 3 4 5);
            )*
        };
    }
    mix!(0: 1 2 3 4 5);
    chunks!(1 2 3 4 5 6 7 8 9 10 11 12 13 14);
    if chunks == 15 {
        return value;
    }
    mix!(15: 1 2 3 4);
    value
}

macro_rules! leaves {
    ($($number:literal)*) => {
        fn call(number: usize, value: u32, chunks: usize) -> u32 {
            match number {
                $($number => leaf::<$number>(value, chunks),)*
                _ => value,
            }
        }
    };
}

leaves! {
    0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
    16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
    32 33 34 35 36 37 38 39
}
