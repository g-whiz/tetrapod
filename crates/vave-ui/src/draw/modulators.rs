//! The screens of the modulators and of the lists of what the sources move, and the marks of the
//! moved values.

use vave_mod::{
    Amount, CONNECTIONS, ModulatorCurve, ModulatorKind, ModulatorPosition, Norm, Place, Polarity,
    SLOTS, SlotIndex, Source,
};
use vave_seq::TrackIndex;

use super::{
    CARD_RADIUS, CARD_SIZE, COLUMN, COLUMN_WIDTH, GAP, Label, PANEL_RADIUS, card, card_place,
    effects::{insert_icon, kind_icons},
    hit_icons,
    plot::{curve, root},
    slider_ends,
    sound::{
        Look, PANEL, Symbol, VALUES_HEIGHT, VALUES_TOP, colours, disc, dot, draw_symbol,
        empty_card, marks, point, value_area, value_card, value_of, value_text,
    },
    text_around, text_before, track_icon, value,
};
use crate::{
    EffectKind, HitIndex, Interface, MixerRow, Screen, Session, TrackKind,
    canvas::{Area, Canvas, Colour, Icon},
    chop::ChopValue,
    live::Moved,
    modulators::{
        Connection, Destination, Field, ModulatorSettings, Setting, is_movable, pages, parameter,
        percent_of, sources,
    },
    pages::MAIN_VALUES,
    shapes,
    sound::KIT_PITCH,
    theme,
};

/// The curve in the panel of a page.
const LARGE: Area = Area::new(16, 40, 208, 90);
/// The radius of the mark for the present place of a value.
const MARK: i16 = 3;
/// The radius of the dot with its border.
const DOT: i16 = 6;
/// The number of values that the picture of an endless random sequence shows.
const RANDOM_VALUES: u8 = 8;
/// The width of the longest stage of an envelope, and that of its sustain.
const STAGE_WIDTH: f32 = 0.21;
const SUSTAIN_WIDTH: f32 = 0.16;
/// The cycles that the reach of the modulators around one value takes beside its shapes, as a rough
/// estimate.
const VALUE_CYCLES: u32 = 10_000;

/// A modulator as a picture shows it.
struct Plot {
    kind: ModulatorKind,
    curve: ModulatorCurve,
    movement: Movement,
    position: Option<ModulatorPosition>,
}

/// What stands beside each other in the picture of a modulator.
enum Movement {
    Cycles {
        note: u32,
        /// The first cycle in view.
        first: u32,
        count: u8,
    },
    /// The stages of an envelope.
    Stages {
        /// The places where they end.
        ends: [f32; 5],
        polarity: Polarity,
    },
}

impl Plot {
    fn new(session: &Session, track: TrackIndex, slot: SlotIndex) -> Self {
        let settings = session.modulation().track(track).get(slot);
        let kind = settings.kind();
        let position = session
            .modulator_position(track, slot)
            .filter(|position| position.kind() == kind);
        let cycles = |count| Movement::Cycles {
            note: 0,
            first: 0,
            count,
        };
        let movement = match kind {
            ModulatorKind::Envelope => Movement::Stages {
                ends: ends(settings),
                polarity: settings.polarity(),
            },
            ModulatorKind::Lfo => cycles(1),
            ModulatorKind::Steps => cycles(settings.choice(Setting::Length) + 1),
            ModulatorKind::Random => {
                let (note, cycle) = position.map_or((0, 0), |at| (at.note(), at.cycle()));
                match settings.choice(Setting::Repeat) {
                    0 => Movement::Cycles {
                        note,
                        first: cycle - cycle % u32::from(RANDOM_VALUES),
                        count: RANDOM_VALUES,
                    },
                    count => Movement::Cycles {
                        note,
                        first: 0,
                        count,
                    },
                }
            }
        };
        Self {
            kind,
            curve: session.modulator_curve(track, slot),
            movement,
            position,
        }
    }

    /// Returns the note and the first cycle in view.
    const fn window(&self) -> (u32, u32) {
        match self.movement {
            Movement::Cycles { note, first, .. } => (note, first),
            Movement::Stages { .. } => (0, 0),
        }
    }

