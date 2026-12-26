/// A set of bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bits([u32; 8]);

impl Bits {
    pub(crate) const NONE: Self = Self([0; 8]);

    /// Returns the numbers in ascending order.
    pub(crate) fn iter(self) -> impl Iterator<Item = usize> {
        (0..256).step_by(32).zip(self.0).flat_map(|(first, word)| {
            let next = |rest: &u32| Some(rest & rest.wrapping_sub(1));
            core::iter::successors(Some(word), next)
                .take_while(|rest| *rest != 0)
                .filter_map(move |rest| Some(first + usize::try_from(rest.trailing_zeros()).ok()?))
        })
    }

    pub(crate) fn contains(&self, number: u8) -> bool {
        let word = self.0.get(usize::from(number / 32));
        word.is_some_and(|word| word & (1 << (number % 32)) != 0)
    }

    pub(crate) fn insert(&mut self, number: u8) {
        if let Some(word) = self.0.get_mut(usize::from(number / 32)) {
            *word |= 1 << (number % 32);
        }
    }

    pub(crate) fn remove(&mut self, number: u8) {
        if let Some(word) = self.0.get_mut(usize::from(number / 32)) {
            *word &= !(1 << (number % 32));
        }
    }

    pub(crate) fn remove_all(&mut self, numbers: &Self) {
        for (word, other) in self.0.iter_mut().zip(numbers.0) {
            *word &= !other;
        }
    }
}
