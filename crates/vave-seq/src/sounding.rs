use crate::{
    BLOCK_FRAMES, Frame, GLIDE_NOTES, Glide, NOTE_STARTS, NoteEnd, NoteId, NoteNumber, NoteSource,
    NoteStart, PreviousNote, SOUNDING_NOTES, TunedPitch, list::List, output::TrackOutput,
};

const _: () = assert!(size_of::<Note>() == 12);

/// What ends a sounding note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Until {
    /// The count of pulses reaches this number. Sequenced notes have it.
    Pulse(u32),
    /// The user releases the source.
    Release(NoteSource),
    /// The block reaches this frame, which may be the first one of the next
    /// block.
    Frame(u8),
}

#[derive(Clone, Copy, Debug)]
struct Note {
    until: Until,
    id: NoteId,
    number: NoteNumber,
}

/// A note from which the next chord can glide.
#[derive(Clone, Copy, Debug)]
struct Remembered {
    pitch: TunedPitch,
    id: NoteId,
}

/// The sounding notes of a track, from the oldest to the latest.
///
/// Every note whose start stays in an output is in the table, and it leaves the
/// table only when its end enters an output. One end therefore follows each
/// start.
///
/// Within a block, the frames of the calls never decrease, and
/// [`advance_to`](Self::advance_to) comes before every other call with a frame.
#[derive(Clone, Debug)]
pub(crate) struct SoundingNotes {
    notes: List<Note, SOUNDING_NOTES>,
    chord: List<Remembered, GLIDE_NOTES>,
    next_id: u16,
    /// The number of starts at the end of the output that form a chord which has
    /// no glides yet.
    new_starts: u8,
    /// Whether a note may end at a frame, so that a search finds one.
    has_due_frames: bool,
    refused: u32,
    stolen: u32,
}

impl SoundingNotes {
    pub(crate) const fn new() -> Self {
        Self {
            notes: List::new(Note {
                until: Until::Frame(0),
                id: NoteId::new(0),
                number: NoteNumber::LOWEST,
            }),
            chord: List::new(Remembered {
                pitch: TunedPitch::LOWEST,
                id: NoteId::new(0),
            }),
            next_id: 0,
            new_starts: 0,
            has_due_frames: false,
            refused: 0,
            stolen: 0,
        }
    }

    /// Returns how many starts the track has refused.
    pub(crate) const fn refused(&self) -> u32 {
        self.refused
    }

    /// Returns how many notes have ended early, because the table was full.
    pub(crate) const fn stolen(&self) -> u32 {
        self.stolen
    }

    /// Returns whether a source holds a note of the track.
    pub(crate) fn has_source(&self, source: NoteSource) -> bool {
        let until = Until::Release(source);
        self.notes.as_slice().iter().any(|note| note.until == until)
    }

    /// Finishes everything that lies before `frame`, and ends the notes that are
    /// due at it.
    pub(crate) fn advance_to(&mut self, frame: Frame, output: &mut TrackOutput) {
        if output
            .starts()
            .last()
            .is_some_and(|start| start.frame() < frame)
        {
            self.finish_chord(output);
        }
        if !self.has_due_frames {
            return;
        }
        self.has_due_frames = false;
        let mut index = 0;
        while let Some(note) = self.notes.as_slice().get(index).copied() {
            match note.until {
                Until::Frame(due) if due <= frame.number() => {
                    let due = Frame::new(due).unwrap_or(frame);
                    output.push_end(NoteEnd::new(due, note.id));
                    self.notes.remove(index);
                }
                Until::Frame(_) => {
                    self.has_due_frames = true;
                    index += 1;
                }
                Until::Pulse(_) | Until::Release(_) => index += 1,
            }
        }
    }

    /// Finishes the block. A note that is due after it ends at the first frame of
    /// the next one.
    pub(crate) fn finish_block(&mut self, output: &mut TrackOutput) {
        self.advance_to(Frame::LAST, output);
        self.finish_chord(output);
        for note in self.notes.as_mut_slice() {
            if matches!(note.until, Until::Frame(_)) {
                note.until = Until::Frame(0);
            }
        }
    }

    /// Ends the sequenced notes that are due when the count of pulses is `count`.
    pub(crate) fn end_due(&mut self, count: u32, frame: Frame, output: &mut TrackOutput) {
        self.end(frame, output, |note| {
            matches!(note.until, Until::Pulse(end) if count.wrapping_sub(end).cast_signed() >= 0)
        });
    }

    /// Ends the sequenced notes.
    pub(crate) fn end_sequenced(&mut self, frame: Frame, output: &mut TrackOutput) {
        self.end(frame, output, |note| matches!(note.until, Until::Pulse(_)));
    }

    /// Ends the note of a source that starts another one.
    pub(crate) fn end_source(
        &mut self,
        source: NoteSource,
        frame: Frame,
        output: &mut TrackOutput,
    ) {
        self.end(frame, output, |note| note.until == Until::Release(source));
    }

