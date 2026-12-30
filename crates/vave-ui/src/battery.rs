//! The state of the battery, and the battery indicator.

use crate::{
    Time,
    canvas::{Area, Canvas, Colour, Icon},
    shapes, theme,
};

/// The counts from which one, two, and three bars show.
const THRESHOLDS: [i32; 3] = [531, 561, 591];
/// How far past its threshold the count has to be until a bar changes.
const HYSTERESIS: i32 = 4;
/// How many readings in a row it has to be there, how many the first bars wait for, and of how
/// many the smoothing takes the median.
const READINGS: usize = 3;
const READING_MILLIS: u32 = 100;
/// The parts of a count that the smoothed one has.
const PARTS: i32 = 16;
/// A reading moves the smoothed count by one part in this many of the way.
const SMOOTHING: i32 = 8;

/// What the battery indicator shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Charge {
    /// The number of bars, or nothing before enough readings.
    bars: Option<u8>,
    is_host_connected: bool,
}

impl Charge {
    /// Returns whether the overview shows the battery indicator.
    pub(crate) fn is_on_overview(self) -> bool {
        self.bars.is_some_and(|bars| bars < 2)
    }
}

/// Turns the counts of the battery into bars.
#[derive(Clone, Debug, Default)]
pub(crate) struct Battery {
    /// The last count from outside.
    count: Option<u16>,
    charge: Charge,
    /// The time of the last reading.
    read: Option<Time>,
    /// The last readings, with the newest at the end.
    latest: [u16; READINGS],
    /// The smoothed median of these in sixteenths.
    smoothed: i32,
    /// The number of readings in a row that ask for another number of bars, or that came
    /// before the first bars.
    readings: usize,
    /// The count that a write needs, or nothing if a write needs no battery.
    write_limit: Option<u16>,
    /// The number of readings in a row that were enough for a write.
    enough: usize,
}

impl Battery {
    pub(crate) const fn charge(&self) -> Charge {
        self.charge
    }

    pub(crate) fn set_count(&mut self, count: Option<u16>) {
        self.count = count;
        self.note_limit();
    }

    pub(crate) fn set_write_limit(&mut self, limit: u16) {
        self.write_limit = Some(limit);
        self.note_limit();
    }

    /// A count that is too low counts at once, because the device refuses with it too.
    fn note_limit(&mut self) {
        if !self.is_enough() {
            self.enough = 0;
        }
    }

    fn is_enough(&self) -> bool {
        self.count >= self.write_limit
    }

    /// Returns whether a project may be saved or deleted.
    pub(crate) fn can_write(&self) -> bool {
        self.write_limit.is_none() || self.enough >= READINGS
    }

    /// Returns whether the battery indicator has changed.
    pub(crate) const fn set_host_connected(&mut self, is_connected: bool) -> bool {
        let is_new = self.charge.is_host_connected != is_connected;
        self.charge.is_host_connected = is_connected;
        is_new
    }

    /// Takes a reading of the count if it is time. Returns whether the battery indicator has
    /// changed.
    pub(crate) fn advance(&mut self, now: Time) -> bool {
        let is_early = |read| now.millis_since(read) < READING_MILLIS;
        if self.read.is_some_and(is_early) {
            return false;
        }
        self.read = Some(now);
        if self.is_enough() {
            self.enough = self.enough.saturating_add(1);
        }
        let Some(count) = self.count else {
            return false;
        };
        self.latest.rotate_left(1);
        self.latest[READINGS - 1] = count;
        let count = i32::from(median(self.latest)) * PARTS;
        let Some(bars) = self.charge.bars else {
            self.readings += 1;
            if self.readings < READINGS {
                return false;
            }
            self.readings = 0;
            self.smoothed = count;
            self.charge.bars = Some(bars_of(self.count(), 0, 0));
            return true;
        };
        self.smoothed += (count - self.smoothed) / SMOOTHING;
        let next = bars_of(self.count(), bars, HYSTERESIS);
        if next == bars {
            self.readings = 0;
            return false;
        }
        self.readings += 1;
        if self.readings < READINGS {
            return false;
        }
        self.readings = 0;
        self.charge.bars = Some(next);
        true
    }

