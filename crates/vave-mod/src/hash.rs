#[inline]
const fn mixed(hash: u32, word: u32) -> u32 {
    let word = hash.wrapping_add(0x9e37_79b9) ^ word;
    let word = (word ^ word >> 16).wrapping_mul(0x85eb_ca6b);
    let word = (word ^ word >> 13).wrapping_mul(0xc2b2_ae35);
    word ^ word >> 16
}

/// Mixes `words` into `seed`, for random values that repeat.
///
/// The number and the order of the words matter. Stored projects depend on the
/// result, so it never changes. The function is safe to call in the audio path,
/// where its cost grows with the number of words.
///
/// # Examples
///
/// ```
/// use vave_mod::hash;
///
/// let (seed, pass, step) = (1234, 0, 5);
/// assert_eq!(hash(seed, &[pass, step]), hash(seed, &[pass, step]));
/// assert_ne!(hash(seed, &[pass, step]), hash(seed, &[step, pass]));
/// ```
#[must_use]
pub fn hash(seed: u32, words: &[u32]) -> u32 {
    words.iter().fold(seed, |hash, word| mixed(hash, *word))
}

/// The random values of one slot, or of the notes themselves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RandomStream(u32);

impl RandomStream {
    pub(crate) const fn new(seed: u32, number: u8) -> Self {
        Self(mixed(seed, number as u32))
    }

    /// Returns the values that belong to a note.
    #[inline]
    pub(crate) const fn of_note(self, note: u32) -> NoteStream {
        NoteStream(mixed(self.0, note))
    }
}

/// The random values of a slot for one note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NoteStream(u32);

impl NoteStream {
    /// Returns the value from -1 to 1 at a place in the sequence.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the shift leaves 24 bits, which an f32 holds exactly"
    )]
    #[inline]
    pub(crate) fn value(self, index: u32) -> f32 {
        let hash = mixed(self.0, index);
        (hash.cast_signed() >> 8) as f32 / 8_388_608.0
    }
}
