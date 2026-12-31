use vave_mod::{LANES, Lane, LaneIndex, PatchChange, Segment, SongPosition};

use crate::{
    Click, ClipStart, Frame, LANE_SEGMENTS, LaneSegment, NOTE_ENDS, NOTE_STARTS, NoteEnd, NoteId,
    NoteNumber, NoteStart, TICKS, TRACKS, TickIndex, TrackIndex, TunedPitch, list::List,
};

const _: () = {
    assert!(size_of::<TrackOutput>() == 920);
    assert!(size_of::<BlockOutput>() == TRACKS * 920 + 20 + TICKS * size_of::<SongPosition>());
};

pub(crate) type Lanes = [Option<Lane>; LANES];

/// Something that a track of the engine does.
#[expect(
    clippy::exhaustive_enums,
    reason = "an engine that ignores an event plays the song wrongly"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Applies a change to the patch of the track.
    Patch(PatchChange),
    /// Moves the song to a position without any time passing.
    Jump(SongPosition),
    /// Restarts the modulators that restart with the clip.
    ClipStart(ClipStart),
    /// Sets the movement of a lane, or ends it.
    Segment(LaneIndex, Option<Segment>),
    /// Ends a note.
    NoteEnd(NoteEnd),
    /// Starts a note.
    NoteStart(NoteStart),
}

/// The lanes of the clip that a track plays from a tick on.
#[derive(Clone, Copy, Debug)]
struct LaneSet {
    lanes: Lanes,
    tick: TickIndex,
}

/// Everything that a track does in a block.
#[derive(Clone, Debug)]
pub(crate) struct TrackOutput {
    /// The lanes of the clip that plays, if the engine needs them again, and those
    /// of a clip that starts.
    lanes: [Option<LaneSet>; 2],
    clip_start: ClipStart,
    segments: [Option<LaneSegment>; LANE_SEGMENTS],
    ends: List<NoteEnd, NOTE_ENDS>,
    starts: List<NoteStart, NOTE_STARTS>,
    has_clip_start: bool,
}

impl TrackOutput {
    const fn new() -> Self {
        let id = NoteId::new(0);
        let start = NoteStart::new(Frame::FIRST, id, NoteNumber::MIN, TunedPitch::LOWEST, 0);
        Self {
            lanes: [None; 2],
            clip_start: ClipStart::new(Frame::FIRST, SongPosition::START),
            segments: [None; LANE_SEGMENTS],
            ends: List::new(NoteEnd::new(Frame::FIRST, id)),
            starts: List::new(start),
            has_clip_start: false,
        }
    }

    fn clear(&mut self) {
        self.lanes = [None; 2];
        self.segments.fill(None);
        self.ends.clear();
        self.starts.clear();
        self.has_clip_start = false;
    }

    pub(crate) fn push_lanes(&mut self, tick: TickIndex, lanes: Lanes) {
        if let Some(place) = self.lanes.iter_mut().find(|place| place.is_none()) {
            *place = Some(LaneSet { lanes, tick });
        }
    }

    pub(crate) const fn has_lanes(&self) -> bool {
        self.lanes[0].is_some()
    }

    pub(crate) const fn set_clip_start(&mut self, start: ClipStart) {
        self.clip_start = start;
        self.has_clip_start = true;
    }

    pub(crate) fn push_segment(&mut self, segment: LaneSegment) {
        if let Some(place) = self.segments.iter_mut().find(|place| place.is_none()) {
            *place = Some(segment);
        }
    }

    pub(crate) fn push_end(&mut self, end: NoteEnd) {
        self.ends.push(end);
    }

    pub(crate) fn push_start(&mut self, start: NoteStart) {
        self.starts.push(start);
    }

    pub(crate) const fn has_all_starts(&self) -> bool {
        self.starts.is_full()
    }

    /// Removes the start of a note if it lies at `frame`, and returns the place that
    /// it had.
    pub(crate) fn remove_start(&mut self, frame: Frame, id: NoteId) -> Option<usize> {
        let is_note = |start: &NoteStart| start.id() == id && start.frame() == frame;
        let place = self.starts().iter().rposition(is_note)?;
        self.starts.remove(place).map(|_| place)
    }