    /// Returns the smoothed count, rounded. It reaches a steady count in this way, although
    /// the smoothing stops up to 7 sixteenths before it.
    const fn count(&self) -> i32 {
        (self.smoothed + PARTS / 2) / PARTS
    }
}

/// A single wrong reading never is the median, however far off it is.
fn median(mut counts: [u16; READINGS]) -> u16 {
    counts.sort_unstable();
    counts[READINGS / 2]
}

/// Returns how many bars show for a count after this number of them. A threshold is higher
/// by the hysteresis for a bar that is to appear, and lower for one that is to go.
fn bars_of(count: i32, bars: u8, hysteresis: i32) -> u8 {
    (1..).zip(THRESHOLDS).fold(0, |all, (bar, threshold)| {
        let threshold = if bar <= bars {
            threshold - hysteresis
        } else {
            threshold + hysteresis
        };
        if count >= threshold { bar } else { all }
    })
}

/// The measures of the battery indicator in pixels.
struct Size {
    body: (i16, i16),
    radius: i16,
    border: i16,
    /// The distance from the edge of the body to the bars.
    inset: i16,
    bar_width: i16,
    bar_gap: i16,
    bar_radius: i16,
    /// The contact at the right end.
    contact: (i16, i16),
    /// The bolt, its width with the distance from the battery, and its height.
    bolt: (&'static Icon, i16, i16),
}

static SMALL: Size = Size {
    body: (24, 14),
    radius: 4,
    border: 2,
    inset: 4,
    bar_width: 4,
    bar_gap: 2,
    bar_radius: 1,
    contact: (2, 6),
    bolt: (&shapes::BOLT, 13, 14),
};

static LARGE: Size = Size {
    body: (132, 72),
    radius: 14,
    border: 6,
    inset: 12,
    bar_width: 32,
    bar_gap: 6,
    bar_radius: 4,
    contact: (8, 28),
    bolt: (&shapes::LARGE_BOLT, 44, 48),
};

/// Draws the small battery indicator around a point, in front of what is there. Nothing shows
/// before the first bars are known.
pub(crate) fn draw_small(canvas: &mut Canvas<'_>, (x, y): (i16, i16), charge: Charge) {
    const FREE: i16 = 2;
    let width = width(&SMALL, charge) + 2 * (FREE + 2);
    let height = SMALL.body.1 + 2 * FREE;
    let area = Area::new(x - width / 2, y - height / 2, width, height);
    if charge.bars.is_none() || !canvas.touches(area) {
        return;
    }
    canvas.rounded(area, SMALL.radius + FREE, theme::BACKGROUND);
    indicator(canvas, &SMALL, (x, y), charge);
}

/// Draws the battery page.
pub(crate) fn draw_page(canvas: &mut Canvas<'_>, charge: Charge) {
    indicator(canvas, &LARGE, (120, 120), charge);
}

const fn width(size: &Size, charge: Charge) -> i16 {
    let bolt = if charge.is_host_connected {
        size.bolt.1
    } else {
        0
    };
    bolt + size.body.0 + size.contact.0
}

fn indicator(canvas: &mut Canvas<'_>, size: &Size, (x, y): (i16, i16), charge: Charge) {
    let mut left = x - width(size, charge) / 2;
    if charge.is_host_connected {
        let (icon, width, height) = size.bolt;
        canvas.icon(icon, (left, y - height / 2), theme::TEXT);
        left += width;
    }
    let colour = colour(charge.bars);
    let (width, height) = size.body;
    let body = Area::new(left, y - height / 2, width, height);
    canvas.frame(body, size.radius, size.border, colour);
    let (contact_width, contact_height) = size.contact;
    let contact = Area::new(
        left + width,
        y - contact_height / 2,
        contact_width,
        contact_height,
    );
    canvas.fill(contact, colour);
    let inside = body.inset(size.inset);
    for bar in 0..i16::from(charge.bars.unwrap_or(0)) {
        let x = inside.x + bar * (size.bar_width + size.bar_gap);
        let area = Area::new(x, inside.y, size.bar_width, inside.height);
        canvas.rounded(area, size.bar_radius, colour);
    }
}

const fn colour(bars: Option<u8>) -> Colour {
    match bars {
        None => theme::QUIET_TEXT,
        Some(0) => theme::EMPTY_BATTERY,
        Some(1) => theme::LOW_BATTERY,
        Some(_) => theme::TEXT,
    }
}
