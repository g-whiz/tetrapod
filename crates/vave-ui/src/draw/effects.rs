//! The chain of the insert effects of a track, and the pages of the effects.

use vave_dsp::{
    distortion::{BentWave, Bias, Drive, Kind},
    eq::{self, BandFrequency, Gain, Peak, Quality, Shelf},
    exp2, log2,
};
use vave_engine::SHOWN_PARAMETERS;
use vave_mod::{Curve, Descriptor, InsertIndex, Norm, Place};
use vave_seq::TrackIndex;

use super::{
    CARD_RADIUS, COLUMN, COLUMN_WIDTH, GAP, PANEL_RADIUS, card, modulators,
    plot::{LINE, PLACE_CYCLES, curve, dear_curve, fall, sine_of},
    sound::{
        PANEL, Pass, QUIET_SHARE, Response, Slope, VALUES_HEIGHT, VALUES_TOP, colours, empty_card,
        filled, marks, value_area, value_card, value_text,
    },
    value,
};
use crate::{
    Effect, EffectKind, Interface, Session,
    canvas::{Area, Canvas, Colour, Icon, Layer},
    effects::{ON, distortion, filter},
    live::Moved,
    modulators::Destination,
    shapes::{self, SMALL},
    sound, theme,
};

/// The rows of the cards of the slots.
const SLOTS_TOP: i16 = 48;
const SLOTS_HEIGHT: i16 = 88;
/// The rows of the line of the sound above the cards.
const WAY_TOP: i16 = 18;
const WAY_WIDTH: i16 = 4;
/// The columns of a card in which the line enters and leaves it.
const WAY_COLUMNS: [i16; 2] = [11, 40];
/// The side of the icon in a card.
const KIND_SIZE: i16 = 38;

/// The rows of the head of a page, with the icon of the effect.
const HEAD_TOP: i16 = 13;
const HEAD_HEIGHT: i16 = 22;

/// The number of the delay's parameter that sets its time, which only the free time uses, and
/// that of the list with the free time.
const DELAY_NOTE: u8 = 0;
const DELAY_TIME: u8 = 1;
const FEEDBACK: u8 = 2;
const DELAY_LEVEL: u8 = 3;
const DECAY: u8 = 4;
const REVERB_LEVEL: u8 = 5;

/// Draws the slots of a track from the left to the right, each above its knob. The line of the
/// sound runs through the effects that are on, and past the others. At an effect with a mix, it
/// splits, and both parts are as bright as their share.
pub(super) fn chain(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let full = theme::track(interface.track()).full;
    if canvas.shows(WAY_TOP, WAY_WIDTH) {
        canvas.fill(Area::new(0, WAY_TOP, 240, WAY_WIDTH), full);
    }
    for (column, (slot, effect)) in (0..).zip(session.effects().slots(interface.track())) {
        canvas.begin_part(0);
        let is_selected = slot == interface.slot();
        slot_card(canvas, column, effect, (full, is_selected));
        let Some(kind) = effect.kind() else {
            if canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
                empty_card(canvas, value_area(column));
            }
            continue;
        };
        let place = Place::Insert(slot);
        let number = kind.mix();
        let value = effect.get(number).map(|(descriptor, stored)| Value {
            icon: &shapes::MIX,
            descriptor,
            stored,
            has_effect: effect.is_on(),
            destination: effect.is_on().then_some(Destination { place, number }),
        });
        value_in(canvas, column, value, (interface, session, full));
    }
    let effect = interface.effect(session);
    let switch = effect.get(ON).map(|(descriptor, stored)| Value {
        icon: &shapes::POWER,
        descriptor,
        stored,
        has_effect: effect.is_on(),
        destination: None,
    });
    value_in(canvas, 3, switch, (interface, session, full));
}

