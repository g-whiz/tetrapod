//! The first screen of the drum kit, and the pictures of the pages of a hit.

use core::f32::consts::LOG2_E;

use vave_dsp::{exp2, log2};

use super::{
    CARD_RADIUS, COLUMN, COLUMN_WIDTH, GAP, KIT_ICONS, Label, PANEL_RADIUS, card,
    plot::{CURVE_CYCLES, LINE, Plot, THIN_LINE, fall, fraction, root, sine_of},
    sound::{self, LEFT_PANEL, Look, PANEL, RIGHT_PANEL, disc, dot, point, stage, stage_place},
    text_around, text_before, value,
};
use crate::{
    HitKind, Interface, KitSound, Session,
    canvas::{Area, Canvas, Icon},
    pages::{HitPicture, KIT_VALUES},
    shapes,
    sound::{HIT_NUMBERS, HITS, place},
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
    let kit = session.sounds().kit();
    let track = interface.track();
    let colour = theme::track(track).full;
    for hit in 0..HITS {
        let x = GAP + i16::from(hit % 4) * COLUMN;
        let y = GAP + i16::from(hit / 4) * HIT_DISTANCE;
        let area = Area::new(x, y, COLUMN_WIDTH, HIT_HEIGHT);
        if !canvas.touches(area.inset(-2)) {
            continue;
        }
        let is_selected = hit == interface.sound();
        let (back, text) = if is_selected {
            (theme::RAISED, theme::SELECTED)
        } else {
            (theme::PANEL, theme::QUIET_TEXT)
        };
        card(canvas, area, CARD_RADIUS, is_selected, back);
        let number = Label::new(format_args!("{}", hit + 1));
        text_before(canvas, number.as_str(), (x + 47, y + 13), text);
        if let Some((_, large)) = KIT_ICONS.get(usize::from(hit)) {
            canvas.icon(large, (x + 10, y + 24), colour);
        }
        if kit.choke_group(hit).is_some() {
            canvas.icon(&shapes::SMALL_CHOKE, (x + 8, y + 6), theme::TEXT);
        }
        let (name, _) = sample(session, hit);
        text_around(canvas, name.as_str(), (x + 27, y + 71), theme::TEXT);
    }
    if !canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        return;
    }
    let area = |x: i16, width: i16| Area::new(x, VALUES_TOP, width, VALUES_HEIGHT);
    canvas.rounded(area(GAP, COLUMN_WIDTH), CARD_RADIUS, theme::PANEL);
    canvas.rounded(area(GAP + COLUMN, 173), CARD_RADIUS, theme::RAISED);
    let icons: [&'static Icon; 4] = [
        &shapes::PITCH,
        &shapes::SOUND_PAN,
        &shapes::CHOKE,
        &shapes::SOUND_LEVEL,
    ];
    for (column, (icon, number)) in (0..).zip(icons.into_iter().zip(KIT_VALUES)) {
        let x = GAP + column * COLUMN;
        canvas.icon(icon, (x + 16, VALUES_TOP + 3), colour);
        let number = place(interface.sound(), number.unwrap_or_default());
        let sounds = session.sounds();
        if let Some(descriptor) = sounds.descriptor(track, number) {
            let (label, unit) = value::text(&descriptor, sounds.stored(track, number));
            let gap = if unit.is_empty() { "" } else { " " };
            let text = Label::new(format_args!("{}{gap}{unit}", label.as_str()));
            text_around(
                canvas,
                text.as_str(),
                (x + 27, VALUES_TOP + 38),
                theme::TEXT,
            );
        }
    }
}

/// Returns the name of what a hit plays.
fn sample(session: &Session, hit: u8) -> (Label, &'static str) {
    let number = place(hit, 0);
    let value = session.sounds().kit().stored(number);
    let descriptor = session.sounds().kit().descriptor(number);
    descriptor.map_or((Label::new(format_args!("")), ""), |descriptor| {
        value::text(&descriptor, value)
    })
}

