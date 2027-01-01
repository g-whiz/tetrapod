//! The three pages with all values of a note.

use vave_seq::{Balance, Level, Note, RepeatLevel};

use super::{
    CARD_RADIUS, COLUMN, COLUMN_WIDTH, GAP, Label, PANEL_RADIUS, is_pitch,
    note::{of_same_number, spend_search},
    passes::{self, Squares},
    sound::{self, VALUES_HEIGHT, VALUES_TOP},
    value, value_icons,
};
use crate::{
    Interface, Session, TrackKind,
    canvas::{Area, Canvas, Colour},
    notes::{self, Lane, NotePlace, PAGE_STEPS, STEP_PULSES, ValuePage},
    theme::{self, TrackShades},
};

/// The panel above the values, and the rows of the pictures in it.
const PANEL: Area = Area::new(GAP, 26, 232, 114);
/// The height of the panels of the passes, which reach to the end of the values.
const PASSES_HEIGHT: i16 = VALUES_TOP + VALUES_HEIGHT - PANEL.y;
const SQUARES: Squares = Squares::on_page(
    PANEL.x + COLUMN_WIDTH / 2,
    COLUMN,
    PANEL.y + PASSES_HEIGHT / 2,
);
const PICTURE_TOP: i16 = 38;
const PICTURE_HEIGHT: i16 = 90;

/// Draws the page in view for a note.
pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    place: NotePlace,
) {
    spend_search(canvas, session, place.clip);
    let mut lane = Lane::new(place.number.number(), place.step.number() / PAGE_STEPS);
    lane.hold(place);
    of_same_number(session, place).for_each(|note| lane.add(note));
    let Some(note) = lane.bars().find(|bar| bar.is_held).map(|bar| bar.note) else {
        return;
    };
    let shades = theme::track(place.clip.track());
    let colour = shades.full;
    row(canvas, &lane, colour);
    let page = interface.value_page();
    let kind = Session::kind(place.clip.track());
    match page {
        ValuePage::Sound if begins_panel(canvas) => values(canvas, note, kind, colour),
        ValuePage::Rhythm if begins_panel(canvas) => repeats(canvas, note, colour),
        ValuePage::Sound | ValuePage::Rhythm => {}
        ValuePage::Passes => {
            pass_panels(canvas, (note, interface.shown_pass(session)), shades);
        }
    }
    cards(canvas, note, (kind, page), colour);
    sound::marks(canvas, page as u8, ValuePage::ALL.len());
    spend_search(canvas, session, place.clip);
}

/// Returns whether the panel above the values lies on the canvas and is still to be drawn.
fn begins_panel(canvas: &mut Canvas<'_>) -> bool {
    canvas.shows(PANEL.y, PANEL.height) && canvas.begin_part(0)
}

/// Returns the first row of the line below the pass that plays, and the one after its last.
pub(crate) const fn pass_line_rows() -> (i16, i16) {
    SQUARES.line_rows()
}

/// Draws a panel for each pass, with its square above its knob.
fn pass_panels(canvas: &mut Canvas<'_>, note: (Note, Option<u8>), shades: &TrackShades) {
    if !canvas.shows(PANEL.y, PASSES_HEIGHT) || !canvas.begin_part(0) {
        return;
    }
    for number in 0..4 {
        let left = PANEL.x + number * COLUMN;
        let panel = Area::new(left, PANEL.y, COLUMN_WIDTH, PASSES_HEIGHT);
        canvas.rounded(panel, CARD_RADIUS, theme::PANEL);
    }
    passes::draw(canvas, note, SQUARES, theme::PANEL, shades);
}

