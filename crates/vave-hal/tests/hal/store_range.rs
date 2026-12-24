extern crate alloc;

use alloc::collections::BTreeSet;

use vave_hal::store_range::{
    STORE, Unit, address, page_address, place_address, sector_address, window_address,
};
use vave_project::{FlashPlace, PageIndex, SectorIndex};

#[test]
fn sectors_and_pages_cover_the_store_once() {
    let sectors: Vec<u32> = FlashPlace::all()
        .flat_map(|place| SectorIndex::all().map(move |sector| sector_address(place, sector)))
        .collect();
    let pages: Vec<u32> = FlashPlace::all()
        .flat_map(|place| PageIndex::all().map(move |page| page_address(place, page)))
        .collect();
    assert_eq!(sectors, STORE.step_by(0x1000).collect::<Vec<_>>());
    assert_eq!(pages, STORE.step_by(0x100).collect::<Vec<_>>());
    let places: Vec<u32> = FlashPlace::all().map(place_address).collect();
    assert_eq!(places, [0xc_8000, 0xc_c000, 0xd_0000, 0xd_4000, 0xd_8000]);
}

/// The routine calculates with plain numbers, which a fault may have changed.
#[test]
fn numbers_without_a_place_give_no_address() {
    for (unit, count) in [(Unit::Sector, 4), (Unit::Page, 64)] {
        let numbers = (0..=0x1_0000)
            .chain((0..32).map(|bit| 1 << bit))
            .chain([u32::MAX]);
        let numbers = numbers.collect::<BTreeSet<_>>();
        let mut found = BTreeSet::new();
        for place in (0..=300).chain([1 << 18, 1 << 30, u32::MAX]) {
            for number in &numbers {
                let result = address(place, unit, *number);
                assert_eq!(result.is_some(), place < 5 && *number < count);
                found.extend(result);
            }
        }
        let expected = STORE.step_by(usize::try_from(unit.bytes()).unwrap());
        assert!(found.into_iter().eq(expected));
    }
}

#[test]
fn the_window_shows_the_store_after_the_boot_area() {
    assert_eq!(window_address(STORE.start), 0x020c_4000);
    assert_eq!(window_address(STORE.end), 0x020d_8000);
}