/// Returns the icon of a value of the kit.
pub(super) fn icon(kit: &KitSound, number: u8) -> Option<&'static Icon> {
    use HitKind::{Clap, Kick, Snare};
    let (hit, number) = (number / HIT_NUMBERS, number % HIT_NUMBERS);
    let kind = kit.kind(hit);
    Some(match number {
        0 => KIT_ICONS.get(usize::from(hit))?.0,
        1 | 3 | 10 => &shapes::SOUND_LEVEL,
        2 => &shapes::TONE,
        4 if matches!(kind, Kick | Snare) => &shapes::PITCH,
        4 => &shapes::LOW_CUT,
        5 if kind == Clap => &shapes::SPACING,
        5 => &shapes::SWEEP,
        6 => &shapes::TIME,
        7 if kind == Kick => &shapes::HOLD,
        7 if kind == Snare => &shapes::INTERVAL,
        7 => &shapes::BITE,
        8 if kind == Snare => &shapes::MIX,
        8 => &shapes::NOISE,
        9 | 12 => &shapes::FALL,
        11 => &shapes::SOUND_PAN,
        13 => &shapes::DRIVE,
        14 => &shapes::CHOKE,
        _ => return None,
    })
}

/// Draws the picture of a page of a hit in the panel above its values.
pub(super) fn picture(
    canvas: &mut Canvas<'_>,
    session: &Session,
    hit: u8,
    picture: HitPicture,
    look: &Look,
) {
    let sound = Hit {
        kit: session.sounds().kit(),
        number: hit,
    };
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
    canvas.rounded(Area::new(191, 11, 37, 20), 8, theme::RAISED);
    text_around(canvas, name.as_str(), (209, 21), theme::TEXT);
}

/// A hit whose sound a picture shows.
struct Hit<'a> {
    kit: &'a KitSound,
    number: u8,
}

