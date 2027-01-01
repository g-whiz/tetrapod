//! The first screen of a synthesizer, and the pages of the sounds.

use vave_dsp::{
    exp2, log2,
    oscillator::{Picture as Wave, Shape},
};
use vave_engine::synthesizer::voice_place;
use vave_mod::{Norm, Place};
use vave_seq::TrackIndex;

use super::{
    CARD_RADIUS, CARD_SIZE, COLUMN, COLUMN_WIDTH, GAP, PANEL_RADIUS, card, card_place, chops,
    drums,
    live::{CURVES, Live, Movable, Plot, crossed, live_curve, swept, widened},
    modulators,
    plot::{LINE, curve, fall, root},
    text_around, text_before, value,
};
use crate::{
    Interface, Session, TrackKind,
    canvas::{Area, Canvas, Colour, Icon, LARGE, Layer, NARROW, SMALL},
    chop::ChopValue,
    modulators::Destination,
    pages::{CARDS, MAIN_VALUES, Picture, SynthesizerPicture},
    shapes,
    sound::{LEGATO, MODE, SHAPES, Sounds, SynthesizerSound, UNISON},
    theme::{self, TrackShades},
};

/// The panel above the values, and its two halves.
pub(super) const PANEL: Area = Area::new(GAP, GAP, 232, 138);
pub(super) const LEFT_PANEL: Area = Area::new(GAP, GAP, 114, 138);
pub(super) const RIGHT_PANEL: Area = Area::new(122, GAP, 114, 138);
/// The first row of the values below the panel, and their height.
pub(super) const VALUES_TOP: i16 = 146;
pub(super) const VALUES_HEIGHT: i16 = 74;
/// The row of the marks for the pages.
const MARKS_TOP: i16 = 227;

/// The part of the colour of a track in the area under a curve, of 256.
const AREA_SHARE: u16 = 92;
/// The part of a colour that stays in the icon of a value without an effect, of 256.
pub(super) const QUIET_SHARE: u16 = 102;

/// The number of the resonance of a synthesizer.
const RESONANCE: u8 = 9;
/// The number of its cutoff.
const CUTOFF: u8 = 8;

/// Draws the four cards of a synthesizer, each with its main value.
pub(super) fn synthesizer(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let track = interface.track();
    let Some(sound) = session.sounds().synthesizer(track) else {
        return;
    };
    let live = Live::new(session, track, Place::Instrument, sound.clone());
    let shades = theme::track(track);
    for (number, value_number) in (0..CARDS).zip(MAIN_VALUES) {
        let (x, y) = card_place(number);
        let area = Area::new(x, y, CARD_SIZE, CARD_SIZE);
        if !canvas.touches(area.inset(-2)) {
            continue;
        }
        let is_selected = number == interface.sound();
        let back = if is_selected {
            theme::RAISED
        } else {
            theme::PANEL
        };
        canvas.begin_part(0);
        card(canvas, area, PANEL_RADIUS, is_selected, back);
        if let Some(value_number) = value_number {
            let has_effect = has_effect(sound, value_number);
            let (front, text) = if has_effect {
                (shades.full, theme::TEXT)
            } else {
                (back.mixed(shades.full, QUIET_SHARE), theme::QUIET_TEXT)
            };
            if let Some(Symbol::Icon(icon)) = symbol(value_number) {
                canvas.icon(icon, (x + 9, y + 7), front);
            }
            let parameter = session.sounds().get(track, value_number);
            if let Some((descriptor, stored)) = parameter.filter(|_| canvas.shows(y + 10, 16)) {
                let (label, unit) = value::text(&descriptor, stored);
                let end = (x + 104, y + 18);
                text_before(canvas, unit, end, text);
                let end = (end.0 - SMALL.width(unit) - 4, end.1);
                text_before(canvas, label.as_str(), end, text);
            }
            let destination = Destination::of_instrument(value_number);
            let place = modulators::on_card(number);
            modulators::range(canvas, session, track, destination, place);
        }
        let inside = Area::new(x + 11, y + 40, 92, 62);
        let look = Look { shades, back };
        match number {
            0 => mix(canvas, &live, inside, 2.999, &look),
            1 => envelope(canvas, &live, inside, &look),
            2 => filter(canvas, &live, inside, &look),
            _ => voices(canvas, &live, inside.inset(2), &look),
        }
    }
}