/// Draws a slot with the icon of its effect, and the way of the sound there.
fn slot_card(
    canvas: &mut Canvas<'_>,
    column: i16,
    effect: &Effect,
    (full, is_selected): (Colour, bool),
) {
    let area = Area::new(GAP + column * COLUMN, SLOTS_TOP, COLUMN_WIDTH, SLOTS_HEIGHT);
    let is_on = effect.is_on();
    if is_on && canvas.shows(WAY_TOP, SLOTS_TOP - WAY_TOP) {
        let mix = effect.mix().map_or(1.0, |number| effect.value(number));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a mix lies between 0 and 1"
        )]
        let wet = (256.0 * mix) as u16;
        let [enters, leaves] = WAY_COLUMNS.map(|column| area.x + column);
        let between = Area::new(
            enters + WAY_WIDTH,
            WAY_TOP,
            leaves - enters - WAY_WIDTH,
            WAY_WIDTH,
        );
        canvas.fill(between, theme::BACKGROUND.mixed(full, 256 - wet));
        let top = WAY_TOP + WAY_WIDTH;
        for x in [enters, leaves] {
            canvas.fill(
                Area::new(x, top, WAY_WIDTH, SLOTS_TOP - top),
                theme::BACKGROUND.mixed(full, wet),
            );
        }
    }
    let back = match (is_selected, is_on) {
        (true, _) => theme::RAISED,
        (false, true) => theme::PANEL,
        (false, false) => theme::QUIET_PANEL,
    };
    let Some(kind) = effect.kind() else {
        if is_selected {
            card(canvas, area, CARD_RADIUS, true, theme::BACKGROUND);
        } else if canvas.shows(area.y, area.height) {
            empty_card(canvas, area);
        }
        plus(canvas, area, is_selected);
        return;
    };
    card(canvas, area, CARD_RADIUS, is_selected, back);
    let place = (
        area.x + (area.width - KIND_SIZE) / 2,
        area.y + (area.height - KIND_SIZE) / 2,
    );
    if canvas.shows(place.1, KIND_SIZE) {
        canvas.icon(kind_icons(kind).1, place, kind_colour(effect, full, back));
    }
}

/// Draws the sign of an empty slot in the middle of its card.
fn plus(canvas: &mut Canvas<'_>, area: Area, is_selected: bool) {
    const LENGTH: i16 = 16;
    const WIDTH: i16 = 2;
    let colour = if is_selected {
        theme::SELECTED
    } else {
        theme::OUTSIDE
    };
    let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
    if canvas.shows(y - LENGTH / 2, LENGTH) {
        canvas.fill(
            Area::new(x - LENGTH / 2, y - WIDTH / 2, LENGTH, WIDTH),
            colour,
        );
        canvas.fill(
            Area::new(x - WIDTH / 2, y - LENGTH / 2, WIDTH, LENGTH),
            colour,
        );
    }
}

/// Returns the sign of a kind of effect, for the head of a page and for the card of a slot.
pub(super) const fn kind_icons(kind: EffectKind) -> (&'static Icon, &'static Icon) {
    match kind {
        EffectKind::Filter => (&shapes::FILTER_EFFECT, &shapes::LARGE_FILTER_EFFECT),
        EffectKind::Distortion => (&shapes::DISTORTION_EFFECT, &shapes::LARGE_DISTORTION_EFFECT),
        EffectKind::Eq => (&shapes::EQ_EFFECT, &shapes::LARGE_EQ_EFFECT),
        EffectKind::Compressor => (&shapes::COMPRESSOR_EFFECT, &shapes::LARGE_COMPRESSOR_EFFECT),
        EffectKind::Gate => (&shapes::GATE_EFFECT, &shapes::LARGE_GATE_EFFECT),
        EffectKind::RingModulator => (&shapes::RING_EFFECT, &shapes::LARGE_RING_EFFECT),
    }
}

/// Returns the colour of what stands for an effect, which is dim for one that is off.
fn kind_colour(effect: &Effect, full: Colour, back: Colour) -> Colour {
    if effect.is_on() {
        full
    } else {
        back.mixed(full, QUIET_SHARE)
    }
}