impl Hit<'_> {
    /// Returns a stored value from 0 to 1. That of a time is the root of its share of the
    /// longest one.
    fn share(&self, number: u8) -> f32 {
        self.kit.stored(place(self.number, number)).to_f32()
    }

    fn value(&self, number: u8) -> f32 {
        self.kit.value(self.number, number)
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

/// The upper half of a picture that is the same above and below its middle.
const UPPER: Area = Area::new(14, 23, 212, 54);
const WHOLE: Area = Area::new(14, 23, 212, 108);

fn middle(canvas: &mut Canvas<'_>, area: Area, look: &Look) {
    canvas.fill(Area::new(area.x, 77, area.width, 1), look.guide());
}

/// Returns whether a curve in an area has to be computed.
fn begins(canvas: &mut Canvas<'_>, area: Area) -> bool {
    canvas.touches(area.inset(-6)) && canvas.begin_part(CURVE_CYCLES)
}

/// Draws the tone of a hit as a wave that falls in pitch and in loudness.
fn drum(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    middle(canvas, WHOLE, look);
    let (level, long) = (hit.height(3), (1.9 * hit.share(9)).clamp(0.02, 1.0));
    let height = |along: f32| level * fall((along - 0.02) / long);
    if begins(canvas, WHOLE) {
        Plot::new(UPPER, 4, height).fill_both_sides(canvas, look.area());
    }
    if !begins(canvas, WHOLE) {
        return;
    }
    let sweep = hit.value(5) / 17.0;
    let sweep_time = hit.share(6).max(0.01);
    let (pace, drive) = (0.08 * root(hit.value(4) / 52.0), 8.0 * hit.share(13));
    let mut turns = 0.0;
    let wave = |along: f32| {
        let octaves = sweep * exp2(-5.8 * along / sweep_time);
        turns += (pace * exp2(octaves)).min(0.4);
        let sine = sine_of(turns);
        let driven = sine * (1.0 + drive) / (1.0 + drive * sine.abs());
        0.5 + 0.5 * driven * height(along)
    };
    Plot::new(WHOLE, 2, wave).stroke(canvas, LINE, look.shades.full);
}

const FALLS: Area = Area::new(14, 18, 212, 112);

/// Draws the loudness of a hit as an area, which begins to fall after `hold`.
fn loudness(canvas: &mut Canvas<'_>, hit: &Hit<'_>, hold: f32, look: &Look) {
    if !begins(canvas, FALLS) {
        return;
    }
    let long = (1.9 * hit.share(9)).clamp(0.02, 1.0);
    let height = |along: f32| 0.86 * fall((along - hold) / long);
    let plot = Plot::new(FALLS, 1, height);
    plot.fill(canvas, look.area());
    plot.stroke(canvas, THIN_LINE, look.back.mixed(look.shades.full, 192));
}

/// Draws the pitch as a white line above the loudness, and marks the end of the hold.
fn sweep(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    let hold = 0.3 * hit.share(7);
    loudness(canvas, hit, hold, look);
    if !begins(canvas, FALLS) {
        return;
    }
    let (depth, time) = (0.9 * hit.share(5), hit.share(6).max(0.01));
    let pitch = Plot::new(FALLS, 1, |along| 0.1 + depth * fall(along / time));
    pitch.stroke(canvas, 48, look.back);
    pitch.stroke(canvas, LINE, theme::TEXT);
    let (x, y) = point(FALLS, hold, 0.86);
    canvas.rounded(Area::new(x - 1, y - 6, 2, 12), 1, theme::TEXT);
    dot(canvas, point(FALLS, time, 0.1), look.back);
}

/// Draws the pitches of both tones of a snare. The dots at their ends show the balance.
fn two_tones(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    loudness(canvas, hit, 0.0, look);
    let (depth, time) = (0.5 * hit.share(5), hit.share(6).max(0.01));
    let second = 0.28 + 0.06 * log2(hit.value(7).max(0.125));
    for low in [0.28, second] {
        if !begins(canvas, FALLS) {
            continue;
        }
        let pitch = Plot::new(FALLS, 1, |along| low + depth * fall(along / time));
        pitch.stroke(canvas, 36, look.back);
        pitch.stroke(canvas, THIN_LINE, theme::TEXT);
    }
    canvas.begin_part(0);
    let balance = hit.share(8);
    for (low, share) in [(0.28, 1.0 - balance), (second, balance)] {
        #[expect(clippy::cast_possible_truncation, reason = "the share is from 0 to 1")]
        let radius = 2 + (6.0 * share + 0.5) as i16;
        let end = point(FALLS, 0.94, low);
        disc(canvas, end, radius + 2, look.back);
        disc(canvas, end, radius, theme::TEXT);
    }
}

/// Draws the click of a kick or the noise of a snare as bars, which are denser when it is
/// brighter and rougher when it holds more noise.
fn click(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    middle(canvas, WHOLE, look);
    if !begins(canvas, WHOLE) {
        return;
    }
    let level = hit.height(1);
    let long = root(hit.share(12)).max(0.03);
    let distance = 5.3 * exp2(hit.value(2) * (-1.0 / 24.0));
    let noise = if hit.kit.kind(hit.number) == HitKind::Kick {
        hit.share(8)
    } else {
        1.0
    };
    let mut bar = u32::MAX;
    let mut height = 0;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a picture has fewer than 212 bars, and a height is at most 54 pixels"
    )]
    let lines = (0_i16..WHOLE.width).map(|column| {
        let place = f32::from(column) / distance;
        let along = f32::from(column) / f32::from(WHOLE.width) / long;
        if place as u32 != bar {
            bar = place as u32;
            let rough = if bar == 0 { 1.0 } else { rough(bar) };
            let share = level * fall(along) * (1.0 - noise + noise * rough);
            height = (share * 54.0 * 16.0) as i16;
        }
        let is_gap = fraction(place) * distance >= (distance - 1.8).max(1.0);
        if is_gap || along >= 1.0 {
            (0, 0)
        } else {
            (77 * 16 - height.max(16), 77 * 16 + height.max(16))
        }
    });
    canvas.lines(WHOLE.x, lines, look.shades.full);
}

/// Returns the height of a bar of noise from 0.35 to 1.
fn rough(bar: u32) -> f32 {
    let word = bar.wrapping_mul(0x9e37_79b1) ^ 0x5bd1_e995;
    let [.., high] = word.wrapping_mul(0x85eb_ca6b).to_be_bytes();
    0.35 + 0.65 * f32::from(high) / 255.0
}

const LEFT: Area = Area::new(15, 23, 92, 108);

/// Draws the sound of metal as a wave that dies away. Bite adds teeth to it.
fn metal(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    /// The width of a wave in pixels.
    const PERIOD: f32 = 13.0;
    middle(canvas, LEFT, look);
    let long = 2.3 * hit.width(9) * f32::from(LEFT.width);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the width is limited to that of the panel"
    )]
    let width = long.clamp(4.0, f32::from(LEFT.width)) as i16;
    let height = |along: f32| fall(along * f32::from(width) / long);
    let upper = Area::new(LEFT.x, LEFT.y, width, 54);
    if begins(canvas, LEFT) {
        Plot::new(upper, 2, height).fill_both_sides(canvas, look.area());
    }
    if !begins(canvas, LEFT) {
        return;
    }
    let teeth = 0.75 * hit.share(7);
    let wave = |along: f32| {
        let turns = along * f32::from(width) / PERIOD;
        let tooth = 4.0 * (fraction(turns * 2.63 + 0.25) - 0.5).abs() - 1.0;
        let wave = (1.0 - teeth) * sine_of(turns) + teeth * tooth;
        0.5 + 0.5 * height(along) * wave
    };
    let whole = Area::new(LEFT.x, LEFT.y, width, LEFT.height);
    Plot::new(whole, 1, wave).stroke(canvas, 16, look.shades.full);
}