    /// Ends the note of a source that the user releases. A note that starts at
    /// `frame` ends one frame later.
    pub(crate) fn release(&mut self, source: NoteSource, frame: Frame, output: &mut TrackOutput) {
        let is_new = |id: NoteId| {
            let mut starts = output.starts().iter().rev();
            starts
                .find(|start| start.id() == id)
                .is_some_and(|start| start.frame() == frame)
        };
        for note in self.notes.as_mut_slice() {
            if note.until == Until::Release(source) && is_new(note.id) {
                note.until = Until::Frame(frame.number() + 1);
                self.has_due_frames = true;
            }
        }
        self.end_source(source, frame, output);
    }

    /// Starts a note, whose identifier `start` does not know yet.
    ///
    /// A sounding note of the same number ends first, and in a full table the
    /// oldest note ends. A track that has used all starts of the block refuses the
    /// note and ends none for it.
    pub(crate) fn start(
        &mut self,
        number: NoteNumber,
        until: Until,
        start: NoteStart,
        output: &mut TrackOutput,
    ) {
        if output.has_all_starts() {
            self.refused = self.refused.wrapping_add(1);
            return;
        }
        let frame = start.frame();
        self.end(frame, output, |note| note.number == number);
        if self.notes.is_full() {
            self.stolen = self.stolen.wrapping_add(1);
            self.end_at(0, frame, output);
        }
        let id = self.unused_id();
        self.notes.push(Note { until, id, number });
        output.push_start(start.with_id(id));
        self.new_starts += 1;
    }

    /// Lets the sequenced notes end at the first frame of the next block.
    pub(crate) fn release_sequenced(&mut self) {
        self.has_due_frames = true;
        for note in self.notes.as_mut_slice() {
            if matches!(note.until, Until::Pulse(_)) {
                note.until = Until::Frame(0);
            }
        }
    }

    /// Lets every note end at the first frame of the next block.
    pub(crate) fn release_all(&mut self) {
        self.has_due_frames = true;
        for note in self.notes.as_mut_slice() {
            note.until = Until::Frame(0);
        }
        self.forget_chord();
    }

    /// Lets the next note start without a glide.
    pub(crate) const fn forget_chord(&mut self) {
        self.chord.clear();
    }

    fn end(&mut self, frame: Frame, output: &mut TrackOutput, ends: impl Fn(&Note) -> bool) {
        let mut index = 0;
        while let Some(note) = self.notes.as_slice().get(index) {
            if ends(note) {
                self.end_at(index, frame, output);
            } else {
                index += 1;
            }
        }
    }

    fn end_at(&mut self, index: usize, frame: Frame, output: &mut TrackOutput) {
        let Some(note) = self.notes.remove(index) else {
            return;
        };
        if output.remove_start(frame, note.id) {
            self.new_starts = self.new_starts.saturating_sub(1);
        } else {
            output.push_end(NoteEnd::new(frame, note.id));
        }
    }

    fn unused_id(&mut self) -> NoteId {
        loop {
            let id = NoteId::new(self.next_id);
            self.next_id = self.next_id.wrapping_add(1);
            if !self.is_sounding(id) {
                return id;
            }
        }
    }

    fn is_sounding(&self, id: NoteId) -> bool {
        self.notes.as_slice().iter().any(|note| note.id == id)
    }

    /// Gives the notes that have started in the same frame their glides, and
    /// remembers them for the next chord.
    fn finish_chord(&mut self, output: &mut TrackOutput) {
        let count = usize::from(core::mem::take(&mut self.new_starts));
        let first = output.starts().len().saturating_sub(count);
        let Some(chord) = output
            .starts()
            .get(first..)
            .filter(|chord| !chord.is_empty())
        else {
            return;
        };

        let mut glides = [None; NOTE_STARTS];
        let mut remembered = [None; GLIDE_NOTES];
        let previous = self.chord.as_slice();
        for (index, start) in chord.iter().enumerate() {
            let is_lower = |(other, lower): (usize, &NoteStart)| {
                (lower.pitch(), other) < (start.pitch(), index)
            };
            let number = chord
                .iter()
                .enumerate()
                .filter(|note| is_lower(*note))
                .count();
            if let Some(place) = remembered.get_mut(number) {
                *place = Some(Remembered {
                    pitch: start.pitch(),
                    id: start.id(),
                });
            }
            let from = previous.get(number).or_else(|| previous.last());
            let glide = from.map(|from| {
                let end = NoteEnd::new(start.frame(), from.id);
                let is_connected = self.is_sounding(from.id) || output.ends().contains(&end);
                Glide::new(
                    from.pitch,
                    if is_connected {
                        PreviousNote::Connected
                    } else {
                        PreviousNote::Ended
                    },
                )
            });
            if let Some(place) = glides.get_mut(index) {
                *place = glide;
            }
        }

        let starts = output.starts_mut().get_mut(first..).unwrap_or_default();
        for (start, glide) in starts.iter_mut().zip(glides) {
            *start = start.with_glide(glide);
        }
        self.chord.clear();
        for note in remembered.into_iter().flatten() {
            self.chord.push(note);
        }
    }
}

const _: () = assert!(
    BLOCK_FRAMES <= u8::MAX as u16,
    "the frame after a block must fit into a u8"
);
