//! What each screen shows.

mod chops;
mod drums;
mod effects;
mod engines;
mod large;
mod live;
mod macros;
mod modulators;
mod note;
mod note_page;
mod passes;
mod plot;
mod recording;
mod rows;
mod settings;
mod sign;
mod sound;
mod value;

use core::fmt::{self, Write as _};

use vave_engine::{
    chops::{Chop, ChopMode},
    kit::HitType,
    waveform::Column,
};
use vave_mod::Norm;
use vave_seq::{
    ClipId, ClipIndex, ClipPosition, Condition, Key as Root, Launch, Level, Note, NoteNumber,
    PassSet, RepeatLevel, TrackIndex, TrackStatus,
};

use self::{
    chops::{chop_waveform, waveform},
    large::{Look, Panel},
    note::{MARK_HEIGHT, Place},
    passes::Squares,
    rows::{Editor, Row},
};
pub(crate) use self::{
    modulators::{MARKS, MovingMark, MovingPoint, moving_marks, moving_points},
    note_page::pass_line_rows,
    plot::fall,
    sign::sign_rows,
};
use crate::{
    HitIndex, Interface, KitSound, Miniature, MixerRow, ProjectNumber, Screen, Send, Session,
    StoredProject, Time, TrackKind, battery, breakwater,
    canvas::{Area, Canvas, Colour, Icon, SMALL},
    chop::Edge,
    interface::{MELODY_ROWS, SOUNDS_IN_VIEW, is_wait_on},
    mixer::FULL,
    notes::{self, Bar, NumberRange, PAGE_STEPS, PAGES, ValuePage},
    projects::PICTURE_COLUMNS,
    session::NO_SOUND,
    shapes,
    spectrum::PLOT,
    theme,
    waves::{COLUMNS, Part},
};

/// Returns the small and the large icon of what a hit of the kit plays.
fn hit_icons(kit: &KitSound, hit: HitIndex) -> (&'static Icon, &'static Icon) {
    let (hit, _) = kit.choice(hit);
    match hit {
        HitType::Kick => (&shapes::KICK, &shapes::LARGE_KICK),
        HitType::Snare => (&shapes::SNARE, &shapes::LARGE_SNARE),
        HitType::Clap => (&shapes::CLAP, &shapes::LARGE_CLAP),
        HitType::ClosedHat => (&shapes::CLOSED, &shapes::LARGE_CLOSED),
        HitType::OpenHat => (&shapes::OPEN, &shapes::LARGE_OPEN),
        HitType::Cymbal => (&shapes::CYMBAL, &shapes::LARGE_CYMBAL),
        HitType::Tom => (&shapes::TOM, &shapes::LARGE_TOM),
        HitType::Rim => (&shapes::RIM, &shapes::LARGE_RIM),
        HitType::Claves => (&shapes::CLAVES, &shapes::LARGE_CLAVES),
        HitType::Cowbell => (&shapes::BELL, &shapes::LARGE_BELL),
    }
}

/// The distance between the edges of the display and the shapes, and between shapes.
const GAP: i16 = 4;
/// The distance from one column of four to the next one, and the width of a column.
const COLUMN: i16 = 59;
const COLUMN_WIDTH: i16 = COLUMN - GAP;

/// The radii of the corners of a panel, a narrow panel, a clip or a button, and a
/// small shape.
const PANEL_RADIUS: i16 = 13;
const CARD_RADIUS: i16 = 11;
const CLIP_RADIUS: i16 = 7;
const SMALL_RADIUS: i16 = 5;
const KEY_RADIUS: i16 = 2;

/// The first row of the steps in a step editor.
const STEPS_TOP: i16 = 25;
/// The row under the small pages of a step editor.
pub(crate) const PAGES_END: i16 = 21;
/// The row below the picture of a sound or an effect.
pub(crate) const PANEL_END: i16 = sound::PANEL.y + sound::PANEL.height;
/// The first row of the cards above the knobs, and the one after their last.
pub(crate) const VALUE_ROWS: (i16, i16) =
    (sound::VALUES_TOP, sound::VALUES_TOP + sound::VALUES_HEIGHT);
/// The distance between the rows of drums and chops, that after the selected one, and the
/// part of both that stays free.
const HIT_ROW_HEIGHT: i16 = 25;
const SELECTED_ROW_HEIGHT: i16 = 36;
const HIT_ROW_GAP: i16 = 2;
const MELODY_ROW_HEIGHT: i16 = 13;
/// The row in the middle of the values below a melody.
const MELODY_VALUES: i16 = 223;
/// The width of the frame around a selected note.
const NOTE_FRAME: i16 = 3;
/// The width and the height of a card where four of them fill the display.
const CARD_SIZE: i16 = 114;
/// The width and the height of the card of a track on the overview.
const TRACK_SIZE: (i16, i16) = (CARD_SIZE, 104);
/// The places of the icon, the level, and the first clip on the card of a track.
const TRACK_ICON: (i16, i16) = (9, 7);
const TRACK_LEVEL: (i16, i16) = (35, 14);
const TRACK_CLIPS: (i16, i16) = (8, 30);
/// The width of the level on the card of a track.
const TRACK_LEVEL_WIDTH: i16 = 70;
/// The width and the height of a clip on the overview.
const CLIP_SIZE: (i16, i16) = (47, 31);
/// The distance between two clips on the overview.
const CLIP_GAP: i16 = 4;
/// The row under the meters of the mixer, and their height.
const METER_BOTTOM: i16 = 137;
const METER_HEIGHT: i16 = 96;

/// A short text that is made while drawing. Characters without a place are lost.
#[derive(Clone, Copy, Debug, Default)]
struct Label {
    bytes: [u8; 12],
    length: usize,
}

impl Label {
    fn new(arguments: fmt::Arguments<'_>) -> Self {
        let mut label = Self::default();
        let written = label.write_fmt(arguments);
        written.map_or_else(|_| Self::default(), |()| label)
    }

    fn as_str(&self) -> &str {
        let bytes = self.bytes.get(..self.length).unwrap_or_default();
        core::str::from_utf8(bytes).unwrap_or_default()
    }
}

impl fmt::Write for Label {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            if let Some(place) = self.bytes.get_mut(self.length) {
                *place = byte;
                self.length += 1;
            }
        }
        Ok(())
    }
}

pub(crate) fn screen(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    if canvas.is_inside(PLOT)
        && interface.tapped_slot(session).is_some()
        && interface.sign(session).is_none()
    {
        effects::plot(canvas, interface, session);
        return;
    }
    canvas.clear(theme::BACKGROUND);
    content(canvas, interface, session, now);
    if let Some(sign) = interface.sign(session) {
        sign::draw(canvas, sign);
    }
}

