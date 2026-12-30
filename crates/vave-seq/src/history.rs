use core::ops::Range;

use crate::{
    ClipId, Edit, EditError, OTHER_BYTES, Other, SceneIndex, Sequencer, Song, Swing, SwingGrid,
    TRACKS, UserTuningIndex,
    bits::Bits,
    recording::Recorded,
    song::{Content, Entry, Exchanged, Location, NoteCounts, Room, SwungNotes, Touched},
};

/// The number of entries. A position in the ring is a byte, which wraps around.
const ENTRIES: u16 = 256;

const _: () = assert!(size_of::<History>() == 4_160);

/// What an undo or a redo has changed, which a screen can then show.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// A clip.
    Clip(ClipId),
    /// A scene.
    Scene(SceneIndex),
    /// A tuning that the user edited.
    Tuning(UserTuningIndex),
    /// The seed of all random values.
    Seed,
    /// Something outside the song, with the key of its [`Other`].
    Other(u16),
}

/// The reason why a [`History`] takes no change.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryError {
    /// The song refuses the edit.
    Edit(EditError),
    /// The present step has no room for what the change replaces, so an undo could
    /// not take back the whole step.
    StepTooLarge,
}

impl From<EditError> for HistoryError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

impl core::fmt::Display for HistoryError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Edit(error) => error.fmt(formatter),
            Self::StepTooLarge => formatter.write_str("too many changes for one undo"),
        }
    }
}

impl core::error::Error for HistoryError {}

