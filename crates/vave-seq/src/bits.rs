use core::num::NonZero;

/// A set of the numbers below 32 times `WORDS`, which holds every byte if nothing else is
/// asked for. It takes no larger number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bits<const WORDS: usize = 8>([u32; WORDS]);

impl<const WORDS: usize> Bits<WORDS> {
    pub(crate) const NONE: Self = Self([0; WORDS]);

    /// Returns the numbers in ascending order.
    pub(crate) fn iter(self) -> impl Iterator<Item = usize> {
        (0..).step_by(32).zip(self.0).flat_map(|(first, word)| {
            let next = |rest: &u32| Some(rest & rest.wrapping_sub(1));
            core::iter::successors(Some(word), next)
                .take_while(|rest| *rest != 0)
                .filter_map(move |rest| Some(first + usize::try_from(rest.trailing_zeros()).ok()?))
        })
    }

    /// Returns the lowest and the highest number, or `None` if the set is empty.
    pub(crate) fn range(&self) -> Option<(u8, u8)> {
        let words = (0_u32..).step_by(32).zip(self.0);
        let mut words = words.filter_map(|(first, word)| Some((first, NonZero::new(word)?)));
        let first = words.next()?;
        let last = words.last().unwrap_or(first);
        let lowest = first.0 + first.1.trailing_zeros();
        let highest = last.0 + last.1.ilog2();
        u8::try_from(lowest).ok().zip(u8::try_from(highest).ok())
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
