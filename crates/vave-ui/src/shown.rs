use vave_engine::SHOWN_PARAMETERS;
use vave_mod::SLOTS;
use vave_seq::{ClipId, ClipIndex, Launch, TRACKS, TrackIndex, TrackStatus};

use crate::{
    Interface, Screen, Session, Time, TrackKind,
    breakwater::{self, Breakwater},
    canvas::{Canvas, ROWS, WIDTH},
    draw::{self, MARKS, MovingMark, MovingPoint},
    interface::{Sign, is_wait_on},
    notes::PAGE_STEPS,
    session::NO_SOUND,
    spectrum::{Bars, PLOT},
};

const STRIPS: usize = WIDTH / ROWS;
/// The strips with the picture of an equalizer.
const PLOT_STRIPS: Strips = Strips::of_rows(PLOT.y, PLOT.y + PLOT.height);

/// A set of the 30 strips of the display, one bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Strips(u32);

impl Strips {
    pub(crate) const NONE: Self = Self(0);
    pub(crate) const ALL: Self = Self((1 << STRIPS) - 1);

    /// Returns the strips that hold a row from `first` up to `end`.
    pub(crate) const fn of_rows(first: i16, end: i16) -> Self {
        Self(Self::above(end + Canvas::HEIGHT - 1).0 & !Self::above(first).0)
    }

    /// Returns the strips that lie above a row as a whole.
    const fn above(row: i16) -> Self {
        let rows = if row < 0 {
            0
        } else {
            row.cast_unsigned() as usize
        };
        if rows / ROWS < STRIPS {
            Self((1 << (rows / ROWS)) - 1)
        } else {
            Self::ALL
        }
    }

    pub(crate) const fn only(strip: usize) -> Self {
        Self(1 << strip)
    }

    pub(crate) const fn add(&mut self, others: Self) {
        self.0 |= others.0;
    }

    pub(crate) const fn remove(&mut self, strip: usize) {
        self.0 &= !(1 << strip);
    }

    pub(crate) const fn remove_all(&mut self, others: Self) {
        self.0 &= !others.0;
    }

    pub(crate) const fn keep(&mut self, others: Self) {
        self.0 &= others.0;
    }

    pub(crate) const fn contains(self, strip: usize) -> bool {
        self.0 >> strip & 1 == 1
    }

    /// Returns the first strip from `first` on.
    pub(crate) const fn next(self, first: usize) -> Option<usize> {
        let rest = (self.0 as u64 >> first) << first;
        if rest == 0 {
            None
        } else {
            Some(rest.trailing_zeros() as usize)
        }
    }
}

/// What the clips of a track on the overview show apart from their notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ShownTrack {
    /// The clip that plays, and how much of the line around it is drawn.
    playing: Option<(ClipIndex, i16)>,
    /// The clip that waits for its launch or its end, and whether its flash is on.
    waiting: Option<(ClipIndex, bool)>,
}

/// The parts of a screen that move while nobody touches a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moving {
    Nothing,
    Tracks([ShownTrack; TRACKS]),
    /// The rows that each meter of the mixer lights.
    Meters([i16; TRACKS]),
    /// What plays in the clip of a step editor.
    Played {
        step: Option<u8>,
        /// The pass, on which the look of the played notes depends.
        pass: Option<u8>,
        /// The page in view.
        page: u8,
        /// Whether the passes of a held note show, and with them the one that plays.
        shows_pass: bool,
    },
    /// The pass that plays, if the passes of a note show on its page.
    Pass(Option<u8>),
    /// The points on the curves of the modulators.
    Modulators([Option<MovingPoint>; SLOTS]),
    /// The values from which the pictures of a sound or an effect are drawn.
    Values([i16; SHOWN_PARAMETERS]),
}

/// A screen, with the clip and the page that a step editor shows, or the page of a sound or a
/// note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct View {
    screen: Screen,
    track: Option<TrackIndex>,
    page: Option<(ClipIndex, u8)>,
}