/// Draws the page of the insert effect that is in view.
pub(super) fn insert_page(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let effect = interface.effect(session);
    let full = theme::track(interface.track()).full;
    if canvas.shows(PANEL.y, PANEL.height) {
        canvas.rounded(PANEL, PANEL_RADIUS, theme::PANEL);
        let inside = PANEL.inset(14);
        if let Some(kind) = effect.kind()
            && canvas.shows(HEAD_TOP, HEAD_HEIGHT)
        {
            let colour = kind_colour(&effect, full, theme::PANEL);
            canvas.icon(kind_icons(kind).0, (inside.x, HEAD_TOP), colour);
            if kind == EffectKind::Distortion {
                distortion_type(canvas, &effect, inside);
            }
        }
        let y = HEAD_TOP + HEAD_HEIGHT + 6;
        let area = Area::new(inside.x, y, inside.width, inside.y + inside.height - y);
        let (track, slot) = (interface.track(), interface.slot());
        let live = LiveEffect::new(session, track, slot, effect);
        if live.is_blurred {
            blurred_picture(canvas, &live, area, full);
        } else {
            insert_picture(canvas, &live.effect, area, (full, theme::PANEL));
        }
    }
    let place = Place::Insert(interface.slot());
    page(canvas, interface, session, full, |number| {
        let (descriptor, stored) = effect.get(number)?;
        Some(Value {
            icon: insert_icon(effect.kind()?, number),
            descriptor,
            stored,
            has_effect: has_effect(&effect, number),
            destination: Some(Destination { place, number }),
        })
    });
}

/// Returns whether a turn of a value changes the sound at present.
fn has_effect(effect: &Effect, number: u8) -> bool {
    match (effect.kind(), number) {
        (Some(EffectKind::Filter), filter::RESONANCE | filter::SLOPE) => {
            let (pass, slope) = filter_type(effect);
            match pass {
                Pass::Band => number == filter::RESONANCE,
                Pass::Low | Pass::High => number == filter::SLOPE || slope != Slope::Six,
            }
        }
        (Some(EffectKind::Distortion), distortion::BIAS) => distortion_kind(effect) != Kind::Rate,
        _ => true,
    }
}

fn filter_type(effect: &Effect) -> (Pass, Slope) {
    let pass = match effect.choice(filter::TYPE) {
        0 => Pass::Low,
        1 => Pass::Band,
        _ => Pass::High,
    };
    let slope = match effect.choice(filter::SLOPE) {
        0 => Slope::Six,
        1 => Slope::Twelve,
        _ => Slope::TwentyFour,
    };
    (pass, slope)
}

fn distortion_kind(effect: &Effect) -> Kind {
    let kind = Kind::ALL.get(usize::from(effect.choice(distortion::TYPE)));
    kind.copied().unwrap_or(Kind::Soft)
}

/// Writes the name of the type, which SELECT chooses, with a mark for its place among all of
/// them.
fn distortion_type(canvas: &mut Canvas<'_>, effect: &Effect, area: Area) {
    const DISTANCE: i16 = 9;
    let Some((parameter, _)) = effect.get(distortion::TYPE) else {
        return;
    };
    let Curve::Choices(names) = parameter.curve() else {
        return;
    };
    let chosen = usize::from(effect.choice(distortion::TYPE));
    let y = HEAD_TOP + HEAD_HEIGHT / 2;
    let name = names.get(chosen).copied().unwrap_or_default();
    canvas.text(&SMALL, name, (area.x + 32, y), theme::TEXT);
    for (number, x) in (0..names.len())
        .rev()
        .zip((1..).map(|place| place * DISTANCE))
    {
        let colour = if number == chosen {
            theme::SELECTED
        } else {
            theme::OUTSIDE
        };
        canvas.rounded(Area::new(area.x + area.width - x, y - 3, 6, 6), 3, colour);
    }
}