/// The last changes of a [`Song`], in steps that the user can take back.
///
/// A step holds what its edits have replaced. It begins with the first change
/// after [`end_step`](Self::end_step), so the caller decides what one step is for
/// the user. A place that changes many times in a step takes room only once. The
/// notes of a take are a step of their own, which [`store_recorded`](Self::store_recorded)
/// describes.
///
/// The history has room for 256 replaced notes or values. When it is full, it
/// loses the oldest steps. A step loses a part of itself only if it is a very long
/// take. Any other change for which a step has no room is refused with
/// [`HistoryError::StepTooLarge`], and the song stays as it was. The caller can then
/// ask the user. To go on without an undo, it makes
/// the remaining changes with [`Song::apply`], which empties the history. An edit of
/// one clip always fits into a new step.
///
/// Every edit of the song has to go through [`apply`](Self::apply). After a change
/// that the history does not know, such as one by [`Song::apply`], it forgets all
/// steps, because their places can have a new meaning. A new module in
/// [`Song::change_patch`] has this effect only if a clip loses a lane by it, or if a
/// step of the track could bring a lane back. A program that puts another song in the
/// place of this one calls [`clear`](Self::clear).
///
/// The functions allocate nothing, have a bounded cost, and are safe to call in the
/// audio path. Each of them does all of its changes at once, so a player that
/// reads the song between two calls never sees half a step.
///
/// # Examples
///
/// ```
/// use vave_seq::{
///     Changed, ClipId, ClipIndex, ClipStep, Edit, History, Level, Note, NoteLength, NoteNumber,
///     Pitch, Song, TrackIndex,
/// };
///
/// let (mut song, mut history) = (Song::new(), History::new());
/// let clip = ClipId::new(TrackIndex::new(0)?, ClipIndex::new(0)?);
/// let kick = Pitch::Note(NoteNumber::new(36)?);
/// let note = Note::new(ClipStep::new(4)?, NoteLength::new(240)?, kick);
/// history.apply(&mut song, &Edit::Note(clip, note))?;
/// history.end_step(&song);
///
/// for level in 1..=40 {
///     let note = note.with_level(Level::new(level)?);
///     history.apply(&mut song, &Edit::Note(clip, note))?;
/// }
/// history.end_step(&song);
///
/// let changed = history.undo(&mut song, |other| other.value());
/// assert_eq!(changed, Some(Changed::Clip(clip)));
/// assert!(song.clip(clip).notes().eq([note]));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct History {
    entries: [Entry; ENTRIES as usize],
    /// The positions at which a step starts.
    starts: Bits,
    /// The number of changes of the song after the last one that is known.
    song_changes: u32,
    /// The same for the modules of each track.
    module_changes: [u32; TRACKS],
    /// The number of entries that undo can put back.
    done: u16,
    /// The number of entries after them that redo can put back.
    undone: u16,
    /// The number of entries of the step that has not ended.
    open: u16,
    /// The take whose notes that step holds, if it holds recorded ones.
    recorded: Option<u16>,
    /// The position of the first entry.
    oldest: u8,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    /// Creates a history without steps.
    ///
    /// The value takes about 4 KiB. A constant or a static holds the result without
    /// the temporary copies that a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [Entry::Seed(0); ENTRIES as usize],
            starts: Bits::NONE,
            song_changes: 0,
            module_changes: [0; TRACKS],
            done: 0,
            undone: 0,
            open: 0,
            recorded: None,
            oldest: 0,
        }
    }

    /// Makes the history like a [new](Self::new) one where it lies, without a copy on the stack.
    #[inline(never)]
    pub fn start_anew(&mut self) {
        let Self {
            entries,
            starts,
            song_changes,
            module_changes,
            done,
            undone,
            open,
            recorded,
            oldest,
        } = self;
        entries.fill(Entry::Seed(0));
        *starts = Bits::NONE;
        *song_changes = 0;
        *module_changes = [0; TRACKS];
        (*done, *undone, *open) = (0, 0, 0);
        *recorded = None;
        *oldest = 0;
    }

    /// Forgets all steps.
    pub const fn clear(&mut self) {
        self.done = 0;
        self.undone = 0;
        self.open = 0;
        self.recorded = None;
    }

    /// Applies a change to the song and adds it to the present step.
    ///
    /// The first change after an undo takes away what redo could bring back. An
    /// edit that changes nothing does not, and it does not divide a take either.
    /// [`Edit::Reset`] cannot be undone and empties the history.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which leaves the song and the history as they
    /// were.
    pub fn apply(&mut self, song: &mut Song, edit: &Edit) -> Result<(), HistoryError> {
        self.follow(song);
        if self.recorded.is_none() {
            return self.add(song, edit);
        }
        let (take, open, done) = (self.recorded, self.open, self.done);
        self.close_step(song);
        self.recorded = take;
        let result = self.add(song, edit);
        if self.open > 0 {
            self.recorded = None;
        } else if self.recorded.is_some() {
            (self.open, self.done) = (open, done);
        }
        result
    }

    /// Stores the next note that a sequencer has recorded, and returns what became of
    /// it, or `None` if no note is ready.
    ///
    /// The caller does this between two blocks. A note becomes ready once the user has
    /// released it and its clip cannot play it any more in the same pass. The function
    /// stores one note, so the caller decides how many it stores before a block.
    ///
    /// The notes of one take are one step, which nothing else joins, whatever clips the
    /// track plays. A take lasts from a [`Command::Record`](crate::Command::Record)
    /// until the next one, whose notes come after all of this one. Another change, an
    /// undo, or a redo divides it, so the notes after that are a step of their own. An
    /// edit that is refused or changes nothing does not.
    ///
    /// Two full clips always fit into the step. If a take changes more than 256 places
    /// of notes, the step forgets the oldest ones, whose notes then stay in the song
    /// after an undo.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::Patch;
    /// use vave_seq::{
    ///     BlockOutput, ClipId, ClipIndex, Command, Frames, History, Launch, Level, LiveNote,
    ///     NoteNumber, NoteSource, Pitch, RecordSettings, Sequencer, Song, TrackIndex,
    /// };
    ///
    /// let (mut song, mut history) = (Song::new(), History::new());
    /// let (mut sequencer, mut output) = (Sequencer::new(), BlockOutput::new());
    /// let patches = [const { Patch::new() }; 4];
    /// let (track, clip) = (TrackIndex::new(0)?, ClipIndex::new(0)?);
    /// sequencer.command(Command::Launch(track, Launch::Start(clip)));
    /// let settings = RecordSettings::DEFAULT.with_count_in(false);
    /// sequencer.command(Command::RecordSettings(settings));
    /// sequencer.command(Command::Record(track));
    /// sequencer.command(Command::Start);
    ///
    /// let pitch = Pitch::Note(NoteNumber::new(60)?);
    /// let note = LiveNote::new(NoteSource::Key(7), pitch, Level::FULL);
    /// for block in 0..100 {
    ///     let now = Frames::new(128 * block);
    ///     match block {
    ///         45 => sequencer.note_on(track, note, now)?,
    ///         90 => sequencer.note_off(NoteSource::Key(7), now)?,
    ///         _ => {}
    ///     }
    ///     sequencer.next_block(&song, &patches, &mut output);
    ///     history.store_recorded(&mut song, &mut sequencer).transpose()?;
    /// }
    ///
    /// let mut notes = song.clip(ClipId::new(track, clip)).notes();
    /// assert_eq!(notes.next().map(|note| note.step().number()), Some(1));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns why the song has no room for the note. The note is lost, and
    /// [`Sequencer::lost_notes`] counts it.
    #[must_use = "a refused note is lost, and only the result gives the reason"]
    pub fn store_recorded(
        &mut self,
        song: &mut Song,
        sequencer: &mut Sequencer,
    ) -> Option<Result<(), HistoryError>> {
        let Recorded { take, clip, note } = sequencer.take_recorded()?;
        self.follow(song);
        if self.recorded != Some(take) {
            self.close_step(song);
            self.recorded = Some(take);
        }
        let is_replaced = song.note_place(clip, note.step(), note.pitch()).is_some();
        let edit = Edit::Note(clip, note);
        let mut result = self.add(song, &edit);
        if result == Err(HistoryError::StepTooLarge) {
            self.forget_first();
            result = self.add(song, &edit);
        }
        if result.is_err() {
            sequencer.count_lost_note();
        } else if is_replaced {
            sequencer.forget_note(clip, note);
        }
        Some(result)
    }

    /// Takes back the last step as [`undo`](Self::undo) does, together with the recorded
    /// notes that the song does not have yet.
    ///
    /// An interface that records calls this instead of [`undo`](Self::undo). Without it,
    /// a key that was pressed before the undo would bring its note into the song
    /// afterwards. A take that goes on keeps the notes that are played from now on.
    ///
    /// That applies to all of these notes, also to those of an earlier take. If they are
    /// all that the last take has, or all since its last step in the history, they are
    /// what the function takes back, and the song stays as it is. A redo does not bring
    /// them back.
    pub fn undo_recorded(
        &mut self,
        song: &mut Song,
        sequencer: &mut Sequencer,
        exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        self.follow(song);
        if let Some((take, clip)) = sequencer.drop_recorded()
            && (self.open == 0 || self.recorded != Some(take))
        {
            return Some(Changed::Clip(clip));
        }
        self.undo(song, exchange)
    }

    /// Forgets the first entry of a step that takes the whole ring.
    fn forget_first(&mut self) {
        self.oldest = self.position(1);
        self.done -= 1;
        self.open -= 1;
        self.starts.insert(self.oldest);
    }

    fn add(&mut self, song: &mut Song, edit: &Edit) -> Result<(), HistoryError> {
        let is_fitting = match song.touched(edit) {
            Touched::Few(locations) => {
                let replaced = locations.map(|location| song.entry(location?));
                song.apply(edit)?;
                self.keep_or_restore(song, replaced)
            }
            Touched::Cells(clip, content) => {
                let is_fitting = self.keep_content(song, clip, content);
                if is_fitting {
                    song.apply(edit)?;
                }
                is_fitting
            }
            Touched::Swung(clip, grid, amount) => self.swing(song, (clip, grid, amount))?,
            Touched::Everything => {
                song.apply(edit)?;
                self.clear();
                true
            }
        };
        self.song_changes = song.changes();
        if is_fitting {
            Ok(())
        } else {
            Err(HistoryError::StepTooLarge)
        }
    }

    /// Adds a change outside the song to the present step.
    ///
    /// `previous` holds the value from before the change. If the step already has a
    /// value with this key, that one stays, because it is the older one. The
    /// history cannot compare the value with the present one, so the caller
    /// records only what changes.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryError::StepTooLarge`] if the step has no room for the value.
    /// The caller therefore records before it makes the change.
    pub fn record(&mut self, song: &Song, previous: Other) -> Result<(), HistoryError> {
        self.record_all(song, core::iter::once(previous))
    }

    /// Adds several changes outside the song to the present step, as [`record`](Self::record) does
    /// with one. Each has another key.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryError::StepTooLarge`] if the step has no room for all of them, and then
    /// keeps none.
    pub fn record_all(
        &mut self,
        song: &Song,
        previous: impl Iterator<Item = Other> + Clone,
    ) -> Result<(), HistoryError> {
        self.follow(song);
        if self.recorded.is_some() {
            self.close_step(song);
        }
        let entries = previous.map(Entry::Other);
        let is_new = |history: &Self, entry: &Entry| {
            let [is_held] = history.holds([Some(entry.location())]);
            !is_held
        };
        let count = entries.clone().filter(|entry| is_new(self, entry)).count();
        if count > usize::from(ENTRIES - self.open) {
            return Err(HistoryError::StepTooLarge);
        }
        for entry in entries {
            if is_new(self, &entry) {
                self.push(entry);
            }
        }
        Ok(())
    }

    /// Ends the present step, so that the next change begins another one.
    ///
    /// A step whose changes have cancelled each other out is forgotten. What it has
    /// taken from the redo and from the oldest steps does not come back.
    ///
    /// The step of a take goes on, because no other change joins it.
    pub fn end_step(&mut self, song: &Song) {
        if self.recorded.is_none() {
            self.close_step(song);
        }
    }

    fn close_step(&mut self, song: &Song) {
        if !self.has_present_step_changed(song) {
            self.done -= self.open;
        }
        self.open = 0;
        self.recorded = None;
    }

    /// Returns whether [`undo`](Self::undo) has a step to take back.
    #[must_use]
    pub fn can_undo(&self, song: &Song) -> bool {
        let mut ended = (0..self.done - self.open).rev();
        self.knows(song)
            && (ended.any(|offset| self.is_start(offset)) || self.has_present_step_changed(song))
    }

    /// Returns whether [`redo`](Self::redo) has a step to do again.
    #[must_use]
    pub fn can_redo(&self, song: &Song) -> bool {
        self.knows(song) && self.undone > 0
    }

    /// Takes back the last step, after ending the present one.
    ///
    /// Returns what the first change of the step was, or `None` if there is no
    /// step. `exchange` gets each value of [`record`](Self::record) in the step, in
    /// no particular order. It puts the value back and returns the one that it
    /// replaces, for the redo.
    pub fn undo(
        &mut self,
        song: &mut Song,
        mut exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        self.follow(song);
        loop {
            let start = (0..self.done).rev().find(|offset| self.is_start(*offset))?;
            let step = start..self.done;
            let was_open = self.open > 0;
            self.open = 0;
            self.done = start;
            let (changed, has_changed) = self.exchange_step(song, step.clone(), &mut exchange);
            if has_changed || !was_open {
                self.undone += step.end - start;
                return changed;
            }
        }
    }

    /// Does the step again that was undone last.
    ///
    /// Returns the same as [`undo`](Self::undo), or `None` if there is no such step
    /// or if something has changed since.
    pub fn redo(
        &mut self,
        song: &mut Song,
        exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        self.follow(song);
        if self.undone == 0 {
            return None;
        }
        let end = self.done + self.undone;
        let next = (self.done + 1..end).find(|offset| self.is_start(*offset));
        let step = self.done..next.unwrap_or(end);
        self.undone = end - step.end;
        self.done = step.end;
        let (changed, _) = self.exchange_step(song, step, exchange);
        changed
    }

    /// Forgets all steps if the song has changed without the history, or if one of
    /// them could bring back a lane for a module that has gone.
    fn follow(&mut self, song: &Song) {
        if !self.knows(song) {
            self.clear();
        }
        self.song_changes = song.changes();
        self.module_changes = *song.module_changes();
    }

    /// Returns whether the steps still fit the song.
    fn knows(&self, song: &Song) -> bool {
        let modules = song.module_changes();
        self.song_changes == song.changes()
            && (self.module_changes == *modules || !self.has_lane_of_changed_track(modules))
    }

    fn has_lane_of_changed_track(&self, modules: &[u32; TRACKS]) -> bool {
        (0..self.done + self.undone).any(|offset| {
            let Some(Entry::Lane(clip, _, Some(_))) = self.entry(offset) else {
                return false;
            };
            let track = clip.track().position();
            self.module_changes.get(track) != modules.get(track)
        })
    }

    const fn present_step(&self) -> Range<u16> {
        self.done - self.open..self.done
    }

    fn has_present_step_changed(&self, song: &Song) -> bool {
        self.present_step().any(|offset| {
            self.entry(offset)
                .is_some_and(|entry| is_changed(song, entry))
        })
    }

    const fn position(&self, offset: u16) -> u8 {
        self.oldest.wrapping_add(offset.to_le_bytes()[0])
    }

    fn is_start(&self, offset: u16) -> bool {
        self.starts.contains(self.position(offset))
    }

    fn entry(&self, offset: u16) -> Option<&Entry> {
        self.entries.get(usize::from(self.position(offset)))
    }

    /// Returns for each location whether the present step has an entry for it.
    fn holds<const N: usize>(&self, locations: [Option<Location>; N]) -> [bool; N] {
        let mut held = [false; N];
        for offset in self.present_step() {
            let present = self.entry(offset).map(Entry::location);
            for (held, location) in held.iter_mut().zip(&locations) {
                *held |= location.is_some() && present == *location;
            }
        }
        held
    }

    /// Adds what an edit has replaced to the present step. If the step has no room for
    /// it, puts it back into the song and returns `false`.
    fn keep_or_restore(&mut self, song: &mut Song, replaced: [Option<Entry>; 2]) -> bool {
        let held = self.holds(replaced.map(|entry| Some(entry?.location())));
        let mut new = replaced;
        for (entry, is_held) in new.iter_mut().zip(held) {
            entry.take_if(|entry| is_held || !is_changed(song, entry));
        }
        let count = new.iter().flatten().fold(0, |count, _| count + 1);
        if self.open + count > ENTRIES {
            let mut entries = [Entry::Seed(0); 2];
            let mut end = 0;
            for (place, entry) in entries.iter_mut().zip(replaced.into_iter().flatten()) {
                *place = entry;
                end += 1;
            }
            exchange_entries(song, &mut entries, 0, 0..end);
            return false;
        }
        for entry in new.into_iter().flatten() {
            self.push(entry);
        }
        true
    }

    /// Swings a clip after adding the notes that move. If the step has no room for them,
    /// does nothing and returns `false`.
    fn swing(
        &mut self,
        song: &mut Song,
        (clip, grid, amount): (ClipId, SwingGrid, Swing),
    ) -> Result<bool, HistoryError> {
        let mut swung = SwungNotes::UNUSED;
        song.find_swung((clip, grid, amount), &mut swung)?;
        let is_fitting = self.keep_content(song, clip, Content::Moved(&swung));
        if is_fitting {
            song.move_all(clip, &swung);
        }
        Ok(is_fitting)
    }

    /// Adds the part of a clip that an edit can change.
    /// If the step has no room for it, adds nothing and returns `false`.
    fn keep_content(&mut self, song: &Song, clip: ClipId, content: Content<'_>) -> bool {
        let kept = self.kept_cells(clip);
        let most = usize::from(self.open) + content.most_cells();
        if most > usize::from(ENTRIES) {
            let mut missing = 0;
            song.visit_content(clip, content, |cell, _| {
                missing += u16::from(!kept.contains(cell.byte()));
            });
            if self.open + missing > ENTRIES {
                return false;
            }
        }
        song.visit_content(clip, content, |cell, entry| {
            if !kept.contains(cell.byte()) {
                self.push(entry);
            }
        });
        true
    }

    /// Returns the numbers of the cells of a clip that the present step holds.
    fn kept_cells(&self, clip: ClipId) -> Bits {
        let mut cells = Bits::NONE;
        for offset in self.present_step() {
            if let Some(Location::Cell(id, cell)) = self.entry(offset).map(Entry::location)
                && id == clip
            {
                cells.insert(cell.byte());
            }
        }
        cells
    }

    /// Adds an entry to the present step, which must have room for it. Forgets the
    /// undone steps, and the oldest entry if the ring is full. The rest of its step
    /// then has no start, so undo never reaches it.
    fn push(&mut self, entry: Entry) {
        self.undone = 0;
        if self.done == ENTRIES {
            self.oldest = self.position(1);
            self.done -= 1;
        }
        let position = self.position(self.done);
        if let Some(place) = self.entries.get_mut(usize::from(position)) {
            *place = entry;
        }
        if self.open == 0 {
            self.starts.insert(position);
        } else {
            self.starts.remove(position);
        }
        self.done += 1;
        self.open += 1;
    }

    /// Exchanges a step with the song and the caller. Returns what its first change
    /// was, and whether anything is different now.
    fn exchange_step(
        &mut self,
        song: &mut Song,
        step: Range<u16>,
        mut exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> (Option<Changed>, bool) {
        let first = self.entry(step.start).map(Entry::location);
        let mut has_changed = exchange_entries(song, &mut self.entries, self.oldest, step.clone());
        self.song_changes = song.changes();
        for offset in step {
            let position = usize::from(self.position(offset));
            if let Some(Entry::Other(other)) = self.entries.get_mut(position) {
                other.set_value(exchange(*other));
                has_changed = true;
            }
        }
        let changed = first.map(|location| match location {
            Location::Cell(clip, _) => Changed::Clip(clip),
            Location::Launch(scene, _) | Location::SceneMode(scene) => Changed::Scene(scene),
            Location::LowerTuning(index) | Location::UpperTuning(index) => Changed::Tuning(index),
            Location::Seed => Changed::Seed,
            Location::Other(key) => Changed::Other(key),
        });
        (changed, has_changed)
    }
}