/// Draws the page of a sound that is in view.
pub(super) fn page(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    let number = interface.sound_page(session);
    let pages = interface.sound_pages(session);
    let Some(page) = pages.get(usize::from(number)) else {
        return;
    };
    let look = Look {
        shades: theme::track(interface.track()),
        back: theme::PANEL,
    };
    if canvas.shows(PANEL.y, PANEL.height) {
        match page.picture {
            Picture::Synthesizer(picture) => {
                if let Some(sound) = session.sounds().synthesizer(interface.track()) {
                    let track = interface.track();
                    let live = Live::new(session, track, Place::Instrument, sound.clone());
                    synthesizer_picture(canvas, &live, picture, &look);
                }
            }
            Picture::Hit(picture) => {
                let hit = (interface.track(), interface.hit());
                drums::picture(canvas, session, hit, picture, &look);
            }
            Picture::Chop => chops::page(canvas, interface, session),
        }
    }
    values(canvas, interface, session);
    marks(canvas, number, pages.len());
}

/// The colours of a picture.
pub(super) struct Look {
    pub(super) shades: &'static TrackShades,
    /// The colour of the panel.
    pub(super) back: Colour,
}

impl Look {
    pub(super) fn area(&self) -> Colour {
        self.back.mixed(self.shades.full, AREA_SHARE)
    }

    /// Returns a curve in the colour of the track.
    pub(super) const fn line(&self) -> [Layer; 1] {
        [Layer::Line(LINE, self.shades.full)]
    }

    /// Returns a curve in the colour of the track above a filled area.
    pub(super) fn filled(&self) -> [Layer; 2] {
        filled(self.shades.full, self.back)
    }

    /// Returns the colour of a line in the background of a picture.
    pub(super) fn guide(&self) -> Colour {
        self.back.mixed(theme::QUIET_TEXT, 70)
    }
}

/// Returns a curve above a filled area, for a panel with the colour `back`.
pub(super) fn filled(colour: Colour, back: Colour) -> [Layer; 2] {
    [
        Layer::Below(back.mixed(colour, AREA_SHARE)),
        Layer::Line(LINE, colour),
    ]
}

fn synthesizer_picture(
    canvas: &mut Canvas<'_>,
    live: &Live<'_, SynthesizerSound>,
    picture: SynthesizerPicture,
    look: &Look,
) {
    let inside = PANEL.inset(12);
    if matches!(
        picture,
        SynthesizerPicture::Waves | SynthesizerPicture::Unison
    ) {
        canvas.rounded(LEFT_PANEL, PANEL_RADIUS, theme::PANEL);
        canvas.rounded(RIGHT_PANEL, PANEL_RADIUS, theme::PANEL);
    } else {
        canvas.rounded(PANEL, PANEL_RADIUS, theme::PANEL);
    }
    match picture {
        SynthesizerPicture::Waves => {
            for (panel, number) in [(LEFT_PANEL, 0), (RIGHT_PANEL, 2)] {
                let area = Area::new(panel.x + 11, 37, 92, 72);
                canvas.fill(Area::new(area.x, 73, area.width, 1), look.guide());
                let plot = Plot {
                    area,
                    step: 1,
                    layers: &look.line(),
                    ground: Some(look.back),
                    numbers: &[number + 1],
                };
                live_curve(canvas, live, &plot, |sound| {
                    let mut wave = Wave::new(sound.shape(number));
                    move |place| 0.5 + 0.5 * wave.at(place * 1.999)
                });
            }
        }
        SynthesizerPicture::Mix => {
            canvas.fill(Area::new(inside.x, 73, inside.width, 1), look.guide());
            mix(canvas, live, inside, 3.999, look);
        }
        SynthesizerPicture::Filter => {
            for share in [0.233, 0.566, 0.9] {
                let (x, _) = point(inside, share, 0.0);
                canvas.fill(Area::new(x, inside.y, 1, inside.height), look.guide());
            }
            filter(canvas, live, inside, look);
        }
        SynthesizerPicture::Envelope => {
            let area = Area::new(16, 18, 208, 112);
            envelope(canvas, live, area, look);
            envelope_corners(canvas, live, area);
            canvas.rounded(Area::new(190, 11, 37, 37), CARD_RADIUS, theme::RAISED);
            canvas.icon(&shapes::LOUDNESS, (195, 16), theme::TEXT);
        }
        SynthesizerPicture::Output => {
            stage(canvas, look);
            let place = |sound: &SynthesizerSound| stage_place(sound.stored(20), sound.stored(19));
            let icon = (&shapes::LARGE_SYNTH_TRACK, 16);
            live_tile(canvas, (live, &[19, 20]), place, icon, look);
        }
        SynthesizerPicture::Unison => {
            voices(canvas, live, Area::new(16, 24, 90, 98), look);
            note_count(canvas, &live.middle());
            spread(canvas, live, look);
        }
        SynthesizerPicture::Glide => glide(canvas, live, look),
    }
}

