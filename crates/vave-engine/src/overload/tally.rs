use vave_mod::VOICES;
use vave_seq::NoteNumber;

use super::{Cycles, NewNote, Sharing, TrackLoad, VoiceLoad, VoiceState, costs::RING_DOWN_FURTHER};

/// Adds up what a track costs with some of its voices and new notes, while all others go.
///
/// Keeping one more never makes the track cheaper, so a caller can decide about one after
/// the other. The caller asks for the [`Change`] first and applies it if it fits.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tally {
    sharing: Sharing,
    fixed: Cycles,
    first_end: Cycles,
    /// The least that a voice and a note count for. The end of a voice is then never dearer
    /// than the voice, and a voice that a note takes over never dearer than the note.
    least_voice: Cycles,
    least_note: Cycles,
    /// The dearest voices and notes that can sound together, the dearest one first.
    dearest: [Kept; VOICES],
    /// The largest number of entries in `dearest`.
    limit: u8,
    /// The voices that only fade out.
    leaving: u8,
    counts: Counts,
    /// The sum of the entries. For [`Sharing::Single`], which has no entries, it is what the
    /// voices or the notes cost, and with a new note also what the leaving voices cost.
    sum: Cycles,
    cost: Cycles,
}

#[derive(Clone, Copy, Debug)]
struct Kept {
    cost: Cycles,
    /// The number of a hit that the next one with the same number replaces.
    hit: Option<NoteNumber>,
}

#[derive(Clone, Copy, Debug)]
struct Counts {
    /// The entries in `dearest`.
    kept: u8,
    /// The voices that go. With a new note, [`Sharing::Single`] counts only the leaving ones
    /// here.
    ended: u8,
    /// The hits that a new one replaces.
    replaced: u8,
    notes: u8,
}

/// What keeping one more voice or note does to a [`Tally`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Change {
    entry: Option<(usize, Kept)>,
    counts: Counts,
    sum: Cycles,
    cost: Cycles,
}

