//! The state of the screens, and what each control does on them.

mod effects;
mod modulation;

use vave_engine::{
    Recording,
    chops::{Chop, ChopSettings},
    kit::{HitEngine, HitType},
};
use vave_seq::{
    CLIP_STEPS, CLIPS, Changed, ClipId, ClipIndex, ClipStep, Command, Edit, EditError,
    HistoryError, Launch, NoteNumber, PULSES_PER_QUARTER, Pitch, RecordStatus, SceneIndex, Status,
    TRACKS, TrackIndex, TrackStatus,
};

use crate::{
    Button, Control, Event, Key, Knob, Lights, Miniature, MixerRow, ProjectNumber, ProjectRequest,
    Send, Session, Shown, Time, TrackKind,
    battery::{Battery, Charge},
    breakwater::Breakwater,
    canvas::Canvas,
    chop::{self, ChopValue, Edge, View},
    control::{Light, Place},
    draw,
    notes::{self, NotePlace, PAGE_STEPS, PAGES, ValuePage},
    pages::{self, CARDS, Knobs, Page},
    projects::{PROJECTS, RequestOutcome, StoredProject},
    session::{NO_SOUND, UndoKey},
    sound::{HIT_NUMBERS, HITS, HitIndex, KIT_PITCH, Sounds, place, with_engine, with_type},
    waves::{self, Part, Progress, Waves},
};

use self::modulation::ModulationView;

/// The number of engines that a synthesizer is to have, and the one that exists.
pub(crate) const ENGINES: u8 = 4;
pub(crate) const ENGINE_IN_USE: u8 = 0;

/// The rows of the step editor of drums and chops.
pub(crate) const SOUNDS_IN_VIEW: u8 = 8;

/// A press shorter than this many milliseconds is a tap.
const TAP_MILLIS: u32 = 350;
/// After a tap on a note that began at an earlier step, a second tap can follow for
/// this many milliseconds. Only then does the note disappear.
const DOUBLE_TAP_MILLIS: u32 = 250;

/// After this many milliseconds without a turn, the next one is another step of the undo.
const PAUSE_MILLIS: u32 = 1_000;

/// How long a write of a project lasts until its sign shows, in milliseconds. One in RAM ends
/// before.
const WRITE_SIGN_MILLIS: u32 = 200;
/// How long the sign of a failed request for a project shows, in milliseconds.
const FAILURE_MILLIS: u32 = 1_000;

/// How long the overview names a macro after its last turn, in milliseconds.
const MACRO_MILLIS: u32 = 1_000;

/// While an edge of a chop moves, the chop plays again at most this often, in
/// milliseconds.
const REPLAY_MILLIS: u32 = 100;

/// The number of rows, one for each semitone, that the step editor of a melody
/// shows.
pub(crate) const MELODY_ROWS: u8 = 14;

/// The keys of a track move by at most this many octaves in each direction.
const FURTHEST_OCTAVE: i8 = 3;

/// The octaves by which the keys of each track are moved at first.
const OCTAVES: [i8; TRACKS] = [0, 0, -2, 0];

/// A screen of the device.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    /// The four tracks with their clips.
    Overview,
    /// The mixer.
    Mixer,
    /// The place of the performance effects, which do not exist yet.
    Effects,
    /// The first of three places without a use yet.
    FirstFree,
    /// The second of three places without a use yet.
    SecondFree,
    /// The third of three places without a use yet.
    ThirdFree,
    /// The instrument of the selected track.
    Track,
    /// The step editor of a clip.
    Steps,
    /// The pages with all values of a note.
    Note,
    /// The editor of a chop of the sampler.
    Chop,
    /// The pages with the values of a sound.
    Sound,
    /// The choice of the engine of a synthesizer.
    Engines,
    /// The four modulators of the selected track.
    Modulators,
    /// The pages with the values of a modulator.
    Modulator,
    /// The list of what a modulator, a macro, or the key tracking moves.
    Connections,
    /// The three slots of the selected track for insert effects.
    Inserts,
    /// The pages with the values of an insert effect.
    Insert,
    /// The pages with the values of the delay and the reverb.
    Sends,
    /// The list of projects.
    Projects,
    /// What the user can do with the selected project: copy it or delete it.
    ProjectActions,
    /// The question whether to delete the selected project.
    DeleteQuestion,
    /// The question whether to save before another project opens.
    SaveQuestion,
    /// The values of the whole project, with the battery.
    Settings,
    /// The settings of a recording.
    Recording,
}

impl Projects {
    fn stored(&self, number: ProjectNumber) -> &StoredProject {
        let stored = self.stored.get(number.index());
        stored.unwrap_or(&StoredProject::Empty)
    }

    fn set_stored(&mut self, number: ProjectNumber, project: &StoredProject) {
        if let Some(stored) = self.stored.get_mut(number.index()) {
            *stored = *project;
        }
    }

    /// Returns what the selected action does, or `None` if it is not possible now. A new
    /// project that is open takes its place before it is saved.
    fn action(&self) -> Option<ProjectAction> {
        if self.is_right {
            Some(ProjectAction::Delete)
        } else {
            self.copy_target().map(ProjectAction::Copy)
        }
    }

    /// Returns the place that a copy of the selected project would get, if there can be one.
    fn copy_target(&self) -> Option<ProjectNumber> {
        let mut places = ProjectNumber::all();
        let is_free = |place: &ProjectNumber| *self.stored(*place) == StoredProject::Empty;
        let to = places.find(|place| is_free(place) && Some(*place) != self.open)?;
        let is_ready = matches!(
            self.stored(self.selected),
            StoredProject::Ready(_) | StoredProject::Older(_)
        );
        is_ready.then_some(to)
    }
}

/// Something that the user can do with a saved project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectAction {
    /// Copy it to this place.
    Copy(ProjectNumber),
    Delete,
}

impl Screen {
    /// Returns the screen one level up. The list of projects is the highest one.
    const fn above(self) -> Self {
        match self {
            Self::Chop | Self::Sound | Self::Engines | Self::Inserts | Self::Modulators => {
                Self::Track
            }
            Self::Insert => Self::Inserts,
            Self::Sends => Self::Mixer,
            Self::Modulator => Self::Modulators,
            Self::Connections => Self::Modulator,
            Self::Note => Self::Steps,
            Self::DeleteQuestion => Self::ProjectActions,
            Self::Overview | Self::Projects | Self::ProjectActions | Self::SaveQuestion => {
                Self::Projects
            }
            Self::Mixer
            | Self::Effects
            | Self::FirstFree
            | Self::SecondFree
            | Self::ThirdFree
            | Self::Track
            | Self::Steps
            | Self::Settings
            | Self::Recording => Self::Overview,
        }
    }

    /// The screens for performing, in the order of their black keys.
    const PERFORMING: [Self; 6] = [
        Self::Overview,
        Self::Mixer,
        Self::Effects,
        Self::FirstFree,
        Self::SecondFree,
        Self::ThirdFree,
    ];

    fn is_for_performing(self) -> bool {
        Self::PERFORMING.contains(&self)
    }
}

/// What a press of a button does while another one is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeldAction {
    /// Takes the last step back, or does it again.
    GoBack {
        is_redo: bool,
    },
    Overview,
    Settings,
    Recording,
    Steps,
    Modulators,
}

/// What a key does while it is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Nothing,
    /// The key plays its track.
    Sound(TrackIndex),
    /// The key has launched a clip.
    Clip(ClipId, Undo),
    Fill,
    Throw(TrackIndex, Send),
    /// The key means a note of a step editor.
    Note(HeldNote),
}

/// How to take back the launch of a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Undo {
    /// The clip was empty, so nothing was launched.
    Nothing,
    /// The first launch waits in place of the second one.
    Replace(Launch, Launch),
    /// The launch also started playback. Before it, this launch waited, and the start would have
    /// played this clip.
    Stop(Launch, Option<ClipIndex>),
}

/// A note whose key is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HeldNote {
    place: NotePlace,
    /// The selected step when the key went down.
    selected: ClipStep,
    origin: Origin,
    is_changed: bool,
}

/// Where a held note comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// The press entered the note.
    New,
    /// The note existed before the press.
    Old,
    /// The press is the second one of a double tap.
    SecondTap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hold {
    action: Action,
    /// The screen on which the key went down.
    screen: Screen,
    since: Time,
    /// The number of the press, which tells which of two keys went down last.
    order: u32,
}

/// A screen that shows only while its key is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Peek {
    key: Key,
    since: Time,
    back: Screen,
}

/// A note that disappears unless a second tap follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TappedNote {
    place: NotePlace,
    since: Time,
}

/// The note with which a screen lets the user hear a changed chop or hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Replay {
    key: Key,
    since: Time,
    /// Whether the sound changed after that note began.
    is_due: bool,
}

/// The list of projects, and what the user does with it.
#[derive(Clone, Debug)]
struct Projects {
    stored: [StoredProject; PROJECTS],
    /// The project that is open, and what it looked like when the list opened. Before the
    /// first choice of a project, none is.
    open: Option<ProjectNumber>,
    present: Miniature,
    selected: ProjectNumber,
    /// Whether the right one of two cards is selected: not to save, or to delete.
    is_right: bool,
    request: Option<ProjectRequest>,
    /// The project that opens after the request to save.
    next: Option<ProjectNumber>,
    /// Since when the present request writes, as far as the interface has learned of it.
    writes_since: Option<Time>,
    /// Whether the sign of a write shows.
    shows_write: bool,
}

/// The sign that a request for a project failed.
#[derive(Clone, Copy, Debug)]
struct Failure {
    /// The first time after the failure that the interface learned of.
    since: Option<Time>,
}

/// A recorded note that the song did not take.
#[derive(Clone, Copy, Debug)]
struct LostNote {
    /// The time from which the sign shows. Another sign in front of it begins the time anew.
    since: Option<Time>,
    /// What is full.
    full: &'static str,
}

/// What shows over the screen for a short time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    /// The flash is written.
    Write,
    /// A request for a project failed.
    Failure,
    /// The song begins after this number of beats.
    CountIn(u8),
    /// A recorded note has no place, because this is full.
    Lost(&'static str),
}

/// The present screen, and what the user selected and holds.
///
/// The caller passes every event with its time to [`handle`](Self::handle), and
/// calls [`advance`](Self::advance) between them, because some taps take effect
/// later.
///
/// # Examples
///
/// ```
/// use vave_ui::{Button, Control, Event, Interface, Knob, Screen, Session, Time};
///
/// let (mut interface, mut session) = (Interface::new(), Session::new());
/// let time = Time::from_millis(0);
/// interface.handle(Event::Turn(Knob::Select, 2), &mut session, time);
/// let edit = Control::Button(Button::Edit);
/// interface.handle(Event::Press(edit), &mut session, time);
/// interface.handle(Event::Release(edit), &mut session, time);
/// assert_eq!(interface.screen(), Screen::Track);
/// ```
#[derive(Clone, Debug)]
pub struct Interface {
    screen: Screen,
    peek: Option<Peek>,
    track: TrackIndex,
    /// The track that the keys play on the overview, in place of launching clips.
    armed: Option<TrackIndex>,
    /// The clip of each track that was launched or opened last.
    clips: [ClipIndex; TRACKS],
    mixer_row: MixerRow,
    /// The selected sound of each track, or the selected card of a synthesizer.
    sounds: [u8; TRACKS],
    octaves: [i8; TRACKS],
    page: u8,
    /// The page that was chosen on the screen of a sound. A hit with fewer pages shows its
    /// last one instead.
    sound_page: u8,
    /// The engine with the frame in the choice of an engine.
    engine: u8,
    modulation: ModulationView,
    effects: effects::View,
    /// The selected step of a melody.
    step: ClipStep,
    /// The number of the note in the top row of a melody.
    top: u8,
    value_page: ValuePage,
    /// The note whose pages opened last.
    note: Option<NotePlace>,
    /// Whether the timing or the repeats of the held notes have changed, so that the step
    /// editor shows one of them large.
    is_magnified: bool,
    chop_view: View,
    edge: Edge,
    replay: Option<Replay>,
    waves: Waves,
    holds: [Option<Hold>; Key::COUNT as usize],
    tapped: Option<TappedNote>,
    /// The button that is held to work with others, if one is: GLO, SEQ, or LFO.
    held: Option<Button>,
    /// The screen to which HOME leads back from the settings.
    before_settings: Screen,
    /// The knob that turned last with every key up, since when nothing else happened.
    turned: Option<(Knob, Time)>,
    /// The last edit that the song refused, for a caller that reports it.
    refusal: Option<HistoryError>,
    projects: Option<Projects>,
    failure: Option<Failure>,
    lost_note: Option<LostNote>,
    /// How many recorded notes were lost at the last look.
    lost_notes: u32,
    /// Whether the interface asks before it opens another project over unsaved changes.
    asks_to_save: bool,
    /// The number of events, each of which can change what the display shows.
    events: u32,
    /// The numbers of changes for which the session knows the values that the screen needs.
    wanted_for: Option<[u32; 2]>,
    breakwater: Breakwater,
    battery: Battery,
    /// The tracks that stay silent, because the processor that rendered them is lost.
    lost: [bool; TRACKS],
}

/// What EDIT opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// The clip whose key was held.
    Clip(ClipId),
    /// The chop whose key was held.
    Chop(u8),
    /// The note whose key was held in a step editor.
    Note(NotePlace),
    /// Whatever the screen selects.
    Selection,
}

/// Where an octave button leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OctaveMove {
    /// Moves the keys by an octave.
    Octave,
    /// Selects this chop, which is in the other set of 8.
    Chop(u8),
    /// Shows this page of a sound.
    SoundPage(u8),
    /// Goes back to the grid of the chops.
    Grid,
    /// Shows this page of an insert effect or of the sends.
    EffectPage(u8),
    /// Shows this page of a note.
    NotePage(ValuePage),
    /// Shows this page of a modulator.
    ModulatorPage(u8),
}

