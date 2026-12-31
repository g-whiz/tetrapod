use core::fmt;

use vave_mod::Patch;
use vave_project::{
    CATALOGUE, DamagedCopy, FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex,
    Progress, Project, ProjectFlash, ProjectSlot, SECTOR_BYTES, SaveError, SaveStart, SectorIndex,
    SlotContent, SlotState, Store,
};
use vave_ui::{
    Interface, Miniature, ProjectNumber, ProjectRequest, RequestOutcome, Session, StoredProject,
};

use crate::{
    KeepError,
    stored::{open_project, write_project},
};

/// What a [`Keeper`] keeps outside of the stack.
pub struct KeeperMemory {
    project: Project,
    scratch: Patch,
}

impl fmt::Debug for KeeperMemory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeeperMemory")
            .finish_non_exhaustive()
    }
}

impl KeeperMemory {
    /// Creates the memory. A constant or a static holds the result without a temporary copy on
    /// the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            project: Project::new(),
            scratch: Patch::new(),
        }
    }

    /// Empties the memory where it lies, without a copy on the stack.
    pub fn clear(&mut self) {
        self.project.clear();
        self.scratch.clone_from(const { &Patch::new() });
    }
}

impl Default for KeeperMemory {
    fn default() -> Self {
        Self::new()
    }
}

/// Keeps the projects of an [`Interface`] in a flash.
///
/// # Examples
///
/// ```
/// use vave_demo::{Keeper, KeeperMemory, RamFlash};
/// use vave_ui::{Interface, Screen, Session};
///
/// let (mut memory, mut flash) = (Box::new(KeeperMemory::new()), Box::new(RamFlash::new()));
/// let mut keeper = Keeper::new(&mut *flash, &mut memory);
/// let (mut interface, mut session) = (Interface::new(), Box::new(Session::new()));
/// keeper.offer(&mut interface);
/// assert_eq!(interface.screen(), Screen::Overview, "no project is saved");
/// keeper.serve(&mut interface, &mut session, |_, _| ());
/// ```
#[derive(Debug)]
pub struct Keeper<'a, F> {
    store: Store<F>,
    memory: &'a mut KeeperMemory,
    last_error: Option<KeepError>,
}

impl<'a, F: ProjectFlash> Keeper<'a, F> {
    /// Reads which projects `flash` holds, and writes nothing.
    pub fn new(flash: F, memory: &'a mut KeeperMemory) -> Self {
        Self {
            store: Store::scan(flash),
            memory,
            last_error: None,
        }
    }

    /// Returns the flash, for example to prepare it for a write.
    pub const fn flash_mut(&mut self) -> &mut F {
        self.store.flash_mut()
    }

    /// Returns the flash.
    #[must_use]
    pub fn into_flash(self) -> F {
        self.store.into_flash()
    }

    /// Returns why the last request has failed, or nothing if it has not.
    #[must_use]
    pub const fn last_error(&self) -> Option<KeepError> {
        self.last_error
    }

    /// Lets the interface show the list of projects if there is one, and the empty project in
    /// the first place otherwise. A project that cannot be opened counts as one.
    ///
    /// It loads every project, which takes far longer than a block.
    pub fn offer(&mut self, interface: &mut Interface) {
        let mut stored = [StoredProject::Empty; 4];
        for (stored, number) in stored.iter_mut().zip(ProjectNumber::all()) {
            *stored = self.look_at(number);
        }
        let is_new = stored.iter().all(|stored| *stored == StoredProject::Empty);
        interface.offer_projects(&stored, is_new.then(ProjectNumber::default));
    }

    /// Saves the session as the first project of an erased flash, and offers it as the open one,
    /// also after an error.
    ///
    /// # Errors
    ///
    /// Returns the reason why the session could not be saved.
    pub fn offer_as_first(
        &mut self,
        interface: &mut Interface,
        session: &mut Session,
    ) -> Result<(), KeepError> {
        let first = ProjectNumber::default();
        let saved = write_project(session, &mut self.memory.project)
            .and_then(|()| self.save(first, &mut || ()));
        let mut stored = [StoredProject::Empty; 4];
        if saved.is_ok() {
            stored[0] = StoredProject::Ready(Miniature::of(session.song()));
            session.set_saved();
        }
        interface.offer_projects(&stored, Some(first));
        saved
    }

