//! What each screen shows.

use core::fmt::{self, Write as _};

use vave_seq::{ClipId, ClipIndex, Condition, Level, Note, NoteNumber, TrackIndex};

use crate::{
    Control, Interface, Key, MixerRow, Screen, Send, Session, Time, TrackKind,
    canvas::{Area, Canvas, Colour, Icon, text_width},
    control::Place,
    interface::MELODY_ROWS,
    mixer::FULL,
    notes::{self, NotePlace, PAGE_STEPS, PAGES, STEP_PULSES, ValuePage},
    shapes,
    theme::{self, TrackShades},
};

const KIT_ICONS: [(&Icon, &Icon); 8] = [
    (&shapes::KICK, &shapes::LARGE_KICK),
    (&shapes::SNARE, &shapes::LARGE_SNARE),
    (&shapes::CLAP, &shapes::LARGE_CLAP),
    (&shapes::CLOSED, &shapes::LARGE_CLOSED),
    (&shapes::OPEN, &shapes::LARGE_OPEN),
    (&shapes::CYMBAL, &shapes::LARGE_CYMBAL),
    (&shapes::TOM, &shapes::LARGE_TOM),
    (&shapes::BELL, &shapes::LARGE_BELL),
];

/// The radius of the corners of a large panel, a clip, and a small shape.
const PANEL_RADIUS: i16 = 10;
const CLIP_RADIUS: i16 = 7;
const SMALL_RADIUS: i16 = 4;

/// The first row of the steps in a step editor.
const STEPS_TOP: i16 = 18;
const MELODY_ROW_HEIGHT: i16 = 14;

/// A short text that is made while drawing. Characters without a place are lost.
#[derive(Clone, Copy, Debug, Default)]
struct Label {
    bytes: [u8; 8],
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
    canvas.clear(theme::BACKGROUND);
    match interface.screen() {
        Screen::Overview => overview(canvas, interface, session, now),
        Screen::Mixer => mixer(canvas, interface, session),
        Screen::Effects => placeholder(canvas, Some(&shapes::EFFECTS)),
        Screen::Macros => placeholder(canvas, Some(&shapes::MACROS)),
        Screen::FirstFree | Screen::SecondFree => placeholder(canvas, None),
        Screen::Track => track(canvas, interface, session, now),
        Screen::Steps => match Session::kind(interface.track()) {
            TrackKind::Synthesizer => melody(canvas, interface, session),
            kind => hits(canvas, interface, session, kind),
        },
    }
}

fn placeholder(canvas: &mut Canvas<'_>, icon: Option<&Icon>) {
    canvas.frame(
        Area::new(72, 72, 96, 96),
        PANEL_RADIUS,
        2,
        theme::EMPTY_OUTLINE,
    );
    if let Some(icon) = icon {
        canvas.icon(icon, (120, 120), theme::PLACEHOLDER);
    }
}

const fn track_icon(kind: TrackKind) -> &'static Icon {
    match kind {
        TrackKind::Drums => &shapes::DRUM_TRACK,
        TrackKind::Sampler => &shapes::SAMPLER_TRACK,
        TrackKind::Synthesizer => &shapes::SYNTH_TRACK,
    }
}

fn overview(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    for track in TrackIndex::all() {
        let number = i16::from(track.number());
        let (x, y) = (number % 2 * 120, number / 2 * 120);
        if !canvas.shows(y, 120) {
            continue;
        }
        let colour = theme::track(track).full;
        canvas.rounded(
            Area::new(x + 1, y + 1, 118, 118),
            PANEL_RADIUS,
            theme::PANEL,
        );
        if track == interface.track() {
            let area = Area::new(x, y, 120, 120);
            canvas.frame(area, PANEL_RADIUS, 3, theme::SELECTED);
        }
        canvas.icon(track_icon(Session::kind(track)), (x + 9, y + 6), colour);
        let level = session.mixer().strip(track).value(MixerRow::Level);
        let bar = Area::new(x + 31, y + 10, 78, 6);
        canvas.rounded(bar, 3, theme::BAR);
        canvas.rounded(Area::new(bar.x, bar.y, 78 * level / FULL, 6), 3, colour);
        for clip in ClipIndex::all() {
            let place = i16::from(clip.number());
            let area = Area::new(x + 6 + place % 2 * 55, y + 23 + place / 2 * 46, 53, 44);
            if canvas.shows(area.y, area.height) {
                clip_square(canvas, session, ClipId::new(track, clip), area, now);
            }
        }
    }
}

