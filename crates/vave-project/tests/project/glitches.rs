//! Reads that return a wrong bit of a header, while the flash itself holds the right one.

use core::{cell::Cell, ops::Range};

use vave_mod::Patch;
use vave_project::{
    DamagedCopy, FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex, Progress,
    Project, ProjectFlash, SECTOR_BYTES, SaveError, SaveStart, SectorIndex, SlotContent, Store,
};

use crate::{
    compare::assert_same,
    flash::{Unit, slot},
    labels::label,
    modules::CATALOGUE,
    raw::Bytes,
    stores::named,
};

/// A byte of the sequence number.
const HEADER_BYTE: usize = 8;

#[derive(Clone)]
struct Glitchy {
    places: Vec<Bytes>,
    /// The same places, each with one wrong bit in the header.
    wrong: Vec<Bytes>,
    /// The place that reads wrong until an erase, and the numbers of the reads that do.
    glitch: (u8, Range<usize>),
    reads: Cell<usize>,
    /// Whether a cache answers every read until the store refreshes a place. The numbers of the
    /// glitch then count how often it has done so.
    is_cached: bool,
    refreshes: usize,
    erased: Vec<u8>,
}

impl Glitchy {
    fn new(unit: &Unit, glitch: (u8, Range<usize>)) -> Self {
        let places: Vec<Bytes> = (0..5).map(|place| unit.place(place).clone()).collect();
        let mut wrong = places.clone();
        for bytes in &mut wrong {
            bytes[HEADER_BYTE] ^= 1;
        }
        Self {
            places,
            wrong,
            glitch,
            reads: Cell::new(0),
            is_cached: false,
            refreshes: 0,
            erased: Vec::new(),
        }
    }

    fn write(&mut self, place: FlashPlace, start: usize, new: &[u8]) {
        let place = usize::from(place.number());
        self.places[place][start..][..new.len()].copy_from_slice(new);
        self.wrong[place] = self.places[place].clone();
        self.wrong[place][HEADER_BYTE] ^= 1;
    }
}

impl ProjectFlash for Glitchy {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let read = self.reads.replace(self.reads.get() + 1);
        let read = if self.is_cached { self.refreshes } else { read };
        let place = place.number();
        let is_wrong = self.glitch.0 == place && self.glitch.1.contains(&read);
        let places = if is_wrong { &self.wrong } else { &self.places };
        &places[usize::from(place)]
    }

    fn refresh(&mut self, _: FlashPlace) {
        self.refreshes += 1;
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        self.erased.push(place.number());
        if self.glitch.0 == place.number() {
            self.glitch.1 = 0..0;
        }
        let start = usize::from(sector.number()) * SECTOR_BYTES;
        self.write(place, start, &[0xff; SECTOR_BYTES]);
        Ok(())
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        self.write(place, usize::from(page.number()) * PAGE_BYTES, bytes);
        Ok(())
    }
}

fn save(
    store: &mut Store<Glitchy>,
    number: u8,
    replace: Option<DamagedCopy>,
    project: &Project,
) -> Result<(), SaveError> {
    let mut scratch = Patch::new();
    let start = store.save(slot(number), replace, project, &CATALOGUE, &mut scratch)?;
    if let SaveStart::Writing(mut save) = start {
        while save.step()? == Progress::Working {}
    }
    Ok(())
}

fn load(store: &Store<Glitchy>, number: u8) -> Project {
    let mut project = Project::new();
    let mut scratch = Patch::new();
    store
        .load(slot(number), &CATALOGUE, &mut scratch, &mut project)
        .unwrap();
    project
}

/// Returns a flash with a project in every slot.
fn full() -> Unit {
    let mut unit = Unit::new(1);
    for (number, name) in (0..).zip(["A", "B", "C", "D"]) {
        unit.save(number, &named(name)).unwrap();
    }
    unit
}

#[test]
fn one_wrong_read_of_a_header_loses_no_project() {
    let unit = full();
    let reads = {
        let mut store = Store::scan(Glitchy::new(&unit, (0, 0..0)));
        save(&mut store, 0, None, &named("New A")).unwrap();
        store.flash().reads.get()
    };
    for place in 0..5 {
        for read in 0..reads {
            let mut store = Store::scan(Glitchy::new(&unit, (place, read..read + 1)));
            let result = save(&mut store, 0, None, &named("New A"));
            let mut flash = store.into_flash();
            flash.glitch.1 = 0..0;
            let store = Store::scan(flash);
            let saved = label(&load(&store, 0));
            assert!(saved == "New A" || result.is_err() && saved == "A");
            for (number, name) in (1..).zip(["B", "C", "D"]) {
                assert_same(&load(&store, number), &named(name));
            }
        }
    }
}

/// The cache holds a header with a wrong bit. The start fetches the place again before it takes the
/// slot for empty.
#[test]
fn a_wrong_header_in_the_cache_is_fetched_again() {
    let unit = full();
    for (place, name) in (0..).zip(["A", "B", "C", "D"]) {
        let first_look = usize::from(place) + 1;
        let mut flash = Glitchy::new(&unit, (place, 0..first_look + 1));
        flash.is_cached = true;
        let store = Store::scan(flash);
        assert_eq!(store.slot(slot(place)).content(), SlotContent::Ready);
        assert_same(&load(&store, place), &named(name));
    }
}

/// The header of a project reads wrong at every read after the start.
#[test]
fn a_header_that_was_valid_since_the_start_is_not_erased() {
    let unit = full();
    let start = Store::scan(Glitchy::new(&unit, (0, 0..0)));
    let after = start.flash().reads.get();
    for number in 1..4 {
        let glitch = (number, after..usize::MAX);
        let mut store = Store::scan(Glitchy::new(&unit, glitch));
        for name in ["Second A", "Third A", "Fourth A"] {
            save(&mut store, 0, None, &named(name)).unwrap();
            assert!(!store.flash().erased.contains(&number));
            assert_eq!(store.slot(slot(number)).content(), SlotContent::Damaged);
        }
        store.flash_mut().glitch.1 = 0..0;
        store.rescan();
        for (number, name) in (0..).zip(["Fourth A", "B", "C", "D"]) {
            assert_same(&load(&store, number), &named(name));
        }
    }
}

/// The same with the newer one of two versions, which takes the last room.
#[test]
fn a_newer_version_that_cannot_be_read_any_more_needs_the_yes_of_the_user() {
    let mut unit = full();
    unit.save(3, &named("New D")).unwrap();
    let newer = u8::try_from(PLACES).unwrap() - 1;
    let start = Store::scan(Glitchy::new(&unit, (0, 0..0)));
    let glitch = (newer, start.flash().reads.get()..usize::MAX);
    let mut store = Store::scan(Glitchy::new(&unit, glitch));

    let refused = save(&mut store, 0, None, &named("New A"));
    let Err(SaveError::DamagedCopy(copy)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(copy.slot(), slot(3));
    assert_eq!(store.flash().erased, []);
    assert!(store.slot(slot(3)).is_older_copy());
    assert_same(&load(&store, 3), &named("D"));

    save(&mut store, 0, Some(copy), &named("New A")).unwrap();
    assert_eq!(store.flash().erased[0], newer);
    assert_same(&load(&store, 0), &named("New A"));
}
