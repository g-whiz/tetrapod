//! The first screen of the drum kit, and the pictures of the pages of a hit.

use core::f32::consts::{FRAC_1_PI, LOG2_E};

use vave_dsp::{exp2, log2};
use vave_mod::{Norm, Place};
use vave_seq::TrackIndex;

use super::{
    CARD_RADIUS, COLUMN, COLUMN_WIDTH, GAP, Label, PANEL_RADIUS, card, hit_icons,
    live::{Live, Movable, Plot, crossed, live_curve},
    modulators,
    plot::{LINE, THIN_LINE, fall, fraction, root, sine_of},
    sound::{self, LEFT_PANEL, Look, PANEL, RIGHT_PANEL, disc, dot, point, stage, stage_place},
    text_around, text_before, value,
};
use crate::{
    HitIndex, HitKind, Interface, KitSound, Session,
    canvas::{Area, Canvas, Colour, Icon, Layer, SMALL},
    modulators::Destination,
    pages::HitPicture,
    shapes,
    sound::{KIT_PITCH, norm, place},
    theme,
};

/// The height of a hit on the first screen, and the distance between the two rows.
const HIT_HEIGHT: i16 = 85;
const HIT_DISTANCE: i16 = 89;
/// The first row and the height of the values below the hits.
const VALUES_TOP: i16 = 184;
const VALUES_HEIGHT: i16 = 52;

/// Draws the hits of the kit, and below them the pitch of all and three values of the
/// selected one.
pub(super) fn kit(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    hit_cards(canvas, interface, session);
    if canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        kit_values(canvas, interface, session);
    }
}

fn hit_cards(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let kit = session.sounds().kit();
    let colour = theme::track(interface.track()).full;
    let selected = interface.hit();
    for hit in HitIndex::all() {
        let place = i16::from(hit.number());
        let (x, y) = (GAP + place % 4 * COLUMN, GAP + place / 4 * HIT_DISTANCE);
        let area = Area::new(x, y, COLUMN_WIDTH, HIT_HEIGHT);
        if !canvas.touches(area.inset(-2)) {
            continue;
        }
        let is_selected = hit == selected;
        let (back, text) = if is_selected {
            (theme::RAISED, theme::SELECTED)
        } else {
            (theme::PANEL, theme::QUIET_TEXT)
        };
        card(canvas, area, CARD_RADIUS, is_selected, back);
        let number = Label::new(format_args!("{}", hit.number() + 1));
        text_before(canvas, number.as_str(), (x + 47, y + 13), text);
        let (_, large) = hit_icons(kit, hit);
        canvas.icon(large, (x + 10, y + 24), colour);
        if kit.choke_group(hit).is_some() {
            canvas.icon(&shapes::SMALL_CHOKE, (x + 8, y + 6), theme::TEXT);
        }
        let (name, _) = sample(session, hit);
        text_around(canvas, name.as_str(), (x + 27, y + 71), theme::TEXT);
    }
}

fn kit_values(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let track = interface.track();
    let colour = theme::track(track).full;
    let area = |x: i16, width: i16| Area::new(x, VALUES_TOP, width, VALUES_HEIGHT);
    canvas.rounded(area(GAP, COLUMN_WIDTH), CARD_RADIUS, theme::PANEL);
    canvas.rounded(area(GAP + COLUMN, 173), CARD_RADIUS, theme::RAISED);
    let numbers = interface.sound_knobs(session).unwrap_or_default();
    for (column, number) in (0..).zip(numbers) {
        let x = GAP + column * COLUMN;
        let Some(number) = number else {
            continue;
        };
        if let Some(icon) = icon(session.sounds().kit(), number) {
            canvas.icon(icon, (x + 16, VALUES_TOP + 3), colour);
        }
        if let Some((descriptor, stored)) = session.sounds().get(track, number) {
            let (label, unit) = value::text(&descriptor, stored);
            let gap = if unit.is_empty() { "" } else { " " };
            let text = Label::new(format_args!("{}{gap}{unit}", label.as_str()));
            text_around(
                canvas,
                text.as_str(),
                (x + 27, VALUES_TOP + 38),
                theme::TEXT,
            );
        }
        let destination = Destination::of_instrument(number);
        let place = modulators::in_kit(column);
        modulators::range(canvas, session, track, destination, place);
    }
}

