mod instrument;
mod leaving;

use vave_dsp::{drums::metal::Loops, spectrum::Ring};
use vave_mod::{
    InsertIndex, ModuleDescriptor, ModuleKind, ParameterIndex, Patch, PatchChange, Place, SLOTS,
    SlotIndex, TrackModulation, VoiceIndex,
};
use vave_seq::{BlockOutput, Event, NoteEnd, NoteEvent, NoteStart, TICKS, TickIndex, TrackIndex};

use crate::{
    Fault, PATCH_CHANGES, Recording, TickAudio, TrackAudio, TrackReport,
    channel::{Channel, ChannelTick},
    chops::Chops,
    context::TickContext,
    slot::{InsertTick, InsertTicks, Inserts},
    tempo::Tempo,
};
use instrument::Instrument;
use leaving::Leaving;

/// Everything that a track reads in a block.
///
/// The caller owns the patches and the recordings and lends them. The builder functions add
/// what not every track or block needs.
///
/// The track plays a copy of the patch that the caller lends in each block. It copies the
/// whole patch at a load, and otherwise follows the single changes of
/// [`with_changes`](Self::with_changes) and [`Event::Patch`]. A load happens in two cases:
///
/// - The caller asks for it with [`with_load`](Self::with_load).
/// - The lent patch has an instrument of another kind than the one that the track plays.
///
/// A load ends all notes and all automation lanes. If the instrument sounds, it first fades
/// out over [`FadeOut::FRAMES`](vave_dsp::FadeOut::FRAMES) frames, which are two blocks, so
/// that it does not click. The insert effects and the channel go on. During the fade, these
/// rules hold:
///
/// - The track keeps its copy of the old patch and ignores single changes. At the end of the
///   fade, it copies the lent patch, and does so again in the next block if the patch that the
///   caller lends there differs. The caller therefore changes its patch at any time and in any
///   way, also without a further [`with_load`](Self::with_load), and is heard after the fade.
/// - Another load does not lengthen the fade.
/// - New notes wait and start together in the first frame after the fade. If more notes come
///   than a track has voices, the later ones are lost, and each counts as a
///   [`Fault::DroppedNote`].
/// - The lanes wait too, and then go on at the right time.
///
/// # Examples
///
/// ```
/// use vave_engine::{CHANNEL, Track, TrackInput};
/// use vave_mod::{Patch, PatchChange, Place};
/// use vave_seq::{BlockOutput, TrackIndex};
///
/// let mut patch = Patch::new();
/// patch.apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))?;
/// let level = patch.parameter(Place::Channel, 4).ok_or("no level")?;
///
/// let (events, shown) = (BlockOutput::new(), [level]);
/// let input = TrackInput::new(TrackIndex::new(2)?, &events, &patch, &[]);
/// let mut track = Track::new();
/// track.render(&input.with_load().with_shown(&shown));
/// assert_eq!(track.report().shown().len(), 1);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct TrackInput<'a> {
    track: TrackIndex,
    events: &'a BlockOutput,
    recordings: &'a [Recording<'a>],
    chops: Option<&'a Chops>,
    loops: Option<Loops<'a>>,
    patch: &'a Patch,
    is_load: bool,
    changes: &'a [PatchChange],
    shown: &'a [ParameterIndex],
    tap: Option<(InsertIndex, &'a Ring)>,
}

