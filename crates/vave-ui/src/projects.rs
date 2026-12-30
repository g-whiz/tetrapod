use vave_seq::{ClipId, ClipIndex, Song, TrackIndex};

use crate::{
    Interface, Session,
    notes::{self, NumberRange},
    session::Content,
};

/// The number of projects that a device keeps.
pub(crate) const PROJECTS: usize = PLACES as usize;
const PLACES: u8 = 4;
/// The numbers of columns and rows in the picture of a clip.
pub(crate) const PICTURE_COLUMNS: u8 = 16;
const PICTURE_ROWS: u8 = 8;

/// One of the four places for a project, counted from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProjectNumber(u8);

impl ProjectNumber {
    const LAST: Self = Self(PLACES - 1);

    /// Returns the place with this number.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number < PLACES {
            Some(Self(number))
        } else {
            None
        }
    }

    /// Returns every place, from the first to the last.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..).map_while(Self::new)
    }

    /// Returns the number of the place, from 0.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }

    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }

    pub(crate) fn moved(self, detents: i8) -> Self {
        let number = self.0.saturating_add_signed(detents);
        Self::new(number).unwrap_or(Self::LAST)
    }
}

/// What the list of projects shows of a song: the notes of its 16 clips in small.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Miniature([[u16; PICTURE_ROWS as usize]; 16]);

impl Miniature {
    /// The picture of a song without notes.
    pub const EMPTY: Self = Self([[0; PICTURE_ROWS as usize]; 16]);

    /// Creates the picture of a song. It goes through every note, so it is not for the
    /// audio path.
    #[must_use]
    pub fn of(song: &Song) -> Self {
        let mut miniature = Self::EMPTY;
        for (rows, clip) in miniature.0.iter_mut().zip(clips()) {
            draw_clip(song, clip, rows);
        }
        miniature
    }

    /// Returns each clip with its rows from the top, of which the highest bit is the
    /// first column. A clip without notes has empty rows.
    pub(crate) fn clips(&self) -> impl Iterator<Item = (ClipId, &[u16; PICTURE_ROWS as usize])> {
        clips().zip(&self.0)
    }
}

fn clips() -> impl Iterator<Item = ClipId> {
    TrackIndex::all().flat_map(|track| ClipIndex::all().map(move |clip| ClipId::new(track, clip)))
}

fn draw_clip(song: &Song, clip: ClipId, rows: &mut [u16; PICTURE_ROWS as usize]) {
    let clip_view = song.clip(clip);
    let numbers = NumberRange::of(Session::kind(clip.track()), || clip_view.numbers());
    let count = numbers.rows(PICTURE_ROWS).max(PICTURE_ROWS);
    let pulses = u32::from(clip_view.settings().pulses());
    for note in clip_view.notes() {
        let Some(number) = notes::number(note) else {
            continue;
        };
        let row = u16::from(numbers.row(number, count)) * u16::from(PICTURE_ROWS - 1);
        let row = row / u16::from(count - 1);
        let columns = u32::from(PICTURE_COLUMNS);
        let column = |pulse: u16| (u32::from(pulse) * columns).checked_div(pulses);
        let last_pulse = notes::end(note).saturating_sub(1);
        if let (Some(first), Some(last), Some(row)) = (
            column(notes::start(note)),
            column(last_pulse),
            rows.get_mut(usize::from(row)),
        ) {
            for column in first..=last.max(first).min(columns - 1) {
                *row |= 0x8000 >> column;
            }
        }
    }
}

/// What a place for a project holds.
#[expect(
    clippy::exhaustive_enums,
    reason = "a keeper of projects has to know every state"
)]
#[expect(
    clippy::large_enum_variant,
    reason = "only the four places of an interface hold one for long"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoredProject {
    /// No project.
    #[default]
    Empty,
    /// A project with this picture.
    Ready(Miniature),
    /// A project with this picture, whose newer version is damaged. It takes room that a save of
    /// another project may need, until this one is saved or deleted.
    Older(Miniature),
    /// A project that nothing can open, because it is damaged or comes from a newer firmware.
    Unreadable,
}

/// Something that the keeper of the projects is to do while the song is stopped.
#[expect(
    clippy::exhaustive_enums,
    reason = "a keeper of projects has to know every request"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectRequest {
    /// Save the session in a place.
    Save(ProjectNumber),
    /// Put the project of a place into the session, or an empty one if the place is
    /// empty.
    Open(ProjectNumber),
    /// Save the project of the first place, as it was saved last, in the second one, which is
    /// empty.
    Copy(ProjectNumber, ProjectNumber),
    /// Delete the project of a place.
    Delete(ProjectNumber),
}