fn content(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    if interface.is_assigning() {
        modulators::assignments(canvas, interface, session);
        return;
    }
    match interface.screen() {
        Screen::Overview => overview(canvas, interface, session, now),
        Screen::Mixer => mixer(canvas, interface, session),
        Screen::Effects => placeholder(canvas, Some(&shapes::EFFECTS)),
        Screen::FirstFree | Screen::SecondFree | Screen::ThirdFree => placeholder(canvas, None),
        Screen::Track => track(canvas, interface, session),
        Screen::Chop => chop(canvas, interface, session),
        Screen::Sound => sound::page(canvas, interface, session),
        Screen::Engines => engines::draw(canvas, interface),
        Screen::Modulators => modulators::list(canvas, interface, session),
        Screen::Modulator => modulators::page(canvas, interface, session),
        Screen::Connections => modulators::connections(canvas, interface, session),
        Screen::Inserts => effects::chain(canvas, interface, session),
        Screen::Insert => effects::insert_page(canvas, interface, session),
        Screen::Sends => effects::send_page(canvas, interface, session),
        Screen::Projects => projects(canvas, interface),
        Screen::ProjectActions => project_actions(canvas, interface),
        Screen::DeleteQuestion => {
            let button = answer(66);
            card(canvas, button, PANEL_RADIUS, true, theme::DISCARD);
            bin(canvas, button, theme::INK);
        }
        Screen::SaveQuestion => save_question(canvas, interface.is_right()),
        Screen::Settings => settings::page(canvas, interface, session),
        Screen::Recording => recording::page(canvas, session),
        Screen::Steps => match Session::kind(interface.track()) {
            TrackKind::Synthesizer => melody(canvas, interface, session),
            kind => hits(canvas, interface, session, kind),
        },
        Screen::Note => {
            if let Some(place) = interface.opened_note() {
                note_page::draw(canvas, interface, session, place);
            }
        }
    }
}

/// Draws a panel. A selected one has a line around it, with a gap in between.
fn card(canvas: &mut Canvas<'_>, area: Area, radius: i16, is_selected: bool, colour: Colour) {
    if !canvas.shows(area.y - 2, area.height + 4) {
        return;
    }
    if is_selected {
        canvas.rounded(area.inset(-2), radius + 2, theme::SELECTED);
        canvas.rounded(area.inset(1), radius - 1, theme::BACKGROUND);
        canvas.rounded(area.inset(2), radius - 2, colour);
    } else {
        canvas.rounded(area, radius, colour);
    }
}

/// Writes a text around a column.
fn text_around(canvas: &mut Canvas<'_>, text: &str, (x, y): (i16, i16), colour: Colour) {
    canvas.text(&SMALL, text, (x - SMALL.width(text) / 2, y), colour);
}

/// Writes a text that ends before a column.
fn text_before(canvas: &mut Canvas<'_>, text: &str, (x, y): (i16, i16), colour: Colour) {
    canvas.text(&SMALL, text, (x - SMALL.width(text), y), colour);
}

fn placeholder(canvas: &mut Canvas<'_>, icon: Option<&'static Icon>) {
    canvas.rounded(Area::new(72, 72, 96, 96), 20, theme::PANEL);
    if let Some(icon) = icon {
        canvas.icon(icon, (96, 96), theme::PLACEHOLDER);
    }
}

const fn track_icon(kind: TrackKind) -> &'static Icon {
    match kind {
        TrackKind::Drums => &shapes::DRUM_TRACK,
        TrackKind::Sampler => &shapes::SAMPLER_TRACK,
        TrackKind::Synthesizer => &shapes::SYNTH_TRACK,
    }
}

/// Returns the card of a track on the overview.
fn track_area(track: TrackIndex) -> Area {
    let number = i16::from(track.number());
    let (width, height) = TRACK_SIZE;
    let x = GAP + number % 2 * (width + GAP);
    let y = GAP + number / 2 * (height + GAP);
    Area::new(x, y, width, height)
}

/// Returns the left column and the upper row of one of four cards that fill the display.
fn card_place(number: u8) -> (i16, i16) {
    let number = i16::from(number);
    let place = |number: i16| GAP + number * (CARD_SIZE + GAP);
    (place(number % 2), place(number / 2))
}

fn overview(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    /// The estimated cycles to ask what plays.
    const STATUS_CYCLES: u32 = 8_000;
    if let Some(breakwater) = interface.shown_breakwater() {
        breakwater::draw(canvas, breakwater);
    } else if let Some(track) = interface.armed() {
        macros::draw(canvas, interface, session, track);
    }
    let mut status = None;
    for track in TrackIndex::all() {
        let area = track_area(track);
        if !canvas.touches(area.inset(-2)) {
            continue;
        }
        let colour = if interface.is_lost(track) {
            theme::LOST
        } else {
            theme::track(track).full
        };
        let is_selected = track == interface.track();
        card(canvas, area, PANEL_RADIUS, is_selected, theme::PANEL);
        let icon = (area.x + TRACK_ICON.0, area.y + TRACK_ICON.1);
        let icon_colour = if interface.armed() == Some(track) {
            let (x, y) = icon;
            canvas.rounded(Area::new(x - 4, y - 3, 26, 24), CLIP_RADIUS, theme::TEXT);
            if interface.is_lost(track) {
                theme::LOST
            } else {
                theme::INK
            }
        } else {
            colour
        };
        canvas.icon(track_icon(Session::kind(track)), icon, icon_colour);
        let level = session.mixer().strip(track).value(MixerRow::Level);
        let (x, y) = (area.x + TRACK_LEVEL.0, area.y + TRACK_LEVEL.1);
        slider(
            canvas,
            (x, y, TRACK_LEVEL_WIDTH),
            level,
            theme::RAISED,
            colour,
        );
        for clip in ClipIndex::all() {
            let area = clip_area(ClipId::new(track, clip));
            let clip = ClipId::new(track, clip);
            if canvas.touches(area) {
                let status = *status.get_or_insert_with(|| {
                    canvas.spend(STATUS_CYCLES);
                    session.status(NO_SOUND)
                });
                clip_square(canvas, session, clip, status.track(track), now);
                if is_selected && clip == interface.clip() && !session.has_notes(clip) {
                    selected_empty_clip(canvas, area);
                }
            }
        }
    }
    if interface.charge().is_on_overview() {
        let middle = (GAP + TRACK_SIZE.0 + GAP / 2, GAP + TRACK_SIZE.1 + GAP / 2);
        battery::draw_in_front(canvas, middle, interface.charge());
    }
}

fn projects(canvas: &mut Canvas<'_>, interface: &Interface) {
    for number in ProjectNumber::all() {
        let (x, y) = card_place(number.number());
        if !canvas.touches(Area::new(x - 2, y - 2, CARD_SIZE + 4, CARD_SIZE + 4)) {
            continue;
        }
        let (project, is_open) = interface.project(number);
        let is_selected = interface.selected_project() == Some(number);
        let colour = match project {
            StoredProject::Empty => theme::QUIET_PANEL,
            StoredProject::Ready(_) | StoredProject::Older(_) | StoredProject::Unreadable => {
                theme::PANEL
            }
        };
        let area = Area::new(x, y, CARD_SIZE, CARD_SIZE);
        card(canvas, area, PANEL_RADIUS, is_selected, colour);
        let middle = CARD_SIZE / 2;
        match project {
            StoredProject::Empty => {
                for (width, height) in [(28, 6), (6, 28)] {
                    let (x, y) = (x + middle - width / 2, y + middle - height / 2);
                    canvas.rounded(Area::new(x, y, width, height), 2, theme::QUIET_TEXT);
                }
                continue;
            }
            StoredProject::Ready(miniature) => small_clips(canvas, &miniature, (x + 6, y + 8)),
            StoredProject::Older(miniature) => {
                small_clips(canvas, &miniature, (x + 6, y + 8));
                damaged_version(canvas, (x + CARD_SIZE - 20, y + 91));
            }
            StoredProject::Unreadable => {
                canvas.icon(&shapes::FORBIDDEN, (x + middle - 46, y + 1), theme::DISCARD);
            }
        }
        let colour = if is_open {
            theme::TEXT
        } else {
            theme::QUIET_TEXT
        };
        let label = Label::new(format_args!("{}", number.number() + 1));
        text_around(canvas, label.as_str(), (x + middle, y + 100), colour);
    }
    let middle = GAP + CARD_SIZE + GAP / 2;
    battery::draw_in_front(canvas, (middle, middle), interface.charge());
}