/// Returns the name of what a hit plays.
fn sample(session: &Session, hit: HitIndex) -> (Label, &'static str) {
    let kit = session.sounds().kit();
    let number = place(hit, 0);
    let descriptor = kit.descriptor(number);
    descriptor.map_or((Label::default(), ""), |descriptor| {
        value::text(&descriptor, kit.stored(number))
    })
}

/// Returns the icon of a value of the kit.
pub(super) fn icon(kit: &KitSound, number: u8) -> Option<&'static Icon> {
    use HitKind::{Clap, Fm, Kick, Snare};
    let (hit, number) = HitIndex::of_value(number)?;
    let kind = kit.kind(hit);
    Some(match number {
        0 => hit_icons(kit, hit).0,
        1 | 3 | 10 => &shapes::SOUND_LEVEL,
        2 => &shapes::TONE,
        4 if matches!(kind, Kick | Snare | Fm) => &shapes::PITCH,
        4 => &shapes::LOW_CUT,
        5 if kind == Clap => &shapes::SPACING,
        5 => &shapes::SWEEP,
        6 => &shapes::TIME,
        7 if kind == Kick => &shapes::HOLD,
        7 if matches!(kind, Snare | Fm) => &shapes::INTERVAL,
        7 => &shapes::BITE,
        8 if kind == Snare => &shapes::MIX,
        8 if kind == Fm => &shapes::BITE,
        8 => &shapes::NOISE,
        9 | 12 => &shapes::FALL,
        11 => &shapes::SOUND_PAN,
        13 if kind == Fm => &shapes::FEEDBACK,
        13 => &shapes::DRIVE,
        14 => &shapes::CHOKE,
        KIT_PITCH => &shapes::PITCH,
        _ => return None,
    })
}

/// Draws the picture of a page of a hit in the panel above its values.
pub(super) fn picture(
    canvas: &mut Canvas<'_>,
    session: &Session,
    (track, hit): (TrackIndex, HitIndex),
    picture: HitPicture,
    look: &Look,
) {
    let sound = Hit::new(session.sounds().kit(), hit);
    let sound = Live::new(session, track, Place::Instrument, sound);
    if matches!(picture, HitPicture::Metal | HitPicture::Bursts) {
        canvas.rounded(LEFT_PANEL, PANEL_RADIUS, theme::PANEL);
        canvas.rounded(RIGHT_PANEL, PANEL_RADIUS, theme::PANEL);
    } else {
        canvas.rounded(PANEL, PANEL_RADIUS, theme::PANEL);
    }
    match picture {
        HitPicture::Drum => drum(canvas, &sound, look),
        HitPicture::Sweep => sweep(canvas, &sound, look),
        HitPicture::TwoTones => two_tones(canvas, &sound, look),
        HitPicture::Click => click(canvas, &sound, look),
        HitPicture::Metal => {
            metal(canvas, &sound, look);
            spectrum(canvas, &sound, look);
        }
        HitPicture::Bursts => {
            bursts(canvas, &sound, look);
            spectrum(canvas, &sound, look);
        }
        HitPicture::Tail => tail(canvas, &sound, look),
        HitPicture::Hits => {
            hits(canvas, &sound, look);
            return;
        }
    }
    canvas.begin_part(0);
    let (name, _) = sample(session, hit);
    let width = (SMALL.width(name.as_str()) + 8).max(37);
    let left = 228 - width;
    canvas.rounded(Area::new(left, 11, width, 20), 8, theme::RAISED);
    text_around(canvas, name.as_str(), (left + width / 2, 21), theme::TEXT);
}

/// A hit whose sound a picture shows.
#[derive(Clone, Copy)]
struct Hit<'a> {
    kit: &'a KitSound,
    number: HitIndex,
    /// The values of the hit as the modulators have moved them.
    values: [Norm; HIT_VALUES],
}

/// The number of values that a hit has.
const HIT_VALUES: usize = 15;

impl Movable for Hit<'_> {
    fn moved(mut self, number: u8, place: f32) -> Self {
        let of_hit = HitIndex::of_value(number).filter(|(hit, _)| *hit == self.number);
        let value = of_hit.and_then(|(_, number)| self.values.get_mut(usize::from(number)));
        if let Some(value) = value {
            *value = norm(place);
        }
        self
    }
}

impl<'a> Hit<'a> {
    fn new(kit: &'a KitSound, number: HitIndex) -> Self {
        let mut values = [Norm::ZERO; HIT_VALUES];
        for (value, of_hit) in values.iter_mut().zip(0..) {
            *value = kit.stored(place(number, of_hit));
        }
        Self {
            kit,
            number,
            values,
        }
    }

