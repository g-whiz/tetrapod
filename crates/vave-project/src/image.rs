use core::num::NonZeroU32;

use vave_mod::Patch;

use crate::{
    Catalogue, FORMAT_VERSION, LoadError, LoadFault, Project, ProjectSlot,
    counts::{BODY_START, CONFIRMATION_START, PLACE_BYTES},
    crc::Crc,
    header::Header,
    read::{self, Check, Transfer},
    write::{self, Cursor},
};

/// A copy of a project in the bytes of a flash place, for reading.
#[derive(Clone, Copy, Debug)]
pub struct StoredCopy<'a> {
    header: Header,
    body: &'a [u8],
    is_confirmed: bool,
}

impl<'a> StoredCopy<'a> {
    /// Finds the copy in a flash place, or returns `None` when no valid header
    /// starts there.
    #[must_use]
    pub fn read(place: &'a [u8; PLACE_BYTES]) -> Option<Self> {
        let header = Header::read(place)?;
        let confirmation = place.get(CONFIRMATION_START..)?;
        let end = BODY_START + usize::from(header.length);
        Some(Self {
            header,
            body: place.get(BODY_START..end)?,
            is_confirmed: header.is_confirmed_by(confirmation),
        })
    }

    pub(crate) const fn header(&self) -> &Header {
        &self.header
    }

    pub(crate) const fn body(&self) -> &'a [u8] {
        self.body
    }

    /// Returns the project slot to which the copy belongs.
    #[must_use]
    pub const fn slot(&self) -> ProjectSlot {
        self.header.slot
    }

    /// Returns the number that is higher in a newer copy of the same slot.
    #[must_use]
    pub const fn sequence(&self) -> u32 {
        self.header.sequence
    }

    /// Returns whether the copy was written to its end.
    #[must_use]
    pub const fn is_confirmed(&self) -> bool {
        self.is_confirmed
    }

    /// Returns whether the body has the checksum of the header.
    #[must_use]
    pub fn is_intact(&self) -> bool {
        Crc::of(self.body) == self.header.body_crc
    }

    /// Checks everything that a load checks. `scratch` holds nothing of use
    /// afterwards.
    ///
    /// The cost grows with the length of the project, so the function is not for
    /// the audio path.
    ///
    /// # Errors
    ///
    /// Returns the first fault.
    pub fn check(&self, catalogue: &Catalogue, scratch: &mut Patch) -> Result<(), LoadError> {
        self.check_header()?;
        read::read(self.body, catalogue, &mut Check(scratch))
    }

    /// Fills `project`, after a [`check`](Self::check) of the whole copy.
    ///
    /// The function is not for the audio path.
    ///
    /// # Errors
    ///
    /// Returns the first fault, which leaves `project` as it was. The one exception
    /// is [`LoadFault::Unstable`], which leaves `project` empty, like
    /// [`Project::new`].
    pub fn load(
        &self,
        catalogue: &Catalogue,
        scratch: &mut Patch,
        project: &mut Project,
    ) -> Result<(), LoadError> {
        self.check(catalogue, scratch)?;
        self.transfer(catalogue, project)
    }

    /// Fills `project` after a check has passed. If the bytes are not sound any more,
    /// the function empties `project` and returns [`LoadFault::Unstable`].
    pub(crate) fn transfer(
        &self,
        catalogue: &Catalogue,
        project: &mut Project,
    ) -> Result<(), LoadError> {
        project.clear();
        let result = self
            .check_header()
            .and_then(|()| read::read(self.body, catalogue, &mut Transfer::new(project)));
        if result.is_ok() {
            project.set_patch_seeds();
            Ok(())
        } else {
            project.clear();
            Err(LoadError::new(LoadFault::Unstable))
        }
    }

    fn check_header(&self) -> Result<(), LoadError> {
        if self.header.version > FORMAT_VERSION {
            return Err(LoadError::new(LoadFault::NewerVersion));
        }
        if !self.header.is_reserved_zero {
            return Err(LoadError::new(LoadFault::Header));
        }
        if self.is_intact() {
            Ok(())
        } else {
            Err(LoadError::new(LoadFault::Damaged))
        }
    }
}

/// Writes a confirmed copy of a project over a flash place in RAM.
///
/// Returns `false` and writes nothing when the body takes more than 15,872
/// bytes, which no project with the modules of a [`Catalogue`] does.
///
/// The result `true` does not mean that the copy loads. A [`Project`] can hold
/// things that the reader refuses, such as a module outside the catalogue. Only
/// [`StoredCopy::check`] shows whether a copy loads.
///
/// # Examples
///
/// ```
/// use core::num::NonZeroU32;
///
/// use vave_mod::Patch;
/// use vave_seq::Edit;
/// use vave_project::{
///     Catalogue, ModuleLists, PLACE_BYTES, Project, ProjectSlot, StoredCopy, write_copy,
/// };
///
/// let catalogue = Catalogue::new(ModuleLists::new())?;
/// let mut project = Project::new();
/// project.edit_song(&Edit::Seed(7))?;
///
/// let mut place = [0xff; PLACE_BYTES];
/// assert!(write_copy(&project, ProjectSlot::new(0)?, NonZeroU32::MIN, &mut place));
///
/// let copy = StoredCopy::read(&place).ok_or("no copy")?;
/// let mut loaded = Project::new();
/// copy.load(&catalogue, &mut Patch::new(), &mut loaded)?;
/// assert_eq!(loaded.song().seed(), 7);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[must_use]
pub fn write_copy(
    project: &Project,
    slot: ProjectSlot,
    sequence: NonZeroU32,
    place: &mut [u8; PLACE_BYTES],
) -> bool {
    let Some(length) = write::stored_length(project) else {
        return false;
    };
    place.fill(0xff);
    let body = place.get_mut(BODY_START..BODY_START + usize::from(length));
    let body = body.unwrap_or_default();
    write::write_part(project, &mut { Cursor::START }, 0, body);
    let header = Header::new(slot, sequence.get(), (length, Crc::of(body)));
    let (pages, _) = place.as_chunks_mut();
    if let [first, second, ..] = pages {
        (*first, *second) = (header.page(), header.confirmation());
    }
    true
}