/// Draws a red exclamation mark for a damaged version of a project.
fn damaged_version(canvas: &mut Canvas<'_>, (x, y): (i16, i16)) {
    for (top, height) in [(0, 11), (14, 5)] {
        canvas.rounded(Area::new(x, y + top, 5, height), 2, theme::DISCARD);
    }
}

/// Draws the clips of a project, a row for each track.
fn small_clips(canvas: &mut Canvas<'_>, miniature: &Miniature, (x, y): (i16, i16)) {
    const ROW: i16 = 28;
    const NOTE: i16 = 22;
    /// The estimated cycles to find the notes of a clip.
    const CLIP_CYCLES: u32 = 2_000;
    for (clip, rows) in miniature.clips() {
        let column = i16::from(clip.clip().number());
        let row = i16::from(clip.track().number());
        let area = Area::new(x + column * 26, y + row * 20, 24, 18);
        if !canvas.touches(area) {
            continue;
        }
        canvas.spend(CLIP_CYCLES);
        let shades = theme::track(clip.track());
        let is_empty = rows.iter().all(|row| *row == 0);
        let back = if is_empty {
            theme::BACKGROUND
        } else {
            shades.clip
        };
        canvas.rounded(area, 4, back);
        for (y, row) in (0..).map(|row| (area.y + 2) * 16 + row * ROW).zip(rows) {
            for (first, columns) in runs(*row) {
                let x = (area.x + 1) * 16 + first * NOTE;
                canvas.fine(Area::new(x, y, columns * NOTE - 4, 20), shades.full);
            }
        }
    }
}

/// Returns the first column and the length of each group of columns that are set. The
/// highest bit is column 0.
fn runs(row: u16) -> impl Iterator<Item = (i16, i16)> {
    let is_set = move |column: u8| row & 0x8000 >> column != 0;
    (0..PICTURE_COLUMNS)
        .filter(move |column| is_set(*column) && (*column == 0 || !is_set(*column - 1)))
        .map(move |first| {
            let columns = (first..PICTURE_COLUMNS).take_while(|column| is_set(*column));
            (i16::from(first), columns.fold(0, |count, _| count + 1))
        })
}

/// Draws a card to copy the selected project and one to delete it. A copy that is not possible
/// is dim.
fn project_actions(canvas: &mut Canvas<'_>, interface: &Interface) {
    let is_right = interface.is_right();
    let copy = answer(8);
    let (colour, ink) = if interface.can_copy_project() {
        (theme::SAVE, theme::INK)
    } else {
        (theme::QUIET_PANEL, theme::QUIET_TEXT)
    };
    card(canvas, copy, PANEL_RADIUS, !is_right, colour);
    let sheet = Area::new(copy.x + 26, copy.y + 20, 40, 50);
    canvas.rounded(sheet, 6, ink);
    let front = Area::new(sheet.x + 16, sheet.y + 18, sheet.width, sheet.height);
    canvas.rounded(front.inset(-5), 10, colour);
    canvas.rounded(front, 6, ink);
    let delete = answer(124);
    card(canvas, delete, PANEL_RADIUS, is_right, theme::DISCARD);
    bin(canvas, delete, theme::INK);
}

fn bin(canvas: &mut Canvas<'_>, button: Area, ink: Colour) {
    let (x, y) = (button.x, button.y);
    for (area, radius) in [
        (Area::new(x + 45, y + 20, 18, 10), 3),
        (Area::new(x + 28, y + 27, 52, 8), 3),
        (Area::new(x + 34, y + 40, 40, 48), 6),
    ] {
        canvas.rounded(area, radius, ink);
    }
}

fn save_question(canvas: &mut Canvas<'_>, discards: bool) {
    let save = answer(8);
    card(canvas, save, PANEL_RADIUS, !discards, theme::SAVE);
    disk(canvas, save);
    let discard = answer(124);
    card(canvas, discard, PANEL_RADIUS, discards, theme::DISCARD);
    crossed_disk(canvas, discard);
}

/// Returns the area of a button of the question whose left edge is in this column.
const fn answer(x: i16) -> Area {
    Area::new(x, 66, 108, 108)
}

fn disk(canvas: &mut Canvas<'_>, button: Area) {
    let place = (button.x + 24, button.y + 24);
    canvas.icon(&shapes::DISK, place, theme::INK);
}

fn crossed_disk(canvas: &mut Canvas<'_>, button: Area) {
    disk(canvas, button);
    let place = (button.x + 8, button.y + 8);
    canvas.icon(&shapes::FORBIDDEN, place, theme::TEXT);
}

/// Draws a value as the filled part of a horizontal line.
fn slider(
    canvas: &mut Canvas<'_>,
    (x, y, width): (i16, i16, i16),
    value: i16,
    back: Colour,
    colour: Colour,
) {
    canvas.rounded(Area::new(x, y, width, 4), 2, back);
    if value > 0 {
        let filled = (width * value / FULL).max(4);
        canvas.rounded(Area::new(x, y, filled, 4), 2, colour);
    }
}

/// Returns the place of a clip on the overview.
pub(crate) fn clip_area(clip: ClipId) -> Area {
    let card = track_area(clip.track());
    let place = i16::from(clip.clip().number());
    let (width, height) = CLIP_SIZE;
    let x = card.x + TRACK_CLIPS.0 + place % 2 * (width + CLIP_GAP);
    let y = card.y + TRACK_CLIPS.1 + place / 2 * (height + CLIP_GAP);
    Area::new(x, y, width, height)
}

/// Returns how many pixels of the line around a clip are drawn.
pub(crate) fn line_length(position: ClipPosition) -> i16 {
    let around = i32::from(2 * (CLIP_SIZE.0 + CLIP_SIZE.1));
    let (progress, whole) = (position.progress().steps(), Norm::ONE.steps());
    let length = (i32::from(progress) * around).checked_div(whole.into());
    i16::try_from(length.unwrap_or_default()).unwrap_or(0)
}

/// Returns the first and the end of the rows of a clip in which its line differs
/// between two lengths. The line starts at the top middle and goes clockwise.
pub(crate) fn line_rows(old: i16, new: i16) -> (i16, i16) {
    let (width, height) = CLIP_SIZE;
    let right = width / 2;
    let row = |length: i16| {
        if length < right {
            0
        } else if length < right + height {
            length - right
        } else if length < right + height + width {
            height
        } else {
            (2 * height + right + width - length).max(0)
        }
    };
    if new < old {
        return (0, height);
    }
    let is_past_the_bottom = old < right + height && new >= right + height + width;
    let (old, new) = (row(old), row(new));
    let (first, end) = (old.min(new) - CLIP_RADIUS, old.max(new) + CLIP_RADIUS);
    let end = if is_past_the_bottom { height } else { end };
    (first.max(0), end.min(height))
}

/// Marks the empty clip that is selected.
fn selected_empty_clip(canvas: &mut Canvas<'_>, area: Area) {
    canvas.frame(area, CLIP_RADIUS, 2, theme::SELECTED);
    let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
    for (width, height) in [(14, 4), (4, 14)] {
        let bar = Area::new(x - width / 2, y - height / 2, width, height);
        canvas.rounded(bar, 1, theme::SELECTED);
    }
}

/// Returns the part of the square of a clip that holds its notes.
const fn notes_area(clip: Area) -> Area {
    Area::new(clip.x + 7, clip.y + 6, clip.width - 14, clip.height - 12)
}

