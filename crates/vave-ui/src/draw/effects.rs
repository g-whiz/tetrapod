//! The chain of the insert effects of a track, and the pages of the effects.

use vave_dsp::{
    compressor::{self, Knee, Makeup, Ratio, Threshold},
    distortion::{BentWave, Bias, Drive, Kind},
    eq::{self, BandFrequency, Gain, Peak, Quality, Shelf},
    exp2,
};
use vave_mod::{Curve, Descriptor, Norm, Place, Sum};

use super::{
    CARD_RADIUS, COLUMN, COLUMN_WIDTH, GAP, PANEL_RADIUS, card,
    live::{CURVES, Live, Plot, live_curve, swept, widened},
    modulators,
    plot::{LINE, curve, fall, root, sine_of},
    sound::{
        PANEL, Pass, QUIET_SHARE, Response, Slope, VALUES_HEIGHT, VALUES_TOP, between, colours,
        empty_card, filled, live_response, marks, point, value_area, value_card, value_text,
    },
    value,
};
use crate::{
    Effect, EffectKind, Interface, Session,
    canvas::{Area, Canvas, Colour, Icon, Layer},
    effects::{ON, compressor as dynamics, distortion, eq as band, filter, gate, ring_modulator},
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
    let shows_values = canvas.shows(VALUES_TOP, VALUES_HEIGHT);
    for (column, (slot, effect)) in (0..).zip(session.effects().slots(interface.track())) {
        canvas.begin_part(0);
        let is_selected = slot == interface.slot();
        let place = Place::Insert(slot);
        let live = Live::new(session, interface.track(), place, *effect);
        slot_card(canvas, column, &live.middle(), (full, is_selected));
        if !shows_values {
            continue;
        }
        let mix = effect.kind().map(EffectKind::mix);
        let value = mix.and_then(|number| {
            effect.get(number).map(|(descriptor, stored)| Value {
                icon: &shapes::MIX,
                descriptor: *descriptor,
                stored,
                has_effect: effect.is_on(),
                destination: effect.is_on().then_some(Destination { place, number }),
            })
        });
        value_in(canvas, column, value, (interface, session, full));
    }
    if !shows_values {
        return;
    }
    let effect = interface.effect(session);
    let switch = effect.get(ON).map(|(descriptor, stored)| Value {
        icon: &shapes::POWER,
        descriptor: *descriptor,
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
    if let Some(number) = effect.mix()
        && canvas.shows(WAY_TOP, SLOTS_TOP - WAY_TOP)
    {
        let mix = effect.value(number);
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
        let place = Place::Insert(interface.slot());
        let live = Live::new(session, interface.track(), place, effect);
        insert_picture(canvas, &live, area, (full, theme::PANEL));
    }
    let place = Place::Insert(interface.slot());
    page(canvas, interface, session, full, |number| {
        let (descriptor, stored) = effect.get(number)?;
        Some(Value {
            icon: insert_icon(effect.kind()?, number),
            descriptor: *descriptor,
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
        modulators::range(canvas, session, interface.track(), destination, place);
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
        (EffectKind::Eq, band::LOW_GAIN) => &shapes::LOW_SHELF,
        (EffectKind::Eq, band::FIRST_GAIN | band::SECOND_GAIN) => &shapes::PEAK,
        (EffectKind::Eq, band::HIGH_GAIN) => &shapes::HIGH_SHELF,
        (EffectKind::Eq, band::FIRST_WIDTH | band::SECOND_WIDTH) => &shapes::WIDTH,
        (
            EffectKind::Eq,
            band::LOW_FREQUENCY
            | band::FIRST_FREQUENCY
            | band::SECOND_FREQUENCY
            | band::HIGH_FREQUENCY,
        )
        | (EffectKind::RingModulator, ring_modulator::FREQUENCY) => &shapes::FREQUENCY,
        (EffectKind::Compressor, dynamics::THRESHOLD) | (EffectKind::Gate, gate::THRESHOLD) => {
            &shapes::THRESHOLD
        }
        (EffectKind::Compressor, dynamics::RATIO) => &shapes::RATIO,
        (EffectKind::Compressor, dynamics::KNEE) => &shapes::KNEE,
        (EffectKind::Compressor, dynamics::ATTACK) | (EffectKind::Gate, gate::ATTACK) => {
            &shapes::ATTACK
        }
        (EffectKind::Compressor, dynamics::RELEASE) | (EffectKind::Gate, gate::RELEASE) => {
            &shapes::RELEASE
        }
        (EffectKind::Compressor, dynamics::MAKEUP) => &shapes::MAKEUP,
        (EffectKind::Gate, gate::HOLD) => &shapes::HOLD,
        (EffectKind::Gate, gate::FLOOR) => &shapes::FLOOR,
        (
            EffectKind::Filter
            | EffectKind::Distortion
            | EffectKind::Eq
            | EffectKind::Compressor
            | EffectKind::Gate
            | EffectKind::RingModulator,
            _,
        ) => &shapes::MIX,
    }
}

/// The frequencies from the left to the right edge of the pictures of filters.
const FREQUENCIES: Curve = Curve::Exponential {
    min: 20.0,
    octaves: Response::OCTAVES,
};

/// Returns the frequency at a place of the picture of an equalizer.
fn hertz(place: f32) -> f32 {
    FREQUENCIES.apply(Sum::new(place))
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
    let shelf =
        |[of_frequency, of_gain]: [u8; 2]| Shelf::new(frequency(of_frequency), gain(of_gain));
    let peak = |[of_frequency, of_gain, of_width]: [u8; 3]| {
        let quality = Quality::limited(effect.value(of_width));
        Peak::new(frequency(of_frequency), gain(of_gain), quality)
    };
    eq::Response::new(
        shelf([band::LOW_FREQUENCY, band::LOW_GAIN]),
        peak([band::FIRST_FREQUENCY, band::FIRST_GAIN, band::FIRST_WIDTH]),
        peak([
            band::SECOND_FREQUENCY,
            band::SECOND_GAIN,
            band::SECOND_WIDTH,
        ]),
        shelf([band::HIGH_FREQUENCY, band::HIGH_GAIN]),
    )
}

/// Returns the function that gives the lowest and the highest place of some equalizers. It joins
/// their peaks, which can be narrower than the way from one to the next.
fn equalizer_range(effects: &[Effect; CURVES]) -> impl Fn(f32) -> (f32, f32) + use<> {
    let responses = effects.each_ref().map(equalizer);
    let peaks = [band::FIRST_FREQUENCY, band::SECOND_FREQUENCY].map(|number| {
        let mut peaks = [(0.0, 0.0); CURVES];
        for ((peak, effect), response) in peaks.iter_mut().zip(effects).zip(&responses) {
            let hertz = effect.value(number);
            let place = FREQUENCIES.place_of(hertz);
            *peak = (place, level_height(response.decibels(hertz)));
        }
        peaks
    });
    move |place| {
        let (low, high) = eq::Response::range(&responses, hertz(place));
        let peaks = peaks.iter().filter_map(|peaks| between(peaks, place));
        peaks.fold((level_height(low), level_height(high)), widened)
    }
}

/// Draws the picture of an insert effect from its values, which is dim for one that is off.
fn insert_picture(
    canvas: &mut Canvas<'_>,
    live: &Live<Effect>,
    area: Area,
    (full, back): (Colour, Colour),
) {
    let effect = live.middle();
    let Some(kind) = effect.kind() else {
        return;
    };
    let colour = kind_colour(&effect, full, back);
    let wave = [Layer::Line(LINE, colour)];
    let filled = filled(colour, back);
    let (step, layers) = match kind {
        EffectKind::Filter | EffectKind::Eq => (3, &filled[..]),
        EffectKind::Compressor => (2, &filled[..]),
        EffectKind::Gate => (1, &filled[..]),
        EffectKind::Distortion | EffectKind::RingModulator => (1, &wave[..]),
    };
    let plot = Plot {
        area,
        step,
        layers,
        ground: Some(back),
        numbers: kind.drawn(),
    };
    match kind {
        EffectKind::Filter => live_response(canvas, live, &plot, |effect| {
            let cutoff = effect.stored(filter::CUTOFF);
            let resonance = effect.value(filter::RESONANCE);
            Response::new(filter_type(effect), cutoff, resonance)
        }),
        EffectKind::Distortion => live_curve(canvas, live, &plot, |effect| {
            let bent = Bent::new(effect);
            move |place| bent.at(place)
        }),
        EffectKind::Eq => levels(canvas, live, &plot),
        EffectKind::Compressor => compressor(canvas, live, &plot),
        EffectKind::Gate => gate(canvas, live, &plot),
        EffectKind::RingModulator => carrier(canvas, live, &plot),
    }
}

/// Draws the level of each frequency behind an equalizer.
fn levels(canvas: &mut Canvas<'_>, live: &Live<Effect>, plot: &Plot<'_>) {
    if live.is_fast(plot.numbers) {
        swept(canvas, plot, || equalizer_range(&live.along()));
        return;
    }
    live_curve(canvas, live, plot, |effect| {
        let response = equalizer(effect);
        move |place| level_height(response.decibels(hertz(place)))
    });
}

/// Draws a slow sine behind a ring modulator.
fn carrier(canvas: &mut Canvas<'_>, live: &Live<Effect>, plot: &Plot<'_>) {
    /// The periods of the slowest carrier in the picture, and the octaves to the fastest. The
    /// octaves of the sound would not fit.
    const PERIODS: f32 = 2.0;
    const OCTAVES: f32 = 3.6;
    live_curve(canvas, live, plot, |effect| {
        let frequency = effect.stored(ring_modulator::FREQUENCY);
        let periods = PERIODS * exp2(OCTAVES * frequency.to_f32());
        let mix = effect.value(ring_modulator::MIX);
        move |place| {
            let carrier = 1.0 - mix + mix * sine_of(periods * place);
            0.5 + 0.48 * sine_of(place) * carrier
        }
    });
}

/// Draws the level behind a compressor for each level of a constant sound, both from -60 to
/// 0 dB.
fn compressor(canvas: &mut Canvas<'_>, live: &Live<Effect>, plot: &Plot<'_>) {
    const LOWEST: f32 = -60.0;
    live_curve(canvas, live, plot, |effect| {
        let response = compressor::Response::new(
            Threshold::limited(effect.value(dynamics::THRESHOLD)),
            Ratio::limited(effect.value(dynamics::RATIO)),
            Knee::limited(effect.value(dynamics::KNEE)),
            Makeup::limited(effect.value(dynamics::MAKEUP)),
        );
        move |place| 1.0 - response.output(LOWEST * (1.0 - place)) / LOWEST
    });
}

/// Draws the gain of a gate that a short sound opens, and the threshold as a line.
fn gate(canvas: &mut Canvas<'_>, live: &Live<Effect>, plot: &Plot<'_>) {
    /// The place at which the sound begins, the width of the longest stage, and the height of
    /// the open gate.
    const START: f32 = 0.1;
    const STAGE: f32 = 0.27;
    const OPEN: f32 = 0.94;
    const STAGES: [u8; 3] = [gate::ATTACK, gate::HOLD, gate::RELEASE];
    let [attack, hold, release] = STAGES;
    let plot = Plot {
        numbers: &[gate::FLOOR, attack, hold, release],
        ..*plot
    };
    live_curve(canvas, live, &plot, |effect| {
        let floor = root(effect.value(gate::FLOOR));
        let [attack, hold, release] =
            STAGES.map(|number| STAGE * root(effect.stored(number).to_f32()).max(0.01));
        move |place| {
            let since = place - START;
            let open = if since < 0.0 {
                0.0
            } else if since < attack {
                since / attack
            } else {
                fall((since - attack - hold) / release)
            };
            OPEN * (floor + (1.0 - floor) * open)
        }
    });
    canvas.begin_part(0);
    let row = |effect: &Effect| {
        let height = OPEN * effect.stored(gate::THRESHOLD).to_f32();
        point(plot.area, 0.0, height).1
    };
    let (rows, share) = if live.is_fast(&[gate::THRESHOLD]) {
        ([row(&live.lowest()), row(&live.highest())], 80)
    } else {
        ([row(&live.middle()); 2], 160)
    };
    let colour = theme::PANEL.mixed(theme::TEXT, share);
    for row in rows {
        canvas.fill(Area::new(plot.area.x, row, plot.area.width, 1), colour);
    }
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