fn mix(
    canvas: &mut Canvas<'_>,
    live: &Live<'_, SynthesizerSound>,
    area: Area,
    periods: f32,
    look: &Look,
) {
    let plot = Plot {
        area,
        step: 1,
        layers: &look.line(),
        ground: Some(look.back),
        numbers: &[1, 3, 4, 5],
    };
    live_curve(canvas, live, &plot, |sound| {
        let [mut first, mut second] = [0, 2].map(|number| Wave::new(sound.shape(number)));
        let part = sound.stored(5).to_f32();
        let ratio = exp2(sound.value(4) / 12.0);
        move |place| {
            let place = place * periods;
            let first = first.at(place);
            let second = second.at(place * ratio);
            0.5 + 0.48 * (first + part * (second - first))
        }
    });
}

/// The frequencies that a filter lets through.
#[derive(Clone, Copy)]
pub(super) enum Pass {
    Low,
    Band,
    High,
}

/// How fast a filter falls, in decibels per octave. That of a band is always 6.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Slope {
    Six,
    Twelve,
    TwentyFour,
}

/// The loudness of a filter from 36 dB below that of the input to 18 dB above it, from 0 to
/// 1, at a place from 20 to 20,000 Hz.
pub(super) struct Response {
    pass: Pass,
    slope: Slope,
    cutoff: f32,
    /// Twice the logarithm of the resonance to the base 2.
    peak: f32,
    /// The power that the resonance adds, from the peak.
    damping: f32,
}

impl Response {
    /// The octaves from the left to the right edge.
    pub(super) const OCTAVES: f32 = 9.965_784;

    /// Takes the cutoff as it is stored, and the resonance in its unit.
    pub(super) fn new((pass, slope): (Pass, Slope), cutoff: Norm, resonance: f32) -> Self {
        let peak = 2.0 * log2(resonance);
        Self {
            pass,
            slope,
            cutoff: cutoff.to_f32(),
            peak,
            damping: exp2(-peak),
        }
    }

    /// Returns the function that gives the lowest and the highest place of the responses. The
    /// peak of each lies at its cutoff and is narrower than the way from one to the next, so the
    /// function also joins the peaks.
    pub(super) fn range(responses: [Self; CURVES]) -> impl Fn(f32) -> (f32, f32) {
        let peaks = responses
            .each_ref()
            .map(|response| (response.cutoff, response.at(response.cutoff)));
        move |place| {
            let heights = responses.iter().map(|response| response.at(place));
            between(&peaks, place)
                .into_iter()
                .chain(heights)
                .fold((1.0, 0.0), widened)
        }
    }

    pub(super) fn at(&self, place: f32) -> f32 {
        /// The decibels of a power that doubles.
        const DOUBLED: f32 = 3.010_3;
        let octaves = 2.0 * Self::OCTAVES * (place - self.cutoff);
        let square = exp2(octaves);
        let of_pair = |damping: f32| (1.0 - square) * (1.0 - square) + square * damping;
        let (below, orders) = match (self.pass, self.slope) {
            (Pass::Band, _) | (_, Slope::Twelve) => (of_pair(self.damping), 2.0),
            (_, Slope::Six) => (1.0 + square, 1.0),
            (_, Slope::TwentyFour) => (of_pair(self.damping) * of_pair(1.0), 4.0),
        };
        let above = match self.pass {
            Pass::Low => 0.0,
            Pass::Band => octaves - self.peak,
            Pass::High => orders * octaves,
        };
        let decibels = DOUBLED * (above - log2(below.max(1e-9)));
        ((decibels + 36.0) / 54.0).clamp(0.0, 1.0)
    }
}

/// Returns the height at a place of the line that joins some peaks, or `None` beside them.
pub(super) fn between(peaks: &[(f32, f32); CURVES], place: f32) -> Option<f32> {
    let mut pairs = peaks.iter().zip(peaks.iter().skip(1));
    pairs.find_map(|((from, first), (to, last))| {
        let part = (place - from) / (to - from);
        (0.0..=1.0)
            .contains(&part)
            .then(|| first + part * (last - first))
    })
}

/// Draws the response of a filter that follows its values, or what it crosses while one of them
/// is fast.
pub(super) fn live_response<T: Movable>(
    canvas: &mut Canvas<'_>,
    live: &Live<'_, T>,
    plot: &Plot<'_>,
    response: impl Fn(&T) -> Response,
) {
    if live.is_fast(plot.numbers) {
        swept(canvas, plot, || {
            Response::range(live.along().map(|values| response(&values)))
        });
        return;
    }
    live_curve(canvas, live, plot, |values| {
        let response = response(values);
        move |place| response.at(place)
    });
}