fn clip_square(
    canvas: &mut Canvas<'_>,
    session: &Session,
    clip: ClipId,
    status: TrackStatus,
    now: Time,
) {
    let area = clip_area(clip);
    let shades = theme::track(clip.track());
    let is_waiting = status.waiting() == Launch::Start(clip.clip());
    let playing = status.clip() == Some(clip.clip());
    if let Some(position) = status.position().filter(|_| playing) {
        let ends = status.waiting() == Launch::Stop && is_wait_on(status, now);
        let inside = if ends { shades.waiting } else { shades.full };
        canvas.frame(area, CLIP_RADIUS, 2, shades.rest);
        canvas.frame_part(area, (CLIP_RADIUS, 2), theme::TEXT, line_length(position));
        canvas.rounded(area.inset(4), CLIP_RADIUS - 3, inside);
        small_notes(canvas, session, clip, notes_area(area), theme::INK);
    } else if session.has_notes(clip) {
        let back = if is_waiting && is_wait_on(status, now) {
            shades.waiting
        } else {
            shades.clip
        };
        canvas.rounded(area, CLIP_RADIUS, back);
        if !is_waiting {
            small_notes(canvas, session, clip, notes_area(area), shades.full);
        }
    } else {
        canvas.rounded(area, CLIP_RADIUS, theme::EMPTY_OUTLINE);
        canvas.rounded(area.inset(1), CLIP_RADIUS - 1, theme::BACKGROUND);
    }
    if is_waiting {
        canvas.icon(&shapes::PLAY, (area.x + 12, area.y + 4), theme::TEXT);
    }
}

/// The estimated cycles to look at a note.
const NOTE_CYCLES: u32 = 350;
/// The estimated cycles to find the place or the colour of a note.
const PLACE_CYCLES: u32 = 800;
/// The estimated cycles for the frame of a selected note beside its shapes.
const FRAMED_NOTE_CYCLES: u32 = 1_500;
/// Returns the estimated cycles to go once through the notes of a clip.
fn walk(session: &Session, clip: ClipId) -> u32 {
    u32::from(session.clip(clip).note_count()) * NOTE_CYCLES
}

/// Draws the notes of a clip in parts, so that a step that goes on with a picture leaves
/// out the notes that are done.
fn each_note(
    canvas: &mut Canvas<'_>,
    session: &Session,
    clip: ClipId,
    mut draw: impl FnMut(&mut Canvas<'_>, &Note),
) {
    for notes in session.clip(clip).note_groups() {
        if canvas.is_full() {
            return;
        }
        let count = u32::try_from(notes.len()).unwrap_or_default();
        if canvas.begin_part(count * NOTE_CYCLES) {
            for note in notes {
                draw(canvas, note);
            }
        }
    }
}

/// Draws the notes of a clip as small lines that fill an area.
fn small_notes(
    canvas: &mut Canvas<'_>,
    session: &Session,
    clip: ClipId,
    area: Area,
    colour: Colour,
) {
    if canvas.is_full() || !canvas.touches(area) {
        return;
    }
    let view = session.clip(clip);
    let kind = Session::kind(clip.track());
    let (width, height) = (area.width * 16, area.height * 16);
    let find_rows = || {
        let numbers = NumberRange::of(kind, || view.numbers());
        let rows = numbers.rows(9);
        let thickness = (height / i16::from(rows) - 12).clamp(26, 44);
        let distance = (height - thickness) / (i16::from(rows) - 1).max(1);
        (numbers, rows, thickness, distance)
    };
    let mut rows_of_clip = None;
    let pulses = i32::from(view.settings().pulses());
    let column = |pulse: u16| {
        let column = (i32::from(pulse) * i32::from(width)).checked_div(pulses);
        i16::try_from(column.unwrap_or_default()).map_or(width, |column| column.min(width))
    };
    each_note(canvas, session, clip, |canvas, note| {
        let Some(number) = notes::number(*note) else {
            return;
        };
        let (numbers, rows, thickness, distance) = *rows_of_clip.get_or_insert_with(|| {
            if kind == TrackKind::Synthesizer {
                canvas.spend(walk(session, clip));
            }
            find_rows()
        });
        let row = numbers.row(number, rows);
        let y = area.y * 16 + i16::from(row) * distance;
        if !canvas.shows(y / 16, thickness / 16 + 2) {
            return;
        }
        canvas.spend(PLACE_CYCLES);
        let (left, right) = (column(notes::start(*note)), column(notes::end(*note)));
        let length = (right - left - 10).max(18);
        canvas.fine(Area::new(area.x * 16 + left, y, length, thickness), colour);
    });
}

fn mixer(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    for track in TrackIndex::all() {
        channel(canvas, session, track, interface.mixer_row());
    }
}

/// Returns how many rows the meter of a track lights.
pub(crate) fn lit_rows(session: &Session, track: TrackIndex) -> i16 {
    if session.mixer().is_heard(track) {
        i16::from(session.peak(track)) * (METER_HEIGHT / 8) / (FULL / 8)
    } else {
        0
    }
}

/// Returns the first and the end of the rows in which a meter differs between two
/// numbers of lit rows. The ends of a short bar are less round.
pub(crate) const fn meter_rows(lowest: i16, highest: i16) -> (i16, i16) {
    let same = if lowest < 8 { 0 } else { lowest - 3 };
    (METER_BOTTOM - highest, METER_BOTTOM - same)
}

/// Returns the ends of the line beside a slider of the mixer on which the modulators move its
/// value.
fn slider_ends(track: TrackIndex, row: MixerRow) -> ((i16, i16), (i16, i16)) {
    let x = GAP + i16::from(track.number()) * COLUMN;
    let (left, right, y) = match row {
        MixerRow::Level => {
            let bottom = METER_BOTTOM - 4;
            return ((x + 34, bottom), (x + 34, bottom - METER_HEIGHT + 8));
        }
        MixerRow::Pan => (29, 45, 162),
        MixerRow::Delay => (25, 49, 180),
        MixerRow::Reverb => (25, 49, 198),
    };
    ((x + left, y), (x + right, y))
}

/// Draws a channel of the mixer. The controls that the knobs change are yellow.
fn channel(canvas: &mut Canvas<'_>, session: &Session, track: TrackIndex, selected: MixerRow) {
    const TOP: i16 = METER_BOTTOM - METER_HEIGHT;
    const HEIGHT: i16 = METER_HEIGHT;
    const BOTTOM: i16 = METER_BOTTOM;
    let x = GAP + i16::from(track.number()) * COLUMN;
    if !canvas.touches(Area::new(x, GAP, COLUMN_WIDTH, 232)) {
        return;
    }
    let strip = session.mixer().strip(track);
    let is_heard = session.mixer().is_heard(track);
    let shades = theme::track(track);
    let (colour, panel, back) = if is_heard {
        (shades.full, theme::PANEL, theme::RAISED)
    } else {
        (shades.silent, theme::QUIET_PANEL, theme::QUIET_RAISED)
    };
    let colour_of = |row: MixerRow| {
        if row == selected {
            theme::SELECTED
        } else {
            colour
        }
    };
    canvas.rounded(
        Area::new(x, GAP, COLUMN_WIDTH, 232),
        PANEL_RADIUS - 1,
        panel,
    );
    canvas.icon(track_icon(Session::kind(track)), (x + 18, 12), colour);

    let y = BOTTOM - 4 - strip.value(MixerRow::Level) * (HEIGHT / 8 - 1) / (FULL / 8);
    canvas.rounded(Area::new(x + 16, TOP, 6, HEIGHT), 3, back);
    canvas.rounded(Area::new(x + 16, y, 6, BOTTOM - y), 3, colour);
    let handle = if selected == MixerRow::Level {
        theme::SELECTED
    } else {
        theme::TEXT
    };
    canvas.rounded(Area::new(x + 7, y - 5, 24, 11), SMALL_RADIUS, handle);
    canvas.fill(
        Area::new(x + 13, y, 12, 1),
        theme::BACKGROUND.mixed(handle, 90),
    );

    let range = |canvas: &mut Canvas<'_>, row| {
        modulators::channel_range(canvas, session, (track, row), slider_ends(track, row));
    };
    range(canvas, MixerRow::Level);

    let lit = lit_rows(session, track);
    canvas.rounded(Area::new(x + 39, TOP, 6, HEIGHT), 3, back);
    if lit > 0 {
        canvas.rounded(Area::new(x + 39, BOTTOM - lit, 6, lit), 3, colour);
    }

    let pan_colour = colour_of(MixerRow::Pan);
    canvas.icon(&shapes::PAN, (x + 7, 150), pan_colour);
    canvas.rounded(Area::new(x + 25, 154, 24, 4), 2, back);
    let dot = x + 33 + strip.value(MixerRow::Pan) * 8 / FULL;
    canvas.rounded(Area::new(dot, 152, 8, 8), 4, pan_colour);
    range(canvas, MixerRow::Pan);
    for (icon, send, row, y) in [
        (&shapes::DELAY, Send::Delay, MixerRow::Delay, 168),
        (&shapes::REVERB, Send::Reverb, MixerRow::Reverb, 186),
    ] {
        let colour = colour_of(row);
        canvas.icon(icon, (x + 7, y), colour);
        slider(canvas, (x + 25, y + 4, 24), strip.send(send), back, colour);
        range(canvas, row);
    }

    for (letter, is_on, x) in [("M", strip.is_muted, x + 6), ("S", strip.is_solo, x + 29)] {
        let (button, text) = if is_on {
            (theme::TEXT, theme::INK)
        } else {
            (back, theme::QUIET_TEXT)
        };
        canvas.rounded(Area::new(x, 208, 20, 20), CLIP_RADIUS, button);
        text_around(canvas, letter, (x + 10, 218), text);
    }
}

