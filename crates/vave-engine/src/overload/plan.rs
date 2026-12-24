use vave_mod::{VOICES, VoiceIndex};
use vave_seq::{Frame, NOTE_STARTS};

use super::{
    Cycles, NewNote, TrackLoad, VoiceLoad, VoiceState, costs,
    tally::{Change, Tally},
};

/// What a track does without in the next block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackPlan {
    ended: u8,
    /// The number of ended voices that new notes can take over.
    takeovers: u8,
    skipped: u16,
}

const _: () = assert!(
    VOICES <= u8::BITS as usize && NOTE_STARTS <= u16::BITS as usize,
    "each voice and each note has a bit"
);

impl TrackPlan {
    /// The plan of a track that keeps everything.
    pub const NOTHING: Self = Self {
        ended: 0,
        takeovers: 0,
        skipped: 0,
    };

    /// Returns whether a voice ends before the first tick of the block.
    #[must_use]
    pub fn ends(self, voice: VoiceIndex) -> bool {
        self.ended >> voice.number() & 1 == 1
    }

    /// Returns whether a note never starts. `place` is its place among the notes of the
    /// [`TrackLoad`].
    #[must_use]
    pub fn skips(self, place: usize) -> bool {
        place < NOTE_STARTS && self.skipped >> place & 1 == 1
    }

    /// Returns how many of the ended voices sound on until a new note takes them over. The
    /// others end before the first tick of the block.
    pub(crate) const fn takeovers(self) -> u8 {
        self.takeovers
    }
}

/// Decides which voices of the tracks of a core end, and which new notes never start, so
/// that the core stays within its budget.
///
/// If everything fits, nothing goes. Otherwise the plan keeps voices and notes as long as
/// they fit, in this order:
///
/// 1. The last new note of each track. It stays even if it does not fit.
/// 2. The protected voice of each track without a new note, the most recently triggered one
///    first. It is the held voice that was triggered last, or the released one if no voice is
///    held.
/// 3. The other new notes, the last one first.
/// 4. The other voices, the most recently triggered one first.
///
/// Seen from the other side, the least recently triggered voice goes first. One that costs
/// little can stay although a dearer one that was triggered after it goes, if ending it
/// would not help. Of two that were triggered in the same frame, the one of the later track
/// is kept first, and within a track the one with the higher index.
///
/// The sum of a track is never too low. A synthesizer counts its dearest voices and new
/// notes, as many as may sound, because the plan does not know which voice the instrument
/// takes over. A voice counts at least what its end costs.
///
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::overload::{
///     Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState, costs::VoiceKind,
///     plan,
/// };
/// use vave_mod::VoiceIndex;
/// use vave_seq::{Frame, NoteNumber};
///
/// let cost = VoiceKind::Synthesizer.cost();
/// let voice = |age, number| {
///     let number = NoteNumber::new(number).ok()?;
///     Some(VoiceLoad::new(age, number, cost.running(), VoiceState::Held))
/// };
/// let pad = TrackLoad::new(Sharing::Voices(4), Cycles::ZERO)
///     .with_voices([voice(9000, 60), voice(7000, 64), None, None]);
/// let note = [NewNote::new(Frame::new(0)?, NoteNumber::new(36)?, cost.start())];
/// let bass = TrackLoad::new(Sharing::Voices(4), Cycles::ZERO).with_notes(&note);
///
/// let enough = Cycles::new(1_000_000);
/// assert_eq!(plan(&[pad, bass], enough), [TrackPlan::NOTHING; 2]);
///
/// let two_voices = cost.start().plus(cost.start()).plus(Cycles::new(6000));
/// let [pad, bass] = plan(&[pad, bass], two_voices);
/// assert!(pad.ends(VoiceIndex::new(0)?) && !pad.ends(VoiceIndex::new(1)?));
/// assert_eq!(bass, TrackPlan::NOTHING);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[must_use]
pub fn plan<const TRACKS: usize>(
    tracks: &[TrackLoad<'_>; TRACKS],
    budget: Cycles,
) -> [TrackPlan; TRACKS] {
    let most = tracks
        .iter()
        .fold(Cycles::ZERO, |sum, track| sum.plus(most(track)));
    if most <= budget {
        return [TrackPlan::NOTHING; TRACKS];
    }
    let mut drafts = tracks.each_ref().map(Draft::new);
    decide(&mut drafts, budget);
    drafts.map(|draft| TrackPlan {
        takeovers: draft.tally.takeovers(),
        ..draft.plan
    })
}

/// Returns a quick estimate of what a track costs with everything that it asks for. It is
/// never too low.
fn most(track: &TrackLoad<'_>) -> Cycles {
    let end = track.first_end.max(costs::RING_DOWN_FURTHER);
    let (mut sum, mut largest) = (Cycles::ZERO, Cycles::ZERO);
    for voice in track.voices.iter().flatten() {
        let cost = voice.cost.max(end);
        sum = sum.plus(cost);
        largest = largest.max(cost);
    }
    let notes = track.notes.iter().take(NOTE_STARTS);
    notes.fold(track.fixed.plus(sum), |sum, note| {
        sum.plus(note.cost.max(largest)).plus(end)
    })
}

/// A voice and its place in the track.
type Placed<'a> = (u8, &'a VoiceLoad);

/// The plan of a track while voices and notes are added to it.
struct Draft<'a> {
    notes: &'a [NewNote],
    /// The notes before this place are not decided yet.
    undecided: usize,
    /// The voice that goes last if no note starts, until it is decided.
    protected: Option<Placed<'a>>,
    /// The other voices that are not decided yet, the most recently triggered one first.
    voices: [Option<Placed<'a>>; VOICES],
    tally: Tally,
    plan: TrackPlan,
}

impl<'a> Draft<'a> {
    fn new(track: &'a TrackLoad<'a>) -> Self {
        let notes = track.notes.get(..NOTE_STARTS).unwrap_or(track.notes);
        let mut plan = TrackPlan::NOTHING;
        for _ in notes {
            plan.skipped = plan.skipped << 1 | 1;
        }
        let mut voices = [None; VOICES];
        for (place, voice) in (0..).zip(&track.voices) {
            if let Some(voice) = voice {
                plan.ended |= 1 << place;
                insert(&mut voices, (place, voice));
            }
        }
        let protected = if notes.is_empty() {
            take_first(&mut voices, VoiceState::Held)
                .or_else(|| take_first(&mut voices, VoiceState::Released))
        } else {
            None
        };
        Self {
            notes,
            undecided: notes.len(),
            protected,
            voices,
            tally: Tally::new(track),
            plan,
        }
    }

    fn protected_voice(&mut self) -> Option<&mut Option<Placed<'a>>> {
        Some(&mut self.protected).filter(|voice| voice.is_some())
    }

    fn next_voice(&mut self) -> Option<&mut Option<Placed<'a>>> {
        self.voices.iter_mut().find(|voice| voice.is_some())
    }

    /// Takes the last note that is not decided yet, with its place.
    fn take_note(&mut self) -> Option<(usize, NewNote)> {
        let place = self.undecided.checked_sub(1)?;
        self.undecided = place;
        Some((place, *self.notes.get(place)?))
    }

    fn next_frame(&self) -> Option<Frame> {
        let place = self.undecided.checked_sub(1)?;
        self.notes.get(place).map(|note| note.frame)
    }
}