impl ProjectRequest {
    /// Returns whether the request changes what is stored.
    #[must_use]
    pub const fn writes(self) -> bool {
        !matches!(self, Self::Open(_))
    }

    /// Returns the place that the request opens or changes.
    #[must_use]
    pub const fn place(self) -> ProjectNumber {
        match self {
            Self::Save(place) | Self::Open(place) | Self::Copy(_, place) | Self::Delete(place) => {
                place
            }
        }
    }
}

/// How a [`ProjectRequest`] ended.
#[expect(
    clippy::exhaustive_enums,
    reason = "a request either does all that it asks for or fails"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RequestOutcome {
    /// The project is saved, in the session, or deleted.
    Done,
    /// The project is not saved, the session is as it was, or the project may still be there.
    Failed,
}

/// Keeps the projects in RAM, so they are lost when the program ends.
///
/// It stands in for a storage that lasts. That one answers the same requests of an
/// [`Interface`], and may take as many steps as it needs for each.
///
/// # Examples
///
/// ```
/// use vave_ui::{Button, Control, Event, Interface, ProjectMemory, Screen, Session, Time};
///
/// let (mut interface, mut session) = (Interface::new(), Session::new());
/// let mut memory = ProjectMemory::new();
/// memory.offer(&mut interface, &mut session);
///
/// let home = Control::Button(Button::Home);
/// let time = Time::from_millis(0);
/// interface.handle(Event::Press(home), &mut session, time);
/// interface.handle(Event::Release(home), &mut session, time);
/// memory.serve(&mut interface, &mut session);
/// assert_eq!(interface.screen(), Screen::Projects);
/// ```
#[derive(Clone, Debug)]
pub struct ProjectMemory {
    contents: [Content; PROJECTS],
    is_saved: [bool; PROJECTS],
}

impl Default for ProjectMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectMemory {
    /// Creates a memory without projects. A constant or a static holds the result
    /// without a temporary copy on the stack.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a constant or a static holds the result"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            contents: [const { Content::new() }; PROJECTS],
            is_saved: [false; PROJECTS],
        }
    }

    /// Saves the session as the first project, and lets the interface show the list.
    pub fn offer(&mut self, interface: &mut Interface, session: &mut Session) {
        let first = ProjectNumber::default();
        self.save(first, session);
        session.set_saved();
        let mut stored = [StoredProject::Empty; PROJECTS];
        for (stored, number) in stored.iter_mut().zip(ProjectNumber::all()) {
            *stored = self.look_at(number);
        }
        interface.offer_projects(&stored, Some(first));
    }

    /// Does what the interface asks for. The caller calls this after each event.
    pub fn serve(&mut self, interface: &mut Interface, session: &mut Session) {
        while let Some(request) = interface.project_request() {
            match request {
                ProjectRequest::Save(number) => self.save(number, session),
                ProjectRequest::Open(number) => session.open(self.content(number)),
                ProjectRequest::Copy(from, to) => self.copy(from, to),
                ProjectRequest::Delete(number) => self.set_saved(number, false),
            }
            let stored = self.look_at(request.place());
            interface.finish_project_request(session, RequestOutcome::Done, &stored);
        }
    }

    fn look_at(&self, number: ProjectNumber) -> StoredProject {
        self.content(number)
            .map_or(StoredProject::Empty, |content| {
                StoredProject::Ready(Miniature::of(&content.song))
            })
    }

    fn content(&self, number: ProjectNumber) -> Option<&Content> {
        let is_saved = self.is_saved.get(number.index()) == Some(&true);
        self.contents.get(number.index()).filter(|_| is_saved)
    }

    fn save(&mut self, number: ProjectNumber, session: &Session) {
        if let Some(content) = self.contents.get_mut(number.index()) {
            session.copy_to(content);
        }
        self.set_saved(number, true);
    }

    fn copy(&mut self, from: ProjectNumber, to: ProjectNumber) {
        let places = [from.index(), to.index()];
        if let Ok([old, new]) = self.contents.get_disjoint_mut(places) {
            new.clone_from(old);
        }
        self.set_saved(to, true);
    }

    fn set_saved(&mut self, number: ProjectNumber, is_saved: bool) {
        if let Some(entry) = self.is_saved.get_mut(number.index()) {
            *entry = is_saved;
        }
    }
}