/// Draws the sounds of a kit or a sampler, or the cards of a synthesizer.
fn track(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let kind = Session::kind(interface.track());
    match kind {
        TrackKind::Synthesizer => return sound::synthesizer(canvas, interface, session),
        TrackKind::Drums => return drums::kit(canvas, interface, session),
        TrackKind::Sampler => {}
    }
    let distance = 59;
    for sound in 0..kind.sounds() {
        let (column, row) = (i16::from(sound % 4), i16::from(sound / 4));
        let (x, y) = (GAP + column * COLUMN, GAP + row * distance);
        let area = Area::new(x, y, COLUMN_WIDTH, distance - GAP);
        if !canvas.touches(Area::new(x - 2, y - 2, COLUMN, distance)) {
            continue;
        }
        let is_selected = sound == interface.sound();
        let (back, text) = if is_selected {
            (theme::RAISED, theme::SELECTED)
        } else {
            (theme::PANEL, theme::QUIET_TEXT)
        };
        card(canvas, area, CARD_RADIUS, is_selected, back);
        let number = Label::new(format_args!("{}", sound + 1));
        let number = number.as_str();
        text_before(canvas, number, (x + 49, y + 11), text);
        if let Some(chop) = session.chops().get(sound) {
            let sign = chops::sign(chop.settings().mode());
            canvas.icon(sign, (x + 6, y + 4), text);
        }
        chop_cell(canvas, interface, session, sound, (x + 5, y + 35));
    }
}

fn chop_cell(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    number: u8,
    (x, middle): (i16, i16),
) {
    const HEIGHT: i16 = 16;
    let Some(chop) = session.chops().get(number) else {
        return;
    };
    if canvas.shows(middle - HEIGHT - 1, 2 * HEIGHT + 2) {
        let colour = theme::recording(theme::track(interface.track()), chop.recording());
        let columns = interface.waves().cell(number);
        let gains = interface.waves().cell_gains(number);
        chop_waveform(
            canvas,
            x,
            (columns, gains),
            (middle, HEIGHT),
            (colour, None),
        );
    }
}

/// Draws the editor of a chop: the whole recording in small, the part in view, and the
/// start and the end in milliseconds.
fn chop(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    canvas.rounded(CHOP_WHOLE, CLIP_RADIUS, theme::PANEL);
    canvas.rounded(CHOP_PANEL, CARD_RADIUS, theme::PANEL);
    let Some(chop) = session.chops().get(interface.sound()) else {
        return;
    };
    let recording = session.breaks().get(usize::from(chop.recording()));
    let Some(recording) = recording else {
        return;
    };
    let wanted = interface.chop_view(chop.recording());
    let is_same = |part: &Part| part.recording == chop.recording();
    let (columns, part) = interface.waves().view();
    let view = part.filter(is_same).unwrap_or(wanted);
    if canvas.shows(CHOP_WHOLE.y - 2, CHOP_WHOLE.height + 4) {
        let all = Part {
            start: 0,
            end: recording.samples(),
            ..wanted
        };
        whole_recording(canvas, interface, chop, all, view);
    }
    if canvas.shows(CHOP_PANEL.y, CHOP_PANEL.height) {
        let columns = part.filter(is_same).map_or(&[][..], |_| columns);
        part_in_view(canvas, interface, chop, columns, view);
    }
    for edge in Edge::BOTH {
        let text = milliseconds(edge.of(chop), recording.sample_rate(), wanted);
        let width = SMALL.width(text.as_str()) + 16;
        let x = match edge {
            Edge::Start => GAP,
            Edge::End => 236 - width,
        };
        let (back, front) = if edge == interface.edge() {
            (theme::SELECTED, theme::INK)
        } else {
            (theme::RAISED, theme::TEXT)
        };
        canvas.rounded(Area::new(x, 210, width, 26), CLIP_RADIUS + 1, back);
        canvas.text(&SMALL, text.as_str(), (x + 8, 223), front);
    }
}

/// The whole recording and the part in view in the editor of a chop, and the first column
/// of both waveforms.
const CHOP_WHOLE: Area = Area::new(GAP, 4, 232, 24);
const CHOP_PANEL: Area = Area::new(GAP, 32, 232, 172);
const CHOP_LEFT: i16 = 8;

/// Draws the recording `all` with the chop in colour and a frame around `view`.
fn whole_recording(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    chop: Chop,
    all: Part,
    view: Part,
) {
    let colour = theme::recording(theme::track(interface.track()), chop.recording());
    let (whole, part) = interface.waves().whole();
    let is_shown = part.is_some_and(|part| part.recording == chop.recording());
    let whole = if is_shown { whole } else { &[] };
    let place = (CHOP_WHOLE.y + CHOP_WHOLE.height / 2, 9);
    waveform(canvas, CHOP_LEFT, whole, place, theme::QUIET_TEXT);
    let (start, end) = (all.column(chop.start()), all.column(chop.end()));
    let inside = whole.get(usize::from(start)..usize::from(end));
    let first = CHOP_LEFT + start.cast_signed();
    waveform(canvas, first, inside.unwrap_or_default(), place, colour);

    let (first, end) = (all.column(view.start), all.column(view.end));
    let width = end.saturating_sub(first).cast_signed().max(6);
    let x = CHOP_LEFT + first.cast_signed() - 2;
    let area = Area::new(x, CHOP_WHOLE.y, width + 4, CHOP_WHOLE.height);
    canvas.frame(area, SMALL_RADIUS, 2, theme::TEXT);
}

