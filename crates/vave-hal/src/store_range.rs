//! The range of flash that holds the projects.

use vave_project::{
    FlashPlace, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex, SECTOR_BYTES, SectorIndex,
};

/// The addresses of the store in flash, from the first byte to the one after the last.
pub const STORE: core::ops::Range<u32> = START..END;

/// The only sector that an image with the feature `flash-sector` and without `flash-store` may
/// write. The three bytes of its address differ, so an address whose bytes are in another
/// order leads elsewhere.
pub const TEST_SECTOR: core::ops::Range<u32> = 0xd_5000..0xd_6000;

const START: u32 = 0xc_8000;
const END: u32 = 0xd_c000;
/// What a flash write to the application may cover.
pub(crate) const APPLICATION: (u32, u32) = (0x0_4000, 0xd_c000);
/// The boot area, the two ranges of the unit data, and the end of the flash.
const FORBIDDEN: [(u32, u32); 4] = [
    (0x0_0000, 0x0_4000),
    (0xe_0000, 0xe_5000),
    (0xe_8000, 0xe_a000),
    (0xf_f000, 0x10_0000),
];

/// The flash address that the first byte of the window shows.
const WINDOW_START: u32 = 0x0_4000;
const WINDOW: u32 = 0x0200_0000;

const PLACE: u32 = 0x4000;
const SECTOR: u32 = 0x1000;
const PAGE: u32 = 0x100;
const PLACE_COUNT: u32 = 5;

/// How many places of the application prove the address on the bus.
pub(crate) const PROBES: usize = 4;

/// Returns the places where a read without the window has to give what the window shows: the
/// first and the last bytes of the application, and two addresses between them.
///
/// The two differ in each of the 20 bits that the chip uses, and the bytes of each one differ,
/// so a bit or a byte that is lost, stuck, or in the wrong place leads elsewhere. The first
/// byte is none that permits, begins, or ends a write, for a chip that takes it for a command.
/// Returns `None` when the application ends too early.
pub(crate) const fn probes(application_bytes: u32) -> Option<[u32; PROBES]> {
    const MIDDLE: [u32; 2] = [0x5_e5c3, 0xa_1a3c];
    const _: () = assert!(MIDDLE[0] ^ MIDDLE[1] == 0xf_ffff);
    let last = WINDOW_START + application_bytes - PAGE;
    if last <= MIDDLE[1] || last > START - PAGE {
        return None;
    }
    Some([APPLICATION.0, MIDDLE[0], MIDDLE[1], last])
}

/// Returns whether 256 bytes from an address on lie in front of the store and behind the boot
/// area.
#[inline(always)]
pub(crate) const fn is_probe(address: u32) -> bool {
    APPLICATION.0 <= address && address <= START - PAGE
}

const _: () = {
    assert!(START.is_multiple_of(SECTOR) && END.is_multiple_of(SECTOR));
    assert!(APPLICATION.0 <= START && START < END && END <= APPLICATION.1);
    assert!(END - START == PLACE_COUNT * PLACE);
    let mut index = 0;
    while index < FORBIDDEN.len() {
        let (start, end) = FORBIDDEN[index];
        assert!(end <= START || END <= start);
        index += 1;
    }
    assert!(START <= TEST_SECTOR.start && TEST_SECTOR.end <= END);
    assert!(TEST_SECTOR.end - TEST_SECTOR.start == SECTOR);
    assert!(PLACES == 5 && PLACE_BYTES == 0x4000 && SECTOR_BYTES == 0x1000 && PAGE_BYTES == 0x100);
};

/// The unit of an operation: a sector for an erase, a page for a program.
#[expect(
    clippy::exhaustive_enums,
    reason = "the chip erases sectors and programs pages, and the driver does nothing else"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// 4 KiB.
    Sector,
    /// 256 bytes.
    Page,
}

impl Unit {
    /// Returns the number of bytes.
    #[inline(always)]
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Sector => SECTOR,
            Self::Page => PAGE,
        }
    }
}

/// Returns the flash address of a sector or page of a place, or `None` when there is no such
/// one.
///
/// The function takes any numbers, because the driver calculates each address again directly
/// before a command, from numbers that a fault may have changed. It compares the address with
/// the range as well as the numbers with their limits.
#[inline(always)]
#[must_use]
pub const fn address(place: u32, unit: Unit, number: u32) -> Option<u32> {
    let bytes = unit.bytes();
    if place >= PLACE_COUNT || number >= PLACE / bytes {
        return None;
    }
    let address = START + place * PLACE + number * bytes;
    if address < START || address > END - bytes || address & (bytes - 1) != 0 {
        return None;
    }
    Some(address)
}

/// Returns the address like [`address`], and `None` for a unit that `limit` does not hold.
#[inline(always)]
#[must_use]
pub(crate) const fn address_within(
    limit: &core::ops::Range<u32>,
    place: u32,
    unit: Unit,
    number: u32,
) -> Option<u32> {
    match address(place, unit, number) {
        Some(address) if limit.start <= address && address <= limit.end - unit.bytes() => {
            Some(address)
        }
        _ => None,
    }
}

/// Returns the flash address of a sector.
#[must_use]
pub const fn sector_address(place: FlashPlace, sector: SectorIndex) -> u32 {
    place_address(place) + sector.number() as u32 * SECTOR
}

/// Returns the flash address of a page.
#[must_use]
pub const fn page_address(place: FlashPlace, page: PageIndex) -> u32 {
    place_address(place) + page.number() as u32 * PAGE
}

/// Returns the flash address of the first byte of a place.
#[must_use]
pub const fn place_address(place: FlashPlace) -> u32 {
    START + place.number() as u32 * PLACE
}

/// Returns the address at which the window shows a byte of the store.
#[inline(always)]
#[must_use]
pub const fn window_address(flash: u32) -> u32 {
    WINDOW + flash - WINDOW_START
}
