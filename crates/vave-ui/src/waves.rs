//! The waveforms that the screens show, which take shape one block of samples at a time.

use vave_engine::{
    chops::Chops,
    waveform::{Column, Waveform},
};

use crate::Session;

/// The columns of a chop in the grid.
pub(crate) const CELL_COLUMNS: usize = 45;
/// The columns of the two waveforms in the editor of a chop.
pub(crate) const COLUMNS: u16 = 224;
const VIEW_COLUMNS: usize = COLUMNS as usize;

/// A part of a recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) recording: u8,
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl Part {
    /// Returns the column of a sample, if all [`COLUMNS`] show this part. A sample outside
    /// belongs to the nearest edge.
    pub(crate) fn column(self, sample: u32) -> u16 {
        let length = self.end.saturating_sub(self.start).max(1);
        let offset = sample.saturating_sub(self.start).min(length);
        let column = offset * u32::from(COLUMNS) / length;
        u16::try_from(column).unwrap_or(COLUMNS)
    }
}

/// A finished waveform, and the part that it shows.
#[derive(Clone, Copy, Debug)]
struct Wave<const COLUMNS: usize> {
    columns: [Column; COLUMNS],
    part: Option<Part>,
}

impl<const COLUMNS: usize> Wave<COLUMNS> {
    const EMPTY: Self = Self {
        columns: [Column::EMPTY; COLUMNS],
        part: None,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Whole,
    View,
    Cell(u8),
}

/// A waveform in the making. An older one of its place shows until it is finished.
#[derive(Clone, Debug)]
struct Draft {
    target: Target,
    part: Part,
    waveform: Waveform,
}

#[derive(Clone, Debug)]
pub(crate) struct Waves {
    cells: [Wave<CELL_COLUMNS>; Chops::COUNT],
    view: Wave<VIEW_COLUMNS>,
    whole: Wave<VIEW_COLUMNS>,
    draft: Option<Draft>,
    columns: [Column; VIEW_COLUMNS],
}

impl Waves {
    pub(crate) const fn new() -> Self {
        Self {
            cells: [Wave::EMPTY; Chops::COUNT],
            view: Wave::EMPTY,
            whole: Wave::EMPTY,
            draft: None,
            columns: [Column::EMPTY; VIEW_COLUMNS],
        }
    }

    /// Forgets the waveform of the editor, which opens for another chop.
    pub(crate) fn close_view(&mut self) {
        self.view = Wave::EMPTY;
        self.draft = None;
    }

    pub(crate) fn cell(&self, number: u8) -> &[Column] {
        let cell = self.cells.get(usize::from(number));
        cell.map_or(&[], |cell| &cell.columns)
    }

    pub(crate) const fn view(&self) -> (&[Column], Option<Part>) {
        (&self.view.columns, self.view.part)
    }

    pub(crate) const fn whole(&self) -> (&[Column], Option<Part>) {
        (&self.whole.columns, self.whole.part)
    }

    /// Returns the first waveform of the present screen that is missing or out of date. The
    /// grid waits while the editor shows `view`, because each turn of a knob there changes a
    /// chop.
    fn next(&self, session: &Session, view: Option<Part>) -> Option<(Target, Part)> {
        let is_editor = view.is_some();
        let whole = view.and_then(|view| {
            let recording = session.breaks().get(usize::from(view.recording))?;
            Some(Part {
                start: 0,
                end: recording.samples(),
                ..view
            })
        });
        let editor = [
            (Target::Whole, whole, self.whole.part),
            (Target::View, view, self.view.part),
        ];
        let cells = self.cells.iter().filter(|_| !is_editor);
        let cells = (0..).zip(cells).map(|(number, cell)| {
            let chop = session.chops().get(number);
            let part = chop.map(|chop| Part {
                recording: chop.recording(),
                start: chop.start(),
                end: chop.end(),
            });
            (Target::Cell(number), part, cell.part)
        });
        editor
            .into_iter()
            .chain(cells)
            .find_map(|(target, wanted, shown)| {
                let wanted = wanted.filter(|_| wanted != shown)?;
                Some((target, wanted))
            })
    }

    /// Reads the next block of samples. Returns the waveform that it finished, or `None`
    /// if there was nothing to do.
    pub(crate) fn prepare(&mut self, session: &Session, view: Option<Part>) -> Option<Progress> {
        if self.draft.is_none() {
            let (target, part) = self.next(session, view)?;
            let columns = draft_columns(&mut self.columns, target);
            self.draft = Some(Draft {
                target,
                part,
                waveform: Waveform::new(part.start, part.end, columns),
            });
        }
        let draft = self.draft.as_mut()?;
        let columns = draft_columns(&mut self.columns, draft.target);
        let recording = session.breaks().get(usize::from(draft.part.recording));
        if recording.is_some_and(|recording| draft.waveform.add_block(recording, columns)) {
            return Some(Progress::Unfinished);
        }
        let Draft { target, part, .. } = self.draft.take()?;
        match target {
            Target::Whole => {
                self.whole = Wave {
                    columns: self.columns,
                    part: Some(part),
                };
            }
            Target::View => {
                self.view = Wave {
                    columns: self.columns,
                    part: Some(part),
                };
            }
            Target::Cell(number) => {
                if let Some(cell) = self.cells.get_mut(usize::from(number)) {
                    let (columns, _) = self.columns.split_at(CELL_COLUMNS);
                    cell.columns.copy_from_slice(columns);
                    cell.part = Some(part);
                }
            }
        }
        Some(Progress::Finished)
    }
}

/// What a call to [`Waves::prepare`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Unfinished,
    Finished,
}

fn draft_columns(columns: &mut [Column; VIEW_COLUMNS], target: Target) -> &mut [Column] {
    match target {
        Target::Whole | Target::View => columns,
        Target::Cell(_) => columns.split_at_mut(CELL_COLUMNS).0,
    }
}