/// Returns what the entry of the list of filters stands for.
fn filter_type(sound: &SynthesizerSound) -> (Pass, Slope) {
    match sound.stored(7).choice(7) {
        0 => (Pass::Low, Slope::Six),
        1 => (Pass::Low, Slope::Twelve),
        2 => (Pass::Low, Slope::TwentyFour),
        3 => (Pass::Band, Slope::Six),
        4 => (Pass::High, Slope::Six),
        5 => (Pass::High, Slope::Twelve),
        _ => (Pass::High, Slope::TwentyFour),
    }
}

fn filter(canvas: &mut Canvas<'_>, live: &Live<'_, SynthesizerSound>, area: Area, look: &Look) {
    const NUMBERS: [u8; 2] = [CUTOFF, RESONANCE];
    let response = |sound: &SynthesizerSound| {
        Response::new(
            filter_type(sound),
            sound.stored(CUTOFF),
            sound.value(RESONANCE),
        )
    };
    let plot = Plot {
        area,
        step: 3,
        layers: &look.filled(),
        ground: Some(look.back),
        numbers: &NUMBERS,
    };
    live_response(canvas, live, &plot, response);
    if live.is_fast(&NUMBERS) {
        return;
    }
    canvas.begin_part(0);
    let response = response(&live.middle());
    let place = point(area, response.cutoff, response.at(response.cutoff));
    dot(canvas, place, look.back);
}

/// The corners of an envelope, from 0 to 1 in both directions.
struct Corners {
    peak: f32,
    sustain: (f32, f32),
    release: f32,
    end: f32,
}

impl Corners {
    /// Each stage takes up to a quarter of the width. Short times get more room than their
    /// share.
    fn new(sound: &SynthesizerSound) -> Self {
        let [attack, decay, sustain, release] =
            [10, 11, 12, 13].map(|number| sound.stored(number).to_f32());
        let peak = 0.25 * root(attack);
        let start = peak + 0.25 * root(decay);
        Self {
            peak,
            sustain: (start, sustain),
            release: start + 0.25,
            end: start + 0.25 + 0.25 * root(release),
        }
    }

    fn at(&self, place: f32) -> f32 {
        let part = |from: f32, to: f32| (place - from) / (to - from).max(0.001);
        let (start, level) = self.sustain;
        if place < self.peak {
            part(0.0, self.peak)
        } else if place < start {
            level + (1.0 - level) * fall(part(self.peak, start))
        } else if place < self.release {
            level
        } else {
            level * fall(part(self.release, self.end))
        }
    }

    /// Returns the loudness of a note that ends at a place, and of the next one, whose attack
    /// begins at the level that is left.
    fn of_two(&self, place: f32, first_end: f32, second: Option<f32>) -> f32 {
        let held = |since: f32| self.at(since.min(self.release));
        let first = |place: f32| {
            let since_end = (place - first_end).max(0.0);
            held(place.min(first_end)) * fall(since_end / (self.end - self.release).max(0.001))
        };
        let Some(second) = second.filter(|second| place >= *second) else {
            return first(place);
        };
        let since = place - second;
        if since < self.peak {
            let left = first(second);
            left + (1.0 - left) * since / self.peak
        } else {
            held(since)
        }
    }
}

/// The numbers of the attack, the decay, the sustain, and the release.
const STAGES: [u8; 4] = [10, 11, 12, 13];

fn envelope(canvas: &mut Canvas<'_>, live: &Live<'_, SynthesizerSound>, area: Area, look: &Look) {
    let plot = Plot {
        area,
        step: 2,
        layers: &look.filled(),
        ground: Some(look.back),
        numbers: &STAGES,
    };
    live_curve(canvas, live, &plot, |sound| {
        let corners = Corners::new(sound);
        move |place| corners.at(place)
    });
}

/// Marks the four places of an envelope that the knobs move, unless one is too fast.
fn envelope_corners(canvas: &mut Canvas<'_>, live: &Live<'_, SynthesizerSound>, area: Area) {
    if live.is_fast(&STAGES) {
        return;
    }
    canvas.begin_part(0);
    let corners = Corners::new(&live.middle());
    let (start, level) = corners.sustain;
    for (place, height) in [
        (corners.peak, 1.0),
        (start, level),
        (corners.release, level),
        (corners.end, 0.0),
    ] {
        dot(canvas, point(area, place, height), theme::PANEL);
    }
}

/// The numbers of the detune and of the width of the voices.
const DETUNE: u8 = 22;
const WIDTH: u8 = 23;

/// Returns the height between the middle and the voice that is detuned most.
fn detune(sound: &SynthesizerSound) -> f32 {
    0.08 + 0.38 * root(sound.stored(DETUNE).to_f32())
}