/// Draws the page of the delay or of the reverb.
pub(super) fn send_page(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let effects = session.effects();
    let stored = |number| {
        effects
            .send(number)
            .map_or(Norm::ZERO, |(_, stored)| stored)
    };
    let (full, back) = (theme::TEXT, theme::PANEL);
    if canvas.shows(PANEL.y, PANEL.height) {
        canvas.rounded(PANEL, PANEL_RADIUS, back);
        let inside = PANEL.inset(14);
        if interface.effect_pages(session).1 == 0 {
            let feedback = effects.send(FEEDBACK).map_or(0.0, |(parameter, stored)| {
                sound::applied(parameter.curve(), stored)
            });
            repeats(canvas, inside, stored(DELAY_LEVEL).to_f32(), feedback, full);
        } else {
            let length = stored(DECAY).to_f32().max(0.02);
            let level = stored(REVERB_LEVEL).to_f32();
            let layers = filled(full, back);
            curve(canvas, inside, 2, &layers, |place| {
                level * fall(place / length)
            });
        }
    }
    page(canvas, interface, session, full, |number| {
        let (descriptor, stored_value) = effects.send(number)?;
        let is_free = stored(DELAY_NOTE) == Norm::ZERO;
        Some(Value {
            icon: match number {
                DELAY_NOTE => &shapes::NOTE,
                DELAY_TIME => &shapes::TIME,
                FEEDBACK => &shapes::FEEDBACK,
                DECAY => &shapes::DECAY,
                _ => &shapes::SOUND_LEVEL,
            },
            descriptor,
            stored: stored_value,
            has_effect: number != DELAY_TIME || is_free,
            destination: None,
        })
    });
}

/// What the card above a knob shows.
struct Value {
    icon: &'static Icon,
    descriptor: Descriptor,
    stored: Norm,
    has_effect: bool,
    /// What a modulator moves here, if it can.
    destination: Option<Destination>,
}

/// Draws the values of the page in view in the order of the knobs, and the marks of the pages.
fn page(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    colour: Colour,
    value_of: impl Fn(u8) -> Option<Value>,
) {
    if canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        canvas.begin_part(0);
        for (column, number) in (0..).zip(interface.effect_knobs(session)) {
            let value = number.and_then(&value_of);
            value_in(canvas, column, value, (interface, session, colour));
        }
    }
    let (pages, number) = interface.effect_pages(session);
    marks(canvas, number, pages.len());
}

/// Draws the card of a knob, or an empty one without a value.
fn value_in(
    canvas: &mut Canvas<'_>,
    column: i16,
    value: Option<Value>,
    (interface, session, colour): (&Interface, &Session, Colour),
) {
    if !canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        return;
    }
    let Some(value) = value else {
        empty_card(canvas, value_area(column));
        return;
    };
    let (back, front, text) = colours(colour, value.has_effect, theme::QUIET_PANEL);
    let area = value_card(canvas, column, back);
    canvas.icon(value.icon, (area.x + 16, area.y + 7), front);
    let (label, unit) = value::text(&value.descriptor, value.stored);
    value_text(canvas, area, (label.as_str(), unit), text);
    if let Some(destination) = value.destination {
        let place = modulators::above(area);
        let mut outputs = modulators::Outputs::new(session);
        modulators::range(canvas, &mut outputs, interface.track(), destination, place);
    }
}

/// Returns the icon of a value of an insert effect. The two peaks of an equalizer share theirs.
pub(super) const fn insert_icon(kind: EffectKind, number: u8) -> &'static Icon {
    match (kind, number) {
        (EffectKind::Filter, filter::TYPE) => &shapes::FILTER,
        (EffectKind::Filter, filter::CUTOFF) => &shapes::CUTOFF,
        (EffectKind::Filter, filter::RESONANCE) => &shapes::RESONANCE,
        (EffectKind::Filter, filter::SLOPE) => &shapes::SLOPE,
        (EffectKind::Distortion, distortion::DRIVE) => &shapes::DRIVE,
        (EffectKind::Distortion, distortion::BIAS) => &shapes::BIAS,
        (EffectKind::Distortion, distortion::TONE) => &shapes::TONE,
        (EffectKind::Distortion, distortion::LEVEL) => &shapes::SOUND_LEVEL,
        (EffectKind::Eq, 2) => &shapes::LOW_SHELF,
        (EffectKind::Eq, 4 | 7) => &shapes::PEAK,
        (EffectKind::Eq, 10) => &shapes::HIGH_SHELF,
        (EffectKind::Eq, 5 | 8) => &shapes::WIDTH,
        (EffectKind::Eq, 1 | 3 | 6 | 9) | (EffectKind::RingModulator, 1) => &shapes::FREQUENCY,
        (EffectKind::Compressor | EffectKind::Gate, 1) => &shapes::THRESHOLD,
        (EffectKind::Compressor, 2) => &shapes::RATIO,
        (EffectKind::Compressor, 3) => &shapes::KNEE,
        (EffectKind::Compressor, 4) | (EffectKind::Gate, 3) => &shapes::ATTACK,
        (EffectKind::Compressor | EffectKind::Gate, 5) => &shapes::RELEASE,
        (EffectKind::Compressor, 6) => &shapes::MAKEUP,
        (EffectKind::Gate, 4) => &shapes::HOLD,
        (EffectKind::Gate, 2) => &shapes::FLOOR,
        _ => &shapes::MIX,
    }
}

