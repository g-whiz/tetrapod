use vave_engine::chops::ChopSpeed;
use vave_seq::{
    ClipId, ClipIndex, ClipSettings, ClipStep, Command, Condition, Edit, EditError, Level, Note,
    NoteLength, NoteNumber, Pitch, StepCount, StepLength, Tempo, TrackIndex,
};

use crate::{Session, notes::STEP_PULSES};

/// The step, the number of steps, the number, and the level of a note.
type DemoNote = (u8, u8, u8, u8);

/// The hits of a kit, one row of 16 steps for each, as levels from 1 to 9. The
/// letters from a to i are the same levels for a hit that plays only in a fill. A dot
/// is a step without a hit.
type Rows = [&'static str; 8];

const BEAT: Rows = [
    "9.........9.....",
    "....9..3.3..9..4",
    "............6...",
    "8.5.8.5.8.5.8.5.",
    "..............6.",
    "",
    "..fg..gh..fg.ghi",
    "",
];
const BUSY: Rows = [
    "9..7......9..7..",
    "....9..4.4..9.3.",
    "............7..5",
    "8585858585858585",
    "......6.......7.",
    "9...............",
    "..gh..gh..fg.56i",
    "..5...5...5.....",
];
const BREAKDOWN: Rows = [
    "9...............",
    "......e.f.g.9ghi",
    "",
    "7...7...7...7...",
    "",
    "8...............",
    "..ff..gg..4.5.6.",
    "",
];

const HALF_TIME: Rows = [
    "9.....7...8.....",
    "......fg9...fg3i",
    "........6.......",
    "8...6...8...6...",
    "..5...5...5...5.",
    "",
    "..gh......f4g.56",
    "4..4..4...4..4..",
];

const BREAK_STRAIGHT: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
const BREAK_CUT: [u8; 8] = [0, 1, 0, 3, 2, 2, 6, 3];
const BREAK_LONG: [u8; 32] = [
    0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 0, 0, 6, 7, 8, 9, 2, 3, 4, 5, 10, 3, 11, 12, 6, 3, 2, 2, 2,
    7,
];
const BREAK_HALF_TIME: [u8; 8] = [0, 0, 6, 7, 2, 3, 1, 1];
/// A chop between the last ones of a bar, and one that cuts off the last chop.
const BREAK_FILL: [DemoNote; 4] = [
    (5, 1, 0, 100),
    (7, 1, 0, 118),
    (13, 1, 2, 100),
    (15, 1, 2, 118),
];

/// The clips of the break when each of the first 11 chops is a bar, the next 4 are the
/// quarters of the first bar, and the last one is its first half.
const BARS: [&[DemoNote]; 4] = [
    &[
        (0, 16, 0, 118),
        (16, 16, 1, 118),
        (32, 16, 2, 118),
        (48, 8, 15, 118),
        (56, 2, 11, 118),
        (58, 2, 11, 100),
        (60, 4, 14, 118),
    ],
    &[
        (0, 16, 3, 118),
        (16, 16, 4, 118),
        (32, 16, 8, 118),
        (48, 16, 9, 118),
    ],
    &[
        (0, 4, 11, 118),
        (4, 4, 12, 118),
        (8, 2, 11, 118),
        (10, 2, 11, 100),
        (12, 4, 14, 118),
        (16, 8, 15, 118),
        (24, 4, 13, 118),
        (28, 2, 12, 118),
        (30, 2, 12, 100),
    ],
    &[
        (0, 16, 5, 118),
        (16, 16, 6, 118),
        (32, 16, 7, 118),
        (48, 16, 10, 118),
    ],
];
/// What replaces the end of the last bar of these clips in a fill.
const BARS_FILL: [DemoNote; 2] = [(13, 1, 11, 118), (15, 1, 12, 118)];

const BASS: [DemoNote; 13] = [
    (0, 6, 29, 118),
    (6, 2, 29, 72),
    (10, 3, 32, 104),
    (14, 2, 36, 88),
    (16, 6, 29, 118),
    (24, 4, 27, 104),
    (28, 4, 24, 96),
    (32, 6, 25, 118),
    (38, 2, 25, 72),
    (42, 3, 29, 104),
    (46, 2, 32, 88),
    (48, 10, 27, 118),
    (60, 4, 28, 60),
];
const BASS_SHORT: [DemoNote; 6] = [
    (0, 2, 29, 118),
    (3, 1, 29, 80),
    (6, 2, 41, 108),
    (8, 2, 29, 118),
    (11, 1, 32, 72),
    (14, 2, 27, 100),
];
const BASS_LONG: [DemoNote; 2] = [(0, 15, 29, 118), (16, 15, 25, 118)];
const BASS_HALF_TIME: [DemoNote; 5] = [
    (0, 5, 29, 118),
    (6, 2, 29, 96),
    (8, 4, 24, 118),
    (12, 2, 27, 96),
    (14, 2, 32, 104),
];
const PADS: [DemoNote; 8] = [
    (0, 32, 53, 96),
    (0, 32, 60, 88),
    (0, 32, 63, 80),
    (0, 32, 67, 72),
    (32, 32, 53, 96),
    (32, 32, 61, 88),
    (32, 32, 65, 80),
    (32, 32, 72, 72),
];
const STABS: [DemoNote; 9] = [
    (0, 3, 56, 110),
    (0, 3, 60, 100),
    (0, 3, 63, 100),
    (6, 2, 56, 64),
    (6, 2, 60, 64),
    (6, 2, 63, 64),
    (11, 4, 58, 110),
    (11, 4, 61, 100),
    (11, 4, 65, 100),
];
const PADS_HIGH: [DemoNote; 6] = [
    (0, 16, 60, 88),
    (0, 16, 65, 80),
    (0, 16, 72, 72),
    (16, 16, 61, 88),
    (16, 16, 65, 80),
    (16, 16, 73, 72),
];
const BROKEN_CHORD: [DemoNote; 8] = [
    (0, 2, 53, 110),
    (2, 2, 60, 88),
    (4, 2, 63, 96),
    (6, 2, 68, 104),
    (8, 2, 67, 110),
    (10, 2, 63, 88),
    (12, 2, 60, 96),
    (14, 2, 56, 88),
];

/// Fills an empty session with a song at 165 BPM: a beat, a break, a bass, and pads.
///
/// If the session has breaks with 11 bars together, each of the first 11 chops becomes a
/// bar, and the others become parts of the first bar. All of them are stretched to the tempo, so
/// they keep the pitch of their recordings.
///
/// # Errors
///
/// Returns the reason why the song refuses a note, which does not happen in an
/// empty session.
pub fn fill_with_demo(session: &mut Session) -> Result<(), EditError> {
    if let Ok(tempo) = Tempo::new(16_500) {
        session.command(Command::Tempo(tempo));
    }
    for (clip, rows) in (0..).zip([
        [BEAT, BEAT],
        [BUSY, BUSY],
        [BEAT, BREAKDOWN],
        [HALF_TIME, HALF_TIME],
    ]) {
        let is_repeated = rows[0] == rows[1];
        let pages = (0..).zip(&rows).take(if is_repeated { 1 } else { 2 });
        let notes = pages.flat_map(|(page, rows)| hits(page, rows));
        add(session, (0, clip), notes)?;
    }
    if session.place_bars(ChopSpeed::Stretch) {
        for (clip, notes) in (0..).zip(BARS) {
            let last = notes.last().map_or(0, |(step, ..)| step / 16);
            let notes = always(notes.iter().copied());
            add(session, (1, clip), notes.chain(fill(&BARS_FILL, last)))?;
        }
    } else {
        add_eighths(session)?;
    }
    let melodies: [[&[DemoNote]; 4]; 2] = [
        [&BASS, &BASS_SHORT, &BASS_LONG, &BASS_HALF_TIME],
        [&PADS, &STABS, &PADS_HIGH, &BROKEN_CHORD],
    ];
    for (track, clips) in (2..).zip(melodies) {
        for (clip, notes) in (0..).zip(clips) {
            add(session, (track, clip), always(notes.iter().copied()))?;
        }
    }
    Ok(())
}

/// Adds the clips of a break whose chops are eighths.
fn add_eighths(session: &mut Session) -> Result<(), EditError> {
    let fill = |bar| fill(&BREAK_FILL, bar);
    add(session, (1, 0), chops(&BREAK_STRAIGHT).chain(fill(0)))?;
    add(
        session,
        (1, 1),
        chops(&BREAK_LONG).chain((0..4).flat_map(fill)),
    )?;
    add(session, (1, 2), chops(&BREAK_CUT).chain(fill(0)))?;
    add(session, (1, 3), chops(&BREAK_HALF_TIME).chain(fill(0)))
}

/// Returns notes that play only in a fill, in one of the bars of a clip.
fn fill(notes: &[DemoNote], bar: u8) -> impl Iterator<Item = (DemoNote, Condition)> {
    notes.iter().map(move |(step, steps, chop, level)| {
        ((16 * bar + step, *steps, *chop, *level), Condition::Fill)
    })
}

fn always(notes: impl Iterator<Item = DemoNote>) -> impl Iterator<Item = (DemoNote, Condition)> {
    notes.map(|note| (note, Condition::Always))
}

fn hits(page: u8, rows: &Rows) -> impl Iterator<Item = (DemoNote, Condition)> {
    (0..).zip(rows).flat_map(move |(hit, row)| {
        (0..).zip(row.bytes()).filter_map(move |(step, byte)| {
            let (level, condition) = match byte {
                b'1'..=b'9' => (byte - b'0', Condition::Always),
                b'a'..=b'i' => (byte - b'a' + 1, Condition::Fill),
                _ => return None,
            };
            Some(((16 * page + step, 1, hit, level * 14), condition))
        })
    })
}

fn chops(order: &[u8]) -> impl Iterator<Item = (DemoNote, Condition)> {
    let steps = (0..).step_by(2);
    always(steps.zip(order).map(|(step, chop)| (step, 2, *chop, 118)))
}

fn add(
    session: &mut Session,
    (track, clip): (u8, u8),
    notes: impl Iterator<Item = (DemoNote, Condition)>,
) -> Result<(), EditError> {
    let (Ok(track), Ok(clip)) = (TrackIndex::new(track), ClipIndex::new(clip)) else {
        return Ok(());
    };
    let clip = ClipId::new(track, clip);
    let mut last = 0;
    for ((step, steps, number, level), condition) in notes {
        last = last.max(step + steps - 1);
        let length = NoteLength::new(u16::from(steps) * STEP_PULSES);
        let (Ok(step), Ok(length), Ok(number), Ok(level)) = (
            ClipStep::new(step),
            length,
            NoteNumber::new(number),
            Level::new(level),
        ) else {
            continue;
        };
        let note = Note::new(step, length, Pitch::Note(number))
            .with_level(level)
            .with_condition(condition);
        session.edit(&Edit::Note(clip, note))?;
    }
    if let Ok(steps) = StepCount::new((last / 16 + 1) * 16) {
        let settings = ClipSettings::new(steps, StepLength::Sixteenth);
        session.edit(&Edit::Settings(clip, settings))?;
    }
    Ok(())
}