fn clip_square(canvas: &mut Canvas<'_>, session: &Session, clip: ClipId, area: Area, now: Time) {
    let shades = theme::track(clip.track());
    let playhead = session.playhead(clip.track());
    let playhead = playhead.filter(|playhead| playhead.clip() == clip.clip());
    let is_waiting = session.waiting(clip.track()) == Some(clip.clip());
    if let Some(playhead) = playhead {
        let pulses = u32::from(session.clip(clip).settings().pulses());
        let whole = (playhead.pulse(), pulses);
        canvas.rounded(area, CLIP_RADIUS, shades.rest);
        canvas.frame_part(area, (CLIP_RADIUS, 3), theme::TEXT, whole);
        canvas.rounded(area.inset(3), CLIP_RADIUS - 3, theme::INK);
        canvas.rounded(area.inset(4), CLIP_RADIUS - 3, shades.full);
        small_notes(canvas, session, clip, area, theme::INK);
    } else if session.has_notes(clip) {
        let (back, front) = if is_waiting && now.is_blink_on() {
            (shades.waiting, shades.clip)
        } else {
            (shades.clip, shades.clip_notes)
        };
        canvas.rounded(area, CLIP_RADIUS, back);
        small_notes(canvas, session, clip, area, front);
    } else {
        canvas.rounded(area, CLIP_RADIUS, theme::BACKGROUND);
        canvas.frame(area, CLIP_RADIUS, 1, theme::EMPTY_OUTLINE);
    }
    if is_waiting {
        let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
        canvas.triangle((x - 12, y), 16, 28, theme::INK);
        canvas.triangle((x - 8, y), 10, 18, theme::TEXT);
    }
}

/// Draws the notes of a clip as small lines inside its square.
fn small_notes(
    canvas: &mut Canvas<'_>,
    session: &Session,
    clip: ClipId,
    area: Area,
    colour: Colour,
) {
    const WIDTH: i16 = 41;
    const HEIGHT: i16 = 32;
    let view = session.clip(clip);
    let numbers = || {
        let numbers = view.notes().filter_map(notes::number);
        numbers.map(|number| i16::from(number.number()))
    };
    let sounds = i16::from(Session::kind(clip.track()).sounds());
    let (top, rows) = if sounds == 0 {
        let highest = numbers().max().unwrap_or_default();
        let lowest = numbers().min().unwrap_or_default();
        (highest, (highest - lowest + 1).max(9))
    } else {
        (0, sounds)
    };
    let height = if rows <= 9 { 3 } else { 2 };
    let pulses = i32::from(view.settings().pulses());
    let column = |pulse: u16| {
        let column = (i32::from(pulse) * i32::from(WIDTH)).checked_div(pulses);
        i16::try_from(column.unwrap_or_default()).map_or(WIDTH, |column| column.min(WIDTH))
    };
    for note in view.notes() {
        let Some(number) = notes::number(note) else {
            continue;
        };
        let row = (top - i16::from(number.number())).abs().min(rows - 1);
        let y = area.y + 6 + row * (HEIGHT - height) / (rows - 1).max(1);
        let (left, right) = (column(notes::start(note)), column(notes::end(note)));
        let gap = i16::from(right - left > 2);
        let width = (right - left - gap).max(1);
        canvas.fill(Area::new(area.x + 6 + left, y, width, height), colour);
    }
}

fn mixer(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    for track in TrackIndex::all() {
        channel(canvas, session, track);
    }
    let selected = match interface.mixer_row() {
        MixerRow::Level => Area::new(0, 24, 240, 119),
        MixerRow::Pan => Area::new(0, 144, 240, 21),
        MixerRow::Delay => Area::new(0, 165, 240, 21),
        MixerRow::Reverb => Area::new(0, 186, 240, 21),
    };
    canvas.frame(selected, 6, 2, theme::SELECTED);
}