/// Exchanges the entries of a step with the song, and returns whether that has
/// changed the song. `oldest` is the position of the entry with the offset 0.
///
/// What takes room comes last, after everything else has given its room back.
/// The song has held the result before, so there is always enough. A lane
/// changes after the values that go and before those that come.
fn exchange_entries(song: &mut Song, entries: &mut [Entry], oldest: u8, step: Range<u16>) -> bool {
    let [mut lanes, mut emptied, mut late] = [Bits::<8>::NONE; 3];
    let mut counts = NoteCounts::default();
    let mut has_changed = false;
    for offset in step {
        let position = oldest.wrapping_add(offset.to_le_bytes()[0]);
        let Some(entry) = entries.get_mut(usize::from(position)) else {
            continue;
        };
        if matches!(entry, Entry::Lane(..)) {
            lanes.insert(position);
            continue;
        }
        let before = (!has_changed).then_some(*entry);
        match song.exchange(entry, Room::Leave, &mut counts) {
            Exchanged::Done => {}
            Exchanged::Emptied => emptied.insert(position),
            Exchanged::NeedsRoom => {
                late.insert(position);
                has_changed = true;
            }
        }
        has_changed |= before.is_some_and(|before| before != *entry);
    }
    song.settle(&mut counts);
    for position in emptied.iter() {
        if let Some(entry) = entries.get(position) {
            song.release_unused(entry);
        }
    }
    for position in lanes.iter().chain(late.iter()) {
        if let Some(entry) = entries.get_mut(position) {
            let before = (!has_changed).then_some(*entry);
            song.exchange(entry, Room::Take, &mut counts);
            has_changed |= before.is_some_and(|before| before != *entry);
        }
    }
    song.settle(&mut counts);
    has_changed
}

/// Returns whether the song holds something else than an entry. A value outside the
/// song counts as changed.
fn is_changed(song: &Song, entry: &Entry) -> bool {
    song.entry(entry.location()).as_ref() != Some(entry)
}
