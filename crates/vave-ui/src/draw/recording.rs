//! The page with the settings of a recording: how its notes snap, the count-in, and the clicks.

use vave_seq::RecordQuantization;

use super::{
    PANEL_RADIUS,
    sound::{PANEL, VALUES_HEIGHT, VALUES_TOP, disc, value_card, value_text},
};
use crate::{
    Session,
    canvas::{Area, Canvas},
    shapes, theme,
};

/// The left edge of the count-in, the width of a beat, and the number of beats in a bar.
const LEFT: i16 = 20;
const BEAT: i16 = 25;
const BEATS: i16 = 4;
/// The left edge of the clip, which begins on the beat after the count-in.
const CLIP_LEFT: i16 = LEFT + BEATS * BEAT;
/// The row of the clicks, and the first row of the clip below.
const CLICKS: i16 = 44;
const CLIP_TOP: i16 = 66;
const CLIP_HEIGHT: i16 = 60;
/// The played notes: the beat, how far beside it the user played, and the row in the clip.
const NOTES: [(i16, i16, i16); 4] = [(0, 5, 42), (1, -6, 27), (2, 7, 34), (3, -4, 12)];

/// Draws the bar before a take and its first bar as they will be. The columns of the values
/// belong to knobs 1 to 3.
pub(super) fn page(canvas: &mut Canvas<'_>, session: &Session) {
    let settings = session.record_settings();
    let snaps = settings.quantization() == RecordQuantization::Step;
    if canvas.shows(PANEL.y, PANEL.height) {
        canvas.rounded(PANEL, PANEL_RADIUS, theme::PANEL);
        clicks(canvas, LEFT, settings.has_count_in());
        clicks(canvas, CLIP_LEFT, settings.has_metronome());
        clip(canvas, snaps);
    }
    if canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        canvas.begin_part(0);
        let columns = [
            (&shapes::NOTE, if snaps { "Grid" } else { "Free" }, "NOTES"),
            (&shapes::TIME, on_or_off(settings.has_count_in()), "COUNT"),
            (
                &shapes::SOUND_LEVEL,
                on_or_off(settings.has_metronome()),
                "CLICKS",
            ),
        ];
        for (column, (icon, value, name)) in (0..).zip(columns) {
            let area = value_card(canvas, column, theme::PANEL);
            canvas.icon(icon, (area.x + 16, area.y + 7), theme::WATER_EDGE);
            value_text(canvas, area, (value, name), theme::TEXT);
        }
    }
}

const fn on_or_off(is_on: bool) -> &'static str {
    if is_on { "On" } else { "Off" }
}

/// Draws the clicks of a bar, or a small mark on each beat without one. The first click is
/// higher, so it is larger.
fn clicks(canvas: &mut Canvas<'_>, left: i16, are_heard: bool) {
    for beat in 0..BEATS {
        let place = (left + beat * BEAT, CLICKS);
        match (are_heard, beat) {
            (true, 0) => disc(canvas, place, 9, theme::WATER_EDGE),
            (true, _) => disc(canvas, place, 6, theme::WATER_EDGE),
            (false, _) => disc(canvas, place, 2, theme::QUIET_TEXT),
        }
    }
}

/// Draws the first bar of the take with a line on each beat.
fn clip(canvas: &mut Canvas<'_>, snaps: bool) {
    let area = Area::new(CLIP_LEFT - 8, CLIP_TOP, BEATS * BEAT + 10, CLIP_HEIGHT);
    canvas.rounded(area, 4, theme::RAISED);
    for beat in 0..BEATS {
        let line = Area::new(CLIP_LEFT + beat * BEAT, CLIP_TOP, 1, CLIP_HEIGHT);
        canvas.fill(line, theme::QUIET_TEXT);
    }
    for (beat, distance, row) in NOTES {
        let x = CLIP_LEFT + beat * BEAT + if snaps { 0 } else { distance };
        let note = Area::new(x, CLIP_TOP + row, 14, 8);
        canvas.rounded(note, 3, theme::TEXT);
    }
}
