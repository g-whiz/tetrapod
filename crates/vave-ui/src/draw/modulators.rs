//! The screens of the modulators, and the marks of what they move.

use vave_mod::{
    Amount, ModulatorCurve, ModulatorKind, ModulatorPosition, Norm, SLOTS, STEPS, SlotIndex,
};
use vave_seq::TrackIndex;

use super::{
    CARD_RADIUS, CARD_SIZE, COLUMN_WIDTH, GAP, Label, PANEL_RADIUS, card, card_place,
    plot::{curve, root},
    sound::{
        Look, PANEL, VALUES_HEIGHT, VALUES_TOP, colours, disc, dot, draw_symbol, empty_card, marks,
        point, value_area, value_card, value_of, value_text,
    },
    text_around, value,
};
use crate::{
    Interface, Screen, Session,
    canvas::{Area, Canvas, Colour, Icon},
    modulators::{Destination, Field, ModulatorSettings, is_movable, pages, parameter},
    shapes, theme,
};

/// The curve in the panel of a page.
const LARGE: Area = Area::new(16, 40, 208, 90);
/// The radius of the dot with its border.
const DOT: i16 = 6;
/// The number of values that the picture of an endless random sequence shows.
const RANDOM_VALUES: u8 = 8;
/// The width of the longest stage of an envelope, and that of its sustain.
const STAGE_WIDTH: f32 = 0.21;
const SUSTAIN_WIDTH: f32 = 0.16;

/// A modulator as a picture shows it: some cycles beside each other, or the stages of an
/// envelope.
struct Plot {
    kind: ModulatorKind,
    curve: ModulatorCurve,
    /// The note, and the first cycle in view.
    window: (u32, u32),
    cycles: u8,
    /// The places where the stages of an envelope end.
    ends: [f32; 5],
    position: Option<ModulatorPosition>,
}

impl Plot {
    fn new(session: &Session, track: TrackIndex, slot: SlotIndex) -> Self {
        let settings = session.modulation().track(track).get(slot);
        let kind = settings.kind();
        let position = session
            .modulator_position(track, slot)
            .filter(|position| position.kind() == kind);
        let (note, cycle) = position.map_or((0, 0), |at| (at.note(), at.cycle()));
        let (cycles, window) = match kind {
            ModulatorKind::Lfo | ModulatorKind::Envelope => (1, (0, 0)),
            ModulatorKind::Steps => (settings.choice("Length") + 1, (0, 0)),
            ModulatorKind::Random => match settings.choice("Repeat") {
                0 => {
                    let first = cycle - cycle % u32::from(RANDOM_VALUES);
                    (RANDOM_VALUES, (note, first))
                }
                count => (count, (note, 0)),
            },
        };
        Self {
            kind,
            curve: session.modulator_curve(track, slot),
            window,
            cycles,
            ends: ends(settings),
            position,
        }
    }

    /// Returns the height of the curve at a place, both from 0 to 1.
    fn height(&mut self, place: f32) -> f32 {
        let (note, first) = self.window;
        let position = if self.kind == ModulatorKind::Envelope {
            let mut start = 0.0;
            let mut found = ModulatorPosition::new(self.kind, 0, 5, 0.0);
            for (stage, end) in (0..).zip(self.ends) {
                if place < end {
                    let part = (place - start) / (end - start);
                    found = ModulatorPosition::new(self.kind, 0, stage, part);
                    break;
                }
                start = end;
            }
            found
        } else {
            let (cycle, part) = split(place * f32::from(self.cycles));
            if cycle < u32::from(self.cycles) {
                ModulatorPosition::new(self.kind, note, first.wrapping_add(cycle), part)
            } else {
                ModulatorPosition::new(
                    self.kind,
                    note,
                    first.wrapping_add(cycle).wrapping_sub(1),
                    1.0,
                )
            }
        };
        self.height_at(position)
    }

    fn height_at(&mut self, position: ModulatorPosition) -> f32 {
        let output = self.curve.output(position);
        if self.kind == ModulatorKind::Envelope {
            output
        } else {
            0.5 + 0.5 * output
        }
    }