/// Draws the waveform of `view` with the chop on its own background, and the edges.
fn part_in_view(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    chop: Chop,
    columns: &[Column],
    view: Part,
) {
    const PANEL: Area = CHOP_PANEL;
    let shades = theme::track(interface.track());
    let colour = theme::recording(shades, chop.recording());
    let (start, end) = (view.column(chop.start()), view.column(chop.end()));
    let x = |column: u16| CHOP_LEFT + column.cast_signed();
    if start < end {
        let (left, right) = (x(start), x(end));
        let (mut filled, mut rounded) = ((left, right), (left, right));
        if start == 0 {
            (filled.0, rounded.0) = (PANEL.x + CARD_RADIUS, PANEL.x);
        }
        if end == COLUMNS {
            let edge = PANEL.x + PANEL.width;
            (filled.1, rounded.1) = (edge - CARD_RADIUS, edge);
        }
        let area = |(left, right): (i16, i16)| {
            Area::new(left, PANEL.y, (right - left).max(0), PANEL.height)
        };
        if filled != rounded {
            canvas.rounded(area(rounded), CARD_RADIUS, shades.clip);
        }
        canvas.fill(area(filled), shades.clip);
    }
    let place = (PANEL.y + PANEL.height / 2, 76);
    let of = |range: core::ops::Range<u16>| {
        let columns = columns.get(usize::from(range.start)..usize::from(range.end));
        (x(range.start), columns.unwrap_or_default())
    };
    for outside in [0..start, end..COLUMNS] {
        let (first, columns) = of(outside);
        waveform(canvas, first, columns, place, theme::OUTSIDE);
    }
    let (first, columns) = of(start..end);
    let gains = interface.waves().view_gains();
    let gains = gains.get(usize::from(start)..usize::from(end));
    let inside = (columns, gains.unwrap_or_default());
    chop_waveform(canvas, first, inside, place, (colour, Some(shades.clip)));
    for is_drawn_selected in [false, true] {
        for edge in Edge::BOTH {
            let (sample, is_selected) = (edge.of(chop), edge == interface.edge());
            if is_selected == is_drawn_selected && (view.start..=view.end).contains(&sample) {
                marker(canvas, edge, x(view.column(sample)), PANEL, is_selected);
            }
        }
    }
}

/// Draws the line at the start or the end of a chop, with a handle that points inwards.
fn marker(canvas: &mut Canvas<'_>, edge: Edge, x: i16, panel: Area, is_selected: bool) {
    let colour = if is_selected {
        theme::SELECTED
    } else {
        theme::TEXT
    };
    let (line, handle) = match edge {
        Edge::Start => (x - 1, x - 1),
        Edge::End => (x - 1, x - 11),
    };
    canvas.fill(Area::new(line, panel.y, 2, panel.height), colour);
    canvas.rounded(Area::new(handle, panel.y, 12, 14), 4, colour);
}

/// Writes the time of a sample. It has decimals once a column of the view lasts less than
/// a millisecond.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a sample is positive and fits into the 24 bits of a float"
)]
fn milliseconds(sample: u32, sample_rate: f32, view: Part) -> Label {
    let milliseconds = |samples: u32| samples as f32 * 1_000.0 / sample_rate;
    let time = milliseconds(sample);
    let column = milliseconds(view.end - view.start) / f32::from(COLUMNS);
    let rounded = |scale: f32| (time * scale + 0.5) as u32;
    if column >= 1.0 {
        Label::new(format_args!("{}", rounded(1.0)))
    } else if column >= 0.1 {
        let tenths = rounded(10.0);
        Label::new(format_args!("{}.{}", tenths / 10, tenths % 10))
    } else {
        let hundredths = rounded(100.0);
        Label::new(format_args!("{}.{:02}", hundredths / 100, hundredths % 100))
    }
}

/// The width of a step in a step editor.
const STEP_WIDTH: i16 = 11;

/// Returns the column of a step of the page in view.
fn column(step: u8) -> i16 {
    let step = i16::from(step);
    31 + step * 12 + step / 4 * 4
}

/// Returns the step of a clip that plays now.
pub(crate) fn played_step(session: &Session, clip: ClipId) -> Option<u8> {
    let position = session.position(clip)?;
    Some(position.step().number())
}

/// Draws the four pages of a clip in small, with a line around the one in view.
/// `row` returns the row of a note, from 0 to 112 sixteenths of a pixel.
fn pages(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    row: impl Fn(NoteNumber) -> i16,
    colour: impl Fn(Note, NoteNumber) -> Colour,
) {
    if !canvas.shows(0, PAGES_END) {
        return;
    }
    let clip = interface.clip();
    let clip_steps = session.clip(clip).settings().steps().number();
    for page in 0..PAGES {
        let is_in_view = page == interface.page();
        let back = if is_in_view {
            theme::RAISED
        } else if page * PAGE_STEPS < clip_steps {
            theme::PANEL
        } else {
            theme::QUIET_PANEL
        };
        let area = Area::new(GAP + i16::from(page) * COLUMN, 5, COLUMN_WIDTH, 13);
        card(canvas, area, SMALL_RADIUS, is_in_view, back);
    }
    let place = |step: u16| {
        let step = i16::try_from(step).unwrap_or_default();
        (GAP + 3 + step / 16 * COLUMN) * 16 + step % 16 * 49
    };
    each_note(canvas, session, clip, |canvas, note| {
        let Some(number) = notes::number(*note) else {
            return;
        };
        let row = 120 + row(number);
        if !canvas.shows(row / 16, 3) {
            return;
        }
        canvas.spend(PLACE_CYCLES);
        let first = u16::from(note.step().number());
        let end = (first + notes::steps(*note)).min(u16::from(PAGES * PAGE_STEPS));
        let mut start = first;
        let mut shade = None;
        while start < end {
            let page_end = (start / 16 + 1) * 16;
            let steps = i16::try_from(page_end.min(end) - start).unwrap_or_default();
            let gap = if page_end < end { 0 } else { 13 };
            let area = Area::new(place(start), row, steps * 49 - gap, 20);
            if canvas.touches(Area::new(area.x / 16, row / 16, area.width / 16 + 2, 3)) {
                let shade = shade.get_or_insert_with(|| colour(*note, number));
                canvas.fine(area, *shade);
            }
            start = page_end;
        }
    });
    if !canvas.begin_part(0) {
        return;
    }
    if let Some(step) = played_step(session, clip) {
        let x = place(step.into()) / 16;
        canvas.rounded(Area::new(x - 1, 2, 4, 19), 2, theme::BACKGROUND);
        canvas.rounded(Area::new(x, 2, 2, 19), 1, theme::TEXT);
    }
}

/// Draws the step editor of a clip whose rows are drum hits or chops.
fn hits(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, kind: TrackKind) {
    let clip = interface.clip();
    let selected = interface.sound();
    let held = interface.held_notes().last();
    if let Some(note) = held.and_then(|held| notes::get(session, held)) {
        let columns = [4, 63, 122, 181];
        values(
            canvas,
            (interface, session),
            note,
            11,
            (columns, Squares::in_strip(32, COLUMN, 11)),
        );
    } else {
        let last = i16::from(kind.sounds().max(2)) - 1;
        let colour = theme::track(clip.track()).full;
        pages(
            canvas,
            interface,
            session,
            |number| i16::from(number.number()) * 112 / last,
            |_, number| {
                if number.number() == selected {
                    theme::SELECTED
                } else {
                    colour
                }
            },
        );
    }

    if canvas.is_full() || !canvas.shows(STEPS_TOP - Hits::MARGIN, 240 - STEPS_TOP) {
        return;
    }
    let editor = Hits {
        interface,
        session,
        kind,
        colour: theme::track(clip.track()).full,
    };
    let panel = interface.magnified_note(session).map(|note| {
        let y = STEPS_TOP + i16::from(selected - editor.first()) * HIT_ROW_HEIGHT;
        let row = (y, SELECTED_ROW_HEIGHT - HIT_ROW_GAP);
        Panel::beside(note, row, (23, 236), 99, Look::Hits)
    });
    rows::draw(canvas, (interface, session), &editor, panel);
}

