//! The waveforms of the chops, which are as loud as the chops play them.

use vave_engine::{
    SAMPLER_LENGTH, SAMPLER_PITCH,
    chops::{Chop, ChopMode, ChopSettings, ChopSpeed},
    waveform::Column,
};
use vave_seq::TrackIndex;

use super::{Label, live::crossed, sound::PANEL, text_before};
use crate::{
    Interface, Session,
    canvas::{Area, Canvas, Colour, Icon},
    chop::{self, ChopValue},
    loudness::WHOLE,
    modulators::Destination,
    shapes, theme,
};

/// The part of the colour of a chop in what its settings take away from the waveform, of 256.
const LOST_SHARE: u16 = 48;
/// The estimated cycles by which the lines of a waveform on a page exceed what the canvas counts
/// for them. Three waveforms above each other would take too long for one step.
const LINES_CYCLES: u32 = 30_000;

/// Draws the lines of a waveform, whose loudest sample is `height` pixels away from the row
/// `middle`.
pub(super) fn waveform(
    canvas: &mut Canvas<'_>,
    x: i16,
    columns: &[Column],
    place: (i16, i16),
    colour: Colour,
) {
    let (middle, height) = place;
    let gains = core::iter::repeat(WHOLE);
    lines(canvas, x, columns, (middle, height, height), colour, gains);
}

/// Draws the waveform of a chop as loud as the chop plays it. Where that is not as loud as the
/// recording, the waveform of the recording stays behind it and is very dim, if the colour
/// `back` of the ground is known.
pub(super) fn chop_waveform(
    canvas: &mut Canvas<'_>,
    x: i16,
    (columns, gains): (&[Column], &[u8]),
    (middle, height): (i16, i16),
    (colour, back): (Colour, Option<Colour>),
) {
    if !canvas.shows(middle - height - 1, 2 * height + 2) {
        return;
    }
    let place = (middle, height);
    let is_quiet = |gain: &u8| *gain < WHOLE;
    let quiet = gains.iter().position(is_quiet);
    let Some((start, last)) = quiet.zip(gains.iter().rposition(is_quiet)) else {
        return waveform(canvas, x, columns, place, colour);
    };
    if let Some(back) = back {
        let quiet = columns.get(start..=last).unwrap_or_default();
        let left = x + i16::try_from(start).unwrap_or_default();
        waveform(canvas, left, quiet, place, back.mixed(colour, LOST_SHARE));
    }
    let loudest = gains.iter().copied().max().unwrap_or_default();
    let reach = scaled(height, loudest) / 256 + 1;
    let reach = i16::try_from(reach).unwrap_or(height).min(height);
    let gains = gains.iter().copied();
    lines(canvas, x, columns, (middle, height, reach), colour, gains);
}

/// Draws the waveform of a chop on a page with the levels that the modulators give to it. The
/// colour is weaker between the lowest and the highest one.
fn moved_waveform(
    canvas: &mut Canvas<'_>,
    x: i16,
    (columns, gains): (&[Column], &[u8]),
    (middle, height): (i16, i16),
    (colour, (low, high)): (Colour, (f32, f32)),
) {
    if !canvas.shows(middle - height - 1, 2 * height + 2) {
        return;
    }
    let back = theme::PANEL;
    let lost = back.mixed(colour, LOST_SHARE);
    waveform(canvas, x, columns, (middle, height), lost);
    let is_blurred = high > low;
    let between = is_blurred.then_some((high, crossed(colour, back)));
    for (level, colour) in between.into_iter().chain([(low, colour)]) {
        if is_blurred && !canvas.begin_part(LINES_CYCLES) {
            continue;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the level lies between 0 and 1"
        )]
        let share = (level * 256.0) as u16;
        let gains = gains.iter().map(|gain| {
            let gain = u32::from(*gain) * u32::from(share) / 256;
            u8::try_from(gain).unwrap_or(WHOLE)
        });
        lines(canvas, x, columns, (middle, height, height), colour, gains);
    }
}

/// Returns a part of a height. A pixel is 256 of its units. The gain [`WHOLE`] counts as 256,
/// because the core divides by a power of two much faster.
fn scaled(height: i16, gain: u8) -> i32 {
    i32::from(height) * (i32::from(gain) + i32::from(gain >> 7))
}