fn channel(canvas: &mut Canvas<'_>, session: &Session, track: TrackIndex) {
    const TOP: i16 = 33;
    const HEIGHT: i16 = 104;
    const BOTTOM: i16 = TOP + HEIGHT;
    let x = i16::from(track.number()) * 60;
    let strip = session.mixer().strip(track);
    let is_heard = session.mixer().is_heard(track);
    let shades = theme::track(track);
    let (colour, panel) = if is_heard {
        (shades.full, theme::PANEL)
    } else {
        (shades.silent, theme::QUIET_PANEL)
    };
    canvas.rounded(Area::new(x + 1, 0, 58, 240), PANEL_RADIUS, panel);
    canvas.icon(track_icon(Session::kind(track)), (x + 22, 5), colour);

    let y = BOTTOM - strip.value(MixerRow::Level) * (HEIGHT / 8) / (FULL / 8);
    canvas.rounded(
        Area::new(x + 14, TOP, 12, HEIGHT),
        SMALL_RADIUS,
        theme::BACKGROUND,
    );
    canvas.rounded(Area::new(x + 14, y, 12, BOTTOM - y), SMALL_RADIUS, colour);
    canvas.rounded(Area::new(x + 7, y - 5, 26, 11), SMALL_RADIUS, theme::INK);
    canvas.rounded(
        Area::new(x + 8, y - 4, 24, 9),
        SMALL_RADIUS,
        theme::SELECTED,
    );
    canvas.fill(Area::new(x + 10, y, 20, 1), theme::INK);

    let lit = i16::from(session.peak(track)) * 26 / FULL;
    for step in 0..26 {
        let colour = match (is_heard && step < lit, step + 1 == lit) {
            (true, true) => theme::TEXT,
            (true, false) => colour,
            (false, _) => theme::METER,
        };
        canvas.fill(Area::new(x + 40, BOTTOM - step * 4 - 3, 12, 3), colour);
    }

    pan_bar(canvas, strip.value(MixerRow::Pan), (x, 149), colour);
    for (icon, send, y) in [
        (&shapes::DELAY, Send::Delay, 170),
        (&shapes::REVERB, Send::Reverb, 191),
    ] {
        canvas.icon(icon, (x + 5, y), colour);
        canvas.rounded(Area::new(x + 23, y + 3, 32, 5), 2, theme::BACKGROUND);
        canvas.rounded(Area::new(x + 23, y + 3, strip.send(send) / 4, 5), 2, colour);
    }

    for (letter, is_on, x) in [("M", strip.is_muted, x + 5), ("S", strip.is_solo, x + 31)] {
        let area = Area::new(x, 210, 24, 24);
        let text = if is_on {
            canvas.rounded(area, 6, theme::TEXT);
            theme::INK
        } else {
            canvas.frame(area, 6, 1, theme::SWITCH_OUTLINE);
            theme::QUIET_TEXT
        };
        canvas.text(letter, (x + 8, 214), text);
    }
}

fn pan_bar(canvas: &mut Canvas<'_>, pan: i16, (x, y): (i16, i16), colour: Colour) {
    canvas.icon(&shapes::PAN, (x + 5, y), colour);
    canvas.rounded(Area::new(x + 23, y + 3, 32, 5), 2, theme::BACKGROUND);
    let middle = x + 38;
    let end = middle + pan * 15 / FULL;
    let (left, width) = (middle.min(end), (end - middle).abs() + 1);
    canvas.fill(Area::new(left, y + 3, width, 5), colour);
    canvas.fill(Area::new(middle, y, 1, 11), theme::PAN_CENTRE);
    canvas.rounded(Area::new(end - 1, y + 1, 3, 9), 1, colour);
}

/// Draws the sounds of a kit or a sampler, or the keyboard of a synthesizer.
fn track(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, now: Time) {
    let kind = Session::kind(interface.track());
    let shades = theme::track(interface.track());
    let sounds = i16::from(kind.sounds());
    if sounds == 0 {
        keyboard(canvas, interface, session, now, shades);
        return;
    }
    let height = 960 / sounds;
    for sound in 0..sounds {
        let (x, y) = (sound % 4 * 60, sound / 4 * height);
        if !canvas.shows(y, height) {
            continue;
        }
        let area = Area::new(x, y, 60, height).inset(1);
        canvas.rounded(area, PANEL_RADIUS, theme::PANEL);
        let text = if sound == i16::from(interface.sound()) {
            canvas.frame(area, PANEL_RADIUS, 3, theme::SELECTED);
            theme::SELECTED
        } else {
            theme::TEXT
        };
        let number = Label::new(format_args!("{}", sound + 1));
        let right = x + 52 - text_width(number.as_str());
        canvas.text(number.as_str(), (right, y + 6), text);
        let icons = usize::try_from(sound)
            .ok()
            .and_then(|sound| KIT_ICONS.get(sound));
        if kind == TrackKind::Drums
            && let Some((_, large)) = icons
        {
            canvas.icon(large, (x + 8, y + 42), shades.full);
        }
    }
}