    fn stored(&self, number: u8) -> Norm {
        let value = self.values.get(usize::from(number));
        value.copied().unwrap_or_default()
    }

    /// Returns a stored value from 0 to 1. That of a time is the root of its share of the
    /// longest one.
    fn share(&self, number: u8) -> f32 {
        self.stored(number).to_f32()
    }

    fn value(&self, number: u8) -> f32 {
        let of_kit = place(self.number, number);
        self.kit.in_unit(of_kit, self.stored(number))
    }

    /// Returns the height that stands for a level, from 0 to 1.
    fn height(&self, number: u8) -> f32 {
        self.share(number) * self.share(number)
    }

    /// Returns the width that stands for a time of up to 8 seconds, from 0 to 1.
    fn width(&self, number: u8) -> f32 {
        let seconds = self.value(number).max(0.000_1);
        exp2(0.35 * (log2(seconds) - 3.0)).min(1.0)
    }
}

/// The values of a hit whose numbers a picture knows, as the numbers in the kit.
struct Numbers([u8; Numbers::MOST]);

impl Numbers {
    const MOST: usize = 8;

    /// Fills the free places with the first number, which changes nothing.
    fn new(hit: HitIndex, numbers: &[u8]) -> Self {
        let first = numbers.first().copied().unwrap_or_default();
        let mut of_kit = [place(hit, first); Self::MOST];
        for (of_kit, number) in of_kit.iter_mut().zip(numbers) {
            *of_kit = place(hit, *number);
        }
        Self(of_kit)
    }
}

/// The upper half of a picture that is the same above and below its middle.
const UPPER: Area = Area::new(14, 23, 212, 54);
const WHOLE: Area = Area::new(14, 23, 212, 108);

fn middle(canvas: &mut Canvas<'_>, area: Area, look: &Look) {
    canvas.fill(Area::new(area.x, 77, area.width, 1), look.guide());
}

type LiveHit<'a> = Live<Hit<'a>>;

/// Draws a curve of a hit, which these of its values change.
fn hit_curve<H: FnMut(f32) -> f32>(
    canvas: &mut Canvas<'_>,
    live: &LiveHit<'_>,
    (area, step, layers, ground): (Area, usize, &[Layer], Option<Colour>),
    numbers: &[u8],
    height: impl Fn(&Hit<'_>) -> H,
) {
    let Numbers(numbers) = Numbers::new(live.middle().number, numbers);
    let plot = Plot {
        area,
        step,
        layers,
        ground,
        numbers: &numbers,
    };
    live_curve(canvas, live, &plot, height);
}

/// Returns whether one of these values of a hit is too fast for the display.
fn is_fast(live: &LiveHit<'_>, numbers: &[u8]) -> bool {
    live.is_fast(&Numbers::new(live.middle().number, numbers).0)
}

/// Returns the colour of a wave. The area that a wave with fast values crosses would hide its
/// loudness, so such a wave is dim and has the middle of these values.
fn wave_colour(live: &LiveHit<'_>, numbers: &[u8], look: &Look) -> Colour {
    if is_fast(live, numbers) {
        crossed(look.shades.full, look.area())
    } else {
        look.shades.full
    }
}

/// Draws the tone of a hit as a wave that falls in pitch and in loudness.
fn drum(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    middle(canvas, WHOLE, look);
    let loudness = |hit: &Hit<'_>| {
        let (level, long) = (hit.height(3), (1.9 * hit.share(9)).clamp(0.02, 1.0));
        move |along: f32| level * fall((along - 0.02) / long)
    };
    let area = [Layer::BothSides(look.area())];
    let place = (UPPER, 4, &area[..], Some(look.back));
    hit_curve(canvas, live, place, &[3, 9], loudness);
    let wave = |hit: &Hit<'_>| {
        let height = loudness(hit);
        let sweep = hit.value(5) / 17.0;
        let sweep_time = sweep_time(hit);
        let speed = 0.08 * root(hit.value(4) / 52.0);
        let is_fm = hit.kit.kind(hit.number) == HitKind::Fm;
        let modulator = is_fm.then(|| Modulator::new(hit));
        let drive = if is_fm { 0.0 } else { 8.0 * hit.share(13) };
        let mut turns = 0.0;
        move |along: f32| {
            let octaves = sweep * exp2(-5.8 * along / sweep_time);
            turns += (speed * exp2(octaves)).min(0.4);
            let bend = modulator
                .as_ref()
                .map_or(0.0, |modulator| modulator.bend(turns));
            let sine = sine_of(turns + bend);
            let driven = sine * (1.0 + drive) / (1.0 + drive * sine.abs());
            0.5 + 0.5 * driven * height(along)
        }
    };
    let colour = wave_colour(live, &[3, 4, 5, 6, 7, 8, 9, 13], look);
    let layers = [Layer::Line(LINE, colour)];
    hit_curve(canvas, live, (WHOLE, 2, &layers, None), &[], wave);
}