/// Draws the lines of a waveform. The upper and the lower end of each are in sixteenths of a
/// pixel, and each line reaches the one before it, so that a close view has no gaps. No line is
/// longer than `reach` pixels from the middle on.
fn lines(
    canvas: &mut Canvas<'_>,
    x: i16,
    columns: &[Column],
    (middle, height, reach): (i16, i16, i16),
    colour: Colour,
    gains: impl Iterator<Item = u8>,
) {
    let mut before = None;
    let lines = columns.iter().zip(gains).map(move |(column, gain)| {
        let Some((lowest, highest)) = column.range() else {
            return (0, 0);
        };
        let height = scaled(height, gain);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a line stays inside of the display"
        )]
        let place = |sample: i8| {
            let distance = i32::from(sample) * height / 2_048;
            middle * 16 - distance as i16
        };
        let (top, bottom) = (place(highest), place(lowest));
        let (last_top, last_bottom) = before.replace((top, bottom)).unwrap_or((top, bottom));
        (top.min(last_bottom) - 8, bottom.max(last_top) + 8)
    });
    let width = i16::try_from(columns.len()).unwrap_or(240);
    let area = Area::new(x, middle - reach - 1, width, 2 * reach + 2);
    canvas.lines(area, lines, colour);
}

/// Draws the selected chop with its number above its values.
pub(super) fn page(canvas: &mut Canvas<'_>, interface: &Interface, session: &Session) {
    const LEFT: i16 = 8;
    const HEIGHT: i16 = 52;
    let number = interface.sound();
    canvas.begin_part(0);
    canvas.rounded(PANEL, super::PANEL_RADIUS, theme::PANEL);
    let Some(chop) = session.chops().get(number) else {
        return;
    };
    let (columns, part) = interface.waves().view();
    if part == Some(chop::part(chop)) {
        let gains = interface.waves().view_gains();
        let colour = theme::recording(theme::track(interface.track()), chop.recording());
        let place = (PANEL.y + PANEL.height / 2, HEIGHT);
        let levels = session.moved_level_of_chops(interface.track());
        if levels == (1.0, 1.0) {
            let colours = (colour, Some(theme::PANEL));
            chop_waveform(canvas, LEFT, (columns, gains), place, colours);
        } else {
            moved_waveform(canvas, LEFT, (columns, gains), place, (colour, levels));
        }
    }
    let label = Label::new(format_args!("{}", number + 1));
    text_before(
        canvas,
        label.as_str(),
        (PANEL.x + PANEL.width - 10, PANEL.y + 14),
        theme::TEXT,
    );
}

/// Returns the sign that tells the mode of a chop in the grid.
pub(super) const fn sign(mode: ChopMode) -> &'static Icon {
    match mode {
        ChopMode::Shot => &shapes::SMALL_SHOT,
        ChopMode::Envelope => &shapes::SMALL_ENVELOPE,
    }
}

/// Returns what stands for a value of a chop, and whether a turn of it changes the sound at
/// present.
pub(super) fn symbol(
    session: &Session,
    track: TrackIndex,
    ChopValue { chop, setting }: ChopValue,
) -> (Option<&'static Icon>, bool) {
    let settings = session.chops().get(chop).map(Chop::settings);
    let settings = settings.unwrap_or(ChopSettings::DEFAULT);
    let is_shot = settings.mode() == ChopMode::Shot;
    let icon = match setting {
        ChopSettings::SPEED => &shapes::SPEED,
        ChopSettings::PITCH => &shapes::PITCH,
        ChopSettings::LEVEL => &shapes::SOUND_LEVEL,
        ChopSettings::PAN => &shapes::SOUND_PAN,
        ChopSettings::MODE if is_shot => &shapes::SHOT,
        ChopSettings::MODE => &shapes::ENVELOPE,
        ChopSettings::FADE_OUT => &shapes::FADE_OUT,
        ChopSettings::ATTACK => &shapes::ATTACK,
        ChopSettings::RELEASE => &shapes::RELEASE,
        ChopSettings::CYCLE => &shapes::CYCLE,
        ChopSettings::LENGTH => &shapes::LENGTH,
        ChopSettings::CHOKE => &shapes::CHOKE,
        _ => return (None, false),
    };
    let has_effect = match setting {
        ChopSettings::FADE_OUT => is_shot,
        ChopSettings::ATTACK | ChopSettings::RELEASE => !is_shot,
        ChopSettings::CYCLE => match settings.speed() {
            ChopSpeed::Free => !plays_as_recorded(session, track, settings),
            speed => speed.is_stretched(),
        },
        ChopSettings::LENGTH => settings.speed() == ChopSpeed::Free,
        _ => true,
    };
    (Some(icon), has_effect)
}

/// Returns whether a chop with [`ChopSpeed::Free`] has the length and the pitch of its recording,
/// and no modulator moves them. Its cycles then follow each other without a gap or a repeat.
fn plays_as_recorded(session: &Session, track: TrackIndex, settings: ChopSettings) -> bool {
    let is_moved = |number| {
        let way = session.way(track, Destination::of_instrument(number));
        way.is_some_and(|(low, high)| low < high)
    };
    let is_own = |setting| settings.value(setting) == ChopSettings::DEFAULT.value(setting);
    [
        (ChopSettings::LENGTH, SAMPLER_LENGTH),
        (ChopSettings::PITCH, SAMPLER_PITCH),
    ]
    .into_iter()
    .all(|(setting, number)| is_own(setting) && !is_moved(number))
}