fn keyboard(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    now: Time,
    shades: &TrackShades,
) {
    let lights = interface.lights(session, now);
    canvas.icon(track_icon(TrackKind::Synthesizer), (112, 28), shades.full);
    let colour = |key: Key, colour: Colour| {
        if lights.is_on(Control::Key(key)) {
            shades.full
        } else {
            colour
        }
    };
    let (mut whites, mut blacks) = (0, 0);
    while let Some(key) = Key::white(whites) {
        let area = Area::new(i16::from(whites) * 15, 80, 14, 100);
        canvas.rounded(area, SMALL_RADIUS, colour(key, theme::WHITE_KEY));
        whites += 1;
    }
    while let Some(key) = Key::black(blacks) {
        let before = Key::all().filter(|other| {
            other.number() < key.number() && matches!(other.place(), Place::White(_))
        });
        let before = i16::try_from(before.count()).unwrap_or_default();
        let area = Area::new(before * 15 - 6, 76, 11, 62);
        canvas.rounded(area, SMALL_RADIUS, theme::INK);
        let area = Area::new(area.x + 1, area.y, 9, 61);
        canvas.rounded(area, SMALL_RADIUS, colour(key, theme::BLACK_KEY));
        blacks += 1;
    }
    let (lowest, highest) = interface.key_range();
    let (lowest, highest) = (note_name(lowest), note_name(highest));
    canvas.text(lowest.as_str(), (2, 188), theme::TEXT);
    let right = 238 - text_width(highest.as_str());
    canvas.text(highest.as_str(), (right, 188), theme::TEXT);
}

/// Returns the column of a step of the page in view.
fn column(step: u8) -> i16 {
    let step = i16::from(step);
    25 + step * 13 + step / 4 * 2
}

/// Returns the step of a clip that plays now.
fn played_step(session: &Session, clip: ClipId) -> Option<u8> {
    let playhead = session.playhead(clip.track());
    let playhead = playhead.filter(|playhead| playhead.clip() == clip.clip())?;
    u8::try_from(playhead.pulse() / u32::from(STEP_PULSES)).ok()
}

/// Draws the four pages of a clip in small, with a frame around the one in view.
/// `look` returns the row of a note, from 0 to 8, and its colour.
fn pages(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    look: impl Fn(Note, NoteNumber) -> (i16, Colour),
) {
    if !canvas.shows(0, 15) {
        return;
    }
    let clip = interface.clip();
    let clip_steps = session.clip(clip).settings().steps().number();
    for page in 0..PAGES {
        let area = Area::new(i16::from(page) * 60, 0, 59, 15);
        let back = if page == interface.page() {
            theme::PAGE_IN_VIEW
        } else if page * PAGE_STEPS < clip_steps {
            theme::PANEL
        } else {
            theme::QUIET_PANEL
        };
        canvas.rounded(area, SMALL_RADIUS, back);
    }
    let place = |step: u16| {
        let step = i16::try_from(step).unwrap_or_default();
        step / 16 * 60 + 5 + step % 16 * 3 + step % 16 / 4
    };
    for note in session.clip(clip).notes() {
        let Some(number) = notes::number(note) else {
            continue;
        };
        let (row, colour) = look(note, number);
        let first = u16::from(note.step().number());
        let end = first + notes::steps(note);
        for step in first..end.min(64) {
            let width = if step + 1 == end { 2 } else { 3 };
            canvas.fill(Area::new(place(step), 3 + row, width, 1), colour);
        }
    }
    let area = Area::new(i16::from(interface.page()) * 60, 0, 59, 15);
    canvas.frame(area, SMALL_RADIUS, 1, theme::SELECTED);
    if let Some(step) = played_step(session, clip) {
        let x = place(step.into());
        canvas.fill(Area::new(x - 1, 0, 4, 15), theme::INK);
        canvas.fill(Area::new(x, 0, 2, 15), theme::TEXT);
    }
}