/// The second oscillator of a tone with frequency modulation, which moves the first one.
struct Modulator {
    ratio: f32,
    /// How far it moves the first oscillator and itself, in turns.
    index: f32,
    feedback: f32,
}

impl Modulator {
    fn new(hit: &Hit<'_>) -> Self {
        /// The turns of an angle of 1.
        const TURN: f32 = FRAC_1_PI / 2.0;
        Self {
            ratio: hit.value(7),
            index: TURN * hit.value(8),
            feedback: TURN * hit.value(13),
        }
    }

    /// Returns the turns by which it moves the first oscillator, which has made `turns`.
    fn bend(&self, turns: f32) -> f32 {
        let own = turns * self.ratio;
        self.index * sine_of(own + self.feedback * sine_of(own))
    }
}

const FALLS: Area = Area::new(14, 18, 212, 112);

/// Draws the loudness of a hit as an area, which begins to fall after its hold if it `holds`.
fn loudness(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, holds: bool, look: &Look) {
    let edge = Layer::Line(THIN_LINE, look.back.mixed(look.shades.full, 192));
    let layers = [Layer::Below(look.area()), edge];
    let numbers = if holds { &[9, 7][..] } else { &[9] };
    let place = (FALLS, 2, &layers[..], Some(look.back));
    hit_curve(canvas, live, place, numbers, |hit| {
        let hold = if holds { hold(hit) } else { 0.0 };
        let long = (1.9 * hit.share(9)).clamp(0.02, 1.0);
        move |along| 0.86 * fall((along - hold) / long)
    });
}

/// Returns the width that stands for the hold of a hit.
fn hold(hit: &Hit<'_>) -> f32 {
    0.3 * hit.share(7)
}

/// Returns the time of the sweep of a hit, as a part of the picture.
fn sweep_time(hit: &Hit<'_>) -> f32 {
    hit.share(6).max(0.01)
}

/// Draws the pitch as a white line above the loudness, and marks the end of the hold.
fn sweep(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    loudness(canvas, live, true, look);
    let layers = [Layer::Line(48, look.back), Layer::Line(LINE, theme::TEXT)];
    hit_curve(canvas, live, (FALLS, 2, &layers, None), &[5, 6], |hit| {
        let (depth, time) = (0.9 * hit.share(5), sweep_time(hit));
        move |along| 0.1 + depth * fall(along / time)
    });
    canvas.begin_part(0);
    let hit = live.middle();
    if !is_fast(live, &[7]) {
        let (x, y) = point(FALLS, hold(&hit), 0.86);
        canvas.rounded(Area::new(x - 1, y - 6, 2, 12), 1, theme::TEXT);
    }
    if !is_fast(live, &[6]) {
        dot(canvas, point(FALLS, sweep_time(&hit), 0.1), look.back);
    }
}

/// Draws the pitches of both tones of a snare. The dots at their ends show the balance.
fn two_tones(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    const FIRST: f32 = 0.28;
    let second = |hit: &Hit<'_>| FIRST + 0.06 * log2(hit.value(7).max(0.125));
    loudness(canvas, live, false, look);
    for is_second in [false, true] {
        let layers = [
            Layer::Line(36, look.back),
            Layer::Line(THIN_LINE, theme::TEXT),
        ];
        let numbers = if is_second { &[5, 6, 7][..] } else { &[5, 6] };
        hit_curve(canvas, live, (FALLS, 2, &layers, None), numbers, |hit| {
            let low = if is_second { second(hit) } else { FIRST };
            let (depth, time) = (0.5 * hit.share(5), sweep_time(hit));
            move |along| low + depth * fall(along / time)
        });
    }
    canvas.begin_part(0);
    let hit = live.middle();
    let balance = hit.share(8);
    for (low, share) in [(FIRST, 1.0 - balance), (second(&hit), balance)] {
        #[expect(clippy::cast_possible_truncation, reason = "the share is from 0 to 1")]
        let radius = 2 + (6.0 * share + 0.5) as i16;
        let end = point(FALLS, 0.94, low);
        disc(canvas, end, radius + 2, look.back);
        disc(canvas, end, radius, theme::TEXT);
    }
}

