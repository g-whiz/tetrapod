/// A 32-bit hash of results, which shows whether two long runs gave the same
/// ones.
///
/// # Examples
///
/// ```
/// use vave_kernels::Digest;
///
/// let digest = |words: [u32; 2]| {
///     let mut digest = Digest::new();
///     words.into_iter().for_each(|word| digest.add(word));
///     digest.value()
/// };
/// assert_eq!(digest([1, 2]), digest([1, 2]));
/// assert_ne!(digest([1, 2]), digest([2, 1]));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digest(u32);

impl Digest {
    /// Creates the digest of no results.
    #[must_use]
    pub const fn new() -> Self {
        Self(0x811c_9dc5)
    }

    /// Adds the next result.
    pub const fn add(&mut self, word: u32) {
        self.0 = (self.0 ^ word).wrapping_mul(0x0100_0193).rotate_left(5);
    }

    /// Returns the hash of all results so far.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

impl Default for Digest {
    fn default() -> Self {
        Self::new()
    }
}