    /// Returns the height of the curve at a place, both from 0 to 1.
    fn height(&mut self, place: f32) -> f32 {
        let position = match &self.movement {
            Movement::Stages { ends, .. } => {
                let mut start = 0.0;
                let mut found = ModulatorPosition::new(self.kind, 0, 5, 0.0);
                for (stage, end) in (0..).zip(*ends) {
                    if place < end {
                        let part = (place - start) / (end - start);
                        found = ModulatorPosition::new(self.kind, 0, stage, part);
                        break;
                    }
                    start = end;
                }
                found
            }
            Movement::Cycles { note, first, count } => {
                let (cycle, part) = split(place * f32::from(*count));
                let last = u32::from(*count) - 1;
                let (cycle, part) = if cycle > last {
                    (last, 1.0)
                } else {
                    (cycle, part)
                };
                ModulatorPosition::new(self.kind, *note, first.wrapping_add(cycle), part)
            }
        };
        self.height_at(position)
    }

    fn height_at(&mut self, position: ModulatorPosition) -> f32 {
        let output = self.curve.output(position);
        match self.movement {
            Movement::Stages {
                polarity: Polarity::Unipolar,
                ..
            } => output,
            Movement::Stages { .. } | Movement::Cycles { .. } => 0.5 + 0.5 * output,
        }
    }

    /// Returns the place and the height of the moving point.
    fn point(&mut self) -> Option<(f32, f32)> {
        let position = self.position?;
        let place = match &self.movement {
            Movement::Stages { ends, .. } => {
                let stage = usize::try_from(position.cycle()).ok()?;
                let end = *ends.get(stage)?;
                let start = stage.checked_sub(1).and_then(|before| ends.get(before));
                let start = start.copied().unwrap_or_default();
                start + (end - start) * position.place()
            }
            Movement::Cycles { first, count, .. } => {
                let cycle = position.cycle().wrapping_sub(*first) % u32::from(*count);
                let cycle = u8::try_from(cycle).unwrap_or_default();
                (f32::from(cycle) + position.place()) / f32::from(*count)
            }
        };
        Some((place, self.height_at(position)))
    }