/// Draws the step editor of a clip whose rows are drum hits or chops.
fn hits(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, kind: TrackKind) {
    let clip = interface.clip();
    let selected = interface.sound();
    let held = interface.held_notes().last();
    if let Some(note) = held.and_then(|held| notes::get(session, held)) {
        values(canvas, interface, note, 0, 60);
    } else {
        let sounds_per_row = i16::from(kind.sounds() / 8).max(1);
        let colour = theme::track(clip.track()).full;
        pages(canvas, interface, session, |_, number| {
            let row = i16::from(number.number()) / sounds_per_row;
            let is_selected = number.number() == selected;
            (row, if is_selected { theme::SELECTED } else { colour })
        });
    }

    let is_shown = |sound: u8| {
        let mut numbers = session.clip(clip).notes().filter_map(notes::number);
        kind == TrackKind::Drums
            || sound == selected
            || numbers.any(|number| number.number() == sound)
    };
    let shown = (0..kind.sounds()).filter(|sound| is_shown(*sound));
    let others = i16::try_from(shown.clone().count()).unwrap_or(i16::MAX) - 1;
    let row_height = 182_i16
        .checked_div(others)
        .map_or(26, |height| height.min(26));
    let mut y = STEPS_TOP;
    for sound in shown {
        let height = if sound == selected { 40 } else { row_height };
        if canvas.shows(y - 1, height + 2) {
            hit_row(canvas, interface, session, sound, (y, height - 2));
        }
        y += height;
    }
}

fn hit_row(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    sound: u8,
    (y, height): (i16, i16),
) {
    let clip = interface.clip();
    let is_selected = sound == interface.sound();
    let colour = theme::track(clip.track()).full;
    let front = if is_selected {
        canvas.rounded(Area::new(0, y, 24, height), SMALL_RADIUS, theme::SELECTED);
        theme::INK
    } else {
        colour
    };
    if Session::kind(clip.track()) == TrackKind::Drums {
        if let Some((icon, _)) = KIT_ICONS.get(usize::from(sound)) {
            canvas.icon(icon, (1, y + (height - 22) / 2), front);
        }
    } else if height >= 11 {
        let number = Label::new(format_args!("{}", sound + 1));
        let x = 12 - text_width(number.as_str()) / 2;
        canvas.text(number.as_str(), (x, y + (height - 16) / 2), front);
    }
    let played = played_step(session, clip);
    let first = interface.page() * PAGE_STEPS;
    for step in 0..PAGE_STEPS {
        let back = if played == Some(first + step) {
            theme::PLAYED_STEP
        } else {
            match (is_selected, step / 4 % 2 == 1) {
                (true, true) => theme::SELECTED_ROW_OTHER_STEP,
                (true, false) => theme::SELECTED_ROW_STEP,
                (false, true) => theme::OTHER_STEP,
                (false, false) => theme::STEP,
            }
        };
        canvas.fill(Area::new(column(step), y, 12, height), back);
    }
    for note in session.clip(clip).notes() {
        let number = notes::number(note).map(NoteNumber::number);
        let step = note.step().number().checked_sub(first);
        let Some(step) = step.filter(|step| *step < PAGE_STEPS && number == Some(sound)) else {
            continue;
        };
        let colour = if played == Some(first + step) {
            theme::TEXT
        } else if is_selected {
            theme::SELECTED
        } else {
            colour
        };
        let level = i16::from(note.level().number());
        let bar = ((height - 1) * level / FULL).max(2);
        let x = column(step);
        canvas.fill(Area::new(x + 1, y + height - bar, 10, bar), colour);
        let is_held = |held: NotePlace| held.step == note.step() && held.number.number() == sound;
        if interface.held_notes().any(is_held) {
            canvas.frame(Area::new(x - 1, y - 1, 14, height + 2), 2, 2, theme::TEXT);
        }
    }
}