    pub(crate) fn ends(&self) -> &[NoteEnd] {
        self.ends.as_slice()
    }

    pub(crate) fn starts(&self) -> &[NoteStart] {
        self.starts.as_slice()
    }

    pub(crate) fn starts_mut(&mut self) -> &mut [NoteStart] {
        self.starts.as_mut_slice()
    }

    fn lane_changes(&self) -> impl Iterator<Item = (TickIndex, PatchChange)> {
        self.lanes
            .into_iter()
            .flatten()
            .flat_map(|LaneSet { lanes, tick }| {
                let removals = LaneIndex::all().map(|index| PatchChange::Lane(index, None));
                let additions = LaneIndex::all()
                    .zip(lanes)
                    .filter(|(_, lane)| lane.is_some())
                    .map(|(index, lane)| PatchChange::Lane(index, lane));
                removals.chain(additions).map(move |change| (tick, change))
            })
    }

    /// Returns the new segments, which fill the first places.
    fn segments(&self) -> impl Iterator<Item = LaneSegment> {
        self.segments.iter().map_while(|segment| *segment)
    }

    fn has_changes(&self, tick: TickIndex) -> bool {
        let has_lanes = self.lanes.iter().flatten().any(|lanes| lanes.tick == tick);
        let has_clip_start = self.has_clip_start && self.clip_start.frame().tick() == tick;
        let has_segment = |segment: LaneSegment| segment.tick() == tick;
        has_lanes || has_clip_start || self.segments().any(has_segment)
    }

    fn has_notes(&self, tick: TickIndex) -> bool {
        self.ends().iter().any(|end| end.frame().tick() == tick)
            || self
                .starts()
                .iter()
                .any(|start| start.frame().tick() == tick)
    }

    #[inline]
    fn changes(&self, tick: TickIndex) -> impl Iterator<Item = Event> {
        let lanes = self
            .lane_changes()
            .filter(move |(changed, _)| *changed == tick)
            .map(|(_, change)| Event::Patch(change));
        let clip_start = Some(self.clip_start)
            .filter(|start| self.has_clip_start && start.frame().tick() == tick)
            .map(Event::ClipStart);
        let segments = self
            .segments()
            .filter(move |segment| segment.tick() == tick)
            .map(|segment| Event::Segment(segment.lane(), segment.segment()));
        lanes.chain(clip_start).chain(segments)
    }

    fn notes(&self, tick: TickIndex) -> NoteEvents<'_> {
        NoteEvents {
            ends: in_tick(self.ends(), tick, NoteEnd::frame),
            starts: in_tick(self.starts(), tick, NoteStart::frame),
        }
    }
}

/// What the engine does in the next block.
///
/// [`events`](Self::events) gives the events of a track in the order in which
/// the engine applies them. The value takes 3,732 bytes.
///
/// # Examples
///
/// ```
/// use vave_mod::Patch;
/// use vave_seq::{
///     BlockOutput, Event, Frames, Level, LiveNote, NoteNumber, NoteSource, Pitch, Sequencer,
///     Song, TickIndex, TrackIndex,
/// };
///
/// let (song, patches) = (Song::new(), [const { Patch::new() }; 4]);
/// let mut sequencer = Sequencer::new();
/// let mut output = BlockOutput::new();
///
/// sequencer.next_block(&song, &patches, &mut output);
///
/// let track = TrackIndex::new(0)?;
/// let pitch = Pitch::Note(NoteNumber::new(60)?);
/// let note = LiveNote::new(NoteSource::Key(7), pitch, Level::FULL);
/// sequencer.note_on(track, note, Frames::new(5))?;
/// sequencer.next_block(&song, &patches, &mut output);
///
/// let events = output.events(track, TickIndex::new(0)?);
/// let starts = events.filter(|event| matches!(event, Event::NoteStart(_)));
/// assert_eq!(starts.count(), 1);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct BlockOutput {
    tracks: [TrackOutput; TRACKS],
    positions: [SongPosition; TICKS],
    jump: SongPosition,
    seed: u32,
    click: Option<Click>,
    /// The tick in which the song starts.
    song_start: Option<TickIndex>,
    has_jump: bool,
    has_seed: bool,
}