impl Default for Interface {
    fn default() -> Self {
        Self::new()
    }
}

impl Interface {
    /// Creates an interface that shows the overview.
    #[expect(
        clippy::missing_panics_doc,
        clippy::expect_used,
        reason = "the first track and the first clip always exist"
    )]
    #[must_use]
    pub fn new() -> Self {
        let clip = ClipIndex::new(0).expect("a track has a first clip");
        Self {
            screen: Screen::Overview,
            peek: None,
            track: TrackIndex::new(0).expect("a song has a first track"),
            armed: None,
            clips: [clip; TRACKS],
            mixer_row: MixerRow::Level,
            sounds: [0; TRACKS],
            octaves: OCTAVES,
            page: 0,
            sound_page: 0,
            engine: ENGINE_IN_USE,
            modulation: ModulationView::new(),
            effects: effects::View::default(),
            step: notes::step(0),
            top: 72,
            value_page: ValuePage::Sound,
            note: None,
            is_magnified: false,
            chop_view: View::default(),
            edge: Edge::Start,
            replay: None,
            waves: const { Waves::new() },
            holds: [None; Key::COUNT as usize],
            tapped: None,
            held: None,
            before_settings: Screen::Overview,
            turned: None,
            refusal: None,
            projects: None,
            failure: None,
            lost_note: None,
            lost_notes: 0,
            asks_to_save: false,
            events: 0,
            wanted_for: None,
            breakwater: const { Breakwater::new() },
            battery: Battery::default(),
            lost: [false; TRACKS],
        }
    }

    /// Returns the present screen.
    #[must_use]
    pub const fn screen(&self) -> Screen {
        self.screen
    }

    /// Sets the last count that the battery gave, from 0 to 1,023, and whether a USB host is
    /// connected.
    ///
    /// The caller may call this as often as it likes. [`advance`](Self::advance) reads the
    /// count ten times per second and smooths it. Without a count, the bars stay as they
    /// are.
    pub fn set_battery(&mut self, count: Option<u16>, is_host_connected: bool) {
        self.battery.set_count(count);
        if self.battery.set_host_connected(is_host_connected) {
            self.events = self.events.wrapping_add(1);
        }
    }

    /// Marks a track on the overview whose sound has failed for good.
    pub fn set_lost(&mut self, track: TrackIndex) {
        if let Some(is_lost) = self.lost.get_mut(usize::from(track.number()))
            && !core::mem::replace(is_lost, true)
        {
            self.events = self.events.wrapping_add(1);
        }
    }

    pub(crate) fn is_lost(&self, track: TrackIndex) -> bool {
        self.lost.get(usize::from(track.number())) == Some(&true)
    }

    /// Sets the count below which the device writes no project. SAVE, a copy, and a deletion
    /// are then off, also without a count, until three readings in a row have reached it.
    /// Without this call, they need no battery.
    pub fn set_write_limit(&mut self, count: u16) {
        self.battery.set_write_limit(count);
    }

    /// Returns why the song refused a change since the last call, if it did.
    pub const fn take_refusal(&mut self) -> Option<HistoryError> {
        self.refusal.take()
    }

    /// Lets a tap on HOME open the list of projects from the overview, and SAVE save.
    ///
    /// `stored` holds what the places of the projects show, and `open` is the place of
    /// the session. Without one, the list shows now, and nothing else does until the user has
    /// chosen a project. A device that cannot save leaves this call out, and then neither HOME
    /// nor SAVE does this.
    pub fn offer_projects(&mut self, stored: &[StoredProject; 4], open: Option<ProjectNumber>) {
        let mut places = ProjectNumber::all().zip(stored);
        let saved = places.find(|(_, stored)| **stored != StoredProject::Empty);
        let first = saved.map_or(ProjectNumber::default(), |(number, _)| number);
        self.projects = Some(Projects {
            stored: *stored,
            open,
            present: Miniature::EMPTY,
            selected: open.unwrap_or(first),
            is_right: false,
            request: None,
            next: None,
            writes_since: None,
            shows_write: false,
        });
        if open.is_none() {
            self.screen = Screen::Projects;
        }
        self.events = self.events.wrapping_add(1);
    }

    /// Sets whether the interface asks before it opens another project while the present
    /// one has unsaved changes. At first, it saves them without a question. It always asks while
    /// the battery is too low for a save, because the changes are lost then.
    pub const fn set_asks_to_save(&mut self, asks: bool) {
        self.asks_to_save = asks;
    }

    /// Returns what the keeper of the projects is to do now, until
    /// [`finish_project_request`](Self::finish_project_request).
    ///
    /// The song is stopped then. Until the request is done, the interface takes no
    /// presses and no turns, so the session stays as it is.
    #[must_use]
    pub fn project_request(&self) -> Option<ProjectRequest> {
        self.projects.as_ref()?.request
    }

    /// Ends the present request. After this, the caller asks for the next one.
    ///
    /// `stored` is what the place of the request holds now, read from where the projects are
    /// kept, also after a failure. For a copy, this is the place of the new project. After a failed
    /// deletion of the open project, SAVE saves the session, which may be all that is left of it.
    ///
    /// After a failure, a red sign shows for a second over the present screen, and the list
    /// of projects shows in place of the question. A failed save leaves the project unsaved,
    /// and a project that was to open after it does not open.
    pub fn finish_project_request(
        &mut self,
        session: &mut Session,
        outcome: RequestOutcome,
        stored: &StoredProject,
    ) {
        self.events = self.events.wrapping_add(1);
        let Some(projects) = &mut self.projects else {
            return;
        };
        let Some(request) = projects.request.take() else {
            return;
        };
        projects.writes_since = None;
        projects.shows_write = false;
        projects.set_stored(request.place(), stored);
        let next = projects.next.take();
        self.failure = match outcome {
            RequestOutcome::Done => None,
            RequestOutcome::Failed => Some(Failure { since: None }),
        };
        match (request, outcome) {
            (ProjectRequest::Save(_), RequestOutcome::Done) => {
                projects.present = Miniature::of(session.song());
                projects.request = next.map(ProjectRequest::Open);
                session.set_saved();
            }
            (ProjectRequest::Open(number), RequestOutcome::Done) => {
                projects.open = Some(number);
                self.look_from_start();
            }
            (ProjectRequest::Copy(_, to), RequestOutcome::Done) => {
                projects.selected = to;
                self.show(Screen::Projects, session);
                self.look_at_project(session);
            }
            (ProjectRequest::Delete(number), RequestOutcome::Done) => {
                if projects.open == Some(number) {
                    session.open_empty();
                    self.look_from_start();
                }
                self.show(Screen::Projects, session);
                self.look_at_project(session);
            }
            (_, RequestOutcome::Failed) => {
                if projects.open.map(ProjectRequest::Delete) == Some(request) {
                    session.set_unsaved();
                }
                if matches!(
                    self.screen,
                    Screen::SaveQuestion | Screen::ProjectActions | Screen::DeleteQuestion
                ) {
                    self.show(Screen::Projects, session);
                    self.look_at_project(session);
                }
            }
        }
    }

    /// Sets what a place holds that no request has named, when the keeper of the projects has
    /// looked at it again.
    pub fn set_stored_project(&mut self, number: ProjectNumber, stored: &StoredProject) {
        if let Some(projects) = &mut self.projects {
            projects.set_stored(number, stored);
            self.events = self.events.wrapping_add(1);
        }
    }

    /// Shows the sign of a failed request for a second, for example because the device cannot
    /// store projects at all.
    pub const fn show_failure(&mut self) {
        self.failure = Some(Failure { since: None });
        self.events = self.events.wrapping_add(1);
    }

    /// Lets the taps take effect that wait for a second one, reads the count of the battery, and
    /// lets the values follow that the modulators move.
    ///
    /// Nothing does while a request for a project waits, except that a disk shows over the
    /// screen once a write takes a fifth of a second. Also takes the sign of a failed
    /// request away after a second, even during such a request.
    pub fn advance(&mut self, session: &mut Session, now: Time) {
        self.follow_values(session);
        session.spectrum.set_pace(self.effects.pace(now));
        if self.battery.advance(now) {
            self.events = self.events.wrapping_add(1);
        }
        if let Some(failure) = &mut self.failure
            && now.millis_since(*failure.since.get_or_insert(now)) >= FAILURE_MILLIS
        {
            self.failure = None;
            self.events = self.events.wrapping_add(1);
        }
        self.forget_turned_macro(now);
        if self.project_request().is_some() {
            self.show_write(now);
            return;
        }
        self.store_recorded(session, now);
        let played = self.played_track();
        let is_over = |tapped: &mut TappedNote| now.millis_since(tapped.since) >= DOUBLE_TAP_MILLIS;
        if self.tapped.as_mut().is_some_and(is_over) {
            self.finish_tap(session);
        }
        if self
            .replay
            .is_some_and(|replay| replay.is_due && now.millis_since(replay.since) >= REPLAY_MILLIS)
        {
            self.replay_sound(session, now);
        }
        self.end_sounds_of_others(played, session);
    }

    /// Shows the sign of a write once the present request has written for a while.
    fn show_write(&mut self, now: Time) {
        let Some(projects) = &mut self.projects else {
            return;
        };
        if projects.shows_write || !projects.request.is_some_and(ProjectRequest::writes) {
            return;
        }
        let since = *projects.writes_since.get_or_insert(now);
        if now.millis_since(since) >= WRITE_SIGN_MILLIS {
            projects.shows_write = true;
            self.events = self.events.wrapping_add(1);
        }
    }

    /// Moves the water on the overview, at most every 40 ms. The caller calls it once after each
    /// complete picture, so that every move is drawn before the next one.
    pub fn move_water(&mut self, session: &Session, now: Time) {
        if self.shown_breakwater().is_some() {
            self.breakwater.advance(session.loudness(), now);
        }
    }

    /// Reads the next 505 samples for the waveforms on the screens. Returns whether there
    /// was anything to read.
    ///
    /// The caller calls this between other work until it returns `false`, and again after
    /// each event. It is not for the audio path. [`Session::set_breaks`] comes first.
    pub fn prepare(&mut self, session: &Session) -> bool {
        let number = self.sound();
        let view = session.chops().get(number).and_then(|chop| {
            let is_editor = self.screen == Screen::Chop;
            let part = if is_editor {
                self.chop_view.part(chop.recording())
            } else if self.shows_chop_pages() {
                chop::part(chop)
            } else {
                return None;
            };
            Some(waves::View {
                chop: number,
                part,
                shows_whole: is_editor,
            })
        });
        let shows_grid = self.shows_chops();
        let progress = self.waves.prepare(session, view, shows_grid);
        if progress == Some(Progress::Finished) && (shows_grid || view.is_some()) {
            self.events = self.events.wrapping_add(1);
        }
        progress.is_some()
    }

    /// Applies an event, which happened at `now`.
    pub fn handle(&mut self, event: Event, session: &mut Session, now: Time) {
        self.advance(session, now);
        if self.project_request().is_some() {
            if let Event::Release(control) = event {
                let played = self.played_track();
                self.release_during_request(control, session, now);
                self.end_sounds_of_others(played, session);
            }
            return;
        }
        self.events = self.events.wrapping_add(1);
        let played = self.played_track();
        self.begin_gesture(event, session, now);
        if matches!(event, Event::Press(_)) && Session::kind(self.track) == TrackKind::Drums {
            self.end_replay(session);
        }
        if !matches!(event, Event::Release(_)) {
            self.modulation.forget_refusal();
        }
        match event {
            Event::Press(Control::Key(key)) => self.press_key(key, session, now),
            Event::Release(Control::Key(key)) => self.release_key(key, session, now),
            Event::Press(Control::Button(button)) => self.press_button(button, session),
            Event::Release(Control::Button(button)) => self.release_button(button),
            Event::Turn(knob, detents) => {
                self.effects.note_turn(now);
                self.turn(knob, detents, session, now);
            }
        }
        let is_heard = match Session::kind(self.track) {
            TrackKind::Drums => matches!(self.screen, Screen::Track | Screen::Sound),
            TrackKind::Sampler | TrackKind::Synthesizer => {
                self.screen == Screen::Chop || self.shows_chop_pages()
            }
        };
        if !is_heard {
            self.end_replay(session);
        }
        self.end_sounds_of_others(played, session);
    }

    /// Draws the part of the present screen that lies on the canvas.
    pub fn draw(&self, canvas: &mut Canvas<'_>, session: &Session, now: Time) {
        draw::screen(canvas, self, session, now);
    }

    /// Returns what stands for the picture that [`draw`](Self::draw) would draw now.
    #[must_use]
    pub fn shown(&self, session: &Session, now: Time) -> Shown {
        let mut counts = [self.events, session.changes()];
        for narrow in [self.macro_changes(), self.equalizer_changes()] {
            for (count, narrow) in counts.iter_mut().zip(narrow) {
                *count = count.wrapping_sub(narrow);
            }
        }
        Shown::new(self, session, now, counts)
    }

    /// Tells the session which values the screen needs.
    fn follow_values(&mut self, session: &mut Session) {
        let changes = [self.events, session.changes()];
        if self.wanted_for != Some(changes) {
            self.wanted_for = Some(changes);
            self.want_values(session);
        }
    }

    /// Returns the breakwater if the present screen shows it. The macros of an armed track take its
    /// place.
    pub(crate) fn shown_breakwater(&self) -> Option<&Breakwater> {
        let is_shown =
            self.screen == Screen::Overview && self.armed.is_none() && !self.is_assigning();
        is_shown.then_some(&self.breakwater)
    }

    pub(crate) const fn charge(&self) -> Charge {
        self.battery.charge()
    }

    /// Returns what a place of the list shows, and whether it is the open one.
    pub(crate) fn project(&self, number: ProjectNumber) -> (StoredProject, bool) {
        let Some(projects) = &self.projects else {
            return (StoredProject::Empty, false);
        };
        let is_open = projects.open == Some(number);
        let project = match *projects.stored(number) {
            StoredProject::Older(_) if is_open => StoredProject::Older(projects.present),
            _ if is_open => StoredProject::Ready(projects.present),
            stored => stored,
        };
        (project, is_open)
    }

    /// Returns whether the user still has to choose the first project.
    fn is_choosing_first(&self) -> bool {
        let projects = self.projects.as_ref();
        projects.is_some_and(|projects| projects.open.is_none())
    }

    /// Returns what the selected card of the project actions does, or `None` if it is not
    /// possible now.
    pub(crate) fn project_action(&self) -> Option<ProjectAction> {
        self.projects.as_ref()?.action()
    }

    /// Returns whether the selected project can be copied now, whichever card is selected.
    pub(crate) fn can_copy_project(&self) -> bool {
        let projects = self.projects.as_ref();
        projects.is_some_and(|projects| projects.copy_target().is_some())
    }

    pub(crate) fn selected_project(&self) -> Option<ProjectNumber> {
        Some(self.projects.as_ref()?.selected)
    }

    /// Returns whether the right one of the two cards on the screen is selected.
    pub(crate) fn is_right(&self) -> bool {
        self.projects
            .as_ref()
            .is_some_and(|projects| projects.is_right)
    }

    /// Returns what shows over the screen now.
    pub(crate) fn sign(&self, session: &Session) -> Option<Sign> {
        let projects = self.projects.as_ref();
        if projects.is_some_and(|projects| projects.shows_write) {
            return Some(Sign::Write);
        }
        if self.failure.is_some() {
            return Some(Sign::Failure);
        }
        if let RecordStatus::CountIn(_, beats) = session.recording() {
            return Some(Sign::CountIn(beats));
        }
        self.lost_note.map(|note| Sign::Lost(note.full))
    }

    pub(crate) const fn track(&self) -> TrackIndex {
        self.track
    }

    pub(crate) const fn armed(&self) -> Option<TrackIndex> {
        self.armed
    }

    /// Returns the armed track while the keys play it, which they do only on the overview.
    fn played_track(&self) -> Option<TrackIndex> {
        self.armed.filter(|_| self.screen == Screen::Overview)
    }

    /// Returns the track that the keys and the octave buttons belong to.
    fn keyed_track(&self) -> TrackIndex {
        self.played_track().unwrap_or(self.track)
    }

    pub(crate) fn clip(&self) -> ClipId {
        ClipId::new(self.track, self.clip_of(self.track))
    }

    pub(crate) const fn mixer_row(&self) -> MixerRow {
        self.mixer_row
    }

    pub(crate) const fn page(&self) -> u8 {
        self.page
    }

    pub(crate) const fn engine(&self) -> u8 {
        self.engine
    }

    /// Returns the page in view on the screen of a sound.
    pub(crate) fn sound_page(&self, session: &Session) -> u8 {
        let last = self.sound_pages(session).len().saturating_sub(1);
        u8::try_from(last).map_or(self.sound_page, |last| self.sound_page.min(last))
    }

    /// Returns the selected hit of the drum kit.
    pub(crate) fn hit(&self) -> HitIndex {
        HitIndex::new(self.sound()).unwrap_or_default()
    }

    /// Returns the pages of the selected sound.
    pub(crate) fn sound_pages(&self, session: &Session) -> &'static [Page] {
        match Session::kind(self.track) {
            TrackKind::Synthesizer => &pages::SYNTHESIZER,
            TrackKind::Drums => pages::of_hit(session.sounds().kit().kind(self.hit())),
            TrackKind::Sampler => &pages::CHOP,
        }
    }

    /// Returns the numbers of the values that knobs 1 to 4 change on a screen of a sound.
    pub(crate) fn sound_knobs(&self, session: &Session) -> Option<Knobs> {
        let kind = Session::kind(self.track);
        let knobs = match (self.screen == Screen::Sound, kind) {
            (true, _) => {
                let page = self
                    .sound_pages(session)
                    .get(usize::from(self.sound_page(session)));
                page?.knobs
            }
            (false, TrackKind::Synthesizer) => pages::MAIN_VALUES,
            (false, TrackKind::Drums) => pages::KIT_VALUES,
            (false, TrackKind::Sampler) => return None,
        };
        Some(match kind {
            TrackKind::Drums => knobs.map(|number| Some(place(self.hit(), number?))),
            TrackKind::Sampler => knobs.map(|number| {
                let (chop, setting) = (self.sound(), number?);
                Some(ChopValue { chop, setting }.number())
            }),
            TrackKind::Synthesizer => knobs,
        })
    }

    pub(crate) const fn step(&self) -> ClipStep {
        self.step
    }

    pub(crate) const fn top(&self) -> u8 {
        self.top
    }

    pub(crate) const fn waves(&self) -> &Waves {
        &self.waves
    }

    pub(crate) const fn edge(&self) -> Edge {
        self.edge
    }

    /// Returns the part of the recording that the editor of a chop is to show.
    pub(crate) const fn chop_view(&self, recording: u8) -> Part {
        self.chop_view.part(recording)
    }

    pub(crate) const fn value_page(&self) -> ValuePage {
        self.value_page
    }

    /// Returns the pass that plays now, counted from 0 in each group of 4, if the passes of a
    /// note show.
    pub(crate) fn shown_pass(&self, session: &Session) -> Option<u8> {
        self.shows_passes()
            .then(|| session.pass(self.clip()))
            .flatten()
    }

    /// Returns whether the passes of a note show.
    pub(crate) fn shows_passes(&self) -> bool {
        self.value_page == ValuePage::Passes
            && (self.screen == Screen::Note || self.held_notes().next().is_some())
    }

    /// Returns the selected sound of the selected track.
    pub(crate) fn sound(&self) -> u8 {
        let sound = self.sounds.get(usize::from(self.track.number()));
        sound.copied().unwrap_or_default()
    }

    /// Returns the notes of the present screen whose keys are down.
    pub(crate) fn held_notes(&self) -> impl Iterator<Item = NotePlace> {
        self.present_holds().filter_map(|hold| match hold.action {
            Action::Note(note) => Some(note.place),
            Action::Nothing
            | Action::Sound(_)
            | Action::Clip(..)
            | Action::Fill
            | Action::Throw(..) => None,
        })
    }

    /// Returns the note whose pages show, if they do.
    pub(crate) fn opened_note(&self) -> Option<NotePlace> {
        self.note.filter(|_| self.screen == Screen::Note)
    }

    /// Returns the held note that the step editor shows large, if it does. Another key can
    /// have removed the note.
    pub(crate) fn magnified_note(&self, session: &Session) -> Option<NotePlace> {
        let held = self.held_notes().last().filter(|_| self.is_magnified);
        held.filter(|note| notes::get(session, *note).is_some())
    }

    /// Returns the numbers of the lowest and the highest note that the keys play.
    pub(crate) fn key_range(&self) -> (u8, u8) {
        let lowest = self.lowest_note(self.track);
        (lowest, lowest + Key::COUNT - 1)
    }

    /// Returns the lights that are on.
    #[must_use]
    pub fn lights(&self, session: &Session, now: Time) -> Lights {
        let mut lights = Lights::default();
        let status = session.status(NO_SOUND);
        let marks = self.marked_keys(session, &status);
        for (key, is_marked) in Key::all().zip(marks) {
            if self.is_lit(key, is_marked, session, &status, now) {
                lights.switch_on(Control::Key(key));
            }
        }
        let beat = Self::beat(session, now);
        for button in Button::all() {
            let light = self.light(button, session);
            if light.is_on(beat, now) {
                lights.switch_on(Control::Button(button));
            }
        }
        lights
    }

    /// Returns the light of a button, and with it what the button does: a solid one works when
    /// it is pressed, one that pulses is held to work with others, and a dark one does nothing.
    ///
    /// While a button is held, only those that work with it are solid. While the key of a clip
    /// is held, only EDIT works.
    fn light(&self, button: Button, session: &Session) -> Light {
        if self.project_request().is_some() {
            return Light::Off;
        }
        if let Some(held) = self.held {
            return if button == held {
                Light::Pulse
            } else {
                Light::solid_if(self.held_action(held, button, session).is_some())
            };
        }
        if self.held_clip().is_some() && button != Button::Edit {
            return Light::Off;
        }
        if self.is_choosing_first() && !matches!(button, Button::Sel | Button::Edit | Button::Home)
        {
            return Light::Off;
        }
        let can_write = self.battery.can_write();
        match button {
            Button::Play if session.is_running() => Light::Beat,
            Button::Home => Light::solid_if(match self.screen {
                Screen::Overview => self.armed.is_some() || self.projects.is_some(),
                Screen::Projects => false,
                Screen::Mixer
                | Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree
                | Screen::Track
                | Screen::Steps
                | Screen::Note
                | Screen::Chop
                | Screen::Sound
                | Screen::Engines
                | Screen::Modulators
                | Screen::Modulator
                | Screen::Connections
                | Screen::Inserts
                | Screen::Insert
                | Screen::Sends
                | Screen::ProjectActions
                | Screen::DeleteQuestion
                | Screen::SaveQuestion
                | Screen::Settings
                | Screen::Recording => true,
            }),
            Button::Save => Light::solid_if(
                can_write
                    && (self.screen == Screen::SaveQuestion
                        || !self.is_question()
                            && self.screen != Screen::ProjectActions
                            && self.projects.is_some()
                            && session.is_unsaved()
                            && !session.is_running()),
            ),
            Button::Sel => Light::solid_if(self.can_select()),
            Button::Edit => Light::solid_if(self.edit_target(session).is_some()),
            Button::Seq if self.can_open_steps() => Light::Pulse,
            Button::Play => Light::Solid,
            Button::Env => Light::solid_if(self.envelope_target(session).is_some()),
            Button::OctaveDown | Button::OctaveUp => {
                let direction = if button == Button::OctaveUp { 1 } else { -1 };
                Light::solid_if(self.octave_move(direction, session).is_some())
            }
            Button::Rec => match session.recording() {
                RecordStatus::Waiting(_) | RecordStatus::CountIn(..) => Light::Fast,
                RecordStatus::Recording(_) => Light::Beat,
                RecordStatus::Off if self.screen != Screen::Overview => {
                    Light::solid_if(self.can_record())
                }
                RecordStatus::Off if self.armed.is_some() => Light::Beat,
                RecordStatus::Off => Light::Solid,
            },
            Button::Glo => Light::Pulse,
            Button::Lfo if self.can_open_modulators() => Light::Pulse,
            Button::Fx => Light::solid_if(self.effects_target().is_some()),
            Button::Seq | Button::Lfo | Button::Arp => Light::Off,
        }
    }

    /// Returns whether the screen asks a question about a project, so that nothing else may change
    /// the song before the answer.
    const fn is_question(&self) -> bool {
        matches!(self.screen, Screen::DeleteQuestion | Screen::SaveQuestion)
    }

    /// Returns whether SEL has a function on the present screen.
    fn can_select(&self) -> bool {
        let can_write = self.battery.can_write();
        match self.screen {
            Screen::Projects | Screen::Modulators => true,
            Screen::SaveQuestion => can_write || self.is_right(),
            Screen::ProjectActions => can_write && self.project_action().is_some(),
            Screen::DeleteQuestion => can_write,
            Screen::Engines => self.engine == ENGINE_IN_USE,
            Screen::Overview
            | Screen::Mixer
            | Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Track
            | Screen::Steps
            | Screen::Note
            | Screen::Chop
            | Screen::Modulator
            | Screen::Connections
            | Screen::Sound
            | Screen::Inserts
            | Screen::Insert
            | Screen::Sends
            | Screen::Settings
            | Screen::Recording => false,
        }
    }

    /// Returns whether the screen belongs to a track or lets the user select one, so that the
    /// buttons lead to the envelope, the effects, and the modulators of this track.
    const fn shows_one_track(&self) -> bool {
        match self.screen {
            Screen::Overview | Screen::Track | Screen::Steps | Screen::Chop | Screen::Sound => true,
            Screen::Mixer
            | Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Note
            | Screen::Engines
            | Screen::Modulators
            | Screen::Modulator
            | Screen::Connections
            | Screen::Inserts
            | Screen::Insert
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => false,
        }
    }

    /// Returns whether REC begins a take on the track of the screen. On the overview, it arms a
    /// track instead.
    const fn can_record(&self) -> bool {
        matches!(
            self.screen,
            Screen::Track
                | Screen::Steps
                | Screen::Chop
                | Screen::Sound
                | Screen::Inserts
                | Screen::Insert
        )
    }

    /// Returns whether SEQ with EDIT opens the step editor. HOME leads to it from the pages of
    /// a note.
    const fn can_open_steps(&self) -> bool {
        match self.screen {
            Screen::Overview
            | Screen::Track
            | Screen::Chop
            | Screen::Sound
            | Screen::Modulator
            | Screen::Connections
            | Screen::Inserts
            | Screen::Insert => true,
            Screen::Mixer
            | Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Steps
            | Screen::Note
            | Screen::Engines
            | Screen::Modulators
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => false,
        }
    }

    /// Returns whether LFO works with EDIT, which opens the modulators, and with the knobs.
    const fn can_open_modulators(&self) -> bool {
        match self.screen {
            Screen::Overview
            | Screen::Mixer
            | Screen::Track
            | Screen::Steps
            | Screen::Chop
            | Screen::Sound
            | Screen::Inserts
            | Screen::Insert => true,
            Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Note
            | Screen::Engines
            | Screen::Modulators
            | Screen::Modulator
            | Screen::Connections
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => false,
        }
    }

    /// Returns what a press of a button does while another one is held, if anything.
    fn held_action(&self, held: Button, button: Button, session: &Session) -> Option<HeldAction> {
        let (action, works) = match (held, button) {
            (Button::Glo, Button::OctaveDown | Button::OctaveUp) => {
                let is_redo = button == Button::OctaveUp;
                let works = !self.is_question() && self.can_go_back(is_redo, session);
                (HeldAction::GoBack { is_redo }, works)
            }
            (Button::Glo, Button::Home) => (HeldAction::Overview, self.screen != Screen::Overview),
            (Button::Glo, Button::Edit) => (HeldAction::Settings, self.screen != Screen::Settings),
            (Button::Glo, Button::Rec) => (HeldAction::Recording, self.can_record()),
            (Button::Seq, Button::Edit) => (HeldAction::Steps, true),
            (Button::Lfo, Button::Edit) => (HeldAction::Modulators, true),
            _ => return None,
        };
        works.then_some(action)
    }

    /// Returns the pulses since the last beat of the song, or of a clock with its tempo while
    /// it is stopped.
    fn beat(session: &Session, now: Time) -> u16 {
        session
            .beat()
            .unwrap_or_else(|| now.pulse_at(session.tempo()))
    }

    /// Returns for each key whether a step editor has something to show there: the notes of a
    /// synthesizer that sound on the selected step, or the steps of the selected sound, where
    /// the one that plays is inverted.
    ///
    /// A clip can hold 128 notes, so this goes through them once for all keys together.
    fn marked_keys(&self, session: &Session, status: &Status) -> [bool; Key::COUNT as usize] {
        let mut marks = [false; Key::COUNT as usize];
        if self.screen != Screen::Steps {
            return marks;
        }
        let clip = self.clip();
        if Session::kind(self.track) == TrackKind::Synthesizer {
            let sounding = session.clip(clip).sounding(self.step);
            let from_lowest = sounding.iter().skip(self.lowest_note(self.track).into());
            for (mark, sounds) in marks.iter_mut().zip(from_lowest) {
                *mark = *sounds;
            }
            return marks;
        }
        let mut mark = |step: ClipStep| {
            let place = step.number().checked_sub(self.page * PAGE_STEPS);
            let key = place.and_then(Key::white);
            if let Some(mark) = key.and_then(|key| marks.get_mut(usize::from(key.number()))) {
                *mark = !*mark;
            }
        };
        let sound = NoteNumber::new(self.sound()).ok();
        let notes = session.clip(clip).notes();
        notes
            .filter(|note| sound.is_some() && notes::number(*note) == sound)
            .for_each(|note| mark(note.step()));
        let track = status.track(self.track);
        if track.clip() == Some(clip.clip())
            && let Some(position) = track.position()
        {
            mark(position.step());
        }
        marks
    }

    fn is_lit(
        &self,
        key: Key,
        is_marked: bool,
        session: &Session,
        status: &Status,
        now: Time,
    ) -> bool {
        if self.held.is_some() {
            return false;
        }
        let is_down = self.hold(key).is_some();
        let plays = || {
            self.hold(key)
                .is_some_and(|hold| matches!(hold.action, Action::Sound(_)))
        };
        if self.played_track().is_some() {
            return plays();
        }
        match (key.place(), self.screen) {
            (Place::Black(number), screen) if screen.is_for_performing() => {
                let screen_of_key = Screen::PERFORMING.get(usize::from(number));
                screen_of_key.map_or_else(
                    || is_down || is_scene_lit(number - 6, session, status, now),
                    |screen| *screen == self.screen,
                )
            }
            (Place::White(number), Screen::Overview) => {
                clip_of_key(number).is_some_and(|clip| is_clip_lit(clip, session, status, now))
            }
            (Place::White(number), Screen::Mixer) => {
                let Ok(track) = TrackIndex::new(number / 4) else {
                    return false;
                };
                let strip = session.mixer().strip(track);
                match number % 4 {
                    0 => strip.is_muted,
                    1 => strip.is_solo,
                    2 => strip.throws[Send::Delay as usize],
                    _ => strip.throws[Send::Reverb as usize],
                }
            }
            (Place::White(number), Screen::Projects) => self
                .light_of_project(number)
                .is_on(Self::beat(session, now), now),
            (Place::White(number), Screen::Modulator) if self.selects_steps(session) => self
                .light_of_step(number, session)
                .is_on(Self::beat(session, now), now),
            (
                _,
                Screen::Track
                | Screen::Sound
                | Screen::Chop
                | Screen::Inserts
                | Screen::Insert
                | Screen::Modulators
                | Screen::Modulator
                | Screen::Connections,
            ) => plays(),
            (Place::Black(number), Screen::Steps)
                if Session::kind(self.track) != TrackKind::Synthesizer =>
            {
                self.light_of_sound(number)
                    .is_on(Self::beat(session, now), now)
            }
            (_, Screen::Steps) => {
                is_marked || is_down && Session::kind(self.track) == TrackKind::Synthesizer
            }
            (_, Screen::Note | Screen::Settings | Screen::Recording) => false,
            (
                _,
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree
                | Screen::Engines
                | Screen::Sends
                | Screen::Projects
                | Screen::ProjectActions
                | Screen::DeleteQuestion
                | Screen::SaveQuestion,
            ) => is_down,
        }
    }

    /// Returns the sound that a black key chooses in a step editor: one of the 8 in view, or
    /// for a sampler the same place in the first or the second 8.
    fn sound_of_key(&self, number: u8) -> Option<u8> {
        let (set, place) = (self.sound() / SOUNDS_IN_VIEW, self.sound() % SOUNDS_IN_VIEW);
        let sound = match number {
            ..SOUNDS_IN_VIEW => set * SOUNDS_IN_VIEW + number,
            _ => (number - SOUNDS_IN_VIEW) * SOUNDS_IN_VIEW + place,
        };
        let has_key = number < SOUNDS_IN_VIEW || Session::kind(self.track) == TrackKind::Sampler;
        (has_key && sound < Session::kind(self.track).sounds()).then_some(sound)
    }

    /// Returns the light of a black key in the step editor of drums or chops. The keys of the
    /// selected sound and of the 8 in view pulse.
    fn light_of_sound(&self, number: u8) -> Light {
        match self.sound_of_key(number) {
            None => Light::Off,
            Some(sound) if sound == self.sound() => Light::Pulse,
            Some(_) => Light::Solid,
        }
    }

    /// Chooses the sound of a black key in the step editor of drums or chops.
    fn press_sound_key(&mut self, number: u8, session: &mut Session) {
        self.is_magnified = false;
        self.keep_held_notes();
        if let Some(sound) = self.sound_of_key(number) {
            self.show_sound(sound, session);
        }
    }

    /// Selects the row of a sound in a step editor. The held notes belong to another row, so
    /// a turn must not change them any more.
    fn show_sound(&mut self, sound: u8, session: &mut Session) {
        if sound != self.sound() {
            self.let_go_of_notes(session);
            self.select_sound(sound);
        }
    }

    /// Returns the light of a white key on the list of projects. The key of the selected one
    /// pulses.
    fn light_of_project(&self, number: u8) -> Light {
        let Some(project) = ProjectNumber::new(number) else {
            return Light::Off;
        };
        if self.project_request().is_some() {
            Light::Off
        } else if self.selected_project() == Some(project) {
            Light::Pulse
        } else {
            Light::Solid
        }
    }

    fn press_key(&mut self, key: Key, session: &mut Session, now: Time) {
        if let Some(track) = self.played_track() {
            let action = self.press_instrument_key(track, key, session);
            self.hold_key(key, action, now);
            return;
        }
        if self.plays_instrument(key, session) {
            let action = if self.screen == Screen::Chop {
                self.press_chop_key(key, session)
            } else {
                self.end_replay(session);
                self.press_instrument_key(self.track, key, session)
            };
            self.hold_key(key, action, now);
            return;
        }
        if self.held.is_some() {
            self.hold_key(key, Action::Nothing, now);
            return;
        }
        let place = key.place();
        if let Place::Black(number) = place
            && self.screen.is_for_performing()
        {
            if let Some(screen) = Screen::PERFORMING.get(usize::from(number)) {
                self.peek_at(key, *screen, session, now);
            } else {
                let action = self.press_performance_key(number - 6, session);
                self.hold_key(key, action, now);
            }
            return;
        }
        let action = match (place, self.screen) {
            (Place::White(number), Screen::Overview) => {
                clip_of_key(number).map_or(Action::Nothing, |clip| self.launch(clip, session))
            }
            (Place::White(number), Screen::Mixer) => press_mixer_key(number, session),
            (Place::White(number), Screen::Projects) => {
                self.press_project_key(number, session);
                Action::Nothing
            }
            (Place::White(number), Screen::Modulator) => {
                self.select_modulator_step(number);
                Action::Nothing
            }
            (_, Screen::Steps) => match (Session::kind(self.track), place) {
                (TrackKind::Synthesizer, _) => self.press_melody_key(key, session),
                (_, Place::White(number)) => self.press_step_key(key, number, session),
                (_, Place::Black(number)) => {
                    self.press_sound_key(number, session);
                    Action::Nothing
                }
            },
            (
                _,
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree
                | Screen::Track
                | Screen::Note
                | Screen::Chop
                | Screen::Sound
                | Screen::Engines
                | Screen::Modulators
                | Screen::Modulator
                | Screen::Connections
                | Screen::Inserts
                | Screen::Insert
                | Screen::Sends
                | Screen::Projects
                | Screen::ProjectActions
                | Screen::DeleteQuestion
                | Screen::SaveQuestion
                | Screen::Settings
                | Screen::Recording,
            ) => Action::Nothing,
        };
        self.hold_key(key, action, now);
    }

    /// Returns whether a key plays the instrument of the track on this screen.
    fn plays_instrument(&self, key: Key, session: &Session) -> bool {
        match self.screen {
            Screen::Track
            | Screen::Chop
            | Screen::Sound
            | Screen::Modulators
            | Screen::Connections
            | Screen::Inserts
            | Screen::Insert => true,
            Screen::Modulator => {
                !(self.selects_steps(session) && matches!(key.place(), Place::White(_)))
            }
            Screen::Overview
            | Screen::Mixer
            | Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Steps
            | Screen::Note
            | Screen::Engines
            | Screen::Sends
            | Screen::Projects
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::Recording => false,
        }
    }

    fn hold_key(&mut self, key: Key, action: Action, now: Time) {
        let (screen, order) = (self.screen, self.events);
        if let Some(hold) = self.holds.get_mut(usize::from(key.number())) {
            *hold = Some(Hold {
                action,
                screen,
                since: now,
                order,
            });
        }
    }

    /// Lets a control go up without its function, so that the song stays as it is. The
    /// request has turned the notes of held keys into mere sounds.
    fn release_during_request(&mut self, control: Control, session: &mut Session, now: Time) {
        self.events = self.events.wrapping_add(1);
        match control {
            Control::Key(key) => self.release_key(key, session, now),
            Control::Button(button) => self.release_button(button),
        }
    }

    fn release_button(&mut self, button: Button) {
        if self.held == Some(button) {
            self.let_go();
        }
    }

    /// Ends the hold of GLO, SEQ, or LFO, also before the button goes up.
    const fn let_go(&mut self) {
        self.held = None;
        self.modulation.end_assignment();
    }

    fn release_key(&mut self, key: Key, session: &mut Session, now: Time) {
        self.release_hold(key, session, now);
        if self.is_every_key_up() {
            session.end_step();
        }
    }

    fn release_hold(&mut self, key: Key, session: &mut Session, now: Time) {
        if let Some(peek) = self.peek.take_if(|peek| peek.key == key) {
            if now.millis_since(peek.since) >= TAP_MILLIS {
                self.screen = peek.back;
            }
            return;
        }
        let hold = self.holds.get_mut(usize::from(key.number()));
        let Some(hold) = hold.and_then(Option::take) else {
            return;
        };
        match hold.action {
            Action::Nothing | Action::Clip(..) => {}
            Action::Sound(track) => session.end(track, key),
            Action::Fill => session.command(Command::ReleaseFill),
            Action::Throw(track, send) => set_throw(session, track, send, false),
            Action::Note(note) => {
                session.end(note.place.clip.track(), key);
                let is_short = now.millis_since(hold.since) < TAP_MILLIS;
                let is_tap = is_short && hold.screen == self.screen;
                self.release_note(note, is_tap, session, now);
            }
        }
    }

    fn release_note(&mut self, note: HeldNote, is_tap: bool, session: &mut Session, now: Time) {
        let result = if note.is_changed {
            notes::remove_covered(session, note.place, |place| self.is_held(place))
        } else if note.origin == Origin::New || !is_tap || self.is_held(note.place) {
            Ok(())
        } else if note.place.step == note.selected {
            notes::remove(session, note.place)
        } else if note.origin == Origin::SecondTap {
            let pitch = Pitch::Note(note.place.number);
            session.change(&Edit::Split(note.place.clip, note.selected, pitch))
        } else {
            self.finish_tap(session);
            self.tapped = Some(TappedNote {
                place: note.place,
                since: now,
            });
            Ok(())
        };
        self.note(result);
    }

    /// Does what the light of a button promises. Any press also keeps a held note.
    fn press_button(&mut self, button: Button, session: &mut Session) {
        self.keep_held_notes();
        if self.light(button, session) == Light::Off {
            return;
        }
        if let Some(held) = self.held {
            if let Some(action) = self.held_action(held, button, session) {
                self.press_with(action, session);
            }
            return;
        }
        match button {
            Button::Glo | Button::Seq | Button::Lfo => self.held = Some(button),
            Button::Home => self.go_up(session),
            Button::Edit => self.press_edit(session),
            Button::Env => {
                if let Some(page) = self.envelope_target(session) {
                    self.show_page(page);
                    self.show(Screen::Sound, session);
                }
            }
            Button::Play if session.is_running() => session.command(Command::Stop),
            Button::Play => self.start(session),
            Button::OctaveDown => self.press_octave(-1, session),
            Button::OctaveUp => self.press_octave(1, session),
            Button::Sel => match self.screen {
                Screen::Projects => self.choose_project(session),
                Screen::ProjectActions => self.choose_action(session),
                Screen::DeleteQuestion => self.delete_project(session),
                Screen::SaveQuestion => self.leave_project(!self.is_right(), session),
                Screen::Engines => self.show(Screen::Track, session),
                Screen::Modulators => self.open_modulator(session),
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree
                | Screen::Track
                | Screen::Steps
                | Screen::Note
                | Screen::Chop
                | Screen::Modulator
                | Screen::Connections
                | Screen::Sound
                | Screen::Inserts
                | Screen::Insert
                | Screen::Sends
                | Screen::Settings
                | Screen::Recording => {}
            },
            Button::Save if self.screen == Screen::SaveQuestion => {
                self.leave_project(true, session);
            }
            Button::Save => self.save(session),
            Button::Rec => self.press_record(session),
            Button::Fx => {
                if let Some(screen) = self.effects_target() {
                    self.show(screen, session);
                }
            }
            Button::Arp => {}
        }
    }

    /// Does what a button does while another one is held. Opening a screen ends the hold, so
    /// that the lights then show what this screen offers.
    fn press_with(&mut self, action: HeldAction, session: &mut Session) {
        if !matches!(action, HeldAction::GoBack { .. }) {
            self.let_go();
        }
        match action {
            HeldAction::GoBack { is_redo } => self.go_back(is_redo, session),
            HeldAction::Overview => self.show(Screen::Overview, session),
            HeldAction::Settings => self.open_settings(Screen::Settings, session),
            HeldAction::Recording => self.open_settings(Screen::Recording, session),
            HeldAction::Steps => self.open_steps(self.clip(), session),
            HeldAction::Modulators => self.open_modulators(session),
        }
    }

    /// Opens settings from which HOME leads back to the present screen.
    fn open_settings(&mut self, settings: Screen, session: &mut Session) {
        self.let_go();
        let before = if matches!(self.screen, Screen::Settings | Screen::Recording) {
            self.before_settings
        } else {
            self.screen
        };
        self.show(settings, session);
        self.before_settings = before;
    }

    /// Ends a take, on every screen, or lets one begin on the track of the screen. On the
    /// overview, arms the selected track instead, or ends this.
    ///
    /// In a running song, the last clip of the track starts if it plays none, and in a step editor
    /// the one that is open.
    fn press_record(&mut self, session: &mut Session) {
        if session.recording() != RecordStatus::Off {
            session.command(Command::EndRecording);
        } else if self.screen == Screen::Overview {
            self.armed = (self.armed != Some(self.track)).then_some(self.track);
        } else if self.can_record() {
            session.command(Command::Record(self.track));
            let clip = self.clip();
            let chosen = session.chosen(self.track);
            let is_in_view = self.screen == Screen::Steps;
            if session.is_running()
                && (chosen.is_none() || is_in_view && chosen != Some(clip.clip()))
            {
                let_wait(session, self.track, Launch::Start(clip.clip()));
            }
        }
    }

    /// Returns the clip whose key is held, and how to take back what its key did.
    fn held_clip(&self) -> Option<(ClipId, Undo)> {
        self.present_holds().find_map(|hold| match hold.action {
            Action::Clip(clip, undo) => Some((clip, undo)),
            Action::Nothing
            | Action::Sound(_)
            | Action::Fill
            | Action::Throw(..)
            | Action::Note(_) => None,
        })
    }

    /// Returns what EDIT opens on the present screen, if anything.
    fn edit_target(&self, session: &Session) -> Option<Target> {
        if let Some((clip, _)) = self.held_clip() {
            return Some(Target::Clip(clip));
        }
        if self.shows_chops()
            && let Some(number) = self.held_sound()
        {
            return Some(Target::Chop(number));
        }
        if let Some(place) = self.held_notes().last() {
            return Some(Target::Note(place));
        }
        let mut holds = self.present_holds();
        let is_free = holds.all(|hold| {
            matches!(
                hold.action,
                Action::Nothing | Action::Fill | Action::Sound(_)
            )
        });
        let is_overview = self.screen == Screen::Overview;
        let shows_effect = self.screen == Screen::Inserts && self.effect(session).kind().is_some();
        let is_saved = self.screen == Screen::Projects
            && self.projects.as_ref().is_some_and(|projects| {
                *projects.stored(projects.selected) != StoredProject::Empty
            });
        let shows_modulator = matches!(self.screen, Screen::Modulators | Screen::Modulator);
        let is_sound = self.shows_sound() || shows_effect || is_saved || shows_modulator;
        (is_sound || is_free && (is_overview || self.shows_chops())).then_some(Target::Selection)
    }

    /// Opens what is held or selected, and takes back what the key of a held clip did.
    fn press_edit(&mut self, session: &mut Session) {
        let target = self.edit_target(session);
        if let Some((clip, undo)) = self.held_clip() {
            match undo {
                Undo::Nothing => {}
                Undo::Replace(waiting, before) => {
                    if session.waiting_launch(clip.track()) == waiting {
                        let_wait(session, clip.track(), before);
                    }
                }
                Undo::Stop(before, chosen) => {
                    stop_and_keep_take(session);
                    let track = clip.track();
                    let_wait(session, track, before);
                    if let Some(chosen) = chosen
                        && session.chosen(track) != Some(chosen)
                    {
                        let_wait(session, track, Launch::Start(chosen));
                    }
                }
            }
        }
        if let Some(target) = target {
            self.open(target, session);
        }
    }

    /// Returns whether GLO with an octave button would change anything. The note that
    /// waits for a second tap disappears first, which ends the redo.
    fn can_go_back(&self, is_redo: bool, session: &Session) -> bool {
        if self.tapped.is_some() {
            return !is_redo;
        }
        session.can_go_back(is_redo)
    }

    /// Returns the page that shows how the loudness of the selected sound falls, or how a chop
    /// begins and ends, if it has one.
    fn envelope_page(&self, session: &Session) -> Option<u8> {
        let decay = match Session::kind(self.track) {
            TrackKind::Synthesizer => pages::DECAY,
            TrackKind::Drums => pages::decay_of_hit(session.sounds().kit().kind(self.hit())),
            TrackKind::Sampler => ChopSettings::MODE,
        };
        self.page_of(decay, session)
    }

    /// Returns the page that ENV opens, or `None` where it does nothing, as on this page itself.
    fn envelope_target(&self, session: &Session) -> Option<u8> {
        if !self.shows_one_track() {
            return None;
        }
        let page = self.envelope_page(session)?;
        let is_open = self.screen == Screen::Sound && self.sound_page(session) == page;
        (!is_open).then_some(page)
    }

    /// Returns the page of the selected sound whose knobs change a value of this sound.
    fn page_of(&self, number: u8, session: &Session) -> Option<u8> {
        let mut pages = (0..).zip(self.sound_pages(session));
        let page = pages.find(|(_, page)| page.knobs.contains(&Some(number)));
        page.map(|(page, _)| page)
    }

    /// Goes one level down.
    fn open(&mut self, target: Target, session: &mut Session) {
        match target {
            Target::Clip(clip) => self.open_steps(clip, session),
            Target::Chop(number) => {
                self.select_sound(number);
                self.open_chop(session);
            }
            Target::Note(place) => {
                self.let_go_of_notes(session);
                if notes::get(session, place).is_some() {
                    self.note = Some(place);
                    self.show(Screen::Note, session);
                }
            }
            Target::Selection if self.screen == Screen::Overview => {
                self.show(Screen::Track, session);
            }
            Target::Selection if self.screen == Screen::Modulators => self.open_modulator(session),
            Target::Selection if self.screen == Screen::Modulator => self.open_connections(session),
            Target::Selection if self.screen == Screen::Inserts => self.open_effect(session),
            Target::Selection if self.screen == Screen::Projects => {
                if let Some(projects) = &mut self.projects {
                    projects.is_right = false;
                }
                self.show(Screen::ProjectActions, session);
            }
            Target::Selection if self.shows_chops() => self.open_chop(session),
            Target::Selection if self.shows_sound() => {
                self.sound_page = match Session::kind(self.track) {
                    TrackKind::Synthesizer => pages::first_page(self.sound()),
                    TrackKind::Drums | TrackKind::Sampler => 0,
                };
                self.show(Screen::Sound, session);
            }
            Target::Selection => {}
        }
    }

    /// Selects in a project that has just opened what a new interface selects.
    fn look_from_start(&mut self) {
        let track = TrackIndex::new(0).unwrap_or(self.track);
        self.screen = Screen::Overview;
        self.track = track;
        self.armed = None;
        self.clips = ClipIndex::new(0).map_or(self.clips, |clip| [clip; TRACKS]);
        self.mixer_row = MixerRow::Level;
        self.sounds = [0; TRACKS];
        self.octaves = OCTAVES;
        self.effects = effects::View::default();
        self.modulation.look_from_start();
        self.peek = None;
        self.replay = None;
        self.tapped = None;
        self.turned = None;
        self.refusal = None;
    }

    fn go_up(&mut self, session: &mut Session) {
        let above = if matches!(self.screen, Screen::Settings | Screen::Recording) {
            self.before_settings
        } else if self.screen == Screen::Connections {
            self.leave_connections()
        } else {
            self.screen.above()
        };
        if self.screen == Screen::Overview {
            if self.armed.take().is_some() {
                return;
            }
            let Some(projects) = &mut self.projects else {
                return;
            };
            projects.selected = projects.open.unwrap_or(projects.selected);
        }
        self.show(above, session);
        self.leave_what_is_gone(session);
        self.look_at_project(session);
    }

    /// Takes a new picture of the open project if the list of projects shows it.
    fn look_at_project(&mut self, session: &Session) {
        if let Some(projects) = &mut self.projects
            && self.screen == Screen::Projects
        {
            projects.present = Miniature::of(session.song());
        }
    }

    /// Selects a project, or opens it if it is the selected one.
    fn press_project_key(&mut self, number: u8, session: &mut Session) {
        let (Some(number), Some(projects)) = (ProjectNumber::new(number), &mut self.projects)
        else {
            return;
        };
        if projects.selected == number {
            self.choose_project(session);
        } else {
            projects.selected = number;
        }
    }

    /// Opens the selected project. Unsaved changes of the present one are saved before,
    /// or the interface asks.
    fn choose_project(&mut self, session: &mut Session) {
        self.finish_notes(session);
        let can_write = self.battery.can_write();
        let Some(projects) = &mut self.projects else {
            return;
        };
        if projects.open == Some(projects.selected) {
            self.show(Screen::Overview, session);
        } else if session.is_unsaved() && (self.asks_to_save || !can_write) {
            projects.is_right = !can_write;
            self.show(Screen::SaveQuestion, session);
        } else {
            self.leave_project(session.is_unsaved(), session);
        }
    }

    /// Stops playback and asks for the selected project, after a save of the present one if the
    /// user wants it.
    fn leave_project(&mut self, saves: bool, session: &mut Session) {
        self.finish_notes(session);
        self.finish_take(session);
        let Some(projects) = &mut self.projects else {
            return;
        };
        let open = projects.open.filter(|_| saves);
        let selected = projects.selected;
        projects.next = open.map(|_| selected);
        let request = open.map_or(ProjectRequest::Open(selected), ProjectRequest::Save);
        self.request_project(request, session);
    }

    /// Stops playback and asks the keeper of the projects for something.
    fn request_project(&mut self, request: ProjectRequest, session: &mut Session) {
        if session.is_running() {
            session.command(Command::Stop);
        }
        if let Some(projects) = &mut self.projects {
            projects.request = Some(request);
        }
    }

    /// Copies the selected project, or asks whether to delete it.
    fn choose_action(&mut self, session: &mut Session) {
        let from = self.selected_project();
        match (self.project_action(), from) {
            (Some(ProjectAction::Copy(to)), Some(from)) => {
                self.request_project(ProjectRequest::Copy(from, to), session);
            }
            (Some(ProjectAction::Delete), _) => self.show(Screen::DeleteQuestion, session),
            (None, _) | (_, None) => {}
        }
    }

    fn delete_project(&mut self, session: &mut Session) {
        if let Some(number) = self.selected_project() {
            self.request_project(ProjectRequest::Delete(number), session);
        }
    }

    /// Asks to save the project, which needs a song that is stopped.
    fn save(&mut self, session: &mut Session) {
        self.finish_notes(session);
        self.finish_take(session);
        if let Some(projects) = &mut self.projects {
            projects.request = projects.open.map(ProjectRequest::Save);
        }
    }

    /// Returns whether the pages with the settings of a chop show.
    fn shows_chop_pages(&self) -> bool {
        self.screen == Screen::Sound && Session::kind(self.track) == TrackKind::Sampler
    }

    fn shows_chops(&self) -> bool {
        self.screen == Screen::Track && Session::kind(self.track) == TrackKind::Sampler
    }

    /// Returns whether the first screen of a sound shows, whose pages EDIT opens.
    fn shows_sound(&self) -> bool {
        self.screen == Screen::Track && Session::kind(self.track) != TrackKind::Sampler
    }

    /// Returns where an octave button leads, or `None` if it does nothing here.
    fn octave_move(&self, direction: i8, session: &Session) -> Option<OctaveMove> {
        let track = self.keyed_track();
        match (self.screen, Session::kind(track)) {
            (Screen::Overview, TrackKind::Synthesizer) if self.armed.is_none() => None,
            (Screen::Steps | Screen::Track | Screen::Overview, TrackKind::Synthesizer) => {
                let octave = self.octave(track) + direction;
                (octave.abs() <= FURTHEST_OCTAVE).then_some(OctaveMove::Octave)
            }
            (Screen::Steps, kind) => {
                let sound = SOUNDS_IN_VIEW.cast_signed() * direction;
                let sound = self.sound().checked_add_signed(sound);
                sound
                    .filter(|sound| *sound < kind.sounds())
                    .map(OctaveMove::Chop)
            }
            (Screen::Track, TrackKind::Sampler) if direction > 0 => Some(OctaveMove::SoundPage(0)),
            (Screen::Sound, TrackKind::Sampler)
                if direction < 0 && self.sound_page(session) == 0 =>
            {
                Some(OctaveMove::Grid)
            }
            (Screen::Sound, _) => {
                let count = self.sound_pages(session).len();
                let page = self.sound_page(session).checked_add_signed(direction)?;
                (usize::from(page) < count).then_some(OctaveMove::SoundPage(page))
            }
            (Screen::Modulator, _) => self
                .next_modulator_page(direction, session)
                .map(OctaveMove::ModulatorPage),
            (Screen::Note, _) => {
                let page = self.value_page.moved(direction);
                (page != self.value_page).then_some(OctaveMove::NotePage(page))
            }
            (Screen::Insert | Screen::Sends, _) => self.turn_effect_page(direction, session),
            (Screen::Track, TrackKind::Drums | TrackKind::Sampler)
            | (
                Screen::Chop
                | Screen::Engines
                | Screen::Modulators
                | Screen::Connections
                | Screen::Inserts
                | Screen::Projects
                | Screen::ProjectActions
                | Screen::DeleteQuestion
                | Screen::SaveQuestion
                | Screen::Settings
                | Screen::Recording
                | Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree,
                _,
            ) => None,
        }
    }

    fn press_octave(&mut self, direction: i8, session: &mut Session) {
        match self.octave_move(direction, session) {
            None => {}
            Some(OctaveMove::Octave) => {
                self.finish_tap(session);
                self.change_octave(direction);
            }
            Some(OctaveMove::Chop(number)) => self.show_sound(number, session),
            Some(OctaveMove::SoundPage(page)) => {
                self.show_page(page);
                self.show(Screen::Sound, session);
            }
            Some(OctaveMove::Grid) => self.show(Screen::Track, session),
            Some(OctaveMove::EffectPage(page)) => self.show_effect_page(page),
            Some(OctaveMove::NotePage(page)) => self.value_page = page,
            Some(OctaveMove::ModulatorPage(page)) => self.show_modulator_page(page),
        }
    }

    /// Shows a page of the sound, and selects the card that it belongs to.
    fn show_page(&mut self, page: u8) {
        self.sound_page = page;
        if Session::kind(self.track) == TrackKind::Synthesizer {
            self.select_sound(pages::card_of(page));
        }
    }

    /// Changes the value of the sound that a knob has on the present screen. What sounds already
    /// follows it, and nothing starts.
    fn turn_sound(&mut self, knob: usize, detents: i8, session: &mut Session) {
        let knobs = self.sound_knobs(session);
        let Some(Some(number)) = knobs.and_then(|knobs| knobs.get(knob).copied()) else {
            return;
        };
        if Sounds::can_turn(self.track, number) {
            let result = session.turn_sound(self.track, number, detents);
            self.note(result);
        }
    }

    fn change_octave(&mut self, octaves: i8) {
        let track = self.keyed_track();
        if let Some(octave) = self.octaves.get_mut(usize::from(track.number())) {
            let old = *octave;
            *octave = old
                .saturating_add(octaves)
                .clamp(-FURTHEST_OCTAVE, FURTHEST_OCTAVE);
            let moved = *octave - old;
            self.scroll(12 * moved);
        }
    }

    fn turn(&mut self, knob: Knob, detents: i8, session: &mut Session, now: Time) {
        self.keep_held_notes();
        match self.held {
            Some(Button::Lfo) => return self.turn_with_lfo(knob, detents, session),
            Some(_) => return,
            None => {}
        }
        let number = match knob {
            Knob::Select => return self.turn_select(detents, session),
            Knob::Presets => {
                if self.held_notes().next().is_some() {
                    self.is_magnified = false;
                    self.value_page = self.value_page.moved(detents);
                } else if self.screen == Screen::Steps {
                    self.turn_page(detents, session);
                } else if self.screen == Screen::Chop {
                    self.change_break(detents, session, now);
                } else if self.screen == Screen::Track {
                    self.choose_hit(|present| with_type(present, detents), session, now);
                }
                return;
            }
            Knob::Algorithm => return self.turn_algorithm(detents, session, now),
            Knob::One => 0,
            Knob::Two => 1,
            Knob::Three => 2,
            Knob::Four => 3,
        };
        match self.screen {
            Screen::Overview => match self.armed {
                Some(track) => self.turn_macro(track, number, detents, session, now),
                None => change_strip(number, MixerRow::Level, detents, session),
            },
            Screen::Mixer => change_strip(number, self.mixer_row, detents, session),
            Screen::Steps | Screen::Note => self.change_notes(number, detents, session),
            Screen::Chop => self.turn_chop(number, detents, session, now),
            Screen::Track | Screen::Sound => self.turn_sound(number.into(), detents, session),
            Screen::Modulator => self.turn_field(number.into(), detents, session),
            Screen::Connections if number == 0 => self.turn_connection(detents, session),
            Screen::Inserts | Screen::Insert | Screen::Sends => {
                self.turn_effect(number, detents, session);
            }
            Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Engines
            | Screen::Modulators
            | Screen::Connections
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion => {}
            Screen::Settings => self.turn_setting(number, detents, session),
            Screen::Recording => {
                let result = session.turn_recording(number, detents);
                self.note(result);
            }
        }
    }

    /// Does what a knob from 0 to 3 does on the page of the settings.
    fn turn_setting(&mut self, knob: u8, detents: i8, session: &mut Session) {
        let result = match knob {
            0 => session.turn_tempo(detents),
            1 => session.turn_key(detents),
            2 => session.turn_mode(detents),
            _ => session.turn_seed(detents),
        };
        self.note(result);
    }

    fn turn_algorithm(&mut self, detents: i8, session: &mut Session, now: Time) {
        if self.shows_melody() {
            return self.scroll(detents);
        }
        match self.screen {
            Screen::Engines => self.engine = moved(self.engine, detents, ENGINES.into()),
            Screen::Modulators | Screen::Modulator => self.turn_modulator_kind(detents, session),
            Screen::Inserts | Screen::Insert => self.change_effect(detents, session),
            Screen::Track if Session::kind(self.track) == TrackKind::Synthesizer => {
                self.engine = ENGINE_IN_USE;
                self.show(Screen::Engines, session);
            }
            Screen::Track | Screen::Sound => {
                self.choose_hit(|present| with_engine(present, detents), session, now);
            }
            Screen::Overview
            | Screen::Mixer
            | Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Steps
            | Screen::Note
            | Screen::Chop
            | Screen::Connections
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => {}
        }
    }

    /// Lets the release of a held note no longer count as a tap, which could remove or
    /// split the note.
    fn keep_held_notes(&mut self) {
        for hold in self.holds.iter_mut().flatten() {
            if let Action::Note(note) = &mut hold.action {
                note.is_changed = true;
            }
        }
    }

    /// Makes every change of a note that waits for a later event, so that the song stays as
    /// it is from now on.
    fn finish_notes(&mut self, session: &mut Session) {
        self.finish_tap(session);
        self.let_go_of_notes(session);
    }

    /// Ends the hold of every note, whose key then only sounds until it goes up.
    ///
    /// An editor that opens or selects another row no longer shows the held notes, so a turn
    /// must not change them.
    fn let_go_of_notes(&mut self, session: &mut Session) {
        let mut result = Ok(());
        for hold in self.holds.iter().flatten() {
            if let Action::Note(note) = hold.action
                && note.is_changed
            {
                let is_held = |place| self.is_held(place);
                result = result.and(notes::remove_covered(session, note.place, is_held));
            }
        }
        for hold in self.holds.iter_mut().flatten() {
            if let Action::Note(note) = hold.action {
                hold.action = Action::Sound(note.place.clip.track());
            }
        }
        self.note(result);
    }

    /// Ends the notes of the keys that are down if these keys now play another track than
    /// `before`, or play in place of launching clips, or no longer do.
    fn end_sounds_of_others(&mut self, before: Option<TrackIndex>, session: &mut Session) {
        if self.played_track() == before {
            return;
        }
        self.let_go_of_notes(session);
        for (key, hold) in Key::all().zip(self.holds.iter_mut()) {
            if let Some(hold) = hold
                && let Action::Sound(track) = hold.action
            {
                session.end(track, key);
                hold.action = Action::Nothing;
            }
        }
    }

    /// Returns whether the key of a note is down.
    fn is_held(&self, place: NotePlace) -> bool {
        let mut holds = self.holds.iter().flatten();
        holds.any(|hold| matches!(hold.action, Action::Note(note) if note.place == place))
    }

    fn turn_select(&mut self, detents: i8, session: &mut Session) {
        match (self.screen, Session::kind(self.track)) {
            (Screen::Overview, _) => {
                let track = moved(self.track.number(), detents, TRACKS);
                self.track = TrackIndex::new(track).unwrap_or(self.track);
            }
            (Screen::Mixer, _) => {
                let row = moved(self.mixer_row as u8, detents, MixerRow::ALL.len());
                let row = MixerRow::ALL.get(usize::from(row));
                self.mixer_row = row.copied().unwrap_or_default();
            }
            (Screen::Steps, TrackKind::Synthesizer) => self.turn_step(detents, session),
            (Screen::Steps, kind @ (TrackKind::Drums | TrackKind::Sampler)) => {
                if self.held_notes().next().is_some() {
                    self.stretch_held_notes(detents.into(), session);
                } else {
                    let sound = moved(self.sound(), detents, kind.sounds().into());
                    self.select_sound(sound);
                }
            }
            (Screen::Projects, _) => {
                if let Some(projects) = &mut self.projects {
                    projects.selected = projects.selected.moved(detents);
                }
            }
            (Screen::SaveQuestion | Screen::ProjectActions, _) => {
                if let Some(projects) = &mut self.projects {
                    projects.is_right = detents > 0;
                }
            }
            (Screen::Chop, _) => {
                self.edge = if detents < 0 { Edge::Start } else { Edge::End };
                self.show_edge(session);
            }
            (Screen::Modulators, _) => self.turn_modulator(detents),
            (Screen::Connections, _) => self.turn_connection_row(detents, session),
            (Screen::Track, TrackKind::Synthesizer) => {
                self.select_sound(moved(self.sound(), detents, CARDS.into()));
            }
            (Screen::Track, TrackKind::Drums) => {
                self.end_replay(session);
                self.select_sound(moved(self.sound(), detents, HITS.into()));
            }
            (Screen::Inserts, _) => self.select_slot(detents),
            (Screen::Insert, _) => self.turn_effect_type(detents, session),
            (Screen::Track, TrackKind::Sampler)
            | (
                Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree
                | Screen::Note
                | Screen::Sound
                | Screen::Modulator
                | Screen::Engines
                | Screen::Sends
                | Screen::DeleteQuestion
                | Screen::Settings
                | Screen::Recording,
                _,
            ) => {}
        }
    }

    /// Returns the step that a turn selects in a melody. While notes are held, it lies in the
    /// clip, and after the start of each of them or on it.
    fn step_after(&self, detents: i8, session: &Session) -> ClipStep {
        let step = notes::step(moved(self.step.number(), detents, CLIP_STEPS));
        let earliest = self.held_notes().map(|note| note.step).max();
        let steps = session.clip(self.clip()).settings().steps().number();
        let last = notes::step(steps - 1).max(self.step);
        earliest.map_or(step, |earliest| step.min(last).max(earliest))
    }

    /// Moves the selected step of a melody, and the ends of the held notes with it.
    fn turn_step(&mut self, detents: i8, session: &mut Session) {
        self.finish_tap(session);
        let step = self.step_after(detents, session);
        if step == self.step {
            return;
        }
        let difference = i16::from(step.number()) - i16::from(self.step.number());
        self.step = step;
        self.page = step.number() / PAGE_STEPS;
        self.stretch_held_notes(difference, session);
        self.show_selected_notes(session);
    }

    /// Shows another page of a step editor. The selected step of a melody keeps its place in
    /// the page.
    fn turn_page(&mut self, detents: i8, session: &mut Session) {
        let page = moved(self.page, detents, PAGES.into());
        if self.shows_melody() {
            let pages = page.cast_signed() - self.page.cast_signed();
            self.turn_step(pages * PAGE_STEPS.cast_signed(), session);
        } else {
            self.page = page;
        }
    }

    /// Lets each held note last for more steps, or for fewer if `steps` is negative.
    fn stretch_held_notes(&mut self, steps: i16, session: &mut Session) {
        let mut result = Ok(());
        for place in self.held_notes() {
            let is_next = |other: &NotePlace| {
                (other.clip, other.number) == (place.clip, place.number) && other.step > place.step
            };
            let next = self.held_notes().filter(is_next).map(|note| note.step);
            result = result.and(notes::stretch(session, place, steps, next.min()));
        }
        self.note(result);
    }

    /// Changes a value of each held note, or of the one whose pages show.
    fn change_notes(&mut self, knob: u8, detents: i8, session: &mut Session) {
        const CONDITION: u8 = 2;
        let page = self.value_page;
        self.is_magnified |= page == ValuePage::Rhythm && knob != CONDITION;
        let mut result = Ok(());
        for place in self.opened_note().into_iter().chain(self.held_notes()) {
            if let Some(note) = notes::get(session, place) {
                let kind = Session::kind(place.clip.track());
                let note = notes::turned(note, (kind, page), knob, detents);
                result = result.and(notes::put(session, place.clip, note));
            }
        }
        self.note(result);
        if self.shows_melody() && self.held_notes().next().is_some() {
            self.show_selected_notes(session);
        }
    }

    /// Launches a clip, or ends the one that plays. A second press takes this back while
    /// it still waits. The key of the clip that plays also takes back the launch of another
    /// one. That of an empty clip that neither plays nor waits only selects it with its track.
    fn launch(&mut self, clip: ClipId, session: &mut Session) -> Action {
        self.remember(clip);
        let track = clip.track();
        let start = Launch::Start(clip.clip());
        let before = session.waiting_launch(track);
        let is_playing = session.position(clip).is_some();
        if !session.has_notes(clip) && !is_playing && before != start {
            self.track = track;
            return Action::Clip(clip, Undo::Nothing);
        }
        if !session.is_running() {
            let chosen = session.chosen(track);
            let_wait(session, track, start);
            self.start_song(session);
            return Action::Clip(clip, Undo::Stop(before, chosen));
        }
        let next = match before {
            Launch::Stop | Launch::Start(_) if is_playing => Launch::Keep,
            _ if before == start => Launch::Keep,
            _ if is_playing => Launch::Stop,
            _ => start,
        };
        let_wait(session, track, next);
        Action::Clip(clip, Undo::Replace(next, before))
    }

    /// Launches the clips of a scene that hold notes. The other tracks play on.
    fn launch_scene(&mut self, scene: SceneIndex, session: &mut Session) {
        for clip in clips_of_scene(scene) {
            if session.has_notes(clip) {
                self.remember(clip);
                session.command(Command::Launch(clip.track(), Launch::Start(clip.clip())));
            }
        }
    }

    fn press_performance_key(&mut self, number: u8, session: &mut Session) -> Action {
        let Ok(scene) = SceneIndex::new(number) else {
            session.command(Command::PressFill);
            return Action::Fill;
        };
        self.launch_scene(scene, session);
        if !session.is_running() {
            self.start_song(session);
        }
        Action::Nothing
    }

    /// Starts playback with the clips that played last, or with the first scene. In a
    /// step editor, its clip plays too.
    ///
    /// The first scene does not choose the clip of a waiting take, because the user has not
    /// chosen the scene.
    fn start(&mut self, session: &mut Session) {
        let last = self.clip_for_take(session);
        if matches!(self.screen, Screen::Steps | Screen::Note) {
            let clip = self.clip();
            session.command(Command::Launch(clip.track(), Launch::Start(clip.clip())));
        } else if TrackIndex::all().all(|track| session.chosen(track).is_none())
            && let Ok(scene) = SceneIndex::new(0)
        {
            self.launch_scene(scene, session);
        }
        if let Some(clip) = last {
            self.remember(clip);
            let_wait(session, clip.track(), Launch::Start(clip.clip()));
        }
        self.start_song(session);
    }

    /// Starts playback, with a clip for a waiting take.
    fn start_song(&self, session: &mut Session) {
        if let Some(clip) = self.clip_for_take(session) {
            let_wait(session, clip.track(), Launch::Start(clip.clip()));
        }
        session.command(Command::Start);
    }

    /// Returns the last clip of the track of a waiting take if the track would play none.
    fn clip_for_take(&self, session: &Session) -> Option<ClipId> {
        let RecordStatus::Waiting(track) = session.recording() else {
            return None;
        };
        let is_free = session.chosen(track).is_none();
        is_free.then(|| ClipId::new(track, self.clip_of(track)))
    }

    /// Plays a track with a key, and selects the hit or the chop of the key there.
    fn press_instrument_key(
        &mut self,
        track: TrackIndex,
        key: Key,
        session: &mut Session,
    ) -> Action {
        let kind = Session::kind(track);
        let number = match (kind, key.place()) {
            (TrackKind::Synthesizer, _) => self.number_of(track, key),
            (TrackKind::Drums | TrackKind::Sampler, Place::White(sound))
                if sound < kind.sounds() =>
            {
                self.select_sound_of(track, sound);
                NoteNumber::new(sound).ok()
            }
            (TrackKind::Drums | TrackKind::Sampler, _) => None,
        };
        let Some(number) = number else {
            return Action::Nothing;
        };
        session.play(track, key, number);
        Action::Sound(track)
    }

    /// Plays a chop and shows it in the editor.
    fn press_chop_key(&mut self, key: Key, session: &mut Session) -> Action {
        self.end_replay(session);
        let before = self.sound();
        let action = self.press_instrument_key(self.track, key, session);
        if self.sound() != before {
            self.open_chop(session);
        }
        action
    }

    /// Returns the number of the sound whose key went down last on this screen and is
    /// still down.
    fn held_sound(&self) -> Option<u8> {
        let held = Key::all().filter_map(|key| {
            let hold = self.hold(key).filter(|hold| hold.screen == self.screen)?;
            match (hold.action, key.place()) {
                (Action::Sound(_), Place::White(number)) => Some((hold.order, number)),
                _ => None,
            }
        });
        held.max().map(|(_, number)| number)
    }

    /// Returns the chop in the editor.
    fn shown_chop(&self, session: &Session) -> Option<Chop> {
        let is_open = self.screen == Screen::Chop;
        session.chops().get(self.sound()).filter(|_| is_open)
    }

    /// Returns the number of samples in a recording.
    fn samples(session: &Session, recording: u8) -> u32 {
        let recording = session.breaks().get(usize::from(recording));
        recording.map_or(0, Recording::samples)
    }

    fn open_chop(&mut self, session: &mut Session) {
        if self.screen != Screen::Chop {
            self.show(Screen::Chop, session);
        }
        self.look_at_chop(session);
    }

    /// Turns the view of the editor of a chop to the start of the selected one.
    fn look_at_chop(&mut self, session: &Session) {
        self.waves.close_view();
        self.edge = Edge::Start;
        if let Some(chop) = session.chops().get(self.sound()) {
            self.chop_view = View::around(chop, Self::samples(session, chop.recording()));
        }
    }

    fn show_edge(&mut self, session: &Session) {
        if let Some(chop) = self.shown_chop(session) {
            let samples = Self::samples(session, chop.recording());
            self.chop_view = self.chop_view.showing(self.edge.of(chop), samples);
        }
    }

    fn turn_chop(&mut self, knob: u8, detents: i8, session: &mut Session, now: Time) {
        let Some(chop) = self.shown_chop(session) else {
            return;
        };
        let samples = Self::samples(session, chop.recording());
        let edge = self.edge.of(chop);
        match knob {
            2 => self.chop_view = self.chop_view.zoom(detents, edge, samples),
            3 => self.chop_view = self.chop_view.scroll(detents, samples),
            _ => {
                let step = if knob == 1 {
                    chop::Step::Fine
                } else {
                    chop::Step::Coarse
                };
                let sample = self.chop_view.moved(edge, detents, step);
                self.change_chop(
                    chop::with_edge(chop, self.edge, sample, samples),
                    session,
                    now,
                );
                self.show_edge(session);
            }
        }
    }

    /// Takes another recording for the chop in the editor.
    fn change_break(&mut self, detents: i8, session: &mut Session, now: Time) {
        let Some(chop) = self.shown_chop(session) else {
            return;
        };
        let recording = moved(chop.recording(), detents, session.breaks().len());
        let lengths = [chop.recording(), recording].map(|number| Self::samples(session, number));
        let [_, samples] = lengths;
        if recording != chop.recording()
            && let Some(chop) = chop::from_recording(chop, recording, lengths.into())
        {
            self.change_chop(chop, session, now);
            self.chop_view = View::around(chop, samples);
        }
    }

    /// Changes the chop in the editor and lets the user hear it.
    fn change_chop(&mut self, chop: Chop, session: &mut Session, now: Time) {
        if session.chops().get(self.sound()) == Some(chop) {
            return;
        }
        let result = session.set_chop(self.sound(), chop);
        self.note(result);
        if result.is_ok() {
            self.let_hear(session, now);
        }
    }

    /// Gives the selected hit of a drum track the sound that `choose` returns for its type and
    /// its engine. The user hears it, unless the song plays the hit anyway.
    fn choose_hit(
        &mut self,
        choose: impl FnOnce((HitType, HitEngine)) -> Option<u8>,
        session: &mut Session,
        now: Time,
    ) {
        if Session::kind(self.track) != TrackKind::Drums {
            return;
        }
        let hit = self.hit();
        let result = session.choose_sound(self.track, hit, choose);
        self.note(result.map(|_| ()));
        if result == Ok(true) && !session.plays(self.track, hit.number()) {
            self.let_hear(session, now);
        }
    }

    /// Plays the selected sound, at most every 100 ms while a knob turns.
    fn let_hear(&mut self, session: &mut Session, now: Time) {
        match &mut self.replay {
            Some(replay) if now.millis_since(replay.since) < REPLAY_MILLIS => replay.is_due = true,
            _ => self.replay_sound(session, now),
        }
    }

    /// Plays the selected hit or chop from its start.
    fn replay_sound(&mut self, session: &mut Session, now: Time) {
        self.end_replay(session);
        let key = Key::white(self.sound());
        if let (Some(key), Ok(number)) = (key, NoteNumber::new(self.sound())) {
            session.play(self.track, key, number);
            self.replay = Some(Replay {
                key,
                since: now,
                is_due: false,
            });
        }
    }

    fn end_replay(&mut self, session: &mut Session) {
        if let Some(replay) = self.replay.take() {
            session.end(self.track, replay.key);
        }
    }

    /// Enters a note at a step of the selected sound, or takes hold of the one there. A new
    /// note ends a longer one that covers its step.
    fn press_step_key(&mut self, key: Key, number: u8, session: &mut Session) -> Action {
        let step = notes::step(self.page * PAGE_STEPS + number);
        let Some(sound) = NoteNumber::new(self.sound()).ok() else {
            return Action::Nothing;
        };
        self.is_magnified = false;
        let place = self.place(step, sound);
        let origin = if notes::get(session, place).is_some() {
            Origin::Old
        } else {
            let result = notes::cut_in(session, place);
            self.note(result);
            if result.is_err() {
                return Action::Nothing;
            }
            Origin::New
        };
        if !session.is_running() {
            session.play(self.track, key, sound);
        }
        Action::Note(HeldNote {
            place,
            selected: step,
            origin,
            is_changed: false,
        })
    }

    /// Enters a note at the selected step, or takes hold of the one that sounds there.
    fn press_melody_key(&mut self, key: Key, session: &mut Session) -> Action {
        let Some(number) = self.number_of(self.track, key) else {
            return Action::Nothing;
        };
        let here = self.place(self.step, number);
        let is_same = |tapped: &mut TappedNote| {
            tapped.place.number == number && tapped.place.clip == here.clip
        };
        let first_tap = self.tapped.take_if(is_same);
        self.is_magnified = false;
        self.finish_tap(session);
        self.show_note(number.number());
        session.play(self.track, key, number);
        let (step, origin) = if let Some(note) = notes::sounding(session, here) {
            let origin = first_tap.map_or(Origin::Old, |_| Origin::SecondTap);
            (note.step(), origin)
        } else {
            let result = notes::add(session, here);
            self.note(result);
            if result.is_err() {
                return Action::Sound(self.track);
            }
            (here.step, Origin::New)
        };
        Action::Note(HeldNote {
            place: NotePlace { step, ..here },
            selected: here.step,
            origin,
            is_changed: false,
        })
    }

    fn peek_at(&mut self, key: Key, screen: Screen, session: &mut Session, now: Time) {
        self.finish_tap(session);
        let back = self.peek.map_or(self.screen, |peek| peek.back);
        self.peek = Some(Peek {
            key,
            since: now,
            back,
        });
        self.screen = screen;
    }

    fn show(&mut self, screen: Screen, session: &mut Session) {
        self.finish_tap(session);
        self.peek = None;
        self.screen = screen;
    }

    fn open_steps(&mut self, clip: ClipId, session: &mut Session) {
        self.show(Screen::Steps, session);
        self.let_go_of_notes(session);
        self.track = clip.track();
        self.remember(clip);
        self.page = 0;
        self.step = notes::step(0);
        self.value_page = ValuePage::Sound;
        let numbers = session.clip(clip).notes().filter_map(notes::number);
        let highest = numbers.map(NoteNumber::number).max();
        let highest = highest.unwrap_or_else(|| self.lowest_note(self.track) + 12);
        self.top = (highest + 2).clamp(MELODY_ROWS, 127);
    }

    /// Removes the note that still waits for a second tap.
    fn finish_tap(&mut self, session: &mut Session) {
        if let Some(tapped) = self.tapped.take() {
            self.note(notes::remove(session, tapped.place));
            if self.is_every_key_up() {
                session.end_step();
            }
        }
    }

    /// Puts the next recorded note into its clip, and notices notes that found no place.
    fn store_recorded(&mut self, session: &mut Session, now: Time) {
        self.store_next(session);
        let is_hidden =
            self.failure.is_some() || matches!(session.recording(), RecordStatus::CountIn(..));
        if let Some(note) = &mut self.lost_note {
            if is_hidden {
                note.since = None;
            } else if now.millis_since(*note.since.get_or_insert(now)) >= FAILURE_MILLIS {
                self.lost_note = None;
            }
        }
    }

    /// Returns whether a recorded note was ready for its clip.
    fn store_next(&mut self, session: &mut Session) -> bool {
        let stored = session.store_recorded();
        let result = stored.unwrap_or(Ok(()));
        self.note(result);
        let lost = session.lost_notes();
        if lost > self.lost_notes {
            let full = match result {
                Err(HistoryError::Edit(EditError::StepFull)) => "Step",
                Err(HistoryError::Edit(EditError::ClipFull)) => "Clip",
                Err(HistoryError::Edit(EditError::NotePoolFull)) => "Song",
                _ => "Take",
            };
            self.lost_note = Some(LostNote { since: None, full });
        }
        self.lost_notes = lost;
        stored.is_some()
    }

    /// Stops playback and puts every recorded note into its clip, so that the song has all of
    /// them when it is saved.
    fn finish_take(&mut self, session: &mut Session) {
        if session.is_running() {
            session.command(Command::Stop);
        }
        while self.store_next(session) {}
    }

    const fn note(&mut self, result: Result<(), HistoryError>) {
        if let Err(error) = result {
            self.refusal = Some(error);
        }
    }

    fn is_every_key_up(&self) -> bool {
        self.holds.iter().all(Option::is_none)
    }

    /// Ends the last step of the undo if an event begins another one.
    ///
    /// A step lasts while any key is down. With every key up, it lasts while the same
    /// knob turns without a pause.
    fn begin_gesture(&mut self, event: Event, session: &mut Session, now: Time) {
        if !self.is_every_key_up() {
            self.turned = None;
            return;
        }
        let turned = match event {
            Event::Turn(knob, _) => Some((knob, now)),
            Event::Press(_) => None,
            Event::Release(_) => return,
        };
        let goes_on = matches!(
            (self.turned, turned),
            (Some((old, since)), Some((new, _)))
                if old == new && now.millis_since(since) < PAUSE_MILLIS
        );
        self.turned = turned;
        if !goes_on {
            session.end_step();
        }
    }

    /// Takes back the last step of the undo, or does the last one again, and shows what
    /// has changed if it belongs to the present editor.
    fn go_back(&mut self, is_redo: bool, session: &mut Session) {
        self.finish_tap(session);
        self.let_go_of_notes(session);
        let before = *session.effects();
        let changed = session.go_back(is_redo);
        if let Some(Changed::Other(key)) = changed
            && let Some(UndoKey::Modulation(track, part)) = UndoKey::from_number(key)
            && track == self.track
        {
            self.show_changed_modulator(part, session);
        }
        if matches!(self.screen, Screen::Settings | Screen::Recording)
            && self.before_settings == Screen::Chop
            && let Some(Changed::Other(key)) = changed
            && let Some(UndoKey::Chop(number)) = UndoKey::from_number(key)
        {
            self.select_sound(number);
            self.look_at_chop(session);
        }
        match (changed, self.screen) {
            (Some(Changed::Clip(clip)), Screen::Steps | Screen::Note) if clip != self.clip() => {
                self.open_steps(clip, session);
            }
            (Some(Changed::Other(key)), Screen::Chop) => {
                if let Some(UndoKey::Chop(number)) = UndoKey::from_number(key) {
                    self.select_sound(number);
                    self.open_chop(session);
                }
            }
            (Some(Changed::Other(key)), Screen::Track | Screen::Sound) => {
                if let Some(UndoKey::Sound(track, number)) = UndoKey::from_number(key)
                    && track == self.track
                {
                    self.show_value(number, session);
                }
                if let Some(UndoKey::Hit(track, hit, _)) = UndoKey::from_number(key)
                    && track == self.track
                {
                    match session.restored_value() {
                        Some(number) if !number.is_multiple_of(HIT_NUMBERS) => {
                            self.show_value(number, session);
                        }
                        _ => self.select_sound(hit.number()),
                    }
                }
            }
            (
                _,
                Screen::Overview
                | Screen::Mixer
                | Screen::Effects
                | Screen::FirstFree
                | Screen::SecondFree
                | Screen::ThirdFree
                | Screen::Track
                | Screen::Steps
                | Screen::Note
                | Screen::Chop
                | Screen::Sound
                | Screen::Engines
                | Screen::Modulators
                | Screen::Modulator
                | Screen::Connections
                | Screen::Inserts
                | Screen::Insert
                | Screen::Sends
                | Screen::Projects
                | Screen::ProjectActions
                | Screen::DeleteQuestion
                | Screen::SaveQuestion
                | Screen::Settings
                | Screen::Recording,
            ) => {}
        }
        self.show_changed_effects(&before, session);
        self.leave_what_is_gone(session);
        self.look_at_project(session);
    }

    /// Leaves the pages of a note or of an effect that an undo has taken away.
    fn leave_what_is_gone(&mut self, session: &mut Session) {
        let note = self.opened_note();
        if note.is_some_and(|place| notes::get(session, place).is_none()) {
            self.show(Screen::Steps, session);
        } else if self.screen == Screen::Insert && self.effect(session).kind().is_none() {
            self.show(Screen::Inserts, session);
        }
    }

    /// Shows a value of the sound of the present track.
    fn show_value(&mut self, number: u8, session: &Session) {
        let (sound, on_page) = match Session::kind(self.track) {
            TrackKind::Sampler => {
                let ChopValue { chop, setting } = ChopValue::from_number(number);
                (Some(chop), setting)
            }
            TrackKind::Drums if number != KIT_PITCH => HitIndex::of_value(number)
                .map_or((None, number), |(hit, of_hit)| (Some(hit.number()), of_hit)),
            TrackKind::Drums | TrackKind::Synthesizer => (None, number),
        };
        if let Some(sound) = sound {
            self.select_sound(sound);
        }
        let knobs = self.sound_knobs(session);
        if self.screen != Screen::Sound || knobs.is_some_and(|knobs| knobs.contains(&Some(number)))
        {
            return;
        }
        if let Some(page) = self.page_of(on_page, session) {
            self.show_page(page);
        }
    }

    fn remember(&mut self, clip: ClipId) {
        if let Some(entry) = self.clips.get_mut(usize::from(clip.track().number())) {
            *entry = clip.clip();
        }
    }

    fn clip_of(&self, track: TrackIndex) -> ClipIndex {
        let clip = self.clips.get(usize::from(track.number()));
        *clip.unwrap_or(&self.clips[0])
    }

    fn select_sound(&mut self, sound: u8) {
        self.select_sound_of(self.track, sound);
    }

    fn select_sound_of(&mut self, track: TrackIndex, sound: u8) {
        if let Some(entry) = self.sounds.get_mut(usize::from(track.number())) {
            *entry = sound;
        }
    }

    const fn place(&self, step: ClipStep, number: NoteNumber) -> NotePlace {
        let clip = ClipId::new(self.track, self.clips[self.track.number() as usize]);
        NotePlace { clip, step, number }
    }

    /// Returns the number of the note that a key plays on a synthesizer.
    fn number_of(&self, track: TrackIndex, key: Key) -> Option<NoteNumber> {
        NoteNumber::new(self.lowest_note(track) + key.number()).ok()
    }

    fn octave(&self, track: TrackIndex) -> i8 {
        let octave = self.octaves.get(usize::from(track.number()));
        octave.copied().unwrap_or_default()
    }

    fn lowest_note(&self, track: TrackIndex) -> u8 {
        Key::FIRST_NOTE.saturating_add_signed(12 * self.octave(track))
    }

    fn hold(&self, key: Key) -> Option<&Hold> {
        self.holds.get(usize::from(key.number()))?.as_ref()
    }

    /// Returns the holds that began on the present screen.
    fn present_holds(&self) -> impl Iterator<Item = &Hold> {
        let holds = self.holds.iter().flatten();
        holds.filter(|hold| hold.screen == self.screen)
    }

    fn shows_melody(&self) -> bool {
        self.screen == Screen::Steps && Session::kind(self.track) == TrackKind::Synthesizer
    }

    fn scroll(&mut self, rows: i8) {
        let top = self.top.saturating_add_signed(rows);
        self.top = top.clamp(MELODY_ROWS - 1, 127);
    }

    /// Scrolls no further than it must to show a note.
    fn show_note(&mut self, number: u8) {
        let lowest_top = number;
        let highest_top = number + MELODY_ROWS - 1;
        self.top = self
            .top
            .clamp(lowest_top, highest_top)
            .clamp(MELODY_ROWS - 1, 127);
    }

    /// Scrolls to the notes on the selected step, if none of them is in view.
    fn show_selected_notes(&mut self, session: &Session) {
        let rows = self.top + 1 - MELODY_ROWS..=self.top;
        let notes = session.clip(self.clip()).notes();
        let mut numbers = notes
            .filter(|note| notes::covers(*note, self.step))
            .filter_map(notes::number)
            .map(NoteNumber::number);
        if let Some(first) = numbers.next()
            && !rows.contains(&first)
            && !numbers.any(|number| rows.contains(&number))
        {
            self.show_note(first);
        }
    }
}