impl<'a> TrackInput<'a> {
    /// Creates the input for the events of `track`.
    ///
    /// `patch` is the present patch of the track, with all changes of the earlier blocks and
    /// with those that this input passes to [`with_changes`](Self::with_changes). It may
    /// leave out the changes among the events of this block.
    ///
    /// The chops of a sampler and the entries of a drum kit name `recordings` by their places,
    /// so each block gets the same ones in the same order.
    #[must_use]
    pub const fn new(
        track: TrackIndex,
        events: &'a BlockOutput,
        patch: &'a Patch,
        recordings: &'a [Recording<'a>],
    ) -> Self {
        Self {
            track,
            events,
            recordings,
            chops: None,
            loops: None,
            patch,
            is_load: false,
            changes: &[],
            shown: &[],
            tap: None,
        }
    }

    /// Lends the chops of a sampler, which it reads at the start of each note.
    ///
    /// The caller passes them in each block. In a block without them, the sampler keeps those
    /// that it has, and a new sampler has none. A sounding chop does not change.
    #[must_use]
    pub const fn with_chops(self, chops: &'a Chops) -> Self {
        Self {
            chops: Some(chops),
            ..self
        }
    }

    /// Lends the loops from which a drum kit plays hi-hats, cymbals, and cowbells. They are
    /// silent in a block without them.
    #[must_use]
    pub const fn with_loops(self, loops: Loops<'a>) -> Self {
        Self {
            loops: Some(loops),
            ..self
        }
    }

    /// Lets the track take the whole patch, and ends all of its notes.
    ///
    /// The patch arrives before the events of this block, or two blocks later if the
    /// instrument sounds. The documentation of [`TrackInput`] describes what happens until
    /// then. The automation lanes stop, until
    /// [`Sequencer::resend_lanes`](vave_seq::Sequencer::resend_lanes) sends them again.
    ///
    /// A load takes long, so during playback only one track loads in a block. A track that fades
    /// out does most of the work at the end of the fade, and the rest in the next block. A
    /// caller keeps to this if it asks for one load in a block at most, and for none while
    /// [`Track::is_load_pending`] is true for another track. Otherwise a silent track could load
    /// in the same block as one that has faded out.
    ///
    /// A change of the kind of the instrument is a load too, so the caller also resends the
    /// lanes for it and counts it as one.
    #[must_use]
    pub const fn with_load(self) -> Self {
        Self {
            is_load: true,
            ..self
        }
    }

    /// Names the changes that the lent patch has got since the last block.
    ///
    /// The track makes them before the events of the block. It takes the first
    /// [`PATCH_CHANGES`] of them. The rest is lost, and the track counts one
    /// [`Fault::RefusedChange`] for all of it, however many changes that are. A caller with
    /// more changes, such as all parameters of a drum kit, uses [`with_load`](Self::with_load).
    /// A track that takes the whole patch in this block, or later because its instrument fades
    /// out, needs none of the changes and counts none.
    #[must_use]
    pub const fn with_changes(self, changes: &'a [PatchChange]) -> Self {
        Self { changes, ..self }
    }

    /// Asks for the values that these parameters have at the end of the block, for
    /// [`TrackReport::shown`]. One that differs between voices has that of the newest note. A
    /// track shows the first [`SHOWN_PARAMETERS`](crate::SHOWN_PARAMETERS) of them.
    #[must_use]
    pub const fn with_shown(self, parameters: &'a [ParameterIndex]) -> Self {
        Self {
            shown: parameters,
            ..self
        }
    }

    /// Copies what comes out of an insert slot into this ring. An empty slot and one that is off
    /// let the sound through. The copy changes no sample of the track.
    #[must_use]
    pub const fn with_tap(self, slot: InsertIndex, ring: &'a Ring) -> Self {
        Self {
            tap: Some((slot, ring)),
            ..self
        }
    }
}

/// A track of a song: its patch with the modulators, an instrument, three insert effects, and
/// its channel.
///
/// A track plays the [`TrackInput`] of each block and shares nothing with the others. What
/// goes wrong is counted in its [`report`](Self::report).
///
/// The value takes more than 10 KiB, so it belongs into a static or a box.
#[derive(Clone, Debug)]
pub struct Track {
    chain: Chain,
    audio: TrackAudio,
    report: TrackReport,
}

/// What makes the sound of a track, in the order in which it runs.
#[derive(Clone, Debug)]
struct Chain {
    modulation: TrackModulation,
    instrument: Instrument,
    /// The kind of the instrument in the patch, if the engine does not know it.
    unknown: Option<ModuleKind>,
    inserts: Inserts,
    channel: Channel,
    tempo: Tempo,
    /// Present from a load until the old instrument is silent.
    leaving: Option<Leaving>,
    /// Whether the instrument was silent in the last tick.
    is_silent: bool,
}

/// The most memory that a track may take, without the room for the delay lines of insert
/// effects and of instruments, which do not exist.
const TRACK_BYTES: usize = 15_360;