/// Stands for everything that the display shows.
///
/// Two equal values mean that the display stays the same. Two different ones tell which
/// strips can differ, so that a [`Picture`](crate::Picture) looks only at these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The numbers of changes of the interface, and of the song and the mixer.
    changes: [u32; 2],
    view: Option<View>,
    moving: Moving,
    /// The marks that show where modulators have moved the values.
    marks: [Option<MovingMark>; MARKS],
    /// The number of the last change of the spectrum and its bars, if the screen shows one.
    spectrum: Option<(u32, Bars)>,
    /// The number of moves of the water on this screen.
    water: u32,
    /// The number of changes of only the macros on the overview.
    macros: u32,
    /// The number of turns that changed only the values of an equalizer on its page.
    equalizer: u32,
    /// What shows over the screen for a short time.
    sign: Option<Sign>,
}

impl Shown {
    /// Stands for a content that does not come from an [`Interface`]. Each content has
    /// another number.
    #[must_use]
    pub const fn other(number: u32) -> Self {
        Self {
            changes: [number, u32::MAX],
            view: None,
            moving: Moving::Nothing,
            marks: [None; MARKS],
            spectrum: None,
            water: 0,
            macros: 0,
            equalizer: 0,
            sign: None,
        }
    }

    pub(crate) fn new(
        interface: &Interface,
        session: &Session,
        now: Time,
        changes: [u32; 2],
    ) -> Self {
        let moving = match interface.screen() {
            Screen::Modulators | Screen::Modulator => {
                Moving::Modulators(draw::moving_points(interface, session))
            }
            _ if interface.is_assigning() => {
                Moving::Modulators(draw::moving_points(interface, session))
            }
            Screen::Overview => {
                let status = session.status(NO_SOUND);
                Moving::Tracks(each_track(|track| shown_track(status.track(track), now)))
            }
            Screen::Mixer => Moving::Meters(each_track(|track| draw::lit_rows(session, track))),
            Screen::Insert | Screen::Sound | Screen::Inserts => {
                Moving::Values(session.live.key(interface.track()))
            }
            Screen::Track if Session::kind(interface.track()) == TrackKind::Synthesizer => {
                Moving::Values(session.live.key(interface.track()))
            }
            Screen::Steps => {
                let clip = interface.clip();
                Moving::Played {
                    step: draw::played_step(session, clip),
                    pass: session.pass(clip),
                    page: interface.page(),
                    shows_pass: interface.shows_passes(),
                }
            }
            Screen::Note => Moving::Pass(interface.shown_pass(session)),
            Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Track
            | Screen::Chop
            | Screen::Engines
            | Screen::Connections
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => Moving::Nothing,
        };
        let (screen, sign) = (interface.screen(), interface.sign(session));
        let view = View {
            screen,
            track: matches!(
                screen,
                Screen::Steps
                    | Screen::Sound
                    | Screen::Track
                    | Screen::Note
                    | Screen::Chop
                    | Screen::Engines
                    | Screen::Modulators
                    | Screen::Modulator
                    | Screen::Connections
                    | Screen::Inserts
                    | Screen::Insert
            )
            .then(|| interface.track()),
            page: page_of(interface, session).map(|page| (interface.clip().clip(), page)),
        };
        Self {
            changes,
            view: Some(view),
            moving,
            marks: draw::moving_marks(interface, session),
            spectrum: (session.spectrum.tapped().is_some() && sign.is_none())
                .then(|| session.spectrum.change()),
            water: interface.shown_breakwater().map_or(0, Breakwater::moves),
            macros: interface.macro_draws(),
            equalizer: interface.equalizer_changes()[0],
            sign,
        }
    }

    /// Returns whether nearly everything looks different from `old`, because another
    /// screen opened.
    pub(crate) fn is_other_view(&self, old: &Self) -> bool {
        self.view != old.view
    }