/// An insert effect with the values to which the modulators have moved it.
struct LiveEffect {
    effect: Effect,
    /// The numbers of the values that move too fast for the display, each with both ends of
    /// its way.
    ways: [Option<(u8, f32, f32)>; SHOWN_PARAMETERS],
    is_blurred: bool,
}

impl LiveEffect {
    fn new(session: &Session, track: TrackIndex, slot: InsertIndex, effect: Effect) -> Self {
        let mut live = Self {
            effect,
            ways: [None; SHOWN_PARAMETERS],
            is_blurred: false,
        };
        let modulators = session.modulation().track(track);
        for (way, (number, stored)) in live.ways.iter_mut().zip(effect.parameters()) {
            let place = Place::Insert(slot);
            let destination = Destination { place, number };
            match session.moved(track, destination) {
                None => {}
                Some(Moved::At(place)) => live.effect = live.effect.with_place(number, place),
                Some(Moved::Blurred) => {
                    let (low, high) = modulators.reach(destination).unwrap_or_default();
                    let ends = [low, high].map(|end| (stored.to_f32() + end).clamp(0.0, 1.0));
                    *way = Some((number, ends[0], ends[1]));
                    live.is_blurred = true;
                }
            }
        }
        live
    }

    /// Returns the effect with each fast value at the same part of its way, from 0 to 1.
    fn at(&self, part: f32) -> Effect {
        let ways = self.ways.iter().flatten();
        ways.fold(self.effect, |effect, (number, start, end)| {
            effect.with_place(*number, start + part * (end - start))
        })
    }
}

/// The heights that the picture of an effect reaches while its values move.
struct Way {
    heights: Heights,
    /// The peaks of each curve, which are narrower than the steps from one curve to the next.
    crests: [[Option<(f32, f32)>; 2]; CURVES],
}

/// The curves that stand for the whole way of the values.
const CURVES: usize = 5;

enum Heights {
    /// The curves of an equalizer share most of their work.
    Eq([eq::Response; CURVES]),
    Other([Height; CURVES]),
}

impl Way {
    fn new(live: &LiveEffect) -> Self {
        const PARTS: [f32; CURVES] = [0.0, 0.25, 0.5, 0.75, 1.0];
        let effects = PARTS.map(|part| live.at(part));
        let mut crests = [[None; 2]; CURVES];
        let places = crests.iter_mut().zip(&effects);
        let heights = if live.effect.kind() == Some(EffectKind::Eq) {
            let responses = effects.each_ref().map(equalizer);
            for ((crests, effect), response) in places.zip(responses) {
                *crests = Height::Eq(response).crests(effect);
            }
            Heights::Eq(responses)
        } else {
            let heights = effects.each_ref().map(Height::of);
            for ((crests, effect), height) in places.zip(&heights) {
                *crests = height.crests(effect);
            }
            Heights::Other(heights)
        };
        Self { heights, crests }
    }

