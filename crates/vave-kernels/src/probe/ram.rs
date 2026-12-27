use core::hint::black_box;

const BYTES: usize = 4096;

/// How the RAM is used.
#[derive(Clone, Copy)]
pub(super) enum Access {
    Loads8,
    Loads16,
    Loads32,
    Loads64,
    Stores8,
    Stores16,
    Stores32,
    Stores64,
    /// Reads each word directly after it was written.
    ReadAfterWrite,
    /// Reads another word after each write.
    ReadBesideWrite,
    /// Reads the place of the next word from each word.
    Chase,
    Copy,
}

/// Memory of 4 KiB for each width.
#[derive(Clone, Debug)]
pub(super) struct Ram {
    bytes: [u8; BYTES],
    halves: [u16; BYTES / 2],
    words: [u32; BYTES / 4],
    doubles: [u64; BYTES / 8],
}

impl Ram {
    pub(super) const fn new() -> Self {
        Self {
            bytes: [0; _],
            halves: [0; _],
            words: [0; _],
            doubles: [0; _],
        }
    }

    pub(super) fn run(&mut self, access: Access) {
        match access {
            Access::Loads8 => load(&self.bytes, |sum: u32, value| sum ^ u32::from(value)),
            Access::Loads16 => load(&self.halves, |sum: u32, value| sum ^ u32::from(value)),
            Access::Loads32 => load(&self.words, |sum: u32, value| sum ^ value),
            Access::Loads64 => load(&self.doubles, |sum: u64, value| sum ^ value),
            Access::Stores8 => store(&mut self.bytes),
            Access::Stores16 => store(&mut self.halves),
            Access::Stores32 => store(&mut self.words),
            Access::Stores64 => store(&mut self.doubles),
            Access::ReadAfterWrite => write_and_read(&mut self.words, 0),
            Access::ReadBesideWrite => write_and_read(&mut self.words, BYTES / 8),
            Access::Chase => chase(&mut self.words),
            Access::Copy => {
                let (from, to) = self.words.split_at_mut(BYTES / 8);
                to.copy_from_slice(black_box(from));
                black_box(to);
            }
        }
    }
}

#[inline(never)]
fn load<T: Copy, S: Default>(memory: &[T], add: impl Fn(S, T) -> S) {
    let sum = memory
        .iter()
        .fold(S::default(), |sum, value| add(sum, *value));
    black_box(sum);
}

/// Writes another value to each place, so that the compiler cannot join the writes.
#[inline(never)]
fn store<T: From<u8>>(memory: &mut [T]) {
    let mut value = 0_u8;
    for place in &mut *memory {
        *place = T::from(value);
        value = value.wrapping_add(1);
    }
    black_box(memory);
}

#[inline(never)]
fn write_and_read(words: &mut [u32], distance: usize) {
    let (distance, mut value) = (black_box(distance), 1);
    for place in 0..words.len() / 2 {
        if let Some(word) = words.get_mut(place) {
            *word = value;
        }
        value = words.get(place + distance).map_or(0, |word| word + 1);
    }
    black_box(value);
}

#[inline(never)]
fn chase(words: &mut [u32]) {
    let count = words.len();
    for (place, word) in (1..).zip(&mut *words) {
        *word = place;
    }
    let mut place = 0;
    for _ in 0..count {
        let next = words.get(place).copied().unwrap_or(0);
        place = usize::try_from(next).unwrap_or(0) % BYTES;
    }
    black_box(place);
}