    fn draw(&mut self, canvas: &mut Canvas<'_>, area: Area, look: &Look) {
        match self.movement {
            Movement::Stages {
                polarity: Polarity::Unipolar,
                ..
            } => {
                curve(canvas, area, 1, &look.filled(), |place| self.height(place));
            }
            Movement::Stages { .. } | Movement::Cycles { .. } => {
                let middle = area.y + area.height / 2;
                canvas.fill(Area::new(area.x, middle, area.width, 1), look.guide());
                curve(canvas, area, 1, &look.line(), |place| self.height(place));
            }
        }
        if let Some((place, height)) = self.point() {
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
    let width = |setting| {
        let descriptor = parameter(ModulatorKind::Envelope, setting);
        let value = descriptor.map_or(Norm::ZERO, |descriptor| settings.value(descriptor));
        STAGE_WIDTH * root(value.to_f32())
    };
    let widths = [
        width(Setting::Attack),
        width(Setting::Hold),
        width(Setting::Decay),
        SUSTAIN_WIDTH,
        width(Setting::Release),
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

/// Returns the moving points of a screen that shows modulators.
pub(crate) fn moving_points(
    interface: &Interface,
    session: &Session,
) -> [Option<MovingPoint>; SLOTS] {
    let mut points = [None; SLOTS];
    let is_list = interface.screen() == Screen::Modulators;
    for (moving, slot) in points.iter_mut().zip(SlotIndex::all()) {
        let area = if is_list { small(slot) } else { LARGE };
        if is_list || Source::Slot(slot) == interface.source() {
            let mut plot = Plot::new(session, interface.track(), slot);
            *moving = plot.point().map(|(place, height)| MovingPoint {
                place: point(area, place, height),
                window: plot.window(),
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

/// Draws a card for each modulator, with a small dot for each parameter that it moves, or
/// their number if there are more than 8.
pub(super) fn list(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    const MOST_DOTS: usize = 8;
    let track = interface.track();
    let modulators = session.modulation().track(track);
    for slot in SlotIndex::all() {
        let (x, y) = card_place(slot.number());
        let area = Area::new(x, y, CARD_SIZE, CARD_SIZE);
        if !canvas.touches(area.inset(-2)) || canvas.is_full() {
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
        let source = Source::Slot(slot);
        let is_full = interface.is_full(session, source);
        badge(
            canvas,
            (x + 9, y + 9),
            source,
            badge_colour(is_selected, is_full),
        );
        let dots = if is_full { theme::FULL } else { theme::TEXT };
        let count = modulators.count(source);
        if count > MOST_DOTS {
            let number = Label::new(format_args!("{count}"));
            text_before(canvas, number.as_str(), (x + 104, y + 18), dots);
        } else {
            let mut column = x + 100;
            for _ in 0..count {
                disc(canvas, (column, y + 18), 3, dots);
                column -= 9;
            }
        }
        let look = Look {
            shades: theme::track(track),
            back,
        };
        Plot::new(session, track, slot).draw(canvas, small(slot), &look);
    }
}

/// Returns the colour of the badge of a source.
const fn badge_colour(is_selected: bool, is_full: bool) -> Colour {
    if is_full {
        theme::FULL
    } else if is_selected {
        theme::SELECTED
    } else {
        theme::TEXT
    }
}

/// Draws the badge of a source: a round one with the number of a modulator, a square one with that
/// of a macro, or some keys for the key tracking.
pub(super) fn badge(canvas: &mut Canvas<'_>, (x, y): (i16, i16), source: Source, back: Colour) {
    let (number, radius) = match source {
        Source::Slot(slot) => (slot.number(), 9),
        Source::Macro(number) => (number.number(), 1),
        Source::KeyTracking | Source::NoteLevel | Source::NoteRandom => {
            canvas.rounded(Area::new(x, y, 20, 18), 2, back);
            for column in [6, 13] {
                canvas.fill(Area::new(x + column, y, 1, 18), theme::INK);
                canvas.fill(Area::new(x + column - 2, y, 5, 11), theme::INK);
            }
            return;
        }
    };
    canvas.rounded(Area::new(x, y, 20, 18), radius, back);
    let number = Label::new(format_args!("{}", number + 1));
    text_around(canvas, number.as_str(), (x + 10, y + 9), theme::INK);
}

/// Draws the badges of some sources in a row, with a gap between the kinds.
fn badges(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    y: i16,
    shown: impl Iterator<Item = Source>,
) {
    let mut x = 14;
    let mut before = None;
    for source in shown {
        let kind = core::mem::discriminant(&source);
        if before.replace(kind).is_some_and(|before| before != kind) {
            x += 4;
        }
        let is_full = interface.is_full(session, source);
        let back = badge_colour(source == interface.source(), is_full);
        badge(canvas, (x, y), source, back);
        x += 23;
    }
}

/// Returns the sources of a track that the badges show together with the selected one: all while
/// the user assigns, and otherwise either the modulators or the others.
fn beside(interface: &Interface) -> impl Iterator<Item = Source> {
    let is_slot = |source| matches!(source, Source::Slot(_));
    let is_assigning = interface.is_assigning();
    let shows_slots = is_slot(interface.source());
    sources(Session::kind(interface.track()))
        .filter(move |source| is_assigning || is_slot(*source) == shows_slots)
}

/// Draws the panel with the selected source, and the badges of those beside it. After a turn that
/// found no free connection, it also says how many are in use.
fn panel(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    if !canvas.shows(PANEL.y, PANEL.height) {
        return;
    }
    let look = Look {
        shades: theme::track(interface.track()),
        back: theme::PANEL,
    };
    canvas.rounded(PANEL, PANEL_RADIUS, look.back);
    badges(canvas, interface, session, 12, beside(interface));
    match interface.source() {
        Source::Slot(_) => slot(canvas, interface, session, &look),
        source => other_source(canvas, session, interface.track(), source, &look),
    }
    if interface.has_no_free_connection() {
        canvas.begin_part(0);
        canvas.rounded(Area::new(70, 67, 100, 36), CARD_RADIUS, theme::FULL);
        let count = Label::new(format_args!("{CONNECTIONS}/{CONNECTIONS}"));
        let x = 120 - shapes::LARGE.width(count.as_str()) / 2;
        canvas.text(&shapes::LARGE, count.as_str(), (x, 85), theme::INK);
    }
}

/// Draws the curve of the selected modulator, and the selected one of its steps.
fn slot(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session, look: &Look) {
    let mut plot = Plot::new(session, interface.track(), interface.modulator());
    if let Movement::Cycles { count, .. } = plot.movement
        && interface.selects_steps(session)
    {
        let step = interface.modulator_step();
        if step < count {
            let place = |step: u8| f32::from(step) / f32::from(count);
            let [(start, _), (end, _)] =
                [step, step + 1].map(|step| point(LARGE, place(step), 0.0));
            let area = Area::new(start, LARGE.y - 3, end - start, LARGE.height + 6);
            canvas.rounded(area, 2, theme::RAISED);
        }
    }
    plot.draw(canvas, LARGE, look);
}

/// Draws the value that a macro or a value of a note has for each place of its knob or its note. A
/// macro has a dot at its present value.
fn other_source(
    canvas: &mut Canvas<'_>,
    session: &Session,
    track: TrackIndex,
    source: Source,
    look: &Look,
) {
    /// The octaves from the lowest to the highest value of the key tracking.
    const OCTAVES: u8 = 10;
    let Source::Macro(number) = source else {
        for octave in 0..=OCTAVES {
            let place = f32::from(octave) / f32::from(OCTAVES);
            let (x, y) = point(LARGE, place, 0.5);
            let height = if octave == OCTAVES / 2 { 6 } else { 2 };
            canvas.fill(Area::new(x, y - height, 1, 2 * height + 1), look.guide());
        }
        let middle = LARGE.y + LARGE.height / 2;
        canvas.fill(Area::new(LARGE.x, middle, LARGE.width, 1), look.guide());
        curve(canvas, LARGE, 1, &look.line(), |place| place);
        return;
    };
    curve(canvas, LARGE, 1, &look.filled(), |place| place);
    let value = session.modulation().track(track).macro_value(number);
    canvas.begin_part(0);
    dot(
        canvas,
        point(LARGE, value.to_f32(), value.to_f32()),
        look.back,
    );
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
                    let step = usize::from(interface.modulator_step());
                    let Some(value) = settings.steps().get(step) else {
                        continue;
                    };
                    let label = match settings.polarity() {
                        Polarity::Bipolar => percent(*value),
                        Polarity::Unipolar => percent_of_way(*value),
                    };
                    (&shapes::SOUND_LEVEL, label, "%")
                }
                Some(Field::Setting(setting)) => {
                    let Some(descriptor) = parameter(kind, setting) else {
                        continue;
                    };
                    let (label, unit) = value::text(descriptor, settings.value(descriptor));
                    (icon(setting), label, unit)
                }
            };
            let is_synchronized = settings.choice(Setting::Division) > 0;
            let has_effect = field != Some(Field::Setting(Setting::Rate)) || !is_synchronized;
            let (back, front, text) = colours(colour, has_effect, theme::QUIET_PANEL);
            let area = value_card(canvas, column, back);
            canvas.icon(icon, (area.x + 16, area.y + 7), front);
            value_text(canvas, area, (label.as_str(), unit), text);
        }
    }
    let number = interface.modulator_page(session);
    marks(canvas, number, pages(kind).len());
}

const fn icon(setting: Setting) -> &'static Icon {
    match setting {
        Setting::Shape => &shapes::TONE,
        Setting::Rate | Setting::Division => &shapes::TIME,
        Setting::Phase => &shapes::SPACING,
        Setting::Skew => &shapes::WIDTH,
        Setting::Restart => &shapes::GLIDE_WHEN,
        Setting::Attack => &shapes::ATTACK,
        Setting::Hold => &shapes::HOLD,
        Setting::Decay => &shapes::DECAY,
        Setting::Sustain => &shapes::SUSTAIN,
        Setting::Release => &shapes::RELEASE,
        Setting::Bend => &shapes::FALL,
        Setting::Slew | Setting::Smoothness => &shapes::GLIDE,
        Setting::Polarity => &shapes::POLARITY,
        Setting::Range => &shapes::RANGE,
        Setting::Step => &shapes::STEP,
        Setting::Length | Setting::Repeat => &shapes::INTERVAL,
    }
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

/// Writes the output of a unipolar step in percent.
fn percent_of_way(amount: Amount) -> Label {
    let steps = amount.steps().abs_diff(-Amount::ONE.steps());
    Label::new(format_args!("{}", percent_of(Norm::saturating(steps))))
}

/// Draws the selected source, and by how much it moves the value of each knob.
pub(super) fn assignments(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    panel(canvas, interface, session);
    if !canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        return;
    }
    for (column, destination) in (0..).zip(interface.destinations(session)) {
        if !canvas.begin_part(VALUE_CYCLES) {
            continue;
        }
        let parameter = destination.and_then(|(track, destination)| {
            Some((track, destination, session.parameter(track, destination)?))
        });
        let Some((track, destination, (descriptor, _))) = parameter else {
            empty_card(canvas, value_area(column));
            continue;
        };
        let is_movable = is_movable(&descriptor) && interface.can_assign(track);
        let (back, front, text) = colours(theme::track(track).full, is_movable, theme::QUIET_PANEL);
        let area = value_card(canvas, column, back);
        let number = chop_value(interface, session, column).unwrap_or(destination.number);
        let symbol = if interface.screen() == Screen::Inserts {
            kind_of(session, track, destination.place)
        } else {
            symbol_of(session, track, destination.place, number)
        };
        if let Some(symbol) = symbol {
            draw_symbol(canvas, &symbol, area, front);
        }
        if is_movable {
            let modulators = session.modulation().track(track);
            let amount = modulators.amount(interface.source(), destination);
            value_text(canvas, area, (percent(amount).as_str(), "%"), text);
            if let Some(stored) = stored(interface, session, column, (track, destination)) {
                let target = (destination, stored);
                range_around(canvas, session, track, target, above(area));
            }
        }
    }
}

/// Returns the number of the value of a chop that a knob changes. A modulator moves this value of
/// all chops together, and the card shows the one of the selected chop.
fn chop_value(interface: &Interface, session: &Session, column: i16) -> Option<u8> {
    if interface.screen() != Screen::Sound || Session::kind(interface.track()) != TrackKind::Sampler
    {
        return None;
    }
    let knobs = interface.sound_knobs(session)?;
    *knobs.get(usize::try_from(column).ok()?)?
}

/// Returns the value on the card of a knob, around which the modulators move it.
fn stored(
    interface: &Interface,
    session: &Session,
    column: i16,
    (track, destination): (TrackIndex, Destination),
) -> Option<Norm> {
    let value = match chop_value(interface, session, column) {
        Some(number) => session.value(track, number),
        None => session.parameter(track, destination),
    };
    value.map(|(_, stored)| stored)
}

/// Returns the icon of the kind of effect in a slot, or nothing for another place or an empty slot.
fn kind_of(session: &Session, track: TrackIndex, place: Place) -> Option<Symbol> {
    let Place::Insert(slot) = place else {
        return None;
    };
    let kind = session.effects().slot(track, slot).kind()?;
    Some(Symbol::Icon(kind_icons(kind).0))
}

/// Returns what stands for a value with this number in a module.
fn symbol_of(session: &Session, track: TrackIndex, place: Place, number: u8) -> Option<Symbol> {
    match place {
        Place::Instrument => value_of(session, track, number).0,
        Place::Insert(slot) => {
            let kind = session.effects().slot(track, slot).kind()?;
            Some(Symbol::Icon(insert_icon(kind, number)))
        }
        Place::Channel => Some(Symbol::Icon(match MixerRow::of_number(number)? {
            MixerRow::Level => &shapes::SOUND_LEVEL,
            MixerRow::Pan => &shapes::PAN,
            MixerRow::Delay => &shapes::DELAY,
            MixerRow::Reverb => &shapes::REVERB,
        })),
        Place::NoteEffects | Place::Slot(_) => None,
    }
}

/// Returns the icon of a parameter that a source moves. A value of the sampler has the icon of the
/// value of a chop that it moves for all chops.
pub(super) fn icon_of(
    session: &Session,
    track: TrackIndex,
    destination: Destination,
) -> Option<&'static Icon> {
    let of_chop = destination
        .setting_of_chop()
        .filter(|_| destination.place == Place::Instrument)
        .filter(|_| Session::kind(track) == TrackKind::Sampler)
        .map(|setting| ChopValue { chop: 0, setting }.number());
    let number = of_chop.unwrap_or(destination.number);
    match symbol_of(session, track, destination.place, number)? {
        Symbol::Icon(icon) => Some(icon),
        Symbol::Wave => None,
    }
}

/// The first row of the list of connections, the height of a row, and the distance to the next one.
const LIST_TOP: i16 = 36;
const ROW_HEIGHT: i16 = 47;
const ROW_DISTANCE: i16 = 50;
/// The number of connections that the list shows at once.
const ROWS_IN_VIEW: usize = 4;

/// Draws what the selected source moves, a row for each connection. The selected one stays in
/// view, and its place in the list stands above.
pub(super) fn connections(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let (selected, count) = interface.connection_row(session);
    let selected = selected.min(count.saturating_sub(1));
    if canvas.shows(8, 18) {
        canvas.begin_part(0);
        badges(canvas, interface, session, 8, beside(interface));
        if count > 0 {
            let place = Label::new(format_args!("{}/{count}", selected + 1));
            text_before(canvas, place.as_str(), (226, 17), theme::QUIET_TEXT);
        }
    }
    let area = |row| {
        let y = LIST_TOP + row * ROW_DISTANCE;
        Area::new(GAP, y, 240 - 2 * GAP, ROW_HEIGHT)
    };
    if count == 0 {
        empty_card(canvas, area(0));
        return;
    }
    let first = (selected + 2).min(count).saturating_sub(ROWS_IN_VIEW);
    let rows = interface.connections(session).enumerate();
    for (row, (place, connection)) in (0..).zip(rows.skip(first).take(ROWS_IN_VIEW)) {
        let area = area(row);
        if !canvas.shows(area.y - 2, area.height + 4) || canvas.is_full() {
            continue;
        }
        canvas.begin_part(0);
        connection_card(
            canvas,
            (interface.track(), session),
            connection,
            area,
            place == selected,
        );
    }
}

/// Draws the module, the parameter, and the amount of a connection. A removed one is dim.
fn connection_card(
    canvas: &mut Canvas<'_>,
    (track, session): (TrackIndex, &Session),
    connection: Connection,
    area: Area,
    is_selected: bool,
) {
    const BAR: i16 = 88;
    let destination = connection.destination;
    let is_removed = connection.amount == Amount::ZERO;
    let (_, colour, text) = colours(theme::track(track).full, !is_removed, theme::PANEL);
    let back = if is_selected {
        theme::RAISED
    } else {
        theme::PANEL
    };
    card(canvas, area, CARD_RADIUS, is_selected, back);
    module(
        canvas,
        (track, session),
        destination,
        (area.x, area.y),
        colour,
    );
    if let Some(icon) = icon_of(session, track, destination) {
        let is_small =
            destination.place == Place::Channel && destination.number != MixerRow::Level.number();
        let (x, y) = if is_small { (53, 16) } else { (50, 12) };
        canvas.icon(icon, (area.x + x, area.y + y), colour);
    }
    if let Some(part) = part_of_module(session, track, destination) {
        let number = Label::new(format_args!("{part}"));
        text_around(
            canvas,
            number.as_str(),
            (area.x + 78, area.y + 12),
            theme::QUIET_TEXT,
        );
    }
    let bar = Area::new(area.x + BAR, area.y + 21, 81, 5);
    canvas.fill(bar, theme::OUTSIDE);
    let [(middle, _), (end, _)] =
        [0.5, 0.5 + 0.5 * connection.amount.to_f32()].map(|place| point(bar, place, 0.0));
    let (from, width) = (middle.min(end), (middle - end).abs());
    canvas.fill(Area::new(from, bar.y, width, bar.height), theme::SELECTED);
    canvas.fill(Area::new(middle, bar.y - 3, 1, bar.height + 6), theme::TEXT);
    let amount = Label::new(format_args!("{}%", percent(connection.amount).as_str()));
    let middle = area.y + ROW_HEIGHT / 2;
    text_before(canvas, amount.as_str(), (area.x + 224, middle), text);
}

/// Returns the number of the oscillator or of the band of an equalizer that a parameter belongs to,
/// because the same icon stands for each of them.
fn part_of_module(session: &Session, track: TrackIndex, destination: Destination) -> Option<u8> {
    match destination.place {
        Place::Instrument if Session::kind(track) == TrackKind::Synthesizer => {
            match destination.number {
                1 => Some(1),
                3 => Some(2),
                _ => None,
            }
        }
        Place::Insert(slot) if session.effects().slot(track, slot).kind()? == EffectKind::Eq => {
            match destination.number {
                1 | 2 => Some(1),
                3..=5 => Some(2),
                6..=8 => Some(3),
                9 | 10 => Some(4),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Draws what the parameter of a connection belongs to: the instrument, the hit with its number, the
/// slot of the effect among the three, or the channel among the four.
fn module(
    canvas: &mut Canvas<'_>,
    (track, session): (TrackIndex, &Session),
    destination: Destination,
    (x, y): (i16, i16),
    colour: Colour,
) {
    let other = theme::OUTSIDE;
    match destination.place {
        Place::Insert(slot) => {
            for (number, row) in (0..).zip([13, 21, 29]) {
                let is_slot = number == slot.number();
                let colour = if is_slot { colour } else { other };
                canvas.rounded(Area::new(x + 12, y + row, 22, 5), 2, colour);
            }
        }
        Place::Channel => {
            for (number, column) in (0..).zip([12, 18, 24, 30]) {
                let is_channel = number == track.number();
                let colour = if is_channel { colour } else { other };
                canvas.rounded(Area::new(x + column, y + 12, 4, 23), 2, colour);
            }
        }
        Place::Instrument | Place::NoteEffects | Place::Slot(_) => {
            let kind = Session::kind(track);
            let hit = HitIndex::of_value(destination.number)
                .filter(|_| kind == TrackKind::Drums && destination.number != KIT_PITCH)
                .map(|(hit, _)| hit);
            let icon = hit.map_or(track_icon(kind), |hit| {
                hit_icons(session.sounds().kit(), hit).0
            });
            canvas.icon(
                icon,
                (x + 10, y + if hit.is_some() { 12 } else { 14 }),
                colour,
            );
            if let Some(hit) = hit {
                let number = Label::new(format_args!("{}", hit.number() + 1));
                text_around(canvas, number.as_str(), (x + 42, y + 12), theme::QUIET_TEXT);
            }
        }
    }
}

/// Returns the row for the range of the main value on a card of a synthesizer.
pub(super) fn on_card(number: u8) -> (i16, i16, i16) {
    let (x, y) = card_place(number);
    (x + 11, y + 33, 92)
}

/// Returns the row for the range of a value below the hits of a kit.
pub(super) const fn in_kit(column: i16) -> (i16, i16, i16) {
    (
        GAP + column * COLUMN + CARD_RADIUS,
        VALUES_TOP + 46,
        COLUMN_WIDTH - 2 * CARD_RADIUS,
    )
}

/// Returns the row for the range of a value at the upper edge of its card.
pub(super) const fn above(card: Area) -> (i16, i16, i16) {
    (
        card.x + CARD_RADIUS,
        card.y + 3,
        COLUMN_WIDTH - 2 * CARD_RADIUS,
    )
}

/// The first and the second end of a slider, which lie on one row or in one column.
type SliderEnds = ((i16, i16), (i16, i16));

/// Draws how far the modulators move a value of a channel, as a line beside its slider, and
/// where the value is now.
pub(super) fn channel_range(
    canvas: &mut Canvas<'_>,
    session: &Session,
    (track, row): (TrackIndex, MixerRow),
    (start, end): SliderEnds,
) {
    const THICKNESS: i16 = 2;
    let (width, height) = (end.0 - start.0 + THICKNESS, start.1 - end.1 + THICKNESS);
    if !canvas.touches(Area::new(start.0, end.1, width, height).inset(-MARK)) {
        return;
    }
    let destination = Destination::of_channel(row);
    let Some((low, high)) = session.way(track, destination) else {
        return;
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a slider is shorter than the display"
    )]
    let [low, high] = [low, high].map(|stored| {
        let place = row.place(stored);
        let between = |from: i16, to: i16| from + (f32::from(to - from) * place) as i16;
        (between(start.0, end.0), between(start.1, end.1))
    });
    let area = Area::new(
        low.0,
        high.1,
        (high.0 - low.0).max(THICKNESS),
        (low.1 - high.1).max(THICKNESS),
    );
    canvas.fill(area, theme::RANGE);
    match session.moved(track, destination) {
        None => {}
        Some(Moved::Blurred) => canvas.rounded(area.inset(-1), 2, theme::SELECTED),
        Some(Moved::At(place)) => {
            let centre = channel_mark((start, end), row, place);
            disc(canvas, centre, MARK, theme::SELECTED);
        }
    }
}

/// Returns the middle of the mark of a moved value beside a slider.
fn channel_mark((start, end): SliderEnds, row: MixerRow, stored: f32) -> (i16, i16) {
    let place = row.place(stored);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a slider is shorter than the display"
    )]
    let between = |from: i16, to: i16| from + (f32::from(to - from) * place) as i16 + 1;
    (between(start.0, end.0), between(start.1, end.1))
}

/// Draws how far the modulators move a value within its range, as a line of a given width, with a
/// line for the value itself and a dot for its present place. Draws nothing for a value that nothing moves.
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
    let border = MARK + 1;
    let around = Area::new(x - border, y - 2, width + 2 * border, HEIGHT + 4);
    if !canvas.touches(around) {
        return;
    }
    let Some((low, high)) = session.way(track, destination) else {
        return;
    };
    let area = Area::new(x, y, width, HEIGHT);
    let target = (destination, stored);
    let end = |place: f32| point(area, session.place_on_card(track, target, place), 0.0).0;
    let (start, end) = (end(low), end(high));
    let (middle, _) = point(area, stored.to_f32(), 0.0);
    canvas.fill(area, theme::OUTSIDE);
    canvas.fill(
        Area::new(start, y, (end - start).max(1), HEIGHT),
        theme::RANGE,
    );
    let moved = session.moved_on_card(track, target);
    if moved == Some(Moved::Blurred) {
        let way = Area::new(start, y - 1, (end - start).max(1), HEIGHT + 2);
        canvas.rounded(way, 2, theme::SELECTED);
    }
    let mark = Area::new(middle - 1, y - 1, GAP / 2, HEIGHT + 2);
    canvas.fill(mark, theme::TEXT);
    if let Some(Moved::At(place)) = moved {
        let (x, _) = point(area, place, 0.0);
        disc(canvas, (x, y + 1), MARK, theme::SELECTED);
    }
}

/// The most values of a screen that move, which are four of each channel in the mixer.
pub(crate) const MARKS: usize = 16;

/// What shows on the display where the modulators have moved a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MovingMark {
    /// A mark with this middle.
    At(i16, i16),
    /// The whole way of the value, from the first row up to the end.
    Blurred(i16, i16),
}

impl MovingMark {
    /// Returns the first row and the one below the last.
    pub(crate) const fn rows(self) -> (i16, i16) {
        match self {
            Self::At(_, y) => (y - MARK, y + MARK + 1),
            Self::Blurred(first, end) => (first, end),
        }
    }
}

/// Returns the marks that show where the modulators have moved the values on the screen.
pub(crate) fn moving_marks(
    interface: &Interface,
    session: &Session,
) -> [Option<MovingMark>; MARKS] {
    let mut marks = [None; MARKS];
    let track = interface.track();
    let is_assigning = interface.is_assigning();
    if interface.screen() == Screen::Mixer && !is_assigning {
        let sliders = TrackIndex::all().flat_map(|track| MixerRow::ALL.map(|row| (track, row)));
        for (mark, (track, row)) in marks.iter_mut().zip(sliders) {
            let moved = session.moved(track, Destination::of_channel(row));
            let ends = slider_ends(track, row);
            *mark = moved.map(|moved| match moved {
                Moved::At(place) => {
                    let (x, y) = channel_mark(ends, row, place);
                    MovingMark::At(x, y)
                }
                Moved::Blurred => MovingMark::Blurred(ends.1.1 - 1, ends.0.1 + 4),
            });
        }
        return marks;
    }
    let mark = |column, target: (TrackIndex, Destination), place| {
        let (x, y, width): (i16, i16, i16) = place;
        let (track, destination) = target;
        let stored = stored(interface, session, column, target)?;
        Some(match session.moved_on_card(track, (destination, stored))? {
            Moved::At(moved) => {
                MovingMark::At(point(Area::new(x, y, width, 1), moved, 0.0).0, y + 1)
            }
            Moved::Blurred => MovingMark::Blurred(y - 1, y + 4),
        })
    };
    let is_kit = match interface.screen() {
        _ if is_assigning => false,
        Screen::Track if Session::kind(track) == TrackKind::Synthesizer => {
            for ((card, place), number) in (0..).zip(marks.iter_mut()).zip(MAIN_VALUES) {
                *place = number.and_then(|number| {
                    let destination = Destination::of_instrument(number);
                    mark(card.into(), (track, destination), on_card(card))
                });
            }
            return marks;
        }
        Screen::Sound | Screen::Inserts | Screen::Insert => false,
        Screen::Track => true,
        Screen::Overview
        | Screen::Mixer
        | Screen::Effects
        | Screen::FirstFree
        | Screen::SecondFree
        | Screen::ThirdFree
        | Screen::Steps
        | Screen::Note
        | Screen::Chop
        | Screen::Engines
        | Screen::Modulators
        | Screen::Modulator
        | Screen::Connections
        | Screen::Sends
        | Screen::Projects
        | Screen::ProjectActions
        | Screen::DeleteQuestion
        | Screen::SaveQuestion
        | Screen::Settings
        | Screen::Recording => return marks,
    };
    for ((column, place), target) in (0..).zip(&mut marks).zip(interface.destinations(session)) {
        let row = if is_kit {
            in_kit(column)
        } else {
            above(value_area(column))
        };
        *place = target.and_then(|target| mark(column, target, row));
    }
    marks
}

#[cfg(test)]
mod tests {
    use vave_mod::Amount;

    use super::percent_of_way;

    #[test]
    fn a_unipolar_step_shows_its_output_from_the_lowest_to_the_highest() {
        for (steps, percent) in [(-16_384, "0"), (0, "50"), (1_638, "55"), (16_384, "100")] {
            let amount = Amount::new(steps).unwrap();
            assert_eq!(percent_of_way(amount).as_str(), percent);
        }
    }
}