const _: () = {
    assert!(
        size_of::<TrackModulation>() <= 6144,
        "the modulation keeps to its share of the memory of a track"
    );
    assert!(
        size_of::<TrackAudio>() <= 1088,
        "the output block keeps to its share of the memory of a track"
    );
    assert!(
        size_of::<TrackReport>() + size_of::<Channel>() <= 512,
        "the channel and the report keep to their share of the memory of a track"
    );
    assert!(
        size_of::<Track>() <= TRACK_BYTES,
        "a track needs more memory than planned"
    );
};

impl Default for Track {
    fn default() -> Self {
        Self::new()
    }
}

impl Track {
    /// Creates a silent track with an empty patch.
    ///
    /// A constant or a static holds the result without the temporary copies that a call at
    /// run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            chain: Chain {
                modulation: TrackModulation::new(),
                instrument: Instrument::Empty,
                unknown: None,
                inserts: Inserts::new(),
                channel: Channel::EMPTY,
                tempo: Tempo::FIRST,
                leaving: None,
                is_silent: true,
            },
            audio: TrackAudio::SILENT,
            report: TrackReport::new(),
        }
    }

    /// Makes the track like a [new](Self::new) one where it lies, whatever it held, without a
    /// copy of all of it on the stack.
    #[inline(never)]
    pub fn start_anew(&mut self) {
        let Self {
            chain:
                Chain {
                    modulation,
                    instrument,
                    unknown,
                    inserts,
                    channel,
                    tempo,
                    leaving,
                    is_silent,
                },
            audio,
            report,
        } = self;
        modulation.start_anew();
        *instrument = Instrument::Empty;
        *unknown = None;
        *inserts = Inserts::new();
        *channel = Channel::EMPTY;
        *tempo = Tempo::FIRST;
        *leaving = None;
        *is_silent = true;
        *audio = TrackAudio::SILENT;
        *report = TrackReport::new();
    }

    /// Plays the next block, which [`audio`](Self::audio) then returns.
    ///
    /// If a sample is not finite, the block is silent, and the instrument and the insert
    /// effects start anew in the next one. The function is safe to call in the audio path.
    pub fn render(&mut self, input: &TrackInput<'_>) {
        let Self {
            chain,
            audio,
            report,
        } = self;
        chain.start_block(input, report);
        let mut inserts = InsertTicks::new();
        let mut channel = [ChannelTick::EMPTY; TICKS];
        let effects = inserts.ticks_mut().zip(&mut channel);
        for ((tick, mut audio), effects) in audio.ticks_mut().zip(effects) {
            if input.events.has_events(input.track, tick) {
                chain.apply_events(input, tick, report);
            }
            chain.render_instrument(input, tick, &mut audio, effects, report);
        }
        chain
            .inserts
            .play(&inserts, &mut audio.left, &mut audio.right, input.tap);
        for ((_, mut audio), tick) in audio.ticks_mut().zip(&channel) {
            chain.channel.play(tick, &mut audio);
        }
        if !audio.finish(report) {
            chain.start_instrument();
            chain.is_silent = true;
            chain.inserts.restart();
        }
        let values = input.shown.iter();
        report.set_shown(values.map(|parameter| chain.modulation.newest_value(*parameter)));
        let mut positions = [None; SLOTS];
        for (place, slot) in positions.iter_mut().zip(SlotIndex::all()) {
            *place = chain.modulation.modulator_position(slot);
        }
        report.set_modulators(positions);
        if chain.leaving.is_some() && chain.is_silent {
            chain.replace(input.patch);
            chain.modulation.prepare();
        }
    }

    /// Makes the next blocks cheaper if the instrument is a sampler with two sounding chops, and
    /// returns whether it did.
    ///
    /// The quieter chop fades out, and the sampler plays one chop at a time until its instrument
    /// starts anew. The caller uses the function between two blocks. It is safe to call in the
    /// audio path.
    pub fn drop_voice(&mut self) -> bool {
        let Chain {
            instrument,
            modulation,
            ..
        } = &mut self.chain;
        instrument.drop_voice(modulation)
    }

    /// Lets a synthesizer play at most `count` voices from now on, until its instrument starts
    /// anew. Other instruments keep their voices.
    ///
    /// The caller uses the function between two blocks. It is safe to call in the audio path.
    pub fn limit_voices(&mut self, count: u8) {
        let Chain {
            instrument,
            modulation,
            ..
        } = &mut self.chain;
        instrument.limit_voices(count, modulation);
    }

    /// Returns the last block after the channel, for the mixer.
    #[must_use]
    pub const fn audio(&self) -> &TrackAudio {
        &self.audio
    }

    /// Returns the faults since the start, and the peaks and the shown values of the last
    /// block.
    #[must_use]
    pub const fn report(&self) -> &TrackReport {
        &self.report
    }

    /// Returns whether the track still has to load a patch, because its old instrument fades
    /// out.
    ///
    /// The load then comes in one of the next two blocks. A caller asks for no load of another
    /// track until then, as [`TrackInput::with_load`] describes.
    #[must_use]
    pub const fn is_load_pending(&self) -> bool {
        self.chain.leaving.is_some()
    }
}