    /// Returns the lowest and the highest place of the picture above a place.
    fn at(&self, place: f32) -> (f32, f32) {
        let ends = match &self.heights {
            Heights::Eq(responses) => {
                let (low, high) = eq::Response::range(responses, hertz(place));
                (level_height(low), level_height(high))
            }
            Heights::Other(heights) => {
                let heights = heights.iter().map(|height| height.at(place));
                heights.fold((1.0, 0.0), widened)
            }
        };
        let pairs = self.crests.iter().zip(self.crests.iter().skip(1));
        let crests = pairs
            .flat_map(|(from, to)| from.iter().zip(to))
            .filter_map(|ends| {
                let ((from, first), (to, last)) = (ends.0.as_ref()?, ends.1.as_ref()?);
                let part = (place - from) / (to - from);
                (0.0..=1.0)
                    .contains(&part)
                    .then(|| first + part * (last - first))
            });
        crests.fold(ends, widened)
    }
}

fn widened((low, high): (f32, f32), height: f32) -> (f32, f32) {
    (height.min(low), height.max(high))
}

/// Draws the picture of an effect whose values move too fast for the display, as the area that
/// its curve crosses.
fn blurred_picture(canvas: &mut Canvas<'_>, live: &LiveEffect, area: Area, colour: Colour) {
    const STEP: usize = 4;
    const CYCLES: u32 = 5 * PLACE_CYCLES;
    let back = theme::PANEL;
    let mut way = None;
    let mut at = |place| way.get_or_insert_with(|| Way::new(live)).at(place);
    let crossed = [Layer::Below(back.mixed(colour, 150))];
    let [below, _] = filled(colour, back);
    dear_curve(canvas, area, (STEP, CYCLES), &crossed, |place| at(place).1);
    let below = [Layer::Below(back), below];
    dear_curve(canvas, area, (STEP, CYCLES), &below, |place| at(place).0);
}

/// The height of the picture of an insert effect at each place, both from 0 to 1.
enum Height {
    Filter(Response),
    Distortion(Bent),
    Eq(eq::Response),
    Compressor,
    Gate,
    RingModulator,
    Nothing,
}

impl Height {
    fn of(effect: &Effect) -> Self {
        match effect.kind() {
            None => Self::Nothing,
            Some(EffectKind::Filter) => {
                let cutoff = effect.stored(filter::CUTOFF);
                let resonance = effect.value(filter::RESONANCE);
                Self::Filter(Response::new(filter_type(effect), cutoff, resonance))
            }
            Some(EffectKind::Distortion) => Self::Distortion(Bent::new(effect)),
            Some(EffectKind::Eq) => Self::Eq(equalizer(effect)),
            Some(EffectKind::Compressor) => Self::Compressor,
            Some(EffectKind::Gate) => Self::Gate,
            Some(EffectKind::RingModulator) => Self::RingModulator,
        }
    }

    /// Returns the places and heights of the peaks that a value moves to and fro.
    fn crests(&self, effect: &Effect) -> [Option<(f32, f32)>; 2] {
        let crest = |place: f32| Some((place, self.at(place)));
        match self {
            Self::Filter(response) => [crest(response.cutoff()), None],
            Self::Eq(_) => [3, 6].map(|number| {
                let hertz = effect.value(number);
                crest(log2(hertz / LOWEST_HERTZ) / Response::OCTAVES)
            }),
            Self::Distortion(_)
            | Self::Compressor
            | Self::Gate
            | Self::RingModulator
            | Self::Nothing => [None; 2],
        }
    }

    fn at(&self, place: f32) -> f32 {
        match self {
            Self::Filter(response) => response.at(place),
            Self::Distortion(wave) => wave.at(place),
            Self::Eq(response) => level_height(response.decibels(hertz(place))),
            Self::Compressor => place.min(0.5) + 0.25 * (place - 0.5).max(0.0),
            Self::Gate if place < 0.25 => 0.0,
            Self::Gate if place < 0.6 => 0.9,
            Self::Gate => 0.9 * fall((place - 0.6) / 0.25),
            Self::RingModulator => 0.5 + 0.48 * sine_of(place) * sine_of(11.0 * place),
            Self::Nothing => 0.0,
        }
    }
}

/// The frequency at the left edge of the pictures of filters.
const LOWEST_HERTZ: f32 = 20.0;

