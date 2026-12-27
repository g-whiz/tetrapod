//! The rows of a step editor with their notes, which are drawn in the same order for drums,
//! chops, and melodies.

use vave_seq::{NoteNumber, NoteNumbers};

use super::{large::Panel, played_step};
use crate::{
    Interface, Session,
    canvas::Canvas,
    notes::{Bar, Lane},
};

/// The estimated cycles to find the look of a note.
const BAR_CYCLES: u32 = 1_300;
/// The estimated cycles to go through the notes in the rows.
const ROWS_CYCLES: u32 = 8_000;
/// The estimated cycles to put a note into the rows.
const ROW_CYCLES: u32 = 100;
/// The estimated cycles that another pass needs for each note of the clip. They are spent
/// after the last shape, so that a step with a long clip goes through it once.
const NEXT_PASS_CYCLES: u32 = 250;

/// A row of a step editor.
#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub(super) lane: Lane,
    pub(super) y: i16,
    pub(super) height: i16,
}

/// The rows that touch a canvas. Its 8 rows of pixels touch at most two of them.
type Rows = [Option<Row>; 2];

/// What differs between the step editors.
pub(super) trait Editor {
    /// The rows of pixels above and below a row that its notes can touch.
    const MARGIN: i16;

    /// Returns the number, the upper row of pixels, and the height of each row in view.
    fn places(&self) -> impl Iterator<Item = (u8, i16, i16)>;

    /// Returns whether a note is drawn after the others, because it can cover them.
    fn is_in_front(&self, bar: &Bar) -> bool;

    /// Draws a row without its notes. `played` is the step of the clip that plays.
    fn row(&self, canvas: &mut Canvas<'_>, row: &Row, played: Option<u8>);

    /// Draws a note of a row.
    fn note(&self, canvas: &mut Canvas<'_>, row: &Row, bar: Bar, played: Option<u8>);
}

/// Draws the rows with their notes, and the large view of a held note over them.
pub(super) fn draw<E: Editor>(
    canvas: &mut Canvas<'_>,
    (interface, session): (&Interface, &Session),
    editor: &E,
    panel: Option<Panel>,
) {
    if let Some(panel) = panel.filter(|panel| panel.hides(canvas)) {
        return panel.draw(canvas, session);
    }
    let Some(rows) = rows_with_notes(canvas, interface, session, editor) else {
        return;
    };
    let played = played_step(session, interface.clip());
    if canvas.begin_part(0) {
        for row in rows.iter().flatten() {
            editor.row(canvas, row, played);
        }
    }
    for is_in_front in [false, true] {
        for row in rows.iter().flatten() {
            let bars = row.lane.bars();
            for bar in bars.filter(|bar| editor.is_in_front(bar) == is_in_front) {
                if canvas.begin_part(BAR_CYCLES) {
                    editor.note(canvas, row, bar, played);
                }
            }
        }
    }
    if let Some(panel) = panel {
        panel.draw(canvas, session);
    }
    let count = session.clip(interface.clip()).note_count();
    canvas.spend(u32::from(count) * NEXT_PASS_CYCLES);
}

/// Finds the notes in the rows that touch the canvas. Returns `None` if they are left for
/// later.
fn rows_with_notes<E: Editor>(
    canvas: &mut Canvas<'_>,
    interface: &Interface,
    session: &Session,
    editor: &E,
) -> Option<Rows> {
    if canvas.is_full() {
        return None;
    }
    let view = session.clip(interface.clip());
    canvas.spend(ROWS_CYCLES + u32::from(view.note_count()) * ROW_CYCLES);
    let places = editor
        .places()
        .filter(|(_, y, height)| canvas.shows(y - E::MARGIN, height + 2 * E::MARGIN));
    let mut rows = Rows::default();
    for (row, (number, y, height)) in rows.iter_mut().zip(places) {
        let lane = Lane::new(number, interface.page());
        *row = Some(Row { lane, y, height });
    }
    let mut numbers = NoteNumbers::default();
    for row in rows.iter().flatten() {
        if let Ok(number) = NoteNumber::new(row.lane.number()) {
            numbers.insert(number);
        }
    }
    for held in interface.held_notes() {
        for row in rows.iter_mut().flatten() {
            row.lane.hold(held);
        }
    }
    for note in view.notes_with(numbers) {
        for row in rows.iter_mut().flatten() {
            row.lane.add(note);
        }
    }
    Some(rows)
}
