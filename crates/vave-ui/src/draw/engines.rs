//! The screen that chooses the engine of a synthesizer.

use super::{
    CARD_SIZE, PANEL_RADIUS, card, card_place,
    plot::{CURVE_CYCLES, Plot, THIN_LINE, fraction, sine_of},
    sound::{QUIET_SHARE, disc},
};
use crate::{
    Interface,
    canvas::{Area, Canvas, Colour},
    interface::{ENGINE_IN_USE, ENGINES},
    theme,
};

/// Half of the width of a line, in sixteenths of a pixel.
const LINE: i16 = 24;

/// Draws a card for each engine. A white dot marks the one in use, and those that do not exist
/// yet are dim.
pub(super) fn draw(canvas: &mut Canvas<'_>, interface: &Interface) {
    let full = theme::track(interface.track()).full;
    for engine in 0..ENGINES {
        let (x, y) = card_place(engine);
        let area = Area::new(x, y, CARD_SIZE, CARD_SIZE);
        if !canvas.touches(area.inset(-2)) {
            continue;
        }
        let is_selected = engine == interface.engine();
        let exists = engine == ENGINE_IN_USE;
        let back = match (is_selected, exists) {
            (true, _) => theme::RAISED,
            (false, true) => theme::PANEL,
            (false, false) => theme::QUIET_PANEL,
        };
        let [front, white] = [full, theme::TEXT].map(|colour| {
            if exists {
                colour
            } else {
                back.mixed(colour, QUIET_SHARE)
            }
        });
        canvas.begin_part(0);
        card(canvas, area, PANEL_RADIUS, is_selected, back);
        if exists {
            disc(canvas, (x + 17, y + 17), 4, theme::TEXT);
        }
        let inside = Area::new(x + 13, y + 33, 88, 62);
        match engine {
            0 => curve(canvas, inside, (LINE, front), |place| {
                fraction(0.5 + 2.0 * place)
            }),
            1 => curve(canvas, inside, (LINE, front), |place| {
                let turns = 4.5 * place + 0.414 * sine_of(place);
                0.5 + 0.48 * sine_of(turns)
            }),
            2 => wavetable(canvas, inside, front, back),
            _ => string(canvas, inside, (front, white), back),
        }
    }
}

fn curve(
    canvas: &mut Canvas<'_>,
    area: Area,
    (half, colour): (i16, Colour),
    height: impl FnMut(f32) -> f32,
) {
    if canvas.touches(area.inset(-2)) && canvas.begin_part(CURVE_CYCLES) {
        Plot::new(area, 1, height).stroke(canvas, half, colour);
    }
}

/// Draws waves behind each other, which turn from a sine into a square.
fn wavetable(canvas: &mut Canvas<'_>, area: Area, front: Colour, back: Colour) {
    for (row, (squareness, share)) in [(1.0, 102), (0.667, 154), (0.333, 205), (0.0, 256)]
        .into_iter()
        .enumerate()
        .map(|(row, look)| (i16::try_from(row).unwrap_or_default(), look))
    {
        let wave = Area::new(area.x + 26 - 8 * row, area.y - 6 + 13 * row, 60, 26);
        if !canvas.touches(wave.inset(-2)) || !canvas.begin_part(CURVE_CYCLES) {
            continue;
        }
        let plot = Plot::new(wave, 1, |place| {
            let sine = sine_of(place);
            let square = (4.0 * sine).clamp(-1.0, 1.0);
            f32::midpoint(1.0, sine + squareness * (square - sine))
        });
        plot.fill(canvas, back);
        plot.stroke(canvas, LINE - 4, back.mixed(front, share));
    }
}

/// Draws a string that swings between two bars.
fn string(canvas: &mut Canvas<'_>, area: Area, (front, white): (Colour, Colour), back: Colour) {
    let swing = Area::new(area.x + 7, area.y + 9, 74, 44);
    let quiet = back.mixed(front, 128);
    for side in [0.5, -0.5] {
        curve(canvas, swing, (THIN_LINE + 4, quiet), |place| {
            0.5 + side * sine_of(0.5 * place)
        });
    }
    curve(canvas, swing, (LINE, front), |place| {
        0.5 + 0.25 * sine_of(place)
    });
    canvas.begin_part(0);
    for x in [area.x, area.x + 82] {
        canvas.rounded(Area::new(x, area.y + 8, 6, 46), 3, white);
    }
}
