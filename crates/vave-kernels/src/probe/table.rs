use core::hint::black_box;

const WORD: usize = 4;
const WORDS: usize = 36 * 1024 / WORD;

/// Constants in the flash.
static TABLE: [u32; WORDS] = {
    let mut words = [0; WORDS];
    let (mut place, mut value) = (0, 1_u32);
    while place < WORDS {
        value ^= value << 13;
        value ^= value >> 17;
        value ^= value << 5;
        words[place] = value;
        place += 1;
    }
    words
};

/// Some reads of the table with a fixed distance.
#[derive(Clone, Copy)]
pub(super) struct Reads {
    start: usize,
    count: usize,
    /// The distance in words.
    stride: usize,
    is_shuffled: bool,
    is_backwards: bool,
}

impl Reads {
    /// The table after its first 4 KiB, for other constants in the cache.
    pub(super) const REST: Self = Self {
        start: 4 * 1024 / WORD,
        ..Self::lines(32)
    };

    /// One read for each 64 bytes of `kibibytes`.
    pub(super) const fn lines(kibibytes: usize) -> Self {
        Self::spread(kibibytes * 16, 64)
    }

    pub(super) const fn spread(count: usize, bytes: usize) -> Self {
        Self {
            start: 0,
            count,
            stride: bytes / WORD,
            is_shuffled: false,
            is_backwards: false,
        }
    }

    /// Returns whether it reads each line of the first `kibibytes` in no order.
    pub(super) const fn is_shuffled(self, kibibytes: usize) -> bool {
        let lines = Self::lines(kibibytes);
        self.is_shuffled && self.count == lines.count && self.stride == lines.stride
    }

    /// The same reads in an order without a pattern.
    pub(super) const fn shuffled(self) -> Self {
        Self {
            is_shuffled: true,
            ..self
        }
    }

    /// The same reads from the last one to the first.
    pub(super) const fn backwards(self) -> Self {
        Self {
            is_backwards: true,
            ..self
        }
    }

    /// The same reads `words` later.
    pub(super) const fn after_words(self, words: usize) -> Self {
        Self {
            start: self.start + words,
            ..self
        }
    }

    /// As many reads up to the end of the table.
    pub(super) const fn at_end(self) -> Self {
        Self {
            start: WORDS - self.count * self.stride,
            ..self
        }
    }

    pub(super) fn run(self) {
        let mut sum = 0;
        let mut place = 0;
        for _ in 0..self.count {
            sum ^= self.read(place);
            place = if self.is_shuffled {
                self.after(place)
            } else {
                place + 1
            };
        }
        black_box(sum);
    }

    fn read(self, place: usize) -> u32 {
        let place = if self.is_backwards {
            self.count - 1 - place
        } else {
            place
        };
        let word = self.start + place * self.stride;
        if let Some(value) = TABLE.get(word) {
            *value
        } else {
            0
        }
    }

    /// Returns the next place of a sequence that visits each one once.
    fn after(self, mut place: usize) -> usize {
        let mask = self.count.next_power_of_two() - 1;
        loop {
            place = place.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) & mask;
            if place < self.count {
                return place;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Reads;

    #[test]
    fn the_order_without_a_pattern_visits_each_place_once() {
        for reads in [4, 24, 28, 32, 36].map(Reads::lines) {
            let mut seen = [false; 576];
            let mut place = 0;
            for _ in 0..reads.count {
                assert!(!core::mem::replace(&mut seen[place], true));
                place = reads.after(place);
            }
            assert_eq!(place, 0);
        }
    }
}
