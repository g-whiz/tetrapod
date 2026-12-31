//! The page with the tempo, the key, the mode, and the seed of the project, and the battery.

use vave_seq::{Key, Mode};

use super::{
    CARD_RADIUS, Label, PANEL_RADIUS,
    sound::{PANEL, VALUES_HEIGHT, VALUES_TOP, disc, value_card, value_text},
    text_around,
};
use crate::{
    Interface, Session, battery,
    canvas::{Area, Canvas, NARROW, SMALL},
    shapes, theme,
};

/// The left edge of the keys, their upper row, and the width of a white key with its gap.
const KEYS_LEFT: i16 = 15;
const KEYS_TOP: i16 = 42;
const WHITE_WIDTH: i16 = 30;
const WHITE_HEIGHT: i16 = 92;
const BLACK_SIZE: (i16, i16) = (20, 54);
/// The number of semitones in an octave.
const SEMITONES: u8 = 12;

/// Draws the page. The columns of the values belong to knobs 1 to 4.
pub(super) fn page(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    if canvas.shows(PANEL.y, PANEL.height) {
        canvas.rounded(PANEL, PANEL_RADIUS, theme::PANEL);
        battery::draw(canvas, (212, 24), interface.charge());
        octave(canvas, session.mode());
    }
    if canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        values(canvas, session);
    }
}

/// Draws an octave from C to B with a dot on each note of the mode. That of the key is yellow.
fn octave(canvas: &mut Canvas<'_>, (key, mode): (Key, Mode)) {
    let notes = mode.semitones();
    let dot = |semitone: u8| {
        let degree = (semitone + SEMITONES - key.semitones()) % SEMITONES;
        notes.contains(&degree).then_some(if degree == 0 {
            theme::SELECTED
        } else {
            theme::WATER_EDGE
        })
    };
    let is_black = |semitone: u8| Key::new(semitone).is_ok_and(Key::is_black);
    let whites = || (0..).zip((0..SEMITONES).filter(|semitone| !is_black(*semitone)));
    for (column, semitone) in whites() {
        let x = KEYS_LEFT + column * WHITE_WIDTH;
        let area = Area::new(x, KEYS_TOP, WHITE_WIDTH - 2, WHITE_HEIGHT);
        canvas.rounded(area, CARD_RADIUS, theme::WHITE_KEY);
        if let Some(colour) = dot(semitone) {
            disc(canvas, (x + 14, KEYS_TOP + WHITE_HEIGHT - 17), 9, colour);
        }
    }
    let (width, height) = BLACK_SIZE;
    for (column, semitone) in whites().map(|(column, semitone)| (column, semitone + 1)) {
        if !is_black(semitone) {
            continue;
        }
        let middle = KEYS_LEFT + (column + 1) * WHITE_WIDTH - 1;
        let area = Area::new(middle - width / 2, KEYS_TOP, width, height);
        canvas.rounded(area, 4, theme::BACKGROUND);
        if let Some(colour) = dot(semitone) {
            disc(canvas, (middle, KEYS_TOP + height - 13), 7, colour);
        }
    }
}

fn values(canvas: &mut Canvas<'_>, session: &Session) {
    canvas.begin_part(0);
    let (key, mode) = session.mode();
    let area = value_card(canvas, 0, theme::PANEL);
    canvas.icon(&shapes::TIME, (area.x + 16, area.y + 7), theme::WATER_EDGE);
    let tempo = session.tempo().hundredths();
    let label = if tempo.is_multiple_of(100) {
        Label::new(format_args!("{}", tempo / 100))
    } else {
        Label::new(format_args!("{}.{:02}", tempo / 100, tempo % 100))
    };
    value_text(canvas, area, (label.as_str(), "BPM"), theme::TEXT);
    let area = value_card(canvas, 1, theme::PANEL);
    canvas.icon(&shapes::NOTE, (area.x + 16, area.y + 7), theme::WATER_EDGE);
    value_text(canvas, area, (key.name(), ""), theme::TEXT);
    let area = value_card(canvas, 2, theme::PANEL);
    mode_name(canvas, area, mode);
    let area = value_card(canvas, 3, theme::PANEL);
    let seed = session.seed();
    die(canvas, (area.x + area.width / 2, area.y + 19), seed);
    let label = Label::new(format_args!("{seed}"));
    value_text(canvas, area, (label.as_str(), ""), theme::TEXT);
}

/// Draws a mode as a stair whose steps are as wide as those of the mode, and its name with each
/// word on a line of its own.
fn mode_name(canvas: &mut Canvas<'_>, area: Area, mode: Mode) {
    /// The width of a semitone, and that of the stair, which spans an octave.
    const SEMITONE: i16 = 3;
    const WIDTH: i16 = SEMITONE * SEMITONES as i16 - 1;
    let middle = area.x + area.width / 2;
    let (first, second) = mode.name().split_once(' ').unwrap_or((mode.name(), ""));
    let y = area.y + if second.is_empty() { 50 } else { 43 };
    let notes = mode.semitones();
    let last = i16::try_from(notes.len()).map_or(1, |count| (count - 1).max(1));
    let ends = notes.iter().skip(1).chain(&[SEMITONES]);
    for (number, (start, end)) in (0..).zip(notes.iter().zip(ends)) {
        let height = 4 + 16 * number / last;
        let x = middle - WIDTH / 2 + SEMITONE * i16::from(*start);
        let width = SEMITONE * i16::from(end - start) - 1;
        canvas.fill(
            Area::new(x, area.y + 29 - height, width, height),
            theme::WATER_EDGE,
        );
    }
    for (word, y) in [(first, y), (second, y + 17)] {
        if SMALL.width(word) > area.width - 4 {
            canvas.text(
                &NARROW,
                word,
                (middle - NARROW.width(word) / 2, y),
                theme::TEXT,
            );
        } else {
            text_around(canvas, word, (middle, y), theme::TEXT);
        }
    }
}

/// Draws a die, which shows another face for each neighbour of a seed.
fn die(canvas: &mut Canvas<'_>, (x, y): (i16, i16), seed: u32) {
    canvas.rounded(Area::new(x - 13, y - 13, 26, 26), 6, theme::WATER_EDGE);
    let face = seed % 6 + 1;
    let mut pip =
        |column: i16, row: i16| disc(canvas, (x + 7 * column, y + 7 * row), 2, theme::INK);
    if !face.is_multiple_of(2) {
        pip(0, 0);
    }
    if face > 1 {
        pip(-1, -1);
        pip(1, 1);
    }
    if face > 3 {
        pip(1, -1);
        pip(-1, 1);
    }
    if face == 6 {
        pip(-1, 0);
        pip(1, 0);
    }
}
