use core::cell::Cell;

/// The most bytes of an item that the compiler copies without a call.
const INLINE_COPY: usize = 16;

/// The first items of an array.
#[derive(Clone, Copy, Debug)]
pub(crate) struct List<T, const N: usize> {
    items: [T; N],
    count: u8,
}

impl<T: Copy, const N: usize> List<T, N> {
    /// Creates an empty list. The unused places hold `filler`.
    pub(crate) const fn new(filler: T) -> Self {
        const { assert!(N <= u8::MAX as usize, "the count is a u8") };
        Self {
            items: [filler; N],
            count: 0,
        }
    }

    pub(crate) const fn is_full(&self) -> bool {
        self.count as usize >= N
    }

    pub(crate) const fn clear(&mut self) {
        self.count = 0;
    }

    /// Returns the number of items. The limit shows the compiler that a slice of so many
    /// items needs no check.
    #[inline]
    fn len(&self) -> usize {
        usize::from(self.count).min(N)
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[T] {
        self.items.split_at(self.len()).0
    }

    #[inline]
    pub(crate) fn as_mut_slice(&mut self) -> &mut [T] {
        let len = self.len();
        self.items.split_at_mut(len).0
    }

    /// Adds an item at the end, or does nothing when the list is full.
    pub(crate) fn push(&mut self, item: T) {
        if let Some(place) = self.items.get_mut(usize::from(self.count)) {
            *place = item;
            self.count += 1;
        }
    }

    /// Adds an item before the one at `index`, or does nothing when the list is full.
    pub(crate) fn insert(&mut self, index: usize, item: T) {
        let end = usize::from(self.count);
        let Some(rest) = self.items.get_mut(index..=end) else {
            return;
        };
        rest.copy_within(..end - index, 1);
        if let Some(place) = rest.first_mut() {
            *place = item;
            self.count += 1;
        }
    }

    /// Removes an item and closes the gap, so the others keep their order.
    ///
    /// A loop moves a few small items with fewer cycles than `copy_within`, which calls a
    /// function for long copies. For a large item, the loop itself calls it each time.
    pub(crate) fn remove(&mut self, index: usize) -> Option<T> {
        let rest = self.as_mut_slice().get_mut(index..)?;
        let removed = *rest.first()?;
        if size_of::<T>() > INLINE_COPY {
            rest.copy_within(1.., 0);
        } else {
            for places in Cell::from_mut(rest).as_slice_of_cells().windows(2) {
                if let [place, next] = places {
                    place.set(next.get());
                }
            }
        }
        self.count -= 1;
        Some(removed)
    }

    /// Keeps the items for which `keeps` returns true, in their order.
    pub(crate) fn retain(&mut self, mut keeps: impl FnMut(&T) -> bool) {
        let mut kept = 0;
        for index in 0..usize::from(self.count) {
            let Some(item) = self.items.get(index).copied() else {
                continue;
            };
            if keeps(&item)
                && let Some(place) = self.items.get_mut(usize::from(kept))
            {
                *place = item;
                kept += 1;
            }
        }
        self.count = kept;
    }
}