    /// Reads a project from the flash, which leaves it in the memory if it can be read.
    #[inline(never)]
    fn look_at(&mut self, number: ProjectNumber) -> StoredProject {
        let state = slot(number).map(|slot| self.store.slot(slot));
        let is_older = state.is_some_and(SlotState::is_older_copy);
        let is_empty = state.is_some_and(|state| state.content() == SlotContent::Empty);
        if is_empty && !is_older {
            StoredProject::Empty
        } else if self.load(number).is_err() {
            StoredProject::Unreadable
        } else {
            let miniature = Miniature::of(self.memory.project.song());
            if is_older {
                StoredProject::Older(miniature)
            } else {
                StoredProject::Ready(miniature)
            }
        }
    }

    /// Returns what a place holds after a write from the memory. The store has just compared the
    /// flash with it, so only a failure needs another look.
    fn after_write(&mut self, number: ProjectNumber, is_saved: bool) -> StoredProject {
        if is_saved {
            StoredProject::Ready(Miniature::of(self.memory.project.song()))
        } else {
            self.look_at(number)
        }
    }

    /// Does what the interface asks for, while the song is stopped. The caller calls this after
    /// each event.
    ///
    /// `between` runs between two steps of a write. A step erases one sector or writes one page at
    /// most, so the caller can do what cannot wait for the end. The interface takes no presses
    /// and no turns meanwhile, so the session stays as it is.
    pub fn serve(
        &mut self,
        interface: &mut Interface,
        session: &mut Session,
        mut between: impl FnMut(&mut Interface, &mut Session),
    ) {
        while let Some(request) = interface.project_request() {
            let place = request.place();
            let (result, stored) = match request {
                ProjectRequest::Save(number) => {
                    let result = write_project(session, &mut self.memory.project)
                        .and_then(|()| self.save(number, &mut || between(interface, session)));
                    (result, self.after_write(place, result.is_ok()))
                }
                ProjectRequest::Open(number) => self.open(number, session),
                ProjectRequest::Copy(from, to) => {
                    let result = self
                        .load(from)
                        .and_then(|()| self.save(to, &mut || between(interface, session)));
                    (result, self.after_write(place, result.is_ok()))
                }
                ProjectRequest::Delete(number) => {
                    let result = self.delete(number, &mut || between(interface, session));
                    (result, self.look_at(place))
                }
            };
            self.last_error = result.err();
            let outcome = if result.is_ok() {
                RequestOutcome::Done
            } else {
                RequestOutcome::Failed
            };
            interface.finish_project_request(session, outcome, &stored);
            if result.is_err() && request.writes() {
                self.look_at_others(place, interface);
            }
        }
    }

    /// Reads the other places again, because one of them can be the reason why a write failed.
    fn look_at_others(&mut self, place: ProjectNumber, interface: &mut Interface) {
        for number in ProjectNumber::all().filter(|number| *number != place) {
            let stored = self.look_at(number);
            interface.set_stored_project(number, &stored);
        }
    }

    /// Ends the present request as failed, when the caller cannot carry it out.
    pub fn refuse(&mut self, interface: &mut Interface, session: &mut Session) {
        if let Some(request) = interface.project_request() {
            let stored = self.look_at(request.place());
            interface.finish_project_request(session, RequestOutcome::Failed, &stored);
        }
    }

    fn load(&mut self, number: ProjectNumber) -> Result<(), KeepError> {
        let KeeperMemory { project, scratch } = &mut *self.memory;
        let slot = slot(number).ok_or(KeepError::Unreadable)?;
        let load = self.store.load(slot, &CATALOGUE, scratch, project);
        load.map_err(|_reason| KeepError::Unreadable)
    }