    /// Returns whether the curves of both pictures are the same. A point that moves on one
    /// changes no curve.
    #[inline(never)]
    pub(crate) fn has_same_curves(&self, old: &Self) -> bool {
        let moving = match (self.moving, old.moving) {
            (Moving::Modulators(new), Moving::Modulators(old)) => {
                let mut points = new.into_iter().zip(old);
                points.all(|(new, old)| MovingPoint::has_same_curve(new, old))
            }
            (new, old) => new == old,
        };
        moving
            && (self.changes, self.view, self.water, self.sign)
                == (old.changes, old.view, old.water, old.sign)
            && (self.macros, self.equalizer) == (old.macros, old.equalizer)
    }

    /// Returns the strips in which decoration has moved since `old`.
    pub(crate) fn decoration_since(&self, old: &Self) -> Strips {
        if self.water == old.water {
            Strips::NONE
        } else {
            Strips::of_rows(breakwater::TOP, 240)
        }
    }

    pub(crate) const fn has_spectrum(&self) -> bool {
        self.spectrum.is_some()
    }

    /// Returns the bars in whose strips only the picture of an equalizer can look different from
    /// `old`, because the spectrum behind it has moved.
    pub(crate) fn spectrum_since(&self, old: &Self) -> Bars {
        let Some((new, changed)) = self.spectrum else {
            return Bars::NONE;
        };
        match old.spectrum.map(|(old, _)| new.wrapping_sub(old)) {
            Some(0) => Bars::NONE,
            Some(1) => changed,
            _ => Bars::ALL,
        }
    }

    /// Returns the strips that can look different from those of `old`, apart from
    /// decoration that moves by itself.
    pub(crate) fn changed_since(&self, old: &Self) -> Strips {
        if self.changes != old.changes || self.is_other_view(old) {
            return Strips::ALL;
        }
        let mut strips = Strips::default();
        if self.macros != old.macros {
            strips.add(Strips::of_rows(breakwater::TOP, 240));
        }
        if self.equalizer != old.equalizer {
            let (first, end) = draw::VALUE_ROWS;
            strips.add(PLOT_STRIPS);
            strips.add(Strips::of_rows(first, end));
        }
        if self.sign != old.sign {
            let (first, end) = draw::sign_rows();
            strips.add(Strips::of_rows(first, end));
        }
        for (new, old) in self.marks.into_iter().zip(old.marks) {
            if new != old {
                for mark in [new, old].into_iter().flatten() {
                    let (first, end) = mark.rows();
                    strips.add(Strips::of_rows(first, end));
                }
            }
        }
        if self.moving == old.moving {
            return strips;
        }
        match (self.moving, old.moving) {
            (Moving::Tracks(new), Moving::Tracks(old)) => {
                for ((track, new), old) in TrackIndex::all().zip(new).zip(old) {
                    strips.add(changed_track(track, new, old));
                }
            }
            (Moving::Meters(new), Moving::Meters(old)) => {
                for (new, old) in new.into_iter().zip(old).filter(|(new, old)| new != old) {
                    let (first, end) = draw::meter_rows(new.min(old), new.max(old));
                    strips.add(Strips::of_rows(first, end));
                }
            }
            (Moving::Pass(_), Moving::Pass(_)) => {
                let (first, end) = draw::pass_line_rows();
                strips.add(Strips::of_rows(first, end));
            }
            (
                Moving::Played {
                    step: new,
                    pass,
                    page,
                    shows_pass,
                },
                Moving::Played {
                    step: old,
                    pass: old_pass,
                    shows_pass: showed_pass,
                    ..
                },
            ) => {
                let is_in_view = |step: u8| step / PAGE_STEPS == page;
                let is_other_pass = (shows_pass || showed_pass) && pass != old_pass;
                if is_other_pass || [new, old].into_iter().flatten().any(is_in_view) {
                    return Strips::ALL;
                }
                strips.add(Strips::of_rows(0, draw::PAGES_END));
            }
            (Moving::Modulators(new), Moving::Modulators(old)) => {
                for (new, old) in new.into_iter().zip(old).filter(|(new, old)| new != old) {
                    if !MovingPoint::has_same_curve(new, old) {
                        return Strips::ALL;
                    }
                    for point in [new, old].into_iter().flatten() {
                        let (first, end) = point.rows();
                        strips.add(Strips::of_rows(first, end));
                    }
                }
            }
            (Moving::Values(_), Moving::Values(_)) => {
                let has_cards = self.view.is_some_and(|view| view.screen == Screen::Track);
                strips.add(if has_cards {
                    Strips::ALL
                } else if self.has_spectrum() && old.has_spectrum() {
                    PLOT_STRIPS
                } else {
                    Strips::of_rows(0, draw::PANEL_END)
                });
            }
            (
                Moving::Nothing
                | Moving::Tracks(_)
                | Moving::Meters(_)
                | Moving::Played { .. }
                | Moving::Pass(_)
                | Moving::Modulators(_)
                | Moving::Values(_),
                _,
            ) => {
                return Strips::ALL;
            }
        }
        strips
    }
}