/// Draws the 16 steps of the row around the note, which is yellow.
fn row(canvas: &mut Canvas<'_>, lane: &Lane, colour: Colour) {
    const TOP: i16 = 4;
    const HEIGHT: i16 = 16;
    const DISTANCE: i16 = 14;
    if !canvas.shows(TOP, HEIGHT) || !canvas.begin_part(0) {
        return;
    }
    let column = |step: i16| 5 + step * DISTANCE + step / 4 * 2;
    for step in 0..i16::from(PAGE_STEPS) {
        let back = if step / 4 % 2 == 1 {
            theme::OTHER_STEP
        } else {
            theme::STEP
        };
        canvas.rounded(Area::new(column(step), TOP, 13, HEIGHT), 2, back);
    }
    for bar in lane.bars() {
        let first = notes::start(bar.note).saturating_sub(lane.first());
        let end = bar.end.saturating_sub(lane.first()).div_ceil(STEP_PULSES);
        let steps = first / STEP_PULSES..end.min(PAGE_STEPS.into());
        let hue = if bar.is_held {
            theme::SELECTED
        } else {
            theme::BACKGROUND.mixed(colour, 160)
        };
        let ends =
            i16::try_from(steps.start).and_then(|first| Ok((first, i16::try_from(steps.end)?)));
        if let Ok((first, end)) = ends {
            let left = column(first) + 1;
            let width = column(end - 1) + 12 - left;
            canvas.rounded(Area::new(left, TOP + 1, width, HEIGHT - 2), 2, hue);
        }
    }
}

/// Draws the level, the pan, the value of the instrument, and the chance, each above its knob.
fn values(canvas: &mut Canvas<'_>, note: Note, kind: TrackKind, colour: Colour) {
    const BAR: i16 = 14;
    let left = |number: i16| PANEL.x + number * COLUMN;
    let middle = |number: i16| left(number) + COLUMN_WIDTH / 2;
    for number in 0..4 {
        let panel = Area::new(left(number), PANEL.y, COLUMN_WIDTH, PANEL.height);
        canvas.rounded(panel, CARD_RADIUS, theme::PANEL);
    }
    let bar =
        |number: i16, y: i16, height: i16| Area::new(middle(number) - BAR / 2, y, BAR, height);
    let end = PICTURE_TOP + PICTURE_HEIGHT;
    let centre = PICTURE_TOP + PICTURE_HEIGHT / 2;

    let level = rows_of(note.level());
    canvas.rounded(bar(0, PICTURE_TOP, PICTURE_HEIGHT), 5, theme::RAISED);
    canvas.rounded(bar(0, end - level, level), 5, colour);

    let guide = theme::PANEL.mixed(theme::QUIET_TEXT, 180);
    canvas.fill(
        Area::new(middle(1), PICTURE_TOP + 12, 1, PICTURE_HEIGHT - 24),
        guide,
    );
    canvas.rounded(Area::new(left(1) + 6, centre - 2, 43, 4), 2, theme::RAISED);
    let pan = i16::from(note.pan().number()) * 20 / 64;
    canvas.rounded(
        Area::new(middle(1) + pan - 6, centre - 6, 13, 13),
        6,
        theme::TEXT,
    );

    canvas.rounded(bar(2, PICTURE_TOP, PICTURE_HEIGHT), 5, theme::RAISED);
    let furthest = if let Some(furthest) = notes::furthest_pitch(kind) {
        for octave in [-2, -1, 1, 2] {
            let y = centre - octave * 12 * (PICTURE_HEIGHT / 2) / furthest;
            canvas.fill(Area::new(middle(2) - 13, y, 27, 1), guide);
        }
        furthest
    } else {
        i16::from(Balance::MAX.number())
    };
    let value = i16::from(note.engine_value().number()).clamp(-furthest, furthest);
    let value = value * (PICTURE_HEIGHT / 2) / furthest;
    canvas.rounded(bar(2, centre - value.max(0), value.abs()), 2, colour);
    canvas.fill(Area::new(middle(2) - 13, centre - 1, 27, 2), theme::TEXT);

    let chance = i16::from(note.chance().number());
    for dot in 0..10 {
        let (x, y) = (middle(3) - 10 + dot % 2 * 20, end - 8 - dot / 2 * 18);
        let hue = match chance - dot * 10 {
            10.. => colour,
            1.. => theme::RAISED.mixed(colour, 128),
            _ => theme::RAISED,
        };
        canvas.rounded(Area::new(x - 6, y - 6, 13, 13), 6, hue);
    }
}

