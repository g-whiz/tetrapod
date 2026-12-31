//! The macros of an armed track at the lower edge of the overview.

use vave_mod::{Amount, MacroIndex, Source};
use vave_seq::TrackIndex;

use super::{
    COLUMN, COLUMN_WIDTH, GAP, Label,
    modulators::{badge, icon_of},
};
use crate::{
    Interface, Session, breakwater,
    canvas::{Area, Canvas, Colour, SMALL},
    modulators::{Connection, SelectedConnection, percent_of},
    theme,
};

/// The middle row of what stands there.
const MIDDLE: i16 = 230;
const BAR_HEIGHT: i16 = 8;
/// The height of the place of a free macro, and the length and the width of its plus.
const FREE_HEIGHT: i16 = 16;
const PLUS: (i16, i16) = (8, 2);
/// The first column of the icons of what a macro moves, and the distance from one to the next.
const TARGETS_LEFT: i16 = 78;
const TARGET_WIDTH: i16 = 39;
/// The number of icons that fit, and that beside the number of the others.
const MOST_TARGETS: usize = 4;
const TARGETS_BESIDE_NUMBER: usize = 3;

/// Draws a bar for each macro, or the macro that turns with what it moves.
pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    track: TrackIndex,
) {
    if !canvas.shows(breakwater::TOP, 240 - breakwater::TOP) {
        return;
    }
    if let Some(number) = interface.turned_macro() {
        turned(canvas, session, track, number);
        return;
    }
    let modulators = session.modulation().track(track);
    for (column, number) in (0..).zip(MacroIndex::all()) {
        let x = GAP + column * COLUMN;
        if modulators.count(Source::Macro(number)) == 0 {
            free(canvas, x);
            continue;
        }
        let colour = theme::track(track).full;
        let area = Area::new(x, MIDDLE - BAR_HEIGHT / 2, COLUMN_WIDTH, BAR_HEIGHT);
        canvas.rounded(area, BAR_HEIGHT / 2, theme::RAISED);
        let percent = percent_of(modulators.macro_value(number));
        if percent > 0 {
            let width = (COLUMN_WIDTH * percent / 100).max(BAR_HEIGHT);
            canvas.rounded(Area { width, ..area }, BAR_HEIGHT / 2, colour);
        }
    }
}

/// Draws the place of a macro that moves nothing.
fn free(canvas: &mut Canvas<'_>, x: i16) {
    let area = Area::new(x, MIDDLE - FREE_HEIGHT / 2, COLUMN_WIDTH, FREE_HEIGHT);
    canvas.frame(area, FREE_HEIGHT / 2, 1, theme::EMPTY_OUTLINE);
    let (length, width) = PLUS;
    let middle = x + COLUMN_WIDTH / 2;
    for (width, height) in [(length, width), (width, length)] {
        let bar = Area::new(middle - width / 2, MIDDLE - height / 2, width, height);
        canvas.fill(bar, theme::OUTSIDE);
    }
}

/// Draws the badge and the value of a macro, and an icon with an arrow for each parameter that it
/// moves. If not all of them fit, the number of the others follows.
fn turned(canvas: &mut Canvas<'_>, session: &Session, track: TrackIndex, number: MacroIndex) {
    let modulators = session.modulation().track(track);
    let source = Source::Macro(number);
    badge(canvas, (GAP, MIDDLE - 9), source, theme::SELECTED);
    let value = Label::new(format_args!(
        "{}%",
        percent_of(modulators.macro_value(number))
    ));
    canvas.text(&SMALL, value.as_str(), (GAP + 26, MIDDLE), theme::TEXT);
    let count = modulators.count(source);
    let shown = if count > MOST_TARGETS {
        TARGETS_BESIDE_NUMBER
    } else {
        count
    };
    let connections = modulators.connections(source, SelectedConnection::default());
    let mut x = TARGETS_LEFT;
    for connection in connections.take(shown) {
        target(canvas, (session, track), connection, x);
        x += TARGET_WIDTH;
    }
    if count > shown {
        let others = i16::try_from(count - shown).unwrap_or_default();
        let others = Label::new(format_args!("+{others}"));
        canvas.text(&SMALL, others.as_str(), (x, MIDDLE), theme::QUIET_TEXT);
    }
}

fn target(
    canvas: &mut Canvas<'_>,
    (session, track): (&Session, TrackIndex),
    connection: Connection,
    x: i16,
) {
    let Some(icon) = icon_of(session, track, connection.destination) else {
        return;
    };
    let colour = theme::track(track).full;
    canvas.icon(icon, (x, MIDDLE - 11), colour);
    arrow(
        canvas,
        x + 25,
        connection.amount >= Amount::ZERO,
        theme::TEXT,
    );
}

/// Draws an arrow that points up or down.
fn arrow(canvas: &mut Canvas<'_>, x: i16, points_up: bool, colour: Colour) {
    const HALF: i16 = 4;
    for row in 0..=HALF {
        let y = if points_up { row } else { HALF - row };
        let line = Area::new(x + HALF - row, MIDDLE - HALF / 2 + y, 2 * row + 1, 1);
        canvas.fill(line, colour);
    }
}
