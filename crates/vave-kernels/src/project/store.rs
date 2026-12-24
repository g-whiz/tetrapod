use vave_mod::Patch;
use vave_project::{
    CATALOGUE, FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, Progress, Project,
    ProjectFlash, ProjectSlot, SECTOR_BYTES, Save, SaveStart, SectorIndex, Store,
};

use super::{
    State,
    content::{Content, LARGEST, USUAL, fill},
    result_word,
};
use crate::{Digest, Event, Memory, StoreCall, random::Random};

/// More steps than any save takes: a check, 5 places to clean, 4 sectors, 64 pages, and the
/// steps for the header and the confirmation.
const MOST_STEPS: usize = 80;

/// The word of the header that holds the length of the body.
const BODY_LENGTH: usize = 3;

static ERASED: [u8; PLACE_BYTES] = [0xff; PLACE_BYTES];

/// A flash whose first place is in RAM. The others stay erased, because a single save does
/// not need them.
struct Flash<'a>(&'a mut [u8; PLACE_BYTES]);

impl Flash<'_> {
    fn part(&mut self, place: FlashPlace, start: usize, length: usize) -> Option<&mut [u8]> {
        let is_first = place.number() == 0;
        let bytes = self.0.get_mut(start..)?.get_mut(..length)?;
        is_first.then_some(bytes)
    }
}

impl ProjectFlash for Flash<'_> {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        if place.number() == 0 { self.0 } else { &ERASED }
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        let start = usize::from(sector.number()) * SECTOR_BYTES;
        if let Some(bytes) = self.part(place, start, SECTOR_BYTES) {
            bytes.fill(0xff);
        }
        Ok(())
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let start = usize::from(page.number()) * PAGE_BYTES;
        if let Some(part) = self.part(place, start, PAGE_BYTES) {
            part.copy_from_slice(bytes);
        }
        Ok(())
    }
}

pub(crate) fn run_usual(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, &USUAL, emit);
}

pub(crate) fn run_largest(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, &LARGEST, emit);
}

/// Saves a project, checks the copy, and loads it over the open project. The project then
/// has to be the one in flash, which a further save finds out.
fn run(memory: &mut Memory, content: &Content, emit: &mut dyn FnMut(Event)) {
    let State {
        project,
        scratch,
        copy,
    } = memory.start().state;
    let Ok(slot) = ProjectSlot::new(0) else {
        return;
    };
    copy.fill(0xff);
    let refused = fill(project, content, &mut Random::new());
    emit(Event::Result(refused));
    let mut store = scan(copy);
    emit(Event::CallEnd(StoreCall::Scan));
    let start = save(&mut store, slot, project);
    emit(Event::CallEnd(StoreCall::Save));
    let mut result = u32::MAX;
    if let Some(SaveStart::Writing(mut save)) = start {
        for _ in 0..MOST_STEPS {
            let progress = step(&mut save, scratch);
            emit(Event::CallEnd(StoreCall::Step));
            if progress != Some(Progress::Working) {
                result = u32::from(progress.is_none());
                break;
            }
        }
    }
    emit(Event::Result(result));
    let result = check(&store, slot, scratch);
    emit(Event::CallEnd(StoreCall::Check));
    emit(Event::Result(result));
    let result = load(&store, slot, scratch, project);
    emit(Event::CallEnd(StoreCall::Load));
    emit(Event::Result(result));
    let again = save(&mut store, slot, project);
    emit(Event::CallEnd(StoreCall::Save));
    let is_saved = matches!(again, Some(SaveStart::AlreadySaved));
    emit(Event::Result(is_saved.into()));
    let mut digest = Digest::new();
    let (words, _) = store.flash().0.as_chunks::<4>();
    let length = words.get(BODY_LENGTH).copied().unwrap_or_default();
    emit(Event::Result(u32::from_le_bytes(length)));
    for word in words {
        digest.add(u32::from_le_bytes(*word));
    }
    emit(Event::Result(digest.value()));
}

/// Stays a call, as each function below, so that the runner sees its frame.
#[inline(never)]
fn scan(copy: &mut [u8; PLACE_BYTES]) -> Store<Flash<'_>> {
    Store::scan(Flash(copy))
}

#[inline(never)]
fn save<'a, 'f>(
    store: &'a mut Store<Flash<'f>>,
    slot: ProjectSlot,
    project: &'a Project,
) -> Option<SaveStart<'a, Flash<'f>>> {
    store.save(slot, None, project).ok()
}

/// Returns the progress, or `None` when the save has failed.
#[inline(never)]
fn step(save: &mut Save<'_, Flash<'_>>, scratch: &mut Patch) -> Option<Progress> {
    save.step(&CATALOGUE, scratch).ok()
}

#[inline(never)]
fn check(store: &Store<Flash<'_>>, slot: ProjectSlot, scratch: &mut Patch) -> u32 {
    result_word(store.check(slot, &CATALOGUE, scratch))
}

#[inline(never)]
fn load(
    store: &Store<Flash<'_>>,
    slot: ProjectSlot,
    scratch: &mut Patch,
    project: &mut Project,
) -> u32 {
    result_word(store.load(slot, &CATALOGUE, scratch, project))
}