/// Returns the frequency at a place of the picture of an equalizer.
fn hertz(place: f32) -> f32 {
    LOWEST_HERTZ * exp2(Response::OCTAVES * place)
}

/// Returns the height of a level in the picture of an equalizer.
fn level_height(decibels: f32) -> f32 {
    /// The decibels between the middle and an edge of the picture.
    const RANGE: f32 = 24.0;
    0.5 + decibels / (2.0 * RANGE)
}

/// Returns what an equalizer does to each frequency.
fn equalizer(effect: &Effect) -> eq::Response {
    let frequency = |number| BandFrequency::limited(effect.value(number));
    let gain = |number| Gain::limited(effect.value(number));
    let shelf = |first| Shelf::new(frequency(first), gain(first + 1));
    let peak = |first| {
        let quality = Quality::limited(effect.value(first + 2));
        Peak::new(frequency(first), gain(first + 1), quality)
    };
    eq::Response::new(shelf(1), peak(3), peak(6), shelf(9))
}

/// Draws the picture of an insert effect, which is dim for one that is off. Those of a filter,
/// of a distortion, and of an equalizer follow their values, and the others stand for their
/// kind.
fn insert_picture(
    canvas: &mut Canvas<'_>,
    effect: &Effect,
    area: Area,
    (full, back): (Colour, Colour),
) {
    let Some(kind) = effect.kind() else {
        return;
    };
    let colour = kind_colour(effect, full, back);
    let line = [Layer::Line(LINE, colour)];
    let filled = filled(colour, back);
    let mut height = None;
    let (step, cycles) = match kind {
        EffectKind::Filter => (3, PLACE_CYCLES),
        EffectKind::Eq => (3, 2 * PLACE_CYCLES),
        EffectKind::Compressor => (2, PLACE_CYCLES),
        EffectKind::Distortion | EffectKind::Gate | EffectKind::RingModulator => (1, PLACE_CYCLES),
    };
    let layers = match kind {
        EffectKind::Distortion | EffectKind::RingModulator => &line[..],
        EffectKind::Filter | EffectKind::Eq | EffectKind::Compressor | EffectKind::Gate => &filled,
    };
    dear_curve(canvas, area, (step, cycles), layers, |place| {
        let height = height.get_or_insert_with(|| Height::of(effect));
        height.at(place)
    });
}

/// Two periods of a sine behind a distortion. The tone changes nothing there.
struct Bent {
    wave: BentWave,
    mix: f32,
}

impl Bent {
    fn new(effect: &Effect) -> Self {
        let drive = Drive::limited(effect.value(distortion::DRIVE));
        let bias = Bias::limited(effect.value(distortion::BIAS));
        Self {
            wave: BentWave::new(distortion_kind(effect), drive, bias),
            mix: effect.value(distortion::MIX),
        }
    }

    fn at(&self, place: f32) -> f32 {
        /// The frames that the picture shows of a sine of 690 Hz.
        const FRAMES: f32 = 128.0;
        const PERIODS: f32 = 2.0;
        const INPUT: f32 = 0.7;
        let sine = |frame: f32| INPUT * sine_of(frame * (PERIODS / FRAMES));
        let frame = place * FRAMES;
        let input = sine(frame);
        let output = self.wave.output(sine(self.wave.sounding(frame)));
        0.5 + 0.46 * (input + self.mix * (output - input))
    }
}

/// Draws the repeats of a delay as bars, each quieter than the one before by the feedback.
fn repeats(canvas: &mut Canvas<'_>, area: Area, level: f32, feedback: f32, colour: Colour) {
    const REPEATS: i16 = 8;
    canvas.begin_part(0);
    let distance = area.width / REPEATS;
    let mut share = level;
    for repeat in 0..REPEATS {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a bar is no higher than the panel"
        )]
        let height = (f32::from(area.height) * share) as i16;
        let height = height.clamp(2, area.height);
        let (x, y) = (
            area.x + repeat * distance + 6,
            area.y + area.height - height,
        );
        let radius = (height / 2).min(5);
        canvas.rounded(Area::new(x, y, distance - 12, height), radius, colour);
        share *= feedback;
    }
}