/// Returns where a voice stands from left to right, and its pitch from low to high, each as a
/// share of the picture.
fn voice_point(sound: &SynthesizerSound, voice: u8) -> (f32, f32) {
    let place = voice_place(voice, sound.unison());
    let width = sound.stored(WIDTH).to_f32();
    (0.5 + 0.5 * width * place, 0.5 + detune(sound) * place)
}

/// Draws a line for each voice. The lines of one note begin together and drift apart by the
/// detune, and the notes that can sound at once lie above each other.
fn voices(canvas: &mut Canvas<'_>, live: &Live<'_, SynthesizerSound>, area: Area, look: &Look) {
    let sound = &live.middle();
    let (notes, count) = (sound.notes(), sound.unison());
    let is_fast = count > 1 && live.is_fast(&[DETUNE]);
    let share = 1.0 / f32::from(notes.max(1));
    let detune_of_note = share * detune(sound);
    for note in 0..notes {
        let middle = 0.5 - 0.36 * voice_place(note, notes);
        if is_fast {
            let plot = Plot {
                area,
                step: 4,
                layers: &look.line(),
                ground: Some(look.back),
                numbers: &[DETUNE],
            };
            swept(canvas, &plot, || {
                let most = live.along().map(|sound| share * detune(&sound));
                let most = most.into_iter().fold(0.0, f32::max);
                move |along| {
                    let drift = most * along * root(along);
                    (middle - drift, middle + drift)
                }
            });
            continue;
        }
        for voice in 0..count {
            let place = voice_place(voice, count);
            let height = |along: f32| middle - detune_of_note * place * along * root(along);
            curve(canvas, area, 4, &look.line(), height);
            canvas.begin_part(0);
            let end = point(area, 1.0, height(1.0));
            disc(canvas, end, 4, look.shades.full);
        }
    }
}

/// Shows how many notes can sound at once, unless there is only ever one.
fn note_count(canvas: &mut Canvas<'_>, sound: &SynthesizerSound) {
    if sound.is_mono() {
        return;
    }
    canvas.begin_part(0);
    canvas.rounded(Area::new(9, 9, 46, 24), CARD_RADIUS, theme::RAISED);
    canvas.icon(&shapes::NOTE, (12, 10), theme::QUIET_TEXT);
    let count = [b'0' + sound.notes()];
    let count = core::str::from_utf8(&count).unwrap_or_default();
    text_around(canvas, count, (44, 21), theme::TEXT);
}

/// Draws where the voices of one note stand between left and right, and which ones are higher.
/// The lowest is on the left.
fn spread(canvas: &mut Canvas<'_>, live: &Live<'_, SynthesizerSound>, look: &Look) {
    let area = Area::new(134, 24, 90, 98);
    canvas.begin_part(0);
    for share in [0.0, 0.5, 1.0] {
        let (x, _) = point(area, share, 0.0);
        canvas.fill(Area::new(x, area.y, 1, area.height), look.guide());
    }
    let mut draw = |sound: &SynthesizerSound, colour: Colour| {
        for voice in 0..sound.unison() {
            let (side, height) = voice_point(sound, voice);
            disc(canvas, point(area, side, height), 6, colour);
        }
    };
    let is_unison = live.middle().unison() > 1;
    if is_unison && live.is_fast(&[DETUNE, WIDTH]) {
        for sound in live.along() {
            draw(&sound, crossed(look.shades.full, look.back));
        }
        return;
    }
    let colour = if is_unison {
        look.shades.full
    } else {
        look.back.mixed(look.shades.full, QUIET_SHARE)
    };
    draw(&live.middle(), colour);
}