impl Default for BlockOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockOutput {
    /// Creates an output without events.
    ///
    /// A constant or a static holds the result without the temporary copies that
    /// a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tracks: [const { TrackOutput::new() }; TRACKS],
            positions: [SongPosition::START; TICKS],
            jump: SongPosition::START,
            seed: 0,
            click: None,
            song_start: None,
            has_jump: false,
            has_seed: false,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.tracks.iter_mut().for_each(TrackOutput::clear);
        self.click = None;
        self.song_start = None;
        self.has_jump = false;
        self.has_seed = false;
    }

    pub(crate) const fn set_seed(&mut self, seed: u32) {
        self.seed = seed;
        self.has_seed = true;
    }

    pub(crate) const fn set_click(&mut self, click: Click) {
        self.click = Some(click);
    }

    pub(crate) const fn set_song_start(&mut self, tick: TickIndex) {
        self.song_start = Some(tick);
    }

    pub(crate) const fn set_jump(&mut self, position: SongPosition) {
        self.jump = position;
        self.has_jump = true;
    }

    pub(crate) fn set_position(&mut self, tick: TickIndex, position: SongPosition) {
        if let Some(entry) = self.positions.get_mut(tick.position()) {
            *entry = position;
        }
    }

    pub(crate) const fn tracks_mut(&mut self) -> &mut [TrackOutput; TRACKS] {
        &mut self.tracks
    }

    /// Returns the position at the end of a tick, which goes on while playback is
    /// stopped.
    #[must_use]
    pub fn position(&self, tick: TickIndex) -> SongPosition {
        self.positions
            .get(tick.position())
            .copied()
            .unwrap_or(SongPosition::START)
    }

    /// Returns whether the song starts in a control tick, which comes after a count-in.
    ///
    /// Each track then calls [`TrackModulation::start_song`](vave_mod::TrackModulation::start_song)
    /// ahead of its [`events`](Self::events). The function is safe to call in the audio path.
    #[must_use]
    pub fn starts_song(&self, tick: TickIndex) -> bool {
        self.song_start == Some(tick)
    }

    /// Returns the click of the count-in or of the metronome in this block. Two beats are
    /// never as close as a block is long.
    #[must_use]
    pub const fn click(&self) -> Option<Click> {
        self.click
    }

    /// Returns the changes of this block to the patch of a track.
    ///
    /// [`events`](Self::events) also contains them. The owner of the patches that
    /// [`Sequencer::next_block`](crate::Sequencer::next_block) reads applies them
    /// before the next block.
    pub fn patch_changes(&self, track: TrackIndex) -> impl Iterator<Item = PatchChange> {
        let lanes = self
            .track(track)
            .into_iter()
            .flat_map(TrackOutput::lane_changes);
        self.seed_change(track)
            .into_iter()
            .chain(lanes.map(|(_, change)| change))
    }

    /// Returns the events of a track in a control tick, in the order in which the
    /// engine applies them.
    ///
    /// A new seed, a jump, new lanes, the start of a clip, and new movements of
    /// lanes come first and count for the whole tick. The ends and starts of notes
    /// follow in the order of their frames, and an end comes before a start in the
    /// same frame. The function is safe to call in the audio path.
    #[inline]
    pub fn events(&self, track: TrackIndex, tick: TickIndex) -> impl Iterator<Item = Event> {
        let notes = self.notes(track, tick).map(|note| match note {
            NoteEvent::End(end) => Event::NoteEnd(*end),
            NoteEvent::Start(start) => Event::NoteStart(*start),
        });
        self.changes(track, tick).chain(notes)
    }

    /// Returns the [`events`](Self::events) of a track in a control tick that come before its
    /// notes. The function is safe to call in the audio path.
    #[inline]
    pub fn changes(&self, track: TrackIndex, tick: TickIndex) -> impl Iterator<Item = Event> {
        let is_first = tick == TickIndex::FIRST;
        let seed = self.seed_change(track).filter(|_| is_first);
        let jump = (is_first && self.has_jump).then_some(self.jump);
        let changes = self
            .track(track)
            .into_iter()
            .flat_map(move |track| track.changes(tick));
        seed.map(Event::Patch)
            .into_iter()
            .chain(jump.map(Event::Jump))
            .chain(changes)
    }

    /// Returns the ends and the starts of notes of a track in a control tick, in the order of
    /// [`events`](Self::events), without a copy of them. The function is safe to call in the
    /// audio path.
    #[inline]
    pub fn notes(&self, track: TrackIndex, tick: TickIndex) -> impl Iterator<Item = NoteEvent<'_>> {
        self.track(track)
            .map_or(NoteEvents::NONE, |track| track.notes(tick))
    }

    /// Returns whether [`events`](Self::events) gives anything for a track in a control tick, or
    /// the song [starts](Self::starts_song) in it.
    ///
    /// Most ticks have no events, and this answer takes far less code than their iterator. The
    /// function is safe to call in the audio path.
    #[must_use]
    pub fn has_events(&self, track: TrackIndex, tick: TickIndex) -> bool {
        self.has_changes(track, tick)
            || self.track(track).is_some_and(|track| track.has_notes(tick))
    }

    /// Returns whether [`changes`](Self::changes) gives anything for a track in a control tick, or
    /// the song [starts](Self::starts_song) in it.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn has_changes(&self, track: TrackIndex, tick: TickIndex) -> bool {
        let has_shared = tick == TickIndex::FIRST && (self.has_seed || self.has_jump);
        has_shared
            || self.starts_song(tick)
            || self
                .track(track)
                .is_some_and(|track| track.has_changes(tick))
    }

    fn track(&self, track: TrackIndex) -> Option<&TrackOutput> {
        self.tracks.get(track.position())
    }

    fn seed_change(&self, track: TrackIndex) -> Option<PatchChange> {
        self.has_seed.then_some(PatchChange::Seed {
            project: self.seed,
            track: track.number(),
        })
    }
}