    /// Returns the place and the height of the moving point.
    fn point(&mut self) -> Option<(f32, f32)> {
        let position = self.position?;
        let place = if self.kind == ModulatorKind::Envelope {
            let stage = usize::try_from(position.cycle()).ok()?;
            let end = *self.ends.get(stage)?;
            let start = stage
                .checked_sub(1)
                .and_then(|before| self.ends.get(before));
            let start = start.copied().unwrap_or_default();
            start + (end - start) * position.place()
        } else {
            let cycles = u32::from(self.cycles);
            let cycle = position.cycle().wrapping_sub(self.window.1) % cycles;
            let cycle = u8::try_from(cycle).unwrap_or_default();
            (f32::from(cycle) + position.place()) / f32::from(self.cycles)
        };
        Some((place, self.height_at(position)))
    }

    fn draw(&mut self, canvas: &mut Canvas<'_>, area: Area, look: &Look, has_point: bool) {
        if self.kind == ModulatorKind::Envelope {
            curve(canvas, area, 1, &look.filled(), |place| self.height(place));
        } else {
            let middle = area.y + area.height / 2;
            canvas.fill(Area::new(area.x, middle, area.width, 1), look.guide());
            curve(canvas, area, 1, &look.line(), |place| self.height(place));
        }
        if let Some((place, height)) = self.point().filter(|_| has_point) {
            canvas.begin_part(0);
            dot(canvas, point(area, place, height), look.back);
        }
    }
}

/// Splits a number of cycles, which is not negative, into the whole ones and the rest.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a picture shows at most 16 cycles"
)]
fn split(cycles: f32) -> (u32, f32) {
    let whole = cycles as u32;
    (whole, cycles - whole as f32)
}

/// Returns where the stages of an envelope end. Short times get more room than their share.
fn ends(settings: &ModulatorSettings) -> [f32; 5] {
    let width = |name| {
        let descriptor = parameter(ModulatorKind::Envelope, name);
        let value = descriptor.map_or(Norm::ZERO, |descriptor| settings.value(descriptor));
        STAGE_WIDTH * root(value.to_f32())
    };
    let widths = [
        width("Attack"),
        width("Hold"),
        width("Decay"),
        SUSTAIN_WIDTH,
        width("Release"),
    ];
    let mut end = 0.0;
    widths.map(|width| {
        end += width;
        end
    })
}

/// The moving point of a modulator on the display, and which part of a random sequence shows
/// around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MovingPoint {
    place: (i16, i16),
    window: (u32, u32),
}

impl MovingPoint {
    /// Returns the first row of the point and the one below it.
    pub(crate) const fn rows(self) -> (i16, i16) {
        (self.place.1 - DOT, self.place.1 + DOT)
    }

    /// Returns whether both pictures show the same curve. One without a point starts at the
    /// first value of the first note.
    pub(crate) fn has_same_curve(new: Option<Self>, old: Option<Self>) -> bool {
        let window = |point: Option<Self>| point.map_or((0, 0), |point| point.window);
        window(new) == window(old)
    }
}

/// Returns the moving points of the present screen.
pub(crate) fn moving_points(
    interface: &Interface,
    session: &Session,
) -> [Option<MovingPoint>; SLOTS] {
    let mut points = [None; SLOTS];
    let is_list = interface.screen() == Screen::Modulators;
    if !is_list && interface.screen() != Screen::Modulator && !interface.is_assigning() {
        return points;
    }
    for (moving, slot) in points.iter_mut().zip(SlotIndex::all()) {
        let area = if is_list { small(slot) } else { LARGE };
        if is_list || slot == interface.modulator() {
            let mut plot = Plot::new(session, interface.track(), slot);
            *moving = plot.point().map(|(place, height)| MovingPoint {
                place: point(area, place, height),
                window: plot.window,
            });
        }
    }
    points
}

/// Returns the area of the curve on the card of a modulator.
fn small(slot: SlotIndex) -> Area {
    let (x, y) = card_place(slot.number());
    Area::new(x + 11, y + 40, 92, 62)
}