fn kind_of(patch: &Patch) -> Option<ModuleKind> {
    let module = patch.module(Place::Instrument);
    module.map(ModuleDescriptor::kind)
}

fn start_note(
    instrument: &mut Instrument,
    start: &NoteStart,
    recordings: &[Recording<'_>],
    modulation: &mut TrackModulation,
    report: &mut TrackReport,
) {
    if instrument
        .note_on(start, recordings, modulation)
        .has_lost_note()
    {
        report.record(Fault::DroppedNote);
    }
}

impl Chain {
    /// Does what comes before the events of a block.
    fn start_block(&mut self, input: &TrackInput<'_>, report: &mut TrackReport) {
        let is_load = input.is_load
            || self.leaving.is_some()
            || kind_of(input.patch) != kind_of(self.modulation.patch());
        if is_load && !self.is_silent {
            self.leaving.get_or_insert_with(Leaving::new);
        } else if is_load {
            self.load(input.patch, report);
        } else {
            self.change(input.changes, report);
        }
        if let Some(chops) = input.chops {
            self.instrument.set_chops(chops);
        }
        self.tempo.follow(input.events);
        if is_load && self.is_silent {
            self.release(input.recordings, report);
        }
    }

    /// Plays the patch from this block on. After a fade, the track has it already, unless the
    /// caller has changed it since.
    ///
    /// The function stays a call, because few blocks need its code.
    #[inline(never)]
    fn load(&mut self, patch: &Patch, report: &mut TrackReport) {
        if self.leaving.is_none() || self.modulation.patch() != patch {
            self.replace(patch);
        }
        self.channel.follow(patch);
        self.inserts.follow(patch, report);
        let unknown = kind_of(patch).filter(|kind| !Instrument::is_known(*kind));
        if unknown.is_some() && unknown != self.unknown {
            report.record(Fault::UnknownModule);
        }
        self.unknown = unknown;
    }

    /// Copies the patch and starts its instrument, both of which wait for the end of a fade.
    ///
    /// The function stays a call, because few blocks need its code.
    #[inline(never)]
    fn replace(&mut self, patch: &Patch) {
        self.modulation.load(patch);
        self.start_instrument();
    }

    fn change(&mut self, changes: &[PatchChange], report: &mut TrackReport) {
        for change in changes.iter().take(PATCH_CHANGES) {
            self.change_patch(change, report);
        }
        if changes.len() > PATCH_CHANGES {
            report.record(Fault::RefusedChange);
        }
    }

    /// Gives what has waited for the end of a fade to the new instrument.
    fn release(&mut self, recordings: &[Recording<'_>], report: &mut TrackReport) {
        let Some(leaving) = &self.leaving else {
            return;
        };
        let (instrument, modulation) = (&mut self.instrument, &mut self.modulation);
        leaving.release_segments(modulation);
        for (start, end) in leaving.notes() {
            start_note(instrument, &start, recordings, modulation, report);
            if let Some(end) = end {
                instrument.note_off(end, modulation);
            }
        }
        self.leaving = None;
    }

    fn change_patch(&mut self, change: &PatchChange, report: &mut TrackReport) {
        let is_other_instrument = |module: Option<&ModuleDescriptor>| {
            module.map(ModuleDescriptor::kind) != kind_of(self.modulation.patch())
        };
        if let PatchChange::Module(Place::Instrument, module) = change
            && is_other_instrument(*module)
        {
            report.record(Fault::RefusedChange);
            return;
        }
        if self.modulation.apply(change).is_err() {
            report.record(Fault::RefusedChange);
            return;
        }
        let patch = self.modulation.patch();
        match change {
            PatchChange::Module(Place::Channel, _) => self.channel.follow(patch),
            PatchChange::Module(Place::Insert(index), _) => {
                self.inserts.follow(patch, report);
                self.inserts.renew(*index);
            }
            _ => {}
        }
    }

    /// Starts the instrument of the patch anew, without a sounding voice.
    fn start_instrument(&mut self) {
        for voice in VoiceIndex::all() {
            self.modulation.end_voice(voice);
        }
        let patch = self.modulation.patch();
        self.instrument.replace(kind_of(patch), patch);
    }

    /// Does what the events of a tick ask for.
    ///
    /// The function stays a call, because few ticks have events and its code is large.
    #[inline(never)]
    fn apply_events(&mut self, input: &TrackInput<'_>, tick: TickIndex, report: &mut TrackReport) {
        if input.events.has_changes(input.track, tick) {
            self.apply_changes(input, tick, report);
        }
        for note in input.events.notes(input.track, tick) {
            match note {
                NoteEvent::End(end) => self.end_note(*end),
                NoteEvent::Start(start) => self.start_note(start, input.recordings, report),
            }
        }
    }

    /// Does what the events ahead of the notes ask for. The function stays a call, because even
    /// fewer ticks have those.
    #[inline(never)]
    fn apply_changes(&mut self, input: &TrackInput<'_>, tick: TickIndex, report: &mut TrackReport) {
        if input.events.starts_song(tick) {
            self.modulation.start_song();
        }
        let changes = input.events.changes(input.track, tick);
        changes.for_each(|change| self.apply(change, input.recordings, report));
    }

    fn end_note(&mut self, end: NoteEnd) {
        let leaving = self.leaving.as_mut();
        if !leaving.is_some_and(|leaving| leaving.end_note(end)) {
            self.instrument.note_off(end, &mut self.modulation);
        }
    }

    fn start_note(
        &mut self,
        start: &NoteStart,
        recordings: &[Recording<'_>],
        report: &mut TrackReport,
    ) {
        if let Some(leaving) = &mut self.leaving {
            if !leaving.hold_note(*start) {
                report.record(Fault::DroppedNote);
            }
        } else {
            let (instrument, modulation) = (&mut self.instrument, &mut self.modulation);
            start_note(instrument, start, recordings, modulation, report);
        }
    }

    fn apply(&mut self, event: Event, recordings: &[Recording<'_>], report: &mut TrackReport) {
        let modulation = &mut self.modulation;
        match event {
            Event::Jump(position) => modulation.set_position(position),
            Event::ClipStart(start) => modulation.start_clip(start.origin()),
            Event::Patch(change) => {
                if self.leaving.is_none() {
                    self.change_patch(&change, report);
                }
            }
            Event::Segment(lane, segment) => match &mut self.leaving {
                Some(leaving) => leaving.hold_segment(lane, segment),
                None => modulation.set_segment(lane, segment),
            },
            Event::NoteEnd(end) => self.end_note(end),
            Event::NoteStart(start) => self.start_note(&start, recordings, report),
        }
    }

    /// Computes a tick of the instrument after its events, and reads what the inserts and the
    /// channel need of the tick.
    fn render_instrument(
        &mut self,
        input: &TrackInput<'_>,
        tick: TickIndex,
        audio: &mut TickAudio<'_>,
        (inserts, channel): (&mut InsertTick, &mut ChannelTick),
        report: &mut TrackReport,
    ) {
        self.modulation.tick(input.events.position(tick));
        let mut context = TickContext::new(
            &self.modulation,
            input.recordings,
            self.tempo.quarter_notes_per_frame(),
        );
        if let Some(loops) = input.loops {
            context = context.with_loops(loops);
        }
        let [left, right] = audio.channels();
        self.instrument.render(&context, report, left, right);
        self.is_silent = left.iter().chain(&*right).all(|sample| *sample == 0.0);
        if let Some(leaving) = &mut self.leaving {
            leaving.tick(left, right);
            self.is_silent |= leaving.is_over();
        }
        self.inserts.read(&context, inserts);
        *channel = self.channel.read(&self.modulation);
        self.instrument.finish_tick(&mut self.modulation);
    }
}