/// Draws the pitch on its way from one note to the next, the loudness of both notes, and
/// their lengths. The notes are connected if one of the values needs that.
fn glide(canvas: &mut Canvas<'_>, live: &Live<'_, SynthesizerSound>, look: &Look) {
    const GLIDE: u8 = 16;
    const NOTES: Area = Area::new(16, 114, 208, 17);
    const SECOND: i16 = 73;
    let place_of = |column: i16| f32::from(column) / f32::from(NOTES.width);
    let start = place_of(SECOND);
    let sound = &live.middle();
    let (is_settling, only_connected) = (sound.is_on(17), sound.is_on(18));
    let is_legato = sound.is_on(LEGATO);
    let first_length = if only_connected || is_legato { 88 } else { 64 };

    let pitch = Plot {
        area: Area::new(NOTES.x, 18, NOTES.width, 34),
        step: 1,
        layers: &look.line(),
        ground: Some(look.back),
        numbers: &[GLIDE],
    };
    live_curve(canvas, live, &pitch, |sound| {
        let time = 0.6 * sound.stored(GLIDE).to_f32();
        move |place| {
            let part = (place - start) / time.max(0.001);
            let rest = match (place < start, is_settling) {
                (true, _) => 1.0,
                (false, true) => fall(part),
                (false, false) => (1.0 - part).max(0.0),
            };
            1.0 - rest
        }
    });

    let first_end = place_of(first_length);
    let loudness = Plot {
        area: Area::new(NOTES.x, 64, NOTES.width, 42),
        step: 2,
        layers: &look.filled(),
        ground: Some(look.back),
        numbers: &STAGES,
    };
    live_curve(canvas, live, &loudness, |sound| {
        let corners = Corners::new(sound);
        move |place| {
            if is_legato {
                corners.of_two(place, 1.0, None)
            } else {
                corners.of_two(place, first_end, Some(start))
            }
        }
    });
    canvas.begin_part(0);
    canvas.icon(&shapes::SMALL_LOUDNESS, (206, 88), theme::TEXT);
    let second_length = NOTES.width - SECOND;
    for (x, length, y) in [(0, first_length, 10), (SECOND, second_length, 0)] {
        let area = Area::new(NOTES.x + x, NOTES.y + y, length, 7);
        canvas.rounded(area, 3, look.area());
    }
}

/// Returns the pixel at a place of an area, both from 0 to 1.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a place is limited to that of the display"
)]
pub(super) fn point(area: Area, place: f32, height: f32) -> (i16, i16) {
    let along = place.clamp(0.0, 1.0) * f32::from(area.width);
    let down = (1.0 - height.clamp(0.0, 1.0)) * f32::from(area.height);
    (area.x + (along + 0.5) as i16, area.y + (down + 0.5) as i16)
}

pub(super) fn disc(canvas: &mut Canvas<'_>, (x, y): (i16, i16), radius: i16, colour: Colour) {
    let area = Area::new(x - radius, y - radius, 2 * radius, 2 * radius);
    canvas.rounded(area, radius, colour);
}

/// Marks a place that a knob moves.
pub(super) fn dot(canvas: &mut Canvas<'_>, place: (i16, i16), back: Colour) {
    disc(canvas, place, 6, back);
    disc(canvas, place, 4, theme::TEXT);
}

/// The places from the left to the right and from silent to loud.
const STAGE: Area = Area::new(30, 30, 180, 86);

/// Draws the lines for the left, the middle, and the right of a stage.
pub(super) fn stage(canvas: &mut Canvas<'_>, look: &Look) {
    for (share, colour) in [
        (0.25, look.guide()),
        (0.5, look.back.mixed(theme::QUIET_TEXT, 150)),
        (0.75, look.guide()),
    ] {
        let (x, _) = point(STAGE, share, 0.0);
        canvas.fill(Area::new(x, 14, 1, 118), colour);
    }
}

/// Returns the place of a pan and a level on a stage. Its lower edge is a level of -30 dB.
pub(super) fn stage_place(pan: Norm, level: Norm) -> (i16, i16) {
    point(STAGE, pan.to_f32(), 2.0 * level.to_f32() - 1.0)
}