/// Draws the bursts of a clap, of which the last one is the longest.
fn bursts(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    middle(canvas, LEFT, look);
    if !begins(canvas, LEFT) {
        return;
    }
    let distance = 0.05 + 0.24 * hit.share(5);
    let long = 0.05 + 0.9 * hit.share(9);
    let height = |along: f32| {
        let last = along - 3.0 * distance;
        if last >= 0.0 {
            fall(last / (1.8 * long))
        } else {
            0.85 * fall(fraction(along / distance) * distance / long)
        }
    };
    let upper = Area::new(LEFT.x, LEFT.y, LEFT.width, 54);
    let plot = Plot::new(upper, 1, height);
    plot.fill_both_sides(canvas, look.shades.full);
}

/// Draws which part of the sound passes its filters. The grey area is what the low cut
/// takes away.
fn spectrum(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    let area = Area::new(133, 38, 92, 92);
    let peak = 0.66 + hit.value(2) * (0.75 / 64.0);
    let edge = 0.34 + hit.value(4) * (0.9 / 64.0);
    let whole = |along: f32| {
        let distance = (along - peak) / 0.085;
        0.5 + 0.42 * exp2((-LOG2_E * distance * distance).max(-20.0))
    };
    let kept = |along: f32| {
        let below = exp2((53.15 * (edge - along)).clamp(-20.0, 20.0));
        whole(along) / root(1.0 + below)
    };
    if begins(canvas, area) {
        Plot::new(area, 2, whole).fill(canvas, look.back.mixed(theme::QUIET_TEXT, 72));
    }
    if !begins(canvas, area) {
        return;
    }
    let passes = Plot::new(area, 2, kept);
    passes.fill(canvas, look.area());
    passes.stroke(canvas, LINE, look.shades.full);
    dot(canvas, point(area, edge, kept(edge)), look.back);
}

/// Draws the main part of a sound in front of its tail.
fn tail(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    middle(canvas, WHOLE, look);
    for (level, decay, colour) in [(1, 12, look.area()), (3, 9, look.shades.full)] {
        if begins(canvas, WHOLE) {
            let (height, width) = (hit.height(level), hit.width(decay));
            let plot = Plot::new(UPPER, 2, |along| height * fall(along / width));
            plot.fill_both_sides(canvas, colour);
        }
    }
}

/// Draws the hit at its place between left and right, and dots for the others. Hits that
/// stop it stand in the corner.
fn hits(canvas: &mut Canvas<'_>, hit: &Hit<'_>, look: &Look) {
    stage(canvas, look);
    let at = |number: u8| {
        let stored = |value: u8| hit.kit.stored(place(number, value));
        stage_place(stored(11), stored(10))
    };
    for other in (0..HITS).filter(|other| *other != hit.number) {
        disc(
            canvas,
            at(other),
            4,
            look.back.mixed(theme::QUIET_TEXT, 205),
        );
    }
    if let Some(group) = hit.kit.choke_group(hit.number) {
        let is_member = |other: &u8| hit.kit.choke_group(*other) == Some(group);
        let mut x = 18;
        let count = (0..HITS).filter(is_member).count();
        let width = 6 + 26 * i16::try_from(count).unwrap_or_default();
        canvas.rounded(Area::new(12, 12, width, 28), 9, theme::RAISED);
        for member in (0..HITS).filter(is_member) {
            let colour = if member == hit.number {
                theme::TEXT
            } else {
                theme::QUIET_TEXT
            };
            if let Some((icon, _)) = KIT_ICONS.get(usize::from(member)) {
                canvas.icon(icon, (x, 16), colour);
            }
            x += 26;
        }
    }
    if let Some((_, large)) = KIT_ICONS.get(usize::from(hit.number)) {
        sound::tile(canvas, at(hit.number), (large, 17), look);
    }
}