/// Draws a card for each modulator, with a small dot for each parameter that it moves.
pub(super) fn list(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    const MOST_DOTS: usize = 8;
    let track = interface.track();
    let modulators = session.modulation().track(track);
    for slot in SlotIndex::all() {
        let (x, y) = card_place(slot.number());
        let area = Area::new(x, y, CARD_SIZE, CARD_SIZE);
        if !canvas.touches(area.inset(-2)) {
            continue;
        }
        let is_selected = slot == interface.modulator();
        let back = if is_selected {
            theme::RAISED
        } else {
            theme::PANEL
        };
        canvas.begin_part(0);
        card(canvas, area, PANEL_RADIUS, is_selected, back);
        let is_full = interface.is_full(session, slot);
        badge(
            canvas,
            (x + 9, y + 9),
            slot,
            badge_colour(is_selected, is_full),
        );
        let dots = if is_full { theme::FULL } else { theme::TEXT };
        let mut column = x + 100;
        for _ in 0..modulators.count(slot).min(MOST_DOTS) {
            disc(canvas, (column, y + 18), 3, dots);
            column -= 9;
        }
        let look = Look {
            shades: theme::track(track),
            back,
        };
        Plot::new(session, track, slot).draw(canvas, small(slot), &look, true);
    }
}

/// Returns the colour behind the number of a modulator.
const fn badge_colour(is_selected: bool, is_full: bool) -> Colour {
    if is_full {
        theme::FULL
    } else if is_selected {
        theme::SELECTED
    } else {
        theme::TEXT
    }
}

/// Draws the number of a modulator.
fn badge(canvas: &mut Canvas<'_>, (x, y): (i16, i16), slot: SlotIndex, back: Colour) {
    canvas.rounded(Area::new(x, y, 20, 18), 6, back);
    let number = Label::new(format_args!("{}", slot.number() + 1));
    text_around(canvas, number.as_str(), (x + 10, y + 9), theme::INK);
}

/// Draws the panel with the selected modulator, and the numbers of all four.
fn panel(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    if !canvas.shows(PANEL.y, PANEL.height) {
        return;
    }
    let look = Look {
        shades: theme::track(interface.track()),
        back: theme::PANEL,
    };
    canvas.rounded(PANEL, PANEL_RADIUS, look.back);
    for slot in SlotIndex::all() {
        let x = 14 + 25 * i16::from(slot.number());
        let is_full = interface.is_full(session, slot);
        let back = badge_colour(slot == interface.modulator(), is_full);
        badge(canvas, (x, 12), slot, back);
    }
    let mut plot = Plot::new(session, interface.track(), interface.modulator());
    if interface
        .modulator_fields(session)
        .contains(&Some(Field::Step))
        && interface.screen() == Screen::Modulator
    {
        let step = interface.modulator_step();
        if step < plot.cycles {
            let place = |step: u8| f32::from(step) / f32::from(plot.cycles);
            let [(start, _), (end, _)] =
                [step, step + 1].map(|step| point(LARGE, place(step), 0.0));
            let area = Area::new(start, LARGE.y - 3, end - start, LARGE.height + 6);
            canvas.rounded(area, 2, theme::RAISED);
        }
    }
    plot.draw(canvas, LARGE, &look, true);
}

/// Draws the page of the selected modulator that is in view.
pub(super) fn page(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let track = interface.track();
    let settings = session.modulation().track(track).get(interface.modulator());
    let kind = settings.kind();
    panel(canvas, interface, session);
    if canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        canvas.begin_part(0);
        let colour = theme::track(track).full;
        for (column, field) in (0..).zip(interface.modulator_fields(session)) {
            let (icon, label, unit) = match field {
                None => {
                    empty_card(canvas, value_area(column));
                    continue;
                }
                Some(Field::Step) => {
                    let step = usize::from(interface.modulator_step()) % STEPS;
                    let label = percent(settings.steps()[step]);
                    (Some(&shapes::SOUND_LEVEL), label, "%")
                }
                Some(Field::Parameter(name)) => {
                    let Some(descriptor) = parameter(kind, name) else {
                        continue;
                    };
                    let (label, unit) = value::text(descriptor, settings.value(descriptor));
                    (icon(name), label, unit)
                }
            };
            let is_synchronized = settings.choice("Division") > 0;
            let has_effect = field != Some(Field::Parameter("Rate")) || !is_synchronized;
            let (back, front, text) = colours(colour, has_effect, theme::QUIET_PANEL);
            let area = value_card(canvas, column, back);
            if let Some(icon) = icon {
                canvas.icon(icon, (area.x + 16, area.y + 7), front);
            }
            value_text(canvas, area, (label.as_str(), unit), text);
        }
    }
    let number = interface.modulator_page(session);
    marks(canvas, number, pages(kind).len());
}