/// Returns the rows of a bar for a level.
fn rows_of(level: Level) -> i16 {
    let full = i16::from(Level::FULL.number());
    (i16::from(level.number()) * PICTURE_HEIGHT / full).max(3)
}

/// Draws a bar for each repeat between the start and the end of the note, which two lines
/// mark. An arrow shows how much earlier or later the note plays.
fn repeats(canvas: &mut Canvas<'_>, note: Note, colour: Colour) {
    /// The columns of the note. An early or late one needs the room beside them.
    const LEFT: i16 = 52;
    const WIDTH: i16 = 136;
    const ARROW: i16 = PICTURE_TOP - 1;
    canvas.rounded(PANEL, PANEL_RADIUS, theme::PANEL);
    let end = PICTURE_TOP + PICTURE_HEIGHT;
    let guide = theme::PANEL.mixed(theme::QUIET_TEXT, 220);
    for x in [LEFT, LEFT + WIDTH] {
        canvas.fill(
            Area::new(x - 1, PICTURE_TOP - 5, 2, PICTURE_HEIGHT + 10),
            guide,
        );
    }
    canvas.fill(Area::new(LEFT, end, WIDTH, 1), theme::RAISED);

    let columns = |pulses: i32| {
        let length = i32::from(note.length().number().max(STEP_PULSES));
        i16::try_from(pulses * i32::from(WIDTH) / length).unwrap_or_default()
    };
    let shift = columns(notes::shift(note));
    let repeats = note.repeats();
    let count = i16::from(repeats.count());
    let width = (WIDTH / count - 4).min(11);
    for (number, index) in (0..count).zip(0..) {
        let height = rows_of(repeats.level_of(index, note.level())) * 7 / 8;
        let x = LEFT + shift + number * WIDTH / count + 1;
        canvas.rounded(Area::new(x, end - height, width, height), 3, colour);
    }

    if shift != 0 {
        let tip = LEFT + shift;
        let line = Area::new(LEFT.min(tip), ARROW - 1, shift.abs(), 2);
        canvas.fill(line, theme::TEXT);
        for back in 0..5.min(shift.abs()) {
            let x = tip - shift.signum() * back - i16::from(shift > 0);
            canvas.fill(Area::new(x, ARROW - 1 - back, 1, 2 * back + 2), theme::TEXT);
        }
    }
}

/// Draws a card for each knob with its value.
fn cards(
    canvas: &mut Canvas<'_>,
    note: Note,
    (kind, page): (TrackKind, ValuePage),
    colour: Colour,
) {
    if !canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        return;
    }
    let Some(icons) = value_icons(note, page, kind) else {
        return;
    };
    canvas.begin_part(0);
    for (number, icon) in (0..4).zip(icons) {
        let column = i16::from(number);
        if (page, number) == (ValuePage::Rhythm, 3) {
            course(canvas, note, column, colour);
            continue;
        }
        let (label, unit) = if (page, number) == (ValuePage::Sound, 3) {
            (Label::new(format_args!("{}", note.chance().number())), "%")
        } else if is_pitch(kind, page, number) {
            (value(note, page, number), "st")
        } else {
            (value(note, page, number), "")
        };
        let area = sound::value_card(canvas, column, theme::PANEL);
        canvas.icon(icon, (area.x + 20, area.y + 9), colour);
        sound::value_text(canvas, area, (label.as_str(), unit), theme::TEXT);
    }
}

/// Draws the course of the level of the repeats, which is dim for a single one.
fn course(canvas: &mut Canvas<'_>, note: Note, column: i16, colour: Colour) {
    let back = theme::PANEL;
    let area = sound::value_card(canvas, column, back);
    let hue = if note.repeats().count() > 1 {
        colour
    } else {
        back.mixed(colour, sound::QUIET_SHARE)
    };
    let heights = match note.repeats().level() {
        RepeatLevel::Falls => [28, 21, 14, 7],
        RepeatLevel::Stays => [18; 4],
        RepeatLevel::Rises => [7, 14, 21, 28],
    };
    for (number, height) in (0..).zip(heights) {
        let x = area.x + 14 + number * 8;
        canvas.rounded(Area::new(x, area.y + 51 - height, 4, height), 2, hue);
    }
}