/// Puts a voice before those that were triggered earlier or have a lower place.
fn insert<'a>(voices: &mut [Option<Placed<'a>>; VOICES], voice: Placed<'a>) {
    let age = voice.1.age;
    let mut carried = Some(voice);
    let mut has_place = false;
    for entry in voices {
        if has_place || entry.is_none_or(|(_, other)| other.age >= age) {
            core::mem::swap(entry, &mut carried);
            has_place = true;
        }
    }
}

fn take_first<'a>(
    voices: &mut [Option<Placed<'a>>; VOICES],
    state: VoiceState,
) -> Option<Placed<'a>> {
    let mut entries = voices.iter_mut();
    entries
        .find(|entry| entry.is_some_and(|(_, voice)| voice.state == state))?
        .take()
}

/// What the core costs so far, and what it may cost.
struct Room {
    spent: Cycles,
    budget: Cycles,
}

impl Room {
    /// Makes a change to a track if it fits or costs nothing, and returns whether it did.
    fn try_change(&mut self, tally: &mut Tally, change: &Change) -> bool {
        let spent = self.spent.minus(tally.cost()).plus(change.cost());
        let is_fine = spent <= self.budget || change.cost() <= tally.cost();
        if is_fine {
            self.spent = spent;
            tally.apply(change);
        }
        is_fine
    }
}

fn decide(drafts: &mut [Draft<'_>], budget: Cycles) {
    let mut spent = Cycles::ZERO;
    for draft in drafts.iter_mut() {
        if let Some((place, note)) = draft.take_note() {
            draft.tally.apply(&draft.tally.with_note(note));
            draft.plan.skipped &= !(1 << place);
        }
        spent = spent.plus(draft.tally.cost());
    }
    let mut room = Room { spent, budget };
    keep_voices(drafts, &mut room, Draft::protected_voice);
    while let Some(draft) = drafts
        .iter_mut()
        .filter(|draft| draft.undecided > 0)
        .max_by_key(|draft| draft.next_frame())
    {
        if let Some((place, note)) = draft.take_note() {
            let change = draft.tally.with_note(note);
            if room.try_change(&mut draft.tally, &change) {
                draft.plan.skipped &= !(1 << place);
            }
        }
    }
    keep_voices(drafts, &mut room, Draft::next_voice);
}

/// Keeps the voices that `next` finds in each track, as long as they fit, the most recently
/// triggered one first.
fn keep_voices<'a>(
    drafts: &mut [Draft<'a>],
    room: &mut Room,
    next: impl for<'b> Fn(&'b mut Draft<'a>) -> Option<&'b mut Option<Placed<'a>>>,
) {
    loop {
        let mut newest: Option<(usize, u32)> = None;
        for (track, draft) in drafts.iter_mut().enumerate() {
            if let Some(Some((_, voice))) = next(draft)
                && newest.is_none_or(|(_, age)| voice.age <= age)
            {
                newest = Some((track, voice.age));
            }
        }
        let Some(draft) = newest.and_then(|(track, _)| drafts.get_mut(track)) else {
            return;
        };
        let Some((place, voice)) = next(draft).and_then(Option::take) else {
            return;
        };
        let change = draft.tally.with_voice(voice);
        if room.try_change(&mut draft.tally, &change) {
            draft.plan.ended &= !(1 << place);
        }
    }
}