/// Returns the length of a click or a noise, as a part of the picture.
fn click_length(hit: &Hit<'_>) -> f32 {
    root(hit.share(12)).max(0.03)
}

/// Draws the click of a kick or the noise of a snare as bars, which are denser when it is
/// brighter and rougher when it holds more noise. A click with fast values has only its
/// outline.
fn click(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    const NUMBERS: [u8; 4] = [1, 2, 8, 12];
    middle(canvas, WHOLE, look);
    let outline = |hit: &Hit<'_>| {
        let level = hit.height(1);
        let long = click_length(hit);
        move |along: f32| level * fall(along / long)
    };
    let layers = [Layer::BothSides(look.shades.full)];
    let place = (UPPER, 1, &layers[..], Some(look.back));
    if is_fast(live, &NUMBERS) {
        hit_curve(canvas, live, place, &NUMBERS, outline);
        return;
    }
    hit_curve(canvas, live, place, &NUMBERS, |hit| {
        let outline = outline(hit);
        let long = click_length(hit);
        let distance = 5.3 * exp2(hit.value(2) * (-1.0 / 24.0));
        let noise = if hit.kit.kind(hit.number) == HitKind::Kick {
            hit.share(8)
        } else {
            1.0
        };
        let mut bar = u32::MAX;
        let mut height = 0.0;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a picture has fewer than 212 bars"
        )]
        move |along: f32| {
            let place = along * f32::from(WHOLE.width) / distance;
            if place as u32 != bar {
                bar = place as u32;
                let rough = if bar == 0 { 1.0 } else { rough(bar) };
                height = (outline(along) * (1.0 - noise + noise * rough)).max(1.0 / 54.0);
            }
            let is_gap = fraction(place) * distance >= (distance - 1.8).max(1.0);
            if is_gap || along >= long { 0.0 } else { height }
        }
    });
}

/// Returns the height of a bar of noise from 0.35 to 1.
fn rough(bar: u32) -> f32 {
    let [high, ..] = vave_mod::hash(0, &[bar]).to_be_bytes();
    0.35 + 0.65 * f32::from(high) / 255.0
}

const LEFT: Area = Area::new(15, 23, 92, 108);

/// Draws the sound of metal as a wave that dies away. Bite adds teeth to it.
fn metal(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    /// The width of a wave in pixels.
    const PERIOD: f32 = 13.0;
    middle(canvas, LEFT, look);
    let hit = live.middle();
    let long = |hit: &Hit<'_>| 2.3 * hit.width(9) * f32::from(LEFT.width);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the width is limited to that of the panel"
    )]
    let width = if is_fast(live, &[9]) {
        LEFT.width
    } else {
        long(&hit).clamp(4.0, f32::from(LEFT.width)) as i16
    };
    let loudness = |hit: &Hit<'_>| {
        let long = long(hit);
        move |along: f32| fall(along * f32::from(width) / long)
    };
    let upper = Area::new(LEFT.x, LEFT.y, width, 54);
    let layers = [Layer::BothSides(look.area())];
    let place = (upper, 2, &layers[..], Some(look.back));
    hit_curve(canvas, live, place, &[9], loudness);
    let whole = Area::new(LEFT.x, LEFT.y, width, LEFT.height);
    let layers = [Layer::Line(16, wave_colour(live, &[7, 9], look))];
    hit_curve(canvas, live, (whole, 1, &layers, None), &[], |hit| {
        let height = loudness(hit);
        let teeth = 0.75 * hit.share(7);
        move |along: f32| {
            let turns = along * f32::from(width) / PERIOD;
            let tooth = 4.0 * (fraction(turns * 2.63 + 0.25) - 0.5).abs() - 1.0;
            let wave = (1.0 - teeth) * sine_of(turns) + teeth * tooth;
            0.5 + 0.5 * height(along) * wave
        }
    });
}

