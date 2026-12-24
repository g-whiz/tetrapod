use vave_seq::{
    ClipId, ClipIndex, ClipSettings, ClipStep, ClipSwing, Command, Edit, EditError, Level, Note,
    NoteLength, NoteNumber, Pitch, StepCount, StepLength, Tempo, TrackIndex,
};

use crate::{Session, notes::STEP_PULSES};

/// The step, the number of steps, the number, and the level of a note.
type DemoNote = (u8, u8, u8, u8);

/// The hits of a kit, one row of 16 steps for each, as levels from 1 to 9. A dot is
/// a step without a hit.
type Rows = [&'static str; 8];

const BEAT: Rows = [
    "9.........9.....",
    "....9..3.3..9..4",
    "............6...",
    "8.5.8.5.8.5.8.5.",
    "..............6.",
    "",
    "",
    "",
];
const BUSY: Rows = [
    "9..7......9..7..",
    "....9..4.4..9.3.",
    "............7..5",
    "8585858585858585",
    "......6.......7.",
    "9...............",
    ".............56.",
    "..5...5...5.....",
];
const BREAKDOWN: Rows = [
    "9...............",
    "............9...",
    "",
    "7...7...7...7...",
    "",
    "8...............",
    "..........4.5.6.",
    "",
];

const BREAK_STRAIGHT: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
const BREAK_CUT: [u8; 8] = [0, 1, 0, 3, 2, 2, 6, 3];
const BREAK_LONG: [u8; 32] = [
    0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 0, 0, 6, 7, 8, 9, 2, 3, 4, 5, 10, 3, 11, 12, 6, 3, 2, 2, 2,
    7,
];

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

/// Fills an empty session with a song at 165 BPM: a beat, a break, a bass, and pads.
///
/// # Errors
///
/// Returns the reason why the song refuses a note, which does not happen in an
/// empty session.
pub fn fill_with_demo(session: &mut Session) -> Result<(), EditError> {
    if let Ok(tempo) = Tempo::new(16_500) {
        session.command(Command::Tempo(tempo));
    }
    for (clip, rows) in (0..).zip([[BEAT, BEAT], [BUSY, BUSY], [BEAT, BREAKDOWN]]) {
        let is_repeated = rows[0] == rows[1];
        let pages = (0..).zip(&rows).take(if is_repeated { 1 } else { 2 });
        let notes = pages.flat_map(|(page, rows)| hits(page, rows));
        add(session, (0, clip), notes)?;
    }
    add(session, (1, 0), chops(&BREAK_STRAIGHT))?;
    add(session, (1, 1), chops(&BREAK_LONG))?;
    add(session, (1, 2), chops(&BREAK_CUT))?;
    add(session, (2, 0), BASS.into_iter())?;
    add(session, (2, 1), BASS_SHORT.into_iter())?;
    add(session, (3, 0), PADS.into_iter())?;
    add(session, (3, 1), STABS.into_iter())
}

fn hits(page: u8, rows: &Rows) -> impl Iterator<Item = DemoNote> {
    (0..).zip(rows).flat_map(move |(hit, row)| {
        (0..).zip(row.bytes()).filter_map(move |(step, byte)| {
            let level = byte.checked_sub(b'0').filter(|level| *level <= 9)?;
            Some((16 * page + step, 1, hit, level * 14))
        })
    })
}

fn chops(order: &[u8]) -> impl Iterator<Item = DemoNote> {
    let steps = (0..).step_by(2);
    steps.zip(order).map(|(step, chop)| (step, 2, *chop, 118))
}

fn add(
    session: &mut Session,
    (track, clip): (u8, u8),
    notes: impl Iterator<Item = DemoNote>,
) -> Result<(), EditError> {
    let (Ok(track), Ok(clip)) = (TrackIndex::new(track), ClipIndex::new(clip)) else {
        return Ok(());
    };
    let clip = ClipId::new(track, clip);
    let mut last = 0;
    for (step, steps, number, level) in notes {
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
        let note = Note::new(step, length, Pitch::Note(number)).with_level(level);
        session.edit(&Edit::Note(clip, note))?;
    }
    if let Ok(steps) = StepCount::new((last / 16 + 1) * 16) {
        let settings = ClipSettings::new(steps, StepLength::Sixteenth, ClipSwing::Follows);
        session.edit(&Edit::Settings(clip, settings))?;
    }
    Ok(())
}