/// Returns a number moved by `detents` within `0..count`.
pub(crate) fn moved(number: u8, detents: i8, count: usize) -> u8 {
    let last = u8::try_from(count.saturating_sub(1)).unwrap_or(u8::MAX);
    number.saturating_add_signed(detents).min(last)
}

fn clip_of_key(number: u8) -> Option<ClipId> {
    let clips = u8::try_from(CLIPS).ok()?;
    let track = TrackIndex::new(number / clips).ok()?;
    Some(ClipId::new(track, ClipIndex::new(number % clips).ok()?))
}

fn clips_of_scene(scene: SceneIndex) -> impl Iterator<Item = ClipId> {
    let clip = ClipIndex::new(scene.number()).ok();
    TrackIndex::all().filter_map(move |track| Some(ClipId::new(track, clip?)))
}

/// Stops playback. A take of the song then waits for the next start, as it did before this one.
fn stop_and_keep_take(session: &mut Session) {
    let take = match session.recording() {
        RecordStatus::Off => None,
        RecordStatus::Waiting(track)
        | RecordStatus::CountIn(track, _)
        | RecordStatus::Recording(track) => Some(track),
    };
    session.command(Command::Stop);
    if let Some(track) = take {
        session.command(Command::Record(track));
    }
}

/// Lets a launch wait on a track in place of any other one.
fn let_wait(session: &mut Session, track: TrackIndex, launch: Launch) {
    session.command(match launch {
        Launch::Keep => Command::CancelLaunch(track),
        Launch::Stop | Launch::Start(_) => Command::Launch(track, launch),
    });
}

