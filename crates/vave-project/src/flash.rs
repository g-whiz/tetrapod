use crate::{
    FlashPlace, PageIndex, SectorIndex,
    counts::{PAGE_BYTES, PLACE_BYTES},
};

/// The reason why an erase or a program did not succeed.
#[expect(
    clippy::exhaustive_enums,
    reason = "a store has to tell both apart, and nothing else can happen to the flash"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlashError {
    /// The operation began, or may have begun, and did not end without a fault. The sector or
    /// page may hold something else.
    Failed,
    /// The operation did not begin, and the flash holds what it held before. This says
    /// nothing against the place, so another try can succeed.
    Refused,
}

impl core::fmt::Display for FlashError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Failed => "flash operation failed",
            Self::Refused => "flash operation refused",
        })
    }
}

impl core::error::Error for FlashError {}

/// The flash that holds the projects and nothing else.
///
/// The trait has no addresses, so its user cannot name a byte outside the flash
/// places. An implementation returns from a write only when the flash has
/// finished it or a time limit has passed. After a write,
/// [`bytes`](Self::bytes) returns what the flash holds, and nothing from a cache
/// that is older.
///
/// Only one value for the flash of a device exists, and it does not implement
/// [`Clone`]. Two of them would allow two stores, and each would trust what it
/// remembers while the other one writes.
pub trait ProjectFlash {
    /// Returns the bytes of a flash place.
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES];

    /// Makes the next [`bytes`](Self::bytes) of a place come from the flash and not from a
    /// cache, so that a wrong read does not repeat itself. A flash without a cache does nothing.
    fn refresh(&mut self, place: FlashPlace);

    /// Sets every bit of a sector.
    ///
    /// # Errors
    ///
    /// Returns [`FlashError::Failed`] when the sector may hold something else, and
    /// [`FlashError::Refused`] when nothing has changed.
    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError>;

    /// Clears the bits of a page that are 0 in `bytes`. A [`Store`](crate::Store) also
    /// programs zeros over a page that holds data.
    ///
    /// # Errors
    ///
    /// Returns [`FlashError::Failed`] when the page may hold something else, and
    /// [`FlashError::Refused`] when nothing has changed.
    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError>;
}

/// Lends a flash to a store, for example one in a static.
impl<F: ProjectFlash> ProjectFlash for &mut F {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        F::bytes(self, place)
    }

    fn refresh(&mut self, place: FlashPlace) {
        F::refresh(self, place);
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        F::erase(self, place, sector)
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        F::program(self, place, page, bytes)
    }
}