/// Returns the items of a tick from a list in the order of the frames.
fn in_tick<T: Copy>(items: &[T], tick: TickIndex, frame: impl Fn(T) -> Frame) -> &[T] {
    let start = items.partition_point(|item| frame(*item).tick() < tick);
    let end = items.partition_point(|item| frame(*item).tick() <= tick);
    items.get(start..end).unwrap_or(&[])
}

/// The end or the start of a note in a [`BlockOutput`].
#[expect(
    clippy::exhaustive_enums,
    reason = "an engine that ignores an event plays the song wrongly"
)]
#[derive(Clone, Copy, Debug)]
pub enum NoteEvent<'a> {
    /// A note ends.
    End(&'a NoteEnd),
    /// A note starts.
    Start(&'a NoteStart),
}

/// Merges ends and starts by their frames.
struct NoteEvents<'a> {
    ends: &'a [NoteEnd],
    starts: &'a [NoteStart],
}

impl NoteEvents<'_> {
    const NONE: Self = Self {
        ends: &[],
        starts: &[],
    };
}

impl<'a> Iterator for NoteEvents<'a> {
    type Item = NoteEvent<'a>;

    #[inline]
    fn next(&mut self) -> Option<NoteEvent<'a>> {
        let is_end_next = match (self.ends.first(), self.starts.first()) {
            (Some(end), Some(start)) => end.frame() <= start.frame(),
            (end, _) => end.is_some(),
        };
        if is_end_next {
            let (end, rest) = self.ends.split_first()?;
            self.ends = rest;
            Some(NoteEvent::End(end))
        } else {
            let (start, rest) = self.starts.split_first()?;
            self.starts = rest;
            Some(NoteEvent::Start(start))
        }
    }
}