/// Returns whether the flash of what waits on a track is on. It is twice as fast as the
/// beat, and starts with the launch.
pub(crate) fn is_wait_on(track: TrackStatus, now: Time) -> bool {
    const HALF_BEAT: u32 = PULSES_PER_QUARTER as u32 / 2;
    track.pulses_until_launch().map_or_else(
        || now.is_blink_on(),
        |pulses| {
            let passed = (HALF_BEAT - pulses % HALF_BEAT) % HALF_BEAT;
            passed < HALF_BEAT / 2
        },
    )
}

/// Returns the light of the key of a clip: dark for an empty one, on for one with notes,
/// and flashing for one that plays, waits, or is about to end.
fn is_clip_lit(clip: ClipId, session: &Session, status: &Status, now: Time) -> bool {
    let track = status.track(clip.track());
    let position = track
        .position()
        .filter(|_| track.clip() == Some(clip.clip()));
    match (track.waiting(), position) {
        (Launch::Start(waiting), _) if waiting == clip.clip() => is_wait_on(track, now),
        (Launch::Stop, Some(_)) => is_wait_on(track, now),
        (_, Some(position)) => session.is_beat_on(clip, position),
        (_, None) => session.has_notes(clip),
    }
}

fn is_scene_lit(number: u8, session: &Session, status: &Status, now: Time) -> bool {
    let Ok(scene) = SceneIndex::new(number) else {
        return false;
    };
    let clips = || clips_of_scene(scene).filter(|clip| session.has_notes(*clip));
    let waits = |clip: &ClipId| {
        let launch = status.track(clip.track()).waiting();
        launch == Launch::Start(clip.clip())
    };
    if let Some(clip) = clips().find(waits) {
        return is_wait_on(status.track(clip.track()), now);
    }
    clips().next().is_some()
        && clips().all(|clip| {
            let track = status.track(clip.track());
            track.position().is_some() && track.clip() == Some(clip.clip())
        })
}

fn press_mixer_key(number: u8, session: &mut Session) -> Action {
    let Ok(track) = TrackIndex::new(number / 4) else {
        return Action::Nothing;
    };
    let send = match number % 4 {
        0 => {
            session.change_strip(track, |strip| strip.is_muted = !strip.is_muted);
            return Action::Nothing;
        }
        1 => {
            session.change_strip(track, |strip| strip.is_solo = !strip.is_solo);
            return Action::Nothing;
        }
        2 => Send::Delay,
        _ => Send::Reverb,
    };
    set_throw(session, track, send, true);
    Action::Throw(track, send)
}

fn change_strip(number: u8, row: MixerRow, detents: i8, session: &mut Session) {
    if let Ok(track) = TrackIndex::new(number) {
        session.change_strip(track, |strip| strip.change(row, 4 * i16::from(detents)));
    }
}

fn set_throw(session: &mut Session, track: TrackIndex, send: Send, is_on: bool) {
    session.change_strip(track, |strip| strip.throws[send as usize] = is_on);
}