/// The step editor of drums or chops. The row of the selected sound is higher.
#[derive(Clone, Copy, Debug)]
struct Hits<'interface> {
    session: &'interface Session,
    interface: &'interface Interface,
    kind: TrackKind,
    colour: Colour,
}

impl Hits<'_> {
    /// Returns the first of the sounds in view.
    fn first(self) -> u8 {
        self.interface.sound() / SOUNDS_IN_VIEW * SOUNDS_IN_VIEW
    }
}

impl Editor for Hits<'_> {
    const MARGIN: i16 = 2;

    fn places(&self) -> impl Iterator<Item = (u8, i16, i16)> {
        let selected = self.interface.sound();
        let shown = self.first()..self.first() + SOUNDS_IN_VIEW;
        shown.scan(STEPS_TOP, move |next, sound| {
            let height = if sound == selected {
                SELECTED_ROW_HEIGHT
            } else {
                HIT_ROW_HEIGHT
            };
            let y = *next;
            *next += height;
            Some((sound, y, height - HIT_ROW_GAP))
        })
    }

    fn is_in_front(&self, _: &Bar) -> bool {
        false
    }

    fn row(&self, canvas: &mut Canvas<'_>, &Row { lane, y, height }: &Row, played: Option<u8>) {
        let sound = lane.number();
        let is_selected = sound == self.interface.sound();
        let front = if is_selected {
            canvas.rounded(Area::new(3, y, 25, height), 8, theme::SELECTED);
            theme::INK
        } else {
            self.colour
        };
        if self.kind == TrackKind::Drums {
            if let Some(hit) = HitIndex::new(sound) {
                let (icon, _) = hit_icons(self.session.sounds().kit(), hit);
                canvas.icon(icon, (6, y + (height - 19) / 2), front);
            }
        } else {
            let number = Label::new(format_args!("{}", sound + 1));
            text_around(canvas, number.as_str(), (16, y + height / 2), front);
        }
        let first = self.interface.page() * PAGE_STEPS;
        for step in 0..PAGE_STEPS {
            let back = if played == Some(first + step) {
                theme::PLAYED_STEP
            } else {
                match (is_selected, step / 4 % 2 == 1) {
                    (true, _) => theme::SELECTED_STEP,
                    (false, true) => theme::OTHER_STEP,
                    (false, false) => theme::STEP,
                }
            };
            canvas.fill(Area::new(column(step), y, STEP_WIDTH, height), back);
        }
    }

    /// Draws a note. A single drum hit and a single chop in shot mode end after a step on the
    /// display, because the length of the note does not end the sound.
    fn note(&self, canvas: &mut Canvas<'_>, row: &Row, bar: Bar, played: Option<u8>) {
        let &Row { lane, y, height } = row;
        let (top, rows) = (y + 1, height - MARK_HEIGHT - 2);
        let is_held = bar.is_held;
        let bar = Place::new(bar, self.interface.page(), 1);
        let ends_by_itself = match self.kind {
            TrackKind::Drums => true,
            TrackKind::Sampler => {
                let chop = self.session.chops().get(lane.number());
                chop.is_some_and(|chop| chop.settings().mode() == ChopMode::Shot)
            }
            TrackKind::Synthesizer => false,
        };
        let shown = if ends_by_itself && bar.note.repeats().count() == 1 {
            bar.of_one_step()
        } else {
            bar
        };
        let plays = || self.session.plays_note(self.interface.clip(), bar.note);
        let hue = if played.is_some_and(|step| shown.holds(step)) && plays() {
            theme::TEXT
        } else if lane.number() == self.interface.sound() {
            theme::SELECTED
        } else {
            self.colour
        };
        bar.outline_after(canvas, shown, (top, rows), hue);
        shown.draw(canvas, top, rows, hue);
        let dot = if is_held {
            theme::SELECTED
        } else {
            theme::TEXT
        };
        bar.mark(canvas, y + height - MARK_HEIGHT, dot);
        if is_held {
            let (left, right) = bar.columns();
            let frame = Area::new(left - 3, y - 2, right - left + 6, height + 4);
            canvas.frame(frame, 3, 2, theme::TEXT);
        }
    }
}

/// Draws the step editor of a melody.
fn melody(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let clip = interface.clip();
    let top = i16::from(interface.top());
    let is_selected = |note: Note| notes::covers(note, interface.step());
    pages(
        canvas,
        interface,
        session,
        |number| ((top - i16::from(number.number())) * 8).clamp(0, 112),
        |note, _| theme::shade(theme::hue_of_pan(note.pan()), note.level()),
    );

    let height = i16::from(MELODY_ROWS) * MELODY_ROW_HEIGHT;
    let margin = Melody::MARGIN;
    if !canvas.is_full() && canvas.shows(STEPS_TOP - margin, height + 2 * margin) {
        let panel = interface.magnified_note(session).map(|note| {
            let row = i16::from(interface.top()) - i16::from(note.number.number());
            let y = STEPS_TOP + row * MELODY_ROW_HEIGHT;
            Panel::beside(
                note,
                (y, MELODY_ROW_HEIGHT - 1),
                (STEPS_TOP, 209),
                93,
                Look::Melody,
            )
        });
        rows::draw(canvas, (interface, session), &Melody { interface }, panel);
    }

    if !canvas.shows(MELODY_VALUES - 8, 16) || !canvas.begin_part(walk(session, clip)) {
        return;
    }
    let held = interface.held_notes().last();
    let held = held.and_then(|held| notes::get(session, held));
    let shown = held.or_else(|| session.clip(clip).notes().find(|note| is_selected(*note)));
    if let Some(note) = shown {
        let number = notes::number(note).map_or(0, NoteNumber::number);
        canvas.text(
            &SMALL,
            note_name(number).as_str(),
            (4, MELODY_VALUES),
            theme::SELECTED,
        );
        let columns = [36, 87, 141, 186];
        values(
            canvas,
            (interface, session),
            note,
            MELODY_VALUES,
            (columns, Squares::in_strip(61, 50, MELODY_VALUES)),
        );
    }
}

/// The step editor of a melody. The notes at the selected step have a frame.
#[derive(Clone, Copy, Debug)]
struct Melody<'interface> {
    interface: &'interface Interface,
}