/// Returns the number of the open page, if the screen has several.
fn page_of(interface: &Interface, session: &Session) -> Option<u8> {
    match interface.screen() {
        Screen::Sound => Some(interface.sound_page(session)),
        Screen::Modulator => Some(interface.modulator_page(session)),
        Screen::Insert | Screen::Sends => Some(interface.effect_pages(session).1),
        Screen::Note => Some(interface.value_page() as u8),
        Screen::Steps => Some(interface.page()),
        Screen::Overview
        | Screen::Mixer
        | Screen::Effects
        | Screen::FirstFree
        | Screen::SecondFree
        | Screen::ThirdFree
        | Screen::Track
        | Screen::Chop
        | Screen::Engines
        | Screen::Modulators
        | Screen::Connections
        | Screen::Inserts
        | Screen::Projects
        | Screen::ProjectActions
        | Screen::DeleteQuestion
        | Screen::SaveQuestion
        | Screen::Settings
        | Screen::Recording => None,
    }
}

fn each_track<T: Copy + Default>(value: impl Fn(TrackIndex) -> T) -> [T; TRACKS] {
    let mut values = [T::default(); TRACKS];
    for (place, track) in values.iter_mut().zip(TrackIndex::all()) {
        *place = value(track);
    }
    values
}

fn shown_track(status: TrackStatus, now: Time) -> ShownTrack {
    let playing = status.clip().zip(status.position());
    ShownTrack {
        playing: playing.map(|(clip, position)| (clip, draw::line_length(position))),
        waiting: match status.waiting() {
            Launch::Start(clip) => Some(clip),
            Launch::Stop => status.clip(),
            Launch::Keep => None,
        }
        .map(|clip| (clip, is_wait_on(status, now))),
    }
}

fn changed_track(track: TrackIndex, new: ShownTrack, old: ShownTrack) -> Strips {
    let mut strips = Strips::default();
    let mut add = |clip: ClipIndex, lengths: Option<(i16, i16)>| {
        let area = draw::clip_area(ClipId::new(track, clip));
        let (first, end) = lengths.map_or((0, area.height), |(old, new)| draw::line_rows(old, new));
        strips.add(Strips::of_rows(area.y + first, area.y + end));
    };
    match (new.playing, old.playing) {
        (Some((new_clip, new)), Some((old_clip, old))) if new_clip == old_clip => {
            if new != old {
                add(new_clip, Some((old, new)));
            }
        }
        (new, old) => [new, old]
            .into_iter()
            .flatten()
            .for_each(|(clip, _)| add(clip, None)),
    }
    if new.waiting != old.waiting {
        let clips = [new.waiting, old.waiting].into_iter().flatten();
        clips.for_each(|(clip, _)| add(clip, None));
    }
    strips
}