/// Draws the bursts of a clap, of which the last one is the longest.
fn bursts(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    middle(canvas, LEFT, look);
    let upper = Area::new(LEFT.x, LEFT.y, LEFT.width, 54);
    let layers = [Layer::BothSides(look.shades.full)];
    let place = (upper, 1, &layers[..], Some(look.back));
    hit_curve(canvas, live, place, &[5, 9], |hit| {
        let distance = 0.05 + 0.24 * hit.share(5);
        let long = 0.05 + 0.9 * hit.share(9);
        move |along: f32| {
            let last = along - 3.0 * distance;
            if last >= 0.0 {
                fall(last / (1.8 * long))
            } else {
                0.85 * fall(fraction(along / distance) * distance / long)
            }
        }
    });
}

/// Draws which part of the sound passes its filters. The grey area is what the low cut
/// takes away.
fn spectrum(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    let area = Area::new(133, 38, 92, 92);
    let edge = |hit: &Hit<'_>| 0.34 + hit.value(4) * (0.9 / 64.0);
    let whole = |hit: &Hit<'_>| {
        let peak = 0.66 + hit.value(2) * (0.75 / 64.0);
        move |along: f32| {
            let distance = (along - peak) / 0.085;
            0.5 + 0.42 * exp2((-LOG2_E * distance * distance).max(-20.0))
        }
    };
    let kept = |hit: &Hit<'_>| {
        let (edge, whole) = (edge(hit), whole(hit));
        move |along: f32| {
            let below = exp2((53.15 * (edge - along)).clamp(-20.0, 20.0));
            whole(along) / root(1.0 + below)
        }
    };
    let numbers = [2, 4];
    if !is_fast(live, &numbers) {
        let grey = [Layer::Below(look.back.mixed(theme::QUIET_TEXT, 72))];
        let place = (area, 2, &grey[..], Some(look.back));
        hit_curve(canvas, live, place, &numbers, whole);
    }
    let layers = look.filled();
    let place = (area, 2, &layers[..], Some(look.back));
    hit_curve(canvas, live, place, &numbers, kept);
    if is_fast(live, &numbers) {
        return;
    }
    canvas.begin_part(0);
    let hit = live.middle();
    let edge = edge(&hit);
    dot(canvas, point(area, edge, kept(&hit)(edge)), look.back);
}

/// Draws the main part of a sound in front of its tail.
fn tail(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    middle(canvas, WHOLE, look);
    for (level, decay, colour) in [(1, 12, look.area()), (3, 9, look.shades.full)] {
        let layers = [Layer::BothSides(colour)];
        let place = (UPPER, 2, &layers[..], Some(look.back));
        hit_curve(canvas, live, place, &[level, decay], |hit| {
            let (height, width) = (hit.height(level), hit.width(decay));
            move |along| height * fall(along / width)
        });
    }
}

/// Draws the hit at its place between left and right, and dots for the others. Hits that
/// stop it stand in the corner.
fn hits(canvas: &mut Canvas<'_>, live: &LiveHit<'_>, look: &Look) {
    let hit = &live.middle();
    stage(canvas, look);
    let at = |number: HitIndex| {
        let stored = |value: u8| hit.kit.stored(place(number, value));
        stage_place(stored(11), stored(10))
    };
    for other in HitIndex::all().filter(|other| *other != hit.number) {
        disc(
            canvas,
            at(other),
            4,
            look.back.mixed(theme::QUIET_TEXT, 205),
        );
    }
    if let Some(group) = hit.kit.choke_group(hit.number) {
        let is_member = |other: &HitIndex| hit.kit.choke_group(*other) == Some(group);
        let mut x = 18;
        let count = HitIndex::all().filter(is_member).count();
        let width = 6 + 26 * i16::try_from(count).unwrap_or_default();
        canvas.rounded(Area::new(12, 12, width, 28), 9, theme::RAISED);
        for member in HitIndex::all().filter(is_member) {
            let colour = if member == hit.number {
                theme::TEXT
            } else {
                theme::QUIET_TEXT
            };
            canvas.icon(hit_icons(hit.kit, member).0, (x, 16), colour);
            x += 26;
        }
    }
    let (_, large) = hit_icons(hit.kit, hit.number);
    let place = |hit: &Hit<'_>| stage_place(hit.stored(11), hit.stored(10));
    let numbers = Numbers::new(hit.number, &[10, 11]).0;
    sound::live_tile(canvas, (live, &numbers), place, (large, 17), look);
}