/// Draws an icon in a frame around a place. `half` is half of the size of the icon.
pub(super) fn tile(
    canvas: &mut Canvas<'_>,
    (x, y): (i16, i16),
    (icon, half): (&'static Icon, i16),
    look: &Look,
) {
    let area = Area::new(x - 23, y - 23, 46, 46);
    card(canvas, area, CARD_RADIUS, true, theme::RAISED);
    canvas.icon(icon, (x - half, y - half), look.shades.full);
}

/// Draws a tile at the place that some values give it. While one of them is too fast, discs
/// along its way stand for it.
pub(super) fn live_tile<T: Movable>(
    canvas: &mut Canvas<'_>,
    (live, numbers): (&Live<'_, T>, &[u8]),
    place: impl Fn(&T) -> (i16, i16),
    icon: (&'static Icon, i16),
    look: &Look,
) {
    if live.is_fast(numbers) {
        let colour = crossed(look.shades.full, look.back);
        for values in live.along() {
            disc(canvas, place(&values), 8, colour);
        }
        return;
    }
    tile(canvas, place(&live.middle()), icon, look);
}

/// Returns whether a turn of a value changes the sound at present.
fn has_effect(sound: &SynthesizerSound, number: u8) -> bool {
    match number {
        4 => !matches!(sound.shape(2), Shape::Noise(_)),
        RESONANCE => !matches!(filter_type(sound), (Pass::Low | Pass::High, Slope::Six)),
        17 | 18 => sound.stored(16) > Norm::ZERO,
        DETUNE | WIDTH => sound.unison() > 1,
        _ => true,
    }
}

/// What stands above a value.
pub(super) enum Symbol {
    Icon(&'static Icon),
    /// The shape of a wave, which also stands for the value itself.
    Wave,
}

/// Draws the icon of a value on its card.
pub(super) fn draw_symbol(canvas: &mut Canvas<'_>, symbol: &Symbol, area: Area, colour: Colour) {
    match symbol {
        Symbol::Icon(icon) => canvas.icon(icon, (area.x + 16, area.y + 7), colour),
        Symbol::Wave => canvas.icon(&shapes::SAW, (area.x + 10, area.y + 20), colour),
    }
}

/// Returns what stands for a value of the sound of a track, and whether a turn of it changes
/// the sound at present.
pub(super) fn value_of(session: &Session, track: TrackIndex, number: u8) -> (Option<Symbol>, bool) {
    if let Some(sound) = session.sounds().synthesizer(track) {
        (symbol(number), has_effect(sound, number))
    } else if Session::kind(track) == TrackKind::Sampler {
        let (icon, has_effect) = chops::symbol(session, track, ChopValue::from_number(number));
        (icon.map(Symbol::Icon), has_effect)
    } else {
        let icon = drums::icon(session.sounds().kit(), number);
        (icon.map(Symbol::Icon), Sounds::can_turn(track, number))
    }
}

/// Returns what stands for a value of a synthesizer.
fn symbol(number: u8) -> Option<Symbol> {
    Some(Symbol::Icon(match number {
        0 | 2 => return Some(Symbol::Wave),
        1 | 3 => &shapes::WIDTH,
        4 => &shapes::INTERVAL,
        5 => &shapes::MIX,
        6 => &shapes::PITCH,
        7 => &shapes::FILTER,
        8 => &shapes::CUTOFF,
        RESONANCE => &shapes::RESONANCE,
        10 => &shapes::ATTACK,
        11 => &shapes::DECAY,
        12 => &shapes::SUSTAIN,
        13 => &shapes::RELEASE,
        MODE => &shapes::VOICES,
        LEGATO => &shapes::LEGATO,
        16 => &shapes::TIME,
        17 => &shapes::GLIDE,
        18 => &shapes::GLIDE_WHEN,
        19 => &shapes::SOUND_LEVEL,
        20 => &shapes::SOUND_PAN,
        UNISON => &shapes::UNISON,
        DETUNE => &shapes::DETUNE,
        WIDTH => &shapes::SPREAD,
        24 => &shapes::KEY_TRACK,
        _ => return None,
    }))
}

/// Returns the colour of the card of a value without an effect.
///
/// The resonance of a synthesizer turns quiet together with a new curve of the filter. Its card
/// keeps its colour, so that this picture needs no more time than the others.
fn quiet_back(kind: TrackKind, number: u8) -> Colour {
    match (kind, number) {
        (TrackKind::Synthesizer, RESONANCE) => theme::PANEL,
        _ => theme::QUIET_PANEL,
    }
}

/// Draws the values of a page in the order of the knobs. One without an effect is dim.
fn values(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    if !canvas.shows(VALUES_TOP, VALUES_HEIGHT) {
        return;
    }
    canvas.begin_part(0);
    let track = interface.track();
    let colour = theme::track(track).full;
    for (column, number) in (0..).zip(interface.sound_knobs(session).unwrap_or_default()) {
        let area = value_area(column);
        let parameter = number.and_then(|number| {
            let (descriptor, stored) = session.value(track, number)?;
            Some((number, descriptor, stored))
        });
        let Some((number, descriptor, stored)) = parameter else {
            empty_card(canvas, area);
            continue;
        };
        let (symbol, has_effect) = value_of(session, track, number);
        let quiet = quiet_back(Session::kind(track), number);
        let (back, front, text) = colours(colour, has_effect, quiet);
        value_card(canvas, column, back);
        if let Some(destination) = Destination::of_value(track, number) {
            let place = modulators::above(area);
            modulators::range_around(canvas, session, track, (destination, stored), place);
        }
        match symbol {
            Some(Symbol::Wave) => {
                let shape = match stored.choice(SHAPES) {
                    0 => &shapes::SINE,
                    1 => &shapes::SAW,
                    2 => &shapes::PULSE,
                    _ => &shapes::NOISE_WAVE,
                };
                canvas.icon(shape, (area.x + 10, area.y + 20), text);
                continue;
            }
            Some(Symbol::Icon(icon)) => canvas.icon(icon, (area.x + 16, area.y + 7), front),
            None => {}
        }
        let (label, unit) = value::text(&descriptor, stored);
        value_text(canvas, area, (label.as_str(), unit), text);
    }
}

/// Draws the outline of a card without content.
pub(super) fn empty_card(canvas: &mut Canvas<'_>, area: Area) {
    canvas.rounded(area, CARD_RADIUS, theme::EMPTY_OUTLINE);
    canvas.rounded(area.inset(1), CARD_RADIUS - 1, theme::BACKGROUND);
}

/// Returns the area of the card above a knob.
pub(super) const fn value_area(column: i16) -> Area {
    Area::new(
        GAP + column * COLUMN,
        VALUES_TOP,
        COLUMN_WIDTH,
        VALUES_HEIGHT,
    )
}

/// Returns the colours of the card of a value, of its icon, and of its text. The card of one
/// without an effect gets `quiet`.
pub(super) const fn colours(
    colour: Colour,
    has_effect: bool,
    quiet: Colour,
) -> (Colour, Colour, Colour) {
    if has_effect {
        (theme::PANEL, colour, theme::TEXT)
    } else {
        (quiet, quiet.mixed(colour, QUIET_SHARE), theme::QUIET_TEXT)
    }
}

/// Draws the empty card of a value, and returns its area.
pub(super) fn value_card(canvas: &mut Canvas<'_>, column: i16, back: Colour) -> Area {
    let area = value_area(column);
    canvas.rounded(area, CARD_RADIUS, back);
    area
}

/// Draws a value and its unit on a card.
pub(super) fn value_text(
    canvas: &mut Canvas<'_>,
    area: Area,
    (label, unit): (&str, &str),
    colour: Colour,
) {
    let middle = area.x + COLUMN_WIDTH / 2;
    let y = area.y + if unit.is_empty() { 50 } else { 46 };
    large_text_around(canvas, label, (middle, y), colour);
    text_around(canvas, unit, (middle, area.y + 64), theme::QUIET_TEXT);
}

/// Writes a text around a column, in the largest size for which a card has room.
fn large_text_around(canvas: &mut Canvas<'_>, text: &str, (x, y): (i16, i16), colour: Colour) {
    let width = LARGE.width(text);
    if width <= COLUMN_WIDTH - 3 {
        canvas.text(&LARGE, text, (x - width / 2, y), colour);
    } else if SMALL.width(text) > COLUMN_WIDTH {
        let x = x - NARROW.width(text) / 2;
        canvas.text(&NARROW, text, (x, y), colour);
    } else {
        text_around(canvas, text, (x, y), colour);
    }
}

/// Draws a mark for each page. The one in view is longer.
pub(super) fn marks(canvas: &mut Canvas<'_>, page: u8, count: usize) {
    const GAP_OF_MARKS: i16 = 4;
    if !canvas.shows(MARKS_TOP, 5) {
        return;
    }
    canvas.begin_part(0);
    let count = i16::try_from(count).unwrap_or_default();
    let mut x = 120 - (count * 5 + 7 + (count - 1) * GAP_OF_MARKS) / 2;
    for mark in 0..count {
        let (width, colour) = if mark == i16::from(page) {
            (12, theme::SELECTED)
        } else {
            (5, theme::OUTSIDE)
        };
        canvas.rounded(Area::new(x, MARKS_TOP, width, 5), 2, colour);
        x += width + GAP_OF_MARKS;
    }
}

#[cfg(test)]
mod tests {
    use vave_mod::Norm;
    use vave_seq::TrackIndex;

    use super::{UNISON, WIDTH, voice_point};
    use crate::sound::Sounds;

    #[test]
    fn the_voices_stand_evenly_around_the_middle_with_the_lowest_on_the_left() {
        let sounds = Sounds::default();
        let mut sound = TrackIndex::all()
            .find_map(|track| sounds.synthesizer(track))
            .unwrap()
            .clone();
        sound.set(WIDTH, Norm::HALF);
        for count in 2..=4 {
            sound.set(UNISON, Norm::for_choice(count - 1, 4));
            let (lowest, _) = voice_point(&sound, 0);
            assert!((lowest - 0.25).abs() < 1e-4, "{count} voices from {lowest}");
            let mut last = (0.0, 0.0);
            for voice in 0..count {
                let (side, height) = voice_point(&sound, voice);
                assert!(side > last.0 && height > last.1, "voice {voice} of {count}");
                let (other_side, other_height) = voice_point(&sound, count - 1 - voice);
                assert!(
                    (side + other_side - 1.0).abs() < 1e-6,
                    "voice {voice} of {count}"
                );
                assert!(
                    (height + other_height - 1.0).abs() < 1e-6,
                    "voice {voice} of {count}"
                );
                last = (side, height);
            }
        }
    }
}
