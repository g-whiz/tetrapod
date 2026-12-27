use vave_dsp::{FadeOut, StereoGain};
use vave_mod::{LANES, LaneIndex, Segment, TrackModulation, VOICES};
use vave_seq::{Frame, NoteEnd, NoteStart};

use crate::TickBuffer;

/// The time in which the old instrument of a track fades out, and what arrives for the new
/// one meanwhile.
#[derive(Clone, Debug)]
pub(super) struct Leaving {
    fade: FadeOut,
    /// The notes in the order in which they arrived, without gaps.
    notes: [Option<WaitingNote>; VOICES],
    /// The last segment of each lane.
    segments: [Option<Segment>; LANES],
}

#[derive(Clone, Copy, Debug)]
struct WaitingNote {
    start: NoteStart,
    has_ended: bool,
}

const _: () = assert!(
    FadeOut::FRAMES.is_multiple_of(vave_seq::BLOCK_FRAMES as usize),
    "the new patch is loaded at the start of a block"
);

impl Leaving {
    pub(super) fn new() -> Self {
        Self {
            fade: StereoGain::new(1.0, 1.0).fade_out(),
            notes: [None; VOICES],
            segments: [None; LANES],
        }
    }

    pub(super) const fn is_over(&self) -> bool {
        self.fade.is_over()
    }

    /// Moves the old sound one tick towards silence, and the waiting lanes one tick ahead.
    pub(super) fn tick(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        self.fade.process(left, right);
        self.segments
            .iter_mut()
            .flatten()
            .for_each(Segment::advance);
    }

    /// Lets a note wait, and returns whether there was room for it.
    #[must_use]
    pub(super) fn hold_note(&mut self, start: NoteStart) -> bool {
        let place = self.notes.iter_mut().find(|note| note.is_none());
        let Some(place) = place else {
            return false;
        };
        *place = Some(WaitingNote {
            start,
            has_ended: false,
        });
        true
    }

    /// Ends a waiting note, and returns whether it is one.
    #[must_use]
    pub(super) fn end_note(&mut self, end: NoteEnd) -> bool {
        let mut notes = self.notes.iter_mut().flatten();
        let Some(note) = notes.find(|note| note.start.id() == end.id()) else {
            return false;
        };
        note.has_ended = true;
        true
    }

    pub(super) fn hold_segment(&mut self, lane: LaneIndex, segment: Option<Segment>) {
        if let Some(entry) = self.segments.get_mut(usize::from(lane.number())) {
            *entry = segment;
        }
    }

    /// Gives the lanes to a modulation that has just loaded its patch.
    pub(super) fn release_segments(&self, modulation: &mut TrackModulation) {
        for (lane, segment) in LaneIndex::all().zip(&self.segments) {
            if segment.is_some() {
                modulation.set_segment(lane, *segment);
            }
        }
    }

    /// Returns the notes that waited, as they start in the first frame of a block, and the
    /// ends of those that are over.
    pub(super) fn notes(&self) -> impl Iterator<Item = (NoteStart, Option<NoteEnd>)> {
        self.notes.iter().flatten().map(|note| {
            let start = note.start.with_frame(Frame::FIRST);
            let end = NoteEnd::new(Frame::FIRST, start.id());
            (start, note.has_ended.then_some(end))
        })
    }
}