fn icon(name: &str) -> Option<&'static Icon> {
    Some(match name {
        "Shape" => &shapes::TONE,
        "Rate" | "Division" => &shapes::TIME,
        "Phase" => &shapes::SPACING,
        "Skew" => &shapes::WIDTH,
        "Restart" => &shapes::GLIDE_WHEN,
        "Attack" => &shapes::ATTACK,
        "Hold" => &shapes::HOLD,
        "Decay" => &shapes::DECAY,
        "Sustain" => &shapes::SUSTAIN,
        "Release" => &shapes::RELEASE,
        "Bend" => &shapes::FALL,
        "Slew" | "Smoothness" => &shapes::GLIDE,
        "Polarity" => &shapes::POLARITY,
        "Range" => &shapes::RANGE,
        "Step" => &shapes::STEP,
        "Length" | "Repeat" => &shapes::INTERVAL,
        _ => return None,
    })
}

/// Writes an amount in percent.
fn percent(amount: Amount) -> Label {
    let half = Amount::ONE.steps() / 2;
    let hundredths = i32::from(amount.steps()) * 100;
    let rounded = (hundredths + i32::from(half * amount.steps().signum())) / i32::from(2 * half);
    let rounded = i16::try_from(rounded).unwrap_or_default();
    let sign = if rounded > 0 { "+" } else { "" };
    Label::new(format_args!("{sign}{rounded}"))
}

/// Draws the selected modulator, and by how much it moves the value of each knob.
pub(super) fn assignments(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    panel(canvas, interface, session);
    if !canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        return;
    }
    canvas.begin_part(0);
    let track = interface.track();
    let modulators = session.modulation().track(track);
    for (column, destination) in (0..).zip(interface.destinations(session)) {
        let parameter = destination
            .and_then(|destination| Some((destination, session.parameter(track, destination)?)));
        let Some((destination, (descriptor, _))) = parameter else {
            empty_card(canvas, value_area(column));
            continue;
        };
        let is_movable = is_movable(&descriptor);
        let (back, front, text) = colours(theme::track(track).full, is_movable, theme::QUIET_PANEL);
        let area = value_card(canvas, column, back);
        if let Some(symbol) = value_of(session, track, destination.number).0 {
            draw_symbol(canvas, &symbol, area, front);
        }
        if is_movable {
            let amount = modulators.amount(interface.modulator(), destination);
            value_text(canvas, area, (percent(amount).as_str(), "%"), text);
            range(canvas, session, track, destination, above(area));
        }
    }
}

/// Returns the row for the range of a value at the upper edge of its card.
pub(super) const fn above(card: Area) -> (i16, i16, i16) {
    (
        card.x + CARD_RADIUS,
        card.y + 3,
        COLUMN_WIDTH - 2 * CARD_RADIUS,
    )
}

/// Draws how far the modulators move a value within its range, as a line of a given width, and
/// marks the value itself. Draws nothing for a value that nothing moves.
pub(super) fn range(
    canvas: &mut Canvas<'_>,
    session: &Session,
    track: TrackIndex,
    destination: Destination,
    place: (i16, i16, i16),
) {
    if let Some((_, stored)) = session.parameter(track, destination) {
        range_around(canvas, session, track, (destination, stored), place);
    }
}

/// Draws the range as [`range`] does, but around a value that is not the one of the destination
/// itself, as the value of a chop is.
pub(super) fn range_around(
    canvas: &mut Canvas<'_>,
    session: &Session,
    track: TrackIndex,
    (destination, stored): (Destination, Norm),
    (x, y, width): (i16, i16, i16),
) {
    const HEIGHT: i16 = 3;
    let Some((low, high)) = session.modulation().track(track).reach(destination) else {
        return;
    };
    let area = Area::new(x, y, width, HEIGHT);
    let base = stored.to_f32();
    let [(start, _), (middle, _), (end, _)] =
        [base + low, base, base + high].map(|place| point(area, place, 0.0));
    canvas.fill(area, theme::OUTSIDE);
    canvas.fill(
        Area::new(start, y, (end - start).max(1), HEIGHT),
        theme::SELECTED,
    );
    let mark = Area::new(middle - 1, y - 1, GAP / 2, HEIGHT + 2);
    canvas.fill(mark, theme::TEXT);
}