/// Draws the step editor of a melody.
fn melody(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let clip = interface.clip();
    let top = i16::from(interface.top());
    let is_selected = |note: Note| {
        let number = notes::number(note);
        let is_held = |held: NotePlace| held.step == note.step() && Some(held.number) == number;
        notes::covers(note, interface.step()) || interface.held_notes().any(is_held)
    };
    pages(canvas, interface, session, |note, number| {
        let below = top - i16::from(number.number());
        let colour = theme::note(note.level(), note.pan());
        ((below * 8 / 13).clamp(0, 8), colour)
    });

    for (row, y) in (0..MELODY_ROWS).zip((STEPS_TOP..).step_by(14)) {
        if canvas.shows(y, MELODY_ROW_HEIGHT) {
            let number = interface.top().saturating_sub(row);
            let mut notes = session.clip(clip).notes();
            let is_lit = notes.any(|note| {
                notes::number(note).map(NoteNumber::number) == Some(number) && is_selected(note)
            });
            melody_row(canvas, interface, session, (number, y), is_lit);
        }
    }
    let marker = column(interface.step().number() % PAGE_STEPS);
    canvas.rounded(Area::new(marker, 214, 12, 4), 2, theme::SELECTED);

    for is_drawn_selected in [false, true] {
        for note in session.clip(clip).notes() {
            if is_selected(note) == is_drawn_selected {
                melody_note(canvas, interface, note, is_drawn_selected);
            }
        }
    }

    let held = interface.held_notes().last();
    let held = held.and_then(|held| notes::get(session, held));
    let shown = held.or_else(|| session.clip(clip).notes().find(|note| is_selected(*note)));
    if let Some(note) = shown {
        let number = notes::number(note).map_or(0, NoteNumber::number);
        canvas.text(note_name(number).as_str(), (1, 221), theme::SELECTED);
        values(canvas, interface, note, 221, 50);
    }
}

fn melody_row(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    (number, y): (u8, i16),
    is_lit: bool,
) {
    let is_black = matches!(number % 12, 1 | 3 | 6 | 8 | 10);
    let (lowest, highest) = interface.key_range();
    let key = match (is_lit, (lowest..=highest).contains(&number)) {
        (true, _) => theme::SELECTED,
        (false, true) => theme::WHITE_KEY,
        (false, false) => theme::FAR_WHITE_KEY,
    };
    canvas.fill(Area::new(0, y, 23, 13), key);
    if is_black && !is_lit {
        canvas.fill(Area::new(0, y, 15, 13), theme::BLACK_KEY);
    }
    if number.is_multiple_of(12) {
        canvas.text(note_name(number).as_str(), (3, y - 2), theme::INK);
    }
    let played = played_step(session, interface.clip());
    let first = interface.page() * PAGE_STEPS;
    for step in 0..PAGE_STEPS {
        let back = if played == Some(first + step) {
            theme::PLAYED_STEP
        } else if first + step == interface.step().number() {
            theme::SELECTED_STEP
        } else if is_black {
            theme::BLACK_KEY_STEP
        } else if step / 4 % 2 == 1 {
            theme::OTHER_STEP
        } else {
            theme::STEP
        };
        canvas.fill(Area::new(column(step), y, 12, 13), back);
    }
}

fn melody_note(canvas: &mut Canvas<'_>, interface: &Interface, note: Note, is_selected: bool) {
    let Some(number) = notes::number(note) else {
        return;
    };
    let row = i16::from(interface.top()) - i16::from(number.number());
    let first = u16::from(interface.page() * PAGE_STEPS);
    let start = u16::from(note.step().number());
    let end = start + notes::steps(note);
    let page_end = first + u16::from(PAGE_STEPS);
    if !(0..i16::from(MELODY_ROWS)).contains(&row) || end <= first || start >= page_end {
        return;
    }
    let step = |step: u16| column(u8::try_from(step - first).unwrap_or_default());
    let (left, right) = (step(start.max(first)), step(end.min(page_end) - 1) + 12);
    let y = STEPS_TOP + row * MELODY_ROW_HEIGHT;
    let area = Area::new(left, y, right - left, 13);
    let colour = theme::note(note.level(), note.pan());
    if is_selected {
        canvas.fill(area.inset(-2), theme::SELECTED);
        canvas.fill(area, theme::INK);
        canvas.fill(area.inset(1), colour);
    } else {
        canvas.fill(area, colour);
    }
}

