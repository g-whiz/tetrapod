use core::num::NonZeroU8;

/// The place of an item that a clip has taken from a [`Pool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoolIndex(NonZeroU8);

impl PoolIndex {
    fn new(position: u32) -> Option<Self> {
        let number = u8::try_from(position).ok()?.checked_add(1)?;
        NonZeroU8::new(number).map(Self)
    }

    fn position(self) -> usize {
        usize::from(self.0.get()) - 1
    }
}

/// Items of which each is free or belongs to one owner, with a bit in `free` for
/// each free one.
#[derive(Clone, Debug)]
pub(crate) struct Pool<T, const N: usize> {
    items: [T; N],
    free: u64,
}

impl<T: Copy, const N: usize> Pool<T, N> {
    const ALL_FREE: u64 = {
        assert!(N > 0 && N <= 64, "the map of free items has 64 bits");
        u64::MAX >> (64 - N)
    };

    pub(crate) const fn new(item: T) -> Self {
        Self {
            items: [item; N],
            free: Self::ALL_FREE,
        }
    }

    /// Takes a free item and gives it a value.
    pub(crate) fn take(&mut self, item: T) -> Option<PoolIndex> {
        let position = self.free.trailing_zeros();
        let index = PoolIndex::new(position)?;
        *self.items.get_mut(index.position())? = item;
        self.free ^= 1_u64.checked_shl(position)?;
        Some(index)
    }

    pub(crate) fn release(&mut self, index: PoolIndex) {
        self.free |= 1 << index.position();
    }

    /// Takes the items of `other`, without a pool on the stack.
    pub(crate) fn copy_from(&mut self, other: &Self) {
        let Self { items, free } = self;
        items.copy_from_slice(&other.items);
        *free = other.free;
    }

    /// Frees every item, and gives each the value of a new pool.
    pub(crate) fn start_anew(&mut self, item: T) {
        self.items.fill(item);
        self.release_all();
    }

    pub(crate) const fn release_all(&mut self) {
        self.free = Self::ALL_FREE;
    }

    pub(crate) fn get(&self, index: PoolIndex) -> Option<&T> {
        self.items.get(index.position())
    }

    pub(crate) fn get_mut(&mut self, index: PoolIndex) -> Option<&mut T> {
        self.items.get_mut(index.position())
    }

    pub(crate) const fn free_count(&self) -> u32 {
        self.free.count_ones()
    }
}