impl Change {
    /// Returns what the track costs after the change.
    pub(super) const fn cost(&self) -> Cycles {
        self.cost
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
const LARGEST_LIMIT: u8 = VOICES as u8;

impl Tally {
    /// Starts with the voices and notes that all go.
    pub(super) fn new(track: &TrackLoad<'_>) -> Self {
        let least_voice = track.first_end.max(RING_DOWN_FURTHER);
        let (mut sounding, mut leaving) = (0, 0);
        let (mut staying, mut largest) = (Cycles::ZERO, Cycles::ZERO);
        for voice in track.voices.iter().flatten() {
            let cost = voice.cost.max(least_voice);
            sounding += 1;
            largest = largest.max(cost);
            if voice.state == VoiceState::Leaving {
                leaving += 1;
            } else {
                staying = staying.plus(cost);
            }
        }
        let (limit, least_note) = match track.sharing {
            Sharing::Hits => (LARGEST_LIMIT, largest),
            Sharing::Voices(limit) => (limit.clamp(1, LARGEST_LIMIT).max(sounding), largest),
            Sharing::Single => (0, staying),
        };
        let counts = Counts {
            kept: 0,
            ended: sounding,
            replaced: 0,
            notes: 0,
        };
        let mut tally = Self {
            sharing: track.sharing,
            fixed: track.fixed,
            first_end: track.first_end,
            least_voice,
            least_note,
            dearest: [Kept {
                cost: Cycles::ZERO,
                hit: None,
            }; VOICES],
            limit,
            leaving,
            counts,
            sum: Cycles::ZERO,
            cost: Cycles::ZERO,
        };
        tally.cost = tally.cost_of(counts, Cycles::ZERO);
        tally
    }

    /// Returns what the track costs.
    pub(super) const fn cost(&self) -> Cycles {
        self.cost
    }

    /// Returns how many of the voices that go are taken over by a new note.
    pub(super) fn takeovers(&self) -> u8 {
        match self.sharing {
            Sharing::Voices(_) => self.counts.ended.min(self.counts.notes),
            Sharing::Hits | Sharing::Single => 0,
        }
    }

    /// Returns what happens if a voice stays that goes so far.
    pub(super) fn with_voice(&self, voice: &VoiceLoad) -> Change {
        let is_leaving = voice.state == VoiceState::Leaving;
        let counts = Counts {
            ended: self.counts.ended.saturating_sub(1),
            ..self.counts
        };
        let cost = voice.cost.max(self.least_voice);
        match self.sharing {
            Sharing::Single if counts.notes > 0 && !is_leaving => {
                self.change(None, self.counts, self.sum)
            }
            Sharing::Single => self.change(None, counts, self.sum.plus(cost)),
            Sharing::Hits if is_leaving => self.add(cost, None, counts),
            Sharing::Hits => self.add(cost, Some(voice.number), counts),
            Sharing::Voices(_) => self.add(cost, None, counts),
        }
    }

    /// Returns what happens if a note starts that is left out so far.
    pub(super) fn with_note(&self, note: NewNote) -> Change {
        let counts = Counts {
            notes: self.counts.notes.saturating_add(1),
            ..self.counts
        };
        let cost = note.cost.max(self.least_note);
        match self.sharing {
            Sharing::Single if self.counts.notes > 0 => {
                self.change(None, counts, self.sum.max(cost))
            }
            Sharing::Single => {
                let ended = self.leaving;
                self.change(None, Counts { ended, ..counts }, cost)
            }
            Sharing::Hits => self.add(cost, Some(note.number), counts),
            Sharing::Voices(_) => self.add(cost, None, counts),
        }
    }

    /// Makes a change that belongs to this state.
    pub(super) fn apply(&mut self, change: &Change) {
        self.counts = change.counts;
        self.sum = change.sum;
        self.cost = change.cost;
        let Some((mut place, entry)) = change.entry else {
            return;
        };
        while let Some(before) = place.checked_sub(1)
            && let Some(cheaper) = self.dearest.get(before).copied()
            && cheaper.cost < entry.cost
        {
            self.store(place, cheaper);
            place = before;
        }
        self.store(place, entry);
    }

    fn store(&mut self, place: usize, entry: Kept) {
        if let Some(stored) = self.dearest.get_mut(place) {
            *stored = entry;
        }
    }

    /// Adds an entry to the dearest ones. If it replaces another hit, or if no more may
    /// sound, the cheaper one of the two gives way.
    fn add(&self, cost: Cycles, hit: Option<NoteNumber>, counts: Counts) -> Change {
        let same = hit.and_then(|_| self.dearest.iter().position(|kept| kept.hit == hit));
        if same.is_none() && counts.kept < self.limit {
            let place = usize::from(counts.kept);
            let counts = Counts {
                kept: counts.kept + 1,
                ..counts
            };
            return self.change(
                Some((place, Kept { cost, hit })),
                counts,
                self.sum.plus(cost),
            );
        }
        let place = same.unwrap_or_else(|| usize::from(self.limit.saturating_sub(1)));
        let counts = Counts {
            replaced: counts.replaced.saturating_add(1),
            ..counts
        };
        let before = self
            .dearest
            .get(place)
            .map_or(Cycles::ZERO, |kept| kept.cost);
        if cost <= before {
            return self.change(None, counts, self.sum);
        }
        let sum = self.sum.minus(before).plus(cost);
        self.change(Some((place, Kept { cost, hit })), counts, sum)
    }

    fn change(&self, entry: Option<(usize, Kept)>, counts: Counts, sum: Cycles) -> Change {
        Change {
            entry,
            counts,
            sum,
            cost: self.cost_of(counts, sum),
        }
    }

    fn cost_of(&self, counts: Counts, sum: Cycles) -> Cycles {
        let ring_downs = match self.sharing {
            Sharing::Hits => counts.ended.saturating_add(counts.replaced),
            Sharing::Voices(_) => counts.ended.saturating_sub(counts.notes),
            Sharing::Single => counts.ended,
        };
        let ends = match ring_downs {
            0 => Cycles::ZERO,
            count => {
                let further = RING_DOWN_FURTHER.number() * u32::from(count - 1);
                self.first_end.plus(Cycles::new(further))
            }
        };
        self.fixed.plus(sum).plus(ends)
    }
}