fn note_name(number: u8) -> Label {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let name = NAMES.get(usize::from(number % 12)).unwrap_or(&"");
    Label::new(format_args!("{name}{}", i16::from(number / 12) - 1))
}

/// Writes the values of a note that knobs 1 to 4 change, in columns that end at the
/// right edge.
fn values(canvas: &mut Canvas<'_>, interface: &Interface, note: Note, y: i16, width: i16) {
    if !canvas.shows(y, 17) {
        return;
    }
    let colour = theme::track(interface.track()).full;
    let page = interface.value_page();
    let columns = (240 - 4 * width..).step_by(width.unsigned_abs().into());
    for (number, x) in (0..4).zip(columns) {
        value_icon(canvas, page, number, (x, y + 1), colour);
        let label = value(note, page, number);
        canvas.text(label.as_str(), (x + 16, y), theme::TEXT);
    }
}

fn value_icon(
    canvas: &mut Canvas<'_>,
    page: ValuePage,
    number: u8,
    (x, y): (i16, i16),
    colour: Colour,
) {
    let bars: &[(i16, i16, i16, i16)] = match (page, number) {
        (ValuePage::Sound, 0) => &[(0, 10, 2, 4), (3, 7, 2, 7), (6, 4, 2, 10), (9, 1, 2, 13)],
        (ValuePage::Sound, 1) => {
            canvas.icon(&shapes::PAN, (x, y + 2), colour);
            &[]
        }
        (ValuePage::Sound, 2) => &[(0, 6, 13, 3), (5, 1, 3, 13)],
        (ValuePage::Sound, _) => {
            canvas.rounded(Area::new(x, y + 1, 13, 13), 3, colour);
            for (left, top) in [(2, 3), (8, 3), (2, 9), (8, 9)] {
                canvas.fill(Area::new(x + left, y + top, 3, 3), theme::INK);
            }
            &[]
        }
        (ValuePage::Rhythm, 0) => &[(6, 1, 2, 13), (0, 4, 4, 7), (10, 4, 4, 7)],
        (ValuePage::Rhythm, 1) => &[(0, 1, 3, 13), (5, 1, 3, 13), (10, 1, 3, 13)],
        (ValuePage::Rhythm, 2) => {
            canvas.frame(Area::new(x, y + 1, 13, 13), 6, 2, colour);
            &[]
        }
        (ValuePage::Rhythm, _) => &[(3, 1, 2, 13), (8, 1, 2, 13), (0, 4, 13, 2), (0, 9, 13, 2)],
    };
    for &(left, top, width, height) in bars {
        canvas.fill(Area::new(x + left, y + top, width, height), colour);
    }
}

fn value(note: Note, page: ValuePage, number: u8) -> Label {
    match (page, number) {
        (ValuePage::Sound, 0) => {
            let percent = u16::from(note.level().number()) * 100 / u16::from(Level::FULL.number());
            Label::new(format_args!("{percent}"))
        }
        (ValuePage::Sound, 1) => match note.pan().number() {
            0 => Label::new(format_args!("0")),
            pan @ 1.. => Label::new(format_args!("R{pan}")),
            pan => Label::new(format_args!("L{}", pan.unsigned_abs())),
        },
        (ValuePage::Sound, 2) => Label::new(format_args!("{:+}", note.engine_value().number())),
        (ValuePage::Sound, _) => Label::new(format_args!("{}%", note.chance().number())),
        (ValuePage::Rhythm, 0) => Label::new(format_args!("{:+}", note.micro_timing())),
        (ValuePage::Rhythm, 1) => Label::new(format_args!("x{}", note.repeats().count())),
        (ValuePage::Rhythm, 2) => match note.condition() {
            Condition::Always => Label::new(format_args!("-")),
            Condition::Fill => Label::new(format_args!("F")),
            Condition::NotFill => Label::new(format_args!("!F")),
            Condition::FirstPass => Label::new(format_args!("1st")),
            Condition::NotFirstPass => Label::new(format_args!("!1st")),
            Condition::Cycle(cycle) => {
                Label::new(format_args!("{}:{}", cycle.pass(), cycle.passes()))
            }
        },
        (ValuePage::Rhythm, _) => Label::new(format_args!("{:+}", note.fine_offset().number())),
    }
}