impl Editor for Melody<'_> {
    const MARGIN: i16 = NOTE_FRAME;

    fn places(&self) -> impl Iterator<Item = (u8, i16, i16)> {
        let top = self.interface.top();
        (0..MELODY_ROWS).map(move |row| {
            let y = STEPS_TOP + i16::from(row) * MELODY_ROW_HEIGHT;
            (top.saturating_sub(row), y, MELODY_ROW_HEIGHT - 1)
        })
    }

    fn is_in_front(&self, bar: &Bar) -> bool {
        let time = notes::start_of(self.interface.step());
        bar.is_held || notes::start(bar.note) <= time && time < bar.end
    }

    fn row(&self, canvas: &mut Canvas<'_>, &Row { lane, y, height }: &Row, played: Option<u8>) {
        let number = lane.number();
        let is_lit = lane.bars().any(|bar| self.is_in_front(&bar));
        let is_black = root_of(number).is_black();
        let (lowest, highest) = self.interface.key_range();
        let key = match (is_lit, (lowest..=highest).contains(&number)) {
            (true, _) => theme::SELECTED,
            (false, true) => theme::WHITE_KEY,
            (false, false) => theme::FAR_WHITE_KEY,
        };
        canvas.rounded(Area::new(GAP, y, 23, height), KEY_RADIUS, key);
        if is_black && !is_lit {
            canvas.rounded(Area::new(GAP, y, 15, height), KEY_RADIUS, theme::BACKGROUND);
            canvas.rounded(Area::new(GAP, y, 14, height), KEY_RADIUS, theme::BLACK_KEY);
        }
        if number.is_multiple_of(12) {
            let name = note_name(number);
            text_around(canvas, name.as_str(), (16, y + height / 2), theme::INK);
        }
        let first = self.interface.page() * PAGE_STEPS;
        for step in 0..PAGE_STEPS {
            let back = if played == Some(first + step) {
                theme::PLAYED_STEP
            } else if first + step == self.interface.step().number() {
                theme::SELECTED_STEP
            } else if is_black {
                theme::BLACK_KEY_STEP
            } else if step / 4 % 2 == 1 {
                theme::OTHER_STEP
            } else {
                theme::STEP
            };
            canvas.fill(Area::new(column(step), y, STEP_WIDTH, height), back);
        }
    }

    fn note(&self, canvas: &mut Canvas<'_>, row: &Row, bar: Bar, _: Option<u8>) {
        let &Row { y, height, .. } = row;
        let is_selected = self.is_in_front(&bar);
        let bar = Place::new(bar, self.interface.page(), 0);
        let (left, right) = bar.columns();
        let area = Area::new(left, y, right - left, height);
        if is_selected {
            canvas.spend(FRAMED_NOTE_CYCLES);
            canvas.rounded(area.inset(-NOTE_FRAME), 3, theme::SELECTED);
            canvas.fill(area.inset(-1), theme::INK);
        }
        let hue = theme::hue_of_pan(bar.note.pan());
        bar.draw(canvas, y, height - MARK_HEIGHT - 1, hue);
        bar.mark(canvas, y + height - MARK_HEIGHT, theme::TEXT);
    }
}

/// Returns the note in the lowest octave with the name of this one.
fn root_of(number: u8) -> Root {
    Root::new(number % 12).unwrap_or(Root::C)
}

fn note_name(number: u8) -> Label {
    let octave = i16::from(number / 12) - 1;
    Label::new(format_args!("{}{octave}", root_of(number).name()))
}

/// Writes the values of a note that knobs 1 to 4 change, each from one of the columns
/// on. The row `y` is their middle. `squares` are those of the passes.
fn values(
    canvas: &mut Canvas<'_>,
    (interface, session): (&Interface, &Session),
    note: Note,
    y: i16,
    (columns, squares): ([i16; 4], Squares),
) {
    if !canvas.shows(y - 8, 16) {
        return;
    }
    let shades = theme::track(interface.track());
    let page = interface.value_page();
    let kind = Session::kind(interface.track());
    let Some(icons) = value_icons(note, page, kind) else {
        return passes::draw(
            canvas,
            (note, interface.shown_pass(session)),
            squares,
            theme::BACKGROUND,
            shades,
        );
    };
    for ((number, x), icon) in (0..4).zip(columns).zip(icons) {
        let has_effect = page != ValuePage::Rhythm || number != 3 || note.repeats().count() > 1;
        let colour = if has_effect { shades.full } else { shades.rest };
        canvas.icon(icon, (x, y - 7), colour);
        let label = value(note, page, number);
        let label = if is_pitch(kind, page, number) {
            Label::new(format_args!("{}st", label.as_str()))
        } else {
            label
        };
        canvas.text(&SMALL, label.as_str(), (x + 18, y), theme::TEXT);
    }
}

/// Returns whether a value of a note moves its pitch in semitones.
fn is_pitch(kind: TrackKind, page: ValuePage, number: u8) -> bool {
    (page, number) == (ValuePage::Sound, 2) && notes::furthest_pitch(kind).is_some()
}

/// Returns the icons of the four values of a note on a page, or `None` for the passes, which are
/// squares.
fn value_icons(note: Note, page: ValuePage, kind: TrackKind) -> Option<[&'static Icon; 4]> {
    Some(match page {
        ValuePage::Sound => [
            &shapes::LEVEL,
            &shapes::NOTE_PAN,
            if is_pitch(kind, page, 2) {
                &shapes::NOTE_PITCH
            } else {
                &shapes::ENGINE_VALUE
            },
            &shapes::CHANCE,
        ],
        ValuePage::Rhythm => [
            &shapes::MICRO_TIMING,
            &shapes::REPEATS,
            &shapes::CONDITION,
            match note.repeats().level() {
                RepeatLevel::Falls => &shapes::FALLING,
                RepeatLevel::Stays => &shapes::EVEN,
                RepeatLevel::Rises => &shapes::RISING,
            },
        ],
        ValuePage::Passes => return None,
    })
}

/// Returns the numbers of the passes of a set, with a line in place of each other one.
fn pass_numbers(passes: PassSet) -> Label {
    let digit = |(pass, digit): (u32, &'static str)| {
        if passes.contains(pass) { digit } else { "-" }
    };
    let digits = [(0, "1"), (1, "2"), (2, "3"), (3, "4")];
    let [first, second, third, fourth] = digits.map(digit);
    Label::new(format_args!("{first}{second}{third}{fourth}"))
}

fn value(note: Note, page: ValuePage, number: u8) -> Label {
    match (page, number) {
        (ValuePage::Sound, 0) => {
            let percent = u16::from(note.level().number()) * 100 / u16::from(Level::FULL.number());
            Label::new(format_args!("{percent}"))
        }
        (ValuePage::Sound, 1) => match i16::from(note.pan().number()) {
            0 => Label::new(format_args!("0")),
            pan @ 1.. => Label::new(format_args!("R{pan}")),
            pan => Label::new(format_args!("L{}", pan.unsigned_abs())),
        },
        (ValuePage::Sound, 2) => Label::new(format_args!(
            "{:+}",
            i16::from(note.engine_value().number())
        )),
        (ValuePage::Sound, _) => Label::new(format_args!("{}%", note.chance().number())),
        (ValuePage::Rhythm, 0) => Label::new(format_args!("{:+}", i16::from(note.micro_timing()))),
        (ValuePage::Rhythm, 1) => Label::new(format_args!("x{}", note.repeats().count())),
        (ValuePage::Rhythm, 2) => match note.condition() {
            Condition::Passes(passes) => pass_numbers(passes),
            Condition::Always => Label::new(format_args!("-")),
            Condition::Fill => Label::new(format_args!("F")),
            Condition::NotFill => Label::new(format_args!("!F")),
            Condition::FirstPass => Label::new(format_args!("1st")),
            Condition::NotFirstPass => Label::new(format_args!("!1st")),
            Condition::Cycle(cycle) => notes::passes(note).map_or_else(
                || Label::new(format_args!("{}:{}", cycle.pass(), cycle.passes())),
                pass_numbers,
            ),
        },
        (ValuePage::Rhythm | ValuePage::Passes, _) => Label::new(format_args!("")),
    }
}