    /// Returns whether the project is open now, and what its place holds.
    fn open(
        &mut self,
        number: ProjectNumber,
        session: &mut Session,
    ) -> (Result<(), KeepError>, StoredProject) {
        let stored = self.look_at(number);
        let result = match stored {
            StoredProject::Empty => {
                session.open_empty();
                Ok(())
            }
            StoredProject::Ready(_) | StoredProject::Older(_) => {
                open_project(&self.memory.project, session)
            }
            StoredProject::Unreadable => Err(KeepError::Unreadable),
        };
        (result, stored)
    }

    /// Saves the project of the memory. The user asked to save over what the place holds, so this
    /// also replaces a damaged newer version of the same place, but none of another one.
    #[inline(never)]
    fn save(&mut self, number: ProjectNumber, between: &mut impl FnMut()) -> Result<(), KeepError> {
        let slot = slot(number).ok_or(KeepError::NoGoodPlace)?;
        let result = match self.save_over(slot, None, between) {
            Err(SaveError::DamagedCopy(copy)) if copy.slot() == slot => {
                self.save_over(slot, Some(copy), between)
            }
            result => result,
        };
        Ok(result?)
    }

    fn save_over(
        &mut self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
        between: &mut impl FnMut(),
    ) -> Result<(), SaveError> {
        let KeeperMemory { project, scratch } = &mut *self.memory;
        let save = self
            .store
            .save(slot, replace, project, &CATALOGUE, scratch)?;
        match save {
            SaveStart::AlreadySaved => Ok(()),
            SaveStart::Writing(mut save) => Progress::finish(|| save.step(), between),
        }
    }

    #[inline(never)]
    fn delete(
        &mut self,
        number: ProjectNumber,
        between: &mut impl FnMut(),
    ) -> Result<(), KeepError> {
        let slot = slot(number).ok_or(KeepError::NoGoodPlace)?;
        if let Some(mut delete) = self.store.delete(slot, None) {
            Progress::finish(|| delete.step(), between)?;
        }
        Ok(())
    }
}

fn slot(number: ProjectNumber) -> Option<ProjectSlot> {
    ProjectSlot::new(number.number()).ok()
}

/// A flash in RAM, whose projects are lost when the program ends.
///
/// It takes 80 KiB, so it lives in a static or on a heap.
pub struct RamFlash([[u8; PLACE_BYTES]; PLACES]);

impl fmt::Debug for RamFlash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RamFlash").finish_non_exhaustive()
    }
}

impl RamFlash {
    /// The start value for a static in an image, where zeros take no room. It holds no project,
    /// and [`clear`](Self::clear) has to erase it before the first use.
    #[expect(clippy::large_stack_arrays, reason = "a static holds the value")]
    pub const ZEROS: Self = Self([[0; PLACE_BYTES]; PLACES]);

    /// Creates an erased flash.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a constant or a static holds the result"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self([[0xff; PLACE_BYTES]; PLACES])
    }

    /// Erases all places where they lie.
    pub fn clear(&mut self) {
        self.0.as_flattened_mut().fill(0xff);
    }

    fn part(&mut self, place: FlashPlace, start: usize, length: usize) -> Option<&mut [u8]> {
        let bytes = self.0.get_mut(usize::from(place.number()))?;
        bytes.get_mut(start..start + length)
    }
}

impl Default for RamFlash {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectFlash for RamFlash {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let [first, ..] = &self.0;
        self.0.get(usize::from(place.number())).unwrap_or(first)
    }

    fn refresh(&mut self, _: FlashPlace) {}

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        let start = usize::from(sector.number()) * SECTOR_BYTES;
        let bytes = self.part(place, start, SECTOR_BYTES);
        bytes.ok_or(FlashError::Refused)?.fill(0xff);
        Ok(())
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let start = usize::from(page.number()) * PAGE_BYTES;
        let stored = self.part(place, start, PAGE_BYTES);
        for (stored, byte) in stored.ok_or(FlashError::Refused)?.iter_mut().zip(bytes) {
            *stored &= byte;
        }
        Ok(())
    }
}
