//! The signs that show for a short time over any screen: a write, a project that failed, the beats of a
//! count-in, and a recorded note without a place.

use super::{CLIP_RADIUS, PANEL_RADIUS, answer, crossed_disk, disk, text_around};
use crate::{
    canvas::{Area, Canvas, LARGE},
    interface::Sign,
    shapes, theme,
};

/// The area of a sign, and the part around it that sets it apart from the screen.
const AREA: Area = answer(66);
const EDGE: i16 = 4;

/// Returns the first row of a sign and the one after its last.
pub(crate) const fn sign_rows() -> (i16, i16) {
    (AREA.y - EDGE, AREA.y + AREA.height + EDGE)
}

pub(super) fn draw(canvas: &mut Canvas<'_>, sign: Sign) {
    let (first, end) = sign_rows();
    if !canvas.shows(first, end - first) {
        return;
    }
    canvas.begin_part(0);
    let colour = match sign {
        Sign::Write => theme::SAVE,
        Sign::Failure | Sign::Lost(_) => theme::DISCARD,
        Sign::CountIn(_) => theme::RAISED,
    };
    canvas.rounded(AREA.inset(-EDGE), PANEL_RADIUS + EDGE, theme::BACKGROUND);
    canvas.rounded(AREA, PANEL_RADIUS, colour);
    match sign {
        Sign::Write => disk(canvas, AREA),
        Sign::Failure => crossed_disk(canvas, AREA),
        Sign::CountIn(beats) => digit(canvas, beats),
        Sign::Lost(full) => {
            let middle = AREA.x + AREA.width / 2;
            canvas.icon(&shapes::NOTE, (middle - 10, AREA.y + 14), theme::TEXT);
            let x = middle - LARGE.width(full) / 2;
            canvas.text(&LARGE, full, (x, AREA.y + 56), theme::TEXT);
            text_around(canvas, "FULL", (middle, AREA.y + 82), theme::TEXT);
        }
    }
}

/// Draws a number from 1 to 4 with bars, which are larger than any font of the interface.
fn digit(canvas: &mut Canvas<'_>, number: u8) {
    const BAR: i16 = 11;
    const WIDTH: i16 = 44;
    const HALF: i16 = 33;
    let x = AREA.x + (AREA.width - WIDTH) / 2;
    let y = AREA.y + (AREA.height - 2 * HALF - BAR) / 2;
    let across = |row: i16| Area::new(x, y + row * HALF, WIDTH, BAR);
    let down = |column: i16, row: i16| {
        let x = x + column * (WIDTH - BAR) / 2;
        Area::new(x, y + row * HALF, BAR, HALF + BAR)
    };
    let bars: &[Area] = match number {
        1 => &[down(1, 0), down(1, 1)],
        2 => &[across(0), down(2, 0), across(1), down(0, 1), across(2)],
        3 => &[across(0), down(2, 0), across(1), down(2, 1), across(2)],
        _ => &[down(0, 0), across(1), down(2, 0), down(2, 1)],
    };
    for bar in bars {
        canvas.rounded(*bar, CLIP_RADIUS - 2, theme::TEXT);
    }
}
