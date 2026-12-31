use core::{hint::black_box, ops::Range};

use vave_dsp::{
    FadeOut, SAMPLE_RATE,
    drums::metal::{LOOP_SAMPLES, Loops},
};
use vave_engine::{
    CHANNEL, Cores, DISTORTION, Engine, FILTER, Fault, KIT, Recording, SAMPLER, SYNTHESIZER,
    SampleFormat, StereoBlock, Track, TrackInput,
    chops::{Chop, Chops},
    kit::model_descriptor,
    mixer::{DELAY_SAMPLES, Echoes, Mixer, MixerChange, Performance, ReverbWork},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, InsertIndex, Modulator, ModulatorKind, ModuleDescriptor,
    Norm, Patch, PatchChange, Place, SLOTS, SlotIndex, Source,
};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Event as TrackEvent, Frames, Level, LiveNote, NoteNumber,
    NoteSource, Pitch, Sequencer, TRACKS, TickIndex, TrackIndex,
};

use super::{
    BLOCKS, EVERY_MODULATOR, VOICES,
    kit::{CYMBAL, SNARE, SOUNDS},
};
use crate::{
    Digest, Event, Job, LINE_SAMPLES, Memory, bits, dsp::THREE_BIT_SAMPLES, load::Stage,
    memory::Lent, two_cores::Work,
};

/// The number of tracks that CPU0 renders, which are the first ones.
const CPU0_TRACKS: usize = 2;

const SAMPLES: u32 = 4040;

/// The distance of a moved parameter from the ends of its range.
const ROOM: u16 = 3000;

/// The blocks in which an old instrument fades out before the new patch is loaded.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a fade takes a few hundred frames"
)]
const FADE_BLOCKS: u32 = FadeOut::FRAMES as u32 / BLOCK_FRAMES as u32;

/// The number of the first parameter of the mixer that is a switch.
const MUTES: u8 = 8;

/// A song that starts notes on all tracks at once, every few blocks.
pub(super) struct Song {
    tracks: [&'static Sound; TRACKS],
    /// The numbers of the notes that start together, first and every other time.
    drums: [&'static [u8]; 2],
    /// The level of every note.
    level: u8,
    /// Whether the levels and the times of the mixer move in each block.
    moves_mixer: bool,
    /// The track whose whole patch is loaded in the block of the second beat, when its old
    /// instrument has faded out.
    loaded: Option<usize>,
}

/// What a track plays.
struct Sound {
    module: &'static ModuleDescriptor,
    modulators: &'static [ModulatorKind],
    settings: &'static [(u8, Norm)],
    /// What the modulators move, one after another.
    moved: &'static [(Part, u8)],
    has_inserts: bool,
    /// Whether the track gets any note.
    plays: bool,
}

#[derive(Clone, Copy)]
enum Part {
    Instrument,
    Insert(u8),
    Channel,
}

/// A pulse beside the saw, a resonance, and a long glide that settles.
const SYNTHESIZER_SETTINGS: &[(u8, Norm)] = &[
    (2, Norm::ONE),
    (16, Norm::HALF),
    (17, Norm::ONE),
    (9, Norm::saturating(12_000)),
];

/// Every parameter that a modulator can move on the inserts and the channel.
macro_rules! moved {
    ($($number:literal)*) => {
        &[
            $((Part::Instrument, $number),)*
            (Part::Insert(0), 2),
            (Part::Insert(0), 6),
            (Part::Insert(1), 2),
            (Part::Insert(1), 3),
            (Part::Insert(2), 2),
            (Part::Insert(2), 6),
            (Part::Channel, 4),
            (Part::Channel, 5),
            (Part::Channel, 6),
            (Part::Channel, 7),
        ]
    };
}

/// Every parameter of the synthesizer that a modulator can move.
const FULL_SYNTHESIZER: Sound = Sound {
    module: &SYNTHESIZER,
    modulators: &EVERY_MODULATOR,
    settings: SYNTHESIZER_SETTINGS,
    moved: moved![1 3 4 5 6 8 9 19 20 1 3 4 5 6 8 9 10 11 12 13 16 22],
    has_inserts: true,
    plays: true,
};

/// The brightness, the levels, the frequency, and the decay of each hit.
const FULL_KIT: Sound = Sound {
    module: &KIT,
    modulators: &EVERY_MODULATOR,
    settings: &[],
    moved: moved![1 2 3 4 9 12 17 18 19 20 25 28 33 34 35 36 41 44 49 50 51 52],
    has_inserts: true,
    plays: true,
};

/// The chords of a usual patch: an LFO moves the width of the pulse, and an
/// envelope opens the filter.
const PLAIN_SYNTHESIZER: Sound = Sound {
    module: &SYNTHESIZER,
    modulators: &[ModulatorKind::Lfo, ModulatorKind::Envelope],
    settings: &[(2, Norm::ONE), (9, Norm::saturating(12_000))],
    moved: &[(Part::Instrument, 3), (Part::Instrument, 8)],
    has_inserts: true,
    plays: true,
};

/// The brightness and the decay of each hit move with LFOs.
const PLAIN_KIT: Sound = Sound {
    module: &KIT,
    modulators: &[ModulatorKind::Lfo; SLOTS],
    settings: &[],
    moved: &[
        (Part::Instrument, 2),
        (Part::Instrument, 9),
        (Part::Instrument, 18),
        (Part::Instrument, 25),
        (Part::Instrument, 34),
        (Part::Instrument, 41),
        (Part::Instrument, 50),
        (Part::Instrument, 57),
    ],
    has_inserts: true,
    plays: true,
};

/// An LFO moves the pitch, and an envelope the level.
const PLAIN_SAMPLER: Sound = Sound {
    module: &SAMPLER,
    modulators: &[ModulatorKind::Lfo, ModulatorKind::Envelope],
    settings: &[],
    moved: &[(Part::Instrument, 1), (Part::Instrument, 0)],
    has_inserts: true,
    plays: true,
};

/// The usual synthesizer with one part less in each step: no inserts, then no modulation
/// either, and then no notes.
const BARE_SYNTHESIZERS: [Sound; 3] = {
    const NO_INSERTS: Sound = Sound {
        has_inserts: false,
        ..PLAIN_SYNTHESIZER
    };
    const STILL: Sound = Sound {
        modulators: &[],
        moved: &[],
        ..NO_INSERTS
    };
    const SILENT: Sound = Sound {
        plays: false,
        ..STILL
    };
    [NO_INSERTS, STILL, SILENT]
};

const BARE_SAMPLER: Sound = Sound {
    has_inserts: false,
    ..PLAIN_SAMPLER
};

/// The usual kit without inserts, and then without hits.
const BARE_KITS: [Sound; 2] = {
    const NO_INSERTS: Sound = Sound {
        has_inserts: false,
        ..PLAIN_KIT
    };
    const SILENT: Sound = Sound {
        plays: false,
        ..NO_INSERTS
    };
    [NO_INSERTS, SILENT]
};

const ALL_HITS: &[u8] = &[0, 1, 2, 3];

/// The largest load of a song: two kits and two synthesizers whose voices are all taken over
/// at once, while everything moves. The notes are loud, because the distortions then compute the
/// most areas under their curves. Of 14 levels, this one costs the most.
pub(super) const SLOWEST: Song = Song {
    tracks: [&FULL_SYNTHESIZER, &FULL_SYNTHESIZER, &FULL_KIT, &FULL_KIT],
    drums: [ALL_HITS; 2],
    level: 128,
    moves_mixer: true,
    loaded: None,
};

/// What music can produce: each instrument with a usual patch, and a second beat that
/// replaces two of the four hits.
pub(super) const BUSY: Song = Song {
    tracks: [
        &PLAIN_SAMPLER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_KIT,
    ],
    drums: [ALL_HITS, &[0, 1]],
    level: 128,
    moves_mixer: false,
    loaded: None,
};

/// The busy song while a synthesizer gets a whole patch in the block of the second beat.
pub(super) const LOAD: Song = Song {
    loaded: Some(1),
    ..BUSY
};

/// Two synthesizers and two kits with usual patches, whose voices are all taken over at once.
/// Of 14 levels, this one costs the most.
pub(super) const DRUMS: Song = Song {
    tracks: [
        &PLAIN_SYNTHESIZER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_KIT,
        &PLAIN_KIT,
    ],
    drums: [ALL_HITS; 2],
    level: 64,
    moves_mixer: false,
    loaded: None,
};

/// The usual synthesizer beside the same one with fewer parts.
const SYNTHESIZERS: Song = Song {
    tracks: [
        &PLAIN_SYNTHESIZER,
        &BARE_SYNTHESIZERS[0],
        &BARE_SYNTHESIZERS[1],
        &BARE_SYNTHESIZERS[2],
    ],
    ..BUSY
};

/// The usual sampler, and the sampler and the kit with fewer parts.
const OTHERS: Song = Song {
    tracks: [&PLAIN_SAMPLER, &BARE_SAMPLER, &BARE_KITS[0], &BARE_KITS[1]],
    ..BUSY
};

/// The part of a song that a kernel reports.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Share {
    /// Everything.
    Both,
    /// The first tracks.
    Cpu0,
    /// The other tracks and the mixer.
    Cpu1,
}

/// A song that a [`SongPlayer`] plays.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayedSong {
    /// One sampler, two synthesizers, and one drum kit with usual patches.
    Busy,
    /// The same, while a synthesizer gets a whole patch in one block.
    Load,
    /// Two synthesizers and two drum kits with usual patches.
    Drums,
    /// The largest load of a song.
    Slowest,
    /// A synthesizer with a usual patch, the same one without inserts, then also without
    /// modulation, and then also without notes.
    Synthesizers,
    /// A sampler with a usual patch, the same one without inserts, a drum kit without
    /// inserts, and the same one without hits.
    Others,
}

impl PlayedSong {
    /// The songs that kernels play too. The others only show what the parts of a track cost.
    pub const ALL: [Self; 4] = [Self::Busy, Self::Load, Self::Drums, Self::Slowest];

    const fn song(self) -> &'static Song {
        match self {
            Self::Busy => &BUSY,
            Self::Load => &LOAD,
            Self::Drums => &DRUMS,
            Self::Slowest => &SLOWEST,
            Self::Synthesizers => &SYNTHESIZERS,
            Self::Others => &OTHERS,
        }
    }
}

/// The sequencer of a song with clips that stay empty. A program that has a sequencer
/// already lends it, because both together take 16 KiB.
#[derive(Debug)]
#[non_exhaustive]
pub struct SongSequencer<'a> {
    clips: &'a vave_seq::Song,
    sequencer: &'a mut Sequencer,
}

impl<'a> SongSequencer<'a> {
    /// Takes a new sequencer and a song without clips.
    pub const fn new(clips: &'a vave_seq::Song, sequencer: &'a mut Sequencer) -> Self {
        Self { clips, sequencer }
    }
}

/// The patches and the chops of a song, and its output.
#[derive(Clone, Debug)]
pub struct SongState {
    patches: [Patch; TRACKS],
    chops: Chops,
    output: StereoBlock,
}

impl SongState {
    /// Creates the state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            patches: [const { Patch::new() }; TRACKS],
            chops: const { Chops::new() },
            output: StereoBlock::SILENT,
        }
    }
}

impl Default for SongState {
    fn default() -> Self {
        Self::new()
    }
}

/// Plays `song` from live notes.
pub(super) fn run(memory: &mut Memory, song: &Song, share: Share, emit: &mut dyn FnMut(Event)) {
    let Lent {
        state:
            State {
                engine,
                clips,
                sequencer,
                events,
                song: state,
                loops,
            },
        line,
        delay,
        ..
    } = memory.start_song();
    let (tracks, mixer) = engine.split();
    let tracks = tracks.each_mut();
    let loops = Loops::new(loops);
    let Some(mut player) = SongPlayer::new(tracks, mixer, events, state, loops, (delay, line))
    else {
        return;
    };
    player.set_up(song, SongSequencer::new(clips, sequencer));
    for block in 0..BLOCKS {
        let sequencer = SongSequencer::new(clips, sequencer);
        player.play(song, sequencer, block, share, emit);
    }
}

/// The state of a song with the loops of the drums.
#[derive(Clone, Debug)]
pub(crate) struct State {
    engine: Engine,
    clips: vave_seq::Song,
    sequencer: Sequencer,
    events: BlockOutput,
    song: SongState,
    loops: [i16; LOOP_SAMPLES],
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            engine: Engine::new(),
            clips: vave_seq::Song::new(),
            sequencer: Sequencer::new(),
            events: BlockOutput::new(),
            song: SongState::new(),
            loops: [0; LOOP_SAMPLES],
        }
    }
}

#[inline(never)]
fn set_up(patch: &mut Patch, sound: &Sound) {
    let inserts = [&DISTORTION, &FILTER, &DISTORTION];
    change(
        patch,
        &PatchChange::Module(Place::Instrument, Some(sound.module)),
    );
    change(patch, &PatchChange::Module(Place::Channel, Some(&CHANNEL)));
    let inserts = inserts.into_iter().filter(|_| sound.has_inserts);
    for (index, module) in InsertIndex::all().zip(inserts) {
        change(
            patch,
            &PatchChange::Module(Place::Insert(index), Some(module)),
        );
    }
    for (slot, kind) in SlotIndex::all().zip(sound.modulators) {
        let modulator = Modulator::new(*kind);
        change(patch, &PatchChange::Slot(slot, Some(modulator)));
    }
    if sound.module == &KIT {
        set_up_hits(patch);
    }
    for (number, value) in sound.settings {
        set(patch, Place::Instrument, *number, *value);
    }
    let of_inserts = [(0, 2, Norm::HALF), (1, 2, Norm::HALF), (2, 2, Norm::HALF)];
    for (index, number, value) in of_inserts {
        if let Ok(index) = InsertIndex::new(index) {
            set(patch, Place::Insert(index), number, value);
        }
    }
    for send in [6, 7] {
        set(patch, Place::Channel, send, Norm::saturating(25_000));
    }
    connect(patch, sound);
}

/// Gives the first hits a cymbal and three snares.
fn set_up_hits(patch: &mut Patch) {
    for (hit, sound) in (0..).zip([CYMBAL, SNARE, SNARE, SNARE]) {
        let first = 16 * hit;
        set(
            patch,
            Place::Instrument,
            first,
            Norm::for_choice(sound, SOUNDS),
        );
        for number in 1..16 {
            if let Some(descriptor) = model_descriptor(sound, number) {
                let value = descriptor.default_value();
                set(patch, Place::Instrument, first + number, value);
            }
        }
    }
}

fn set(patch: &mut Patch, place: Place, number: u8, value: Norm) {
    if let Some(parameter) = patch.parameter(place, number) {
        change(patch, &PatchChange::Base(parameter, value));
    }
}

fn change(patch: &mut Patch, change: &PatchChange) {
    let result = patch.apply(black_box(change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
}

/// Moves the parameters of `sound` around values that keep them within their ranges.
fn connect(patch: &mut Patch, sound: &Sound) {
    for (index, (part, number)) in ConnectionIndex::all().zip(sound.moved) {
        let place = match *part {
            Part::Instrument => Some(Place::Instrument),
            Part::Insert(insert) => InsertIndex::new(insert).ok().map(Place::Insert),
            Part::Channel => Some(Place::Channel),
        };
        let slot = usize::from(index.number()) % sound.modulators.len();
        if let Some(target) = place.and_then(|place| patch.parameter(place, *number))
            && let Some(slot) = SlotIndex::all().nth(slot)
            && let Ok(amount) = Amount::new(black_box(1500))
        {
            let base = patch.base(target).steps();
            let base = Norm::saturating(base.clamp(ROOM, Norm::ONE.steps() - ROOM));
            change(patch, &PatchChange::Base(target, base));
            let connection = Connection::new(Source::Slot(slot), target, amount);
            change(patch, &PatchChange::Connection(index, Some(connection)));
        }
    }
}

/// Starts notes on all tracks at the start of the next block. From the second time on, they
/// replace those that sound.
#[inline(never)]
fn start_notes(song: &Song, sequencer: &mut Sequencer, block: u32) {
    let is_first = block == 0;
    let Ok(level) = Level::new(song.level) else {
        return;
    };
    for (track, sound) in TrackIndex::all().zip(song.tracks) {
        let chord = if is_first {
            [45, 49, 53, 57]
        } else {
            [57, 61, 65, 69]
        };
        let notes: &[u8] = if !sound.plays {
            &[]
        } else if sound.module == &KIT {
            song.drums[usize::from(!is_first)]
        } else if sound.module == &SAMPLER {
            &[0]
        } else {
            &chord
        };
        for (key, number) in (0..).zip(notes) {
            if let Ok(number) = NoteNumber::new(*number) {
                let first = 2 * VOICES * track.number() + if is_first { 0 } else { VOICES };
                let source = NoteSource::Key(first + key);
                let note = LiveNote::new(source, Pitch::Note(number), level);
                let arrival = Frames::new(block * u32::from(BLOCK_FRAMES) + u32::from(key));
                let result = sequencer.note_on(track, note, arrival);
                debug_assert!(result.is_ok(), "the note gave {result:?}");
            }
        }
    }
}

/// Returns whether each synthesizer keeps its newest chord in the block `number`. The notes of
/// the first chord may end when the second one takes their voices.
fn holds_every_chord(song: &Song, events: &BlockOutput, number: u32) -> bool {
    let mut tracks = TrackIndex::all().zip(song.tracks);
    tracks.all(|(track, sound)| {
        let all = || TickIndex::all().flat_map(|tick| events.events(track, tick));
        let has_started = |id| {
            all().any(|event| matches!(event, TrackEvent::NoteStart(start) if start.id() == id))
        };
        let mut ends = all().filter_map(|event| match event {
            TrackEvent::NoteEnd(end) => Some(end.id()),
            _ => None,
        });
        let is_change = number == super::BLOCKS_PER_CHORD;
        sound.module != &SYNTHESIZER || ends.all(|id| is_change && !has_started(id))
    })
}

/// Moves all levels and times of the mixer from one end of their ranges to the middle and
/// back.
#[inline(never)]
fn move_mixer(mixer: &mut Mixer, block: u32) {
    let value = if block.is_multiple_of(2) {
        Norm::HALF
    } else {
        Norm::ONE
    };
    for number in 0..MUTES - 1 {
        let result = mixer.apply(MixerChange::new(number, black_box(value)));
        debug_assert!(result.is_ok(), "{number} gave {result:?}");
    }
}

/// Plays the songs of the kernels `song-*` one block at a time, so that a program can do
/// something else between two blocks.
///
/// # Examples
///
/// ```
/// use vave_dsp::drums::metal::{LOOP_SAMPLES, Loops};
/// use vave_kernels::{
///     Event, LINE_SAMPLES, Mixer, PlayedSong, SongPlayer, SongSequencer, SongState, Track,
///     load::DELAY_SAMPLES,
/// };
/// use vave_seq::{BlockOutput, Sequencer, Song};
///
/// let [mut first, mut second, mut third, mut fourth] = [const { Track::new() }; 4];
/// let tracks = [&mut first, &mut second, &mut third, &mut fourth];
/// let (mut mixer, mut events, mut state) = (Mixer::new(), BlockOutput::new(), SongState::new());
/// let mut loops = [0; LOOP_SAMPLES];
/// let loops = Loops::new(&mut loops);
/// let (mut delay, mut line) = ([0; DELAY_SAMPLES], [0; LINE_SAMPLES]);
/// let lines = (&mut delay, &mut line);
/// let mut player =
///     SongPlayer::new(tracks, &mut mixer, &mut events, &mut state, loops, lines).unwrap();
/// let (clips, mut sequencer) = (Song::new(), Sequencer::new());
/// player.start(PlayedSong::Busy, SongSequencer::new(&clips, &mut sequencer));
/// let mut stages = 0;
/// for block in 0..SongPlayer::BLOCKS {
///     let sequencer = SongSequencer::new(&clips, &mut sequencer);
///     player.play_block(PlayedSong::Busy, sequencer, block, &mut |event| {
///         stages += u32::from(matches!(event, Event::StageEnd(_)));
///     });
/// }
/// assert_eq!(stages, 8 * SongPlayer::BLOCKS);
/// ```
#[derive(Debug)]
pub struct SongPlayer<'a> {
    tracks: [&'a mut Track; TRACKS],
    mixer: &'a mut Mixer,
    events: &'a mut BlockOutput,
    state: &'a mut SongState,
    recording: Recording<'static>,
    loops: Loops<'a>,
    /// The lines of the delay and of the reverb.
    lines: (&'a mut [i16; DELAY_SAMPLES], &'a mut [i16; LINE_SAMPLES]),
}

impl<'a> SongPlayer<'a> {
    /// The number of blocks of each song.
    pub const BLOCKS: u32 = BLOCKS;

    /// Creates the player. `loops` are those of the drums. Returns nothing when the recording
    /// of the sampler is refused, which does not happen.
    pub fn new(
        tracks: [&'a mut Track; TRACKS],
        mixer: &'a mut Mixer,
        events: &'a mut BlockOutput,
        state: &'a mut SongState,
        loops: Loops<'a>,
        lines: (&'a mut [i16; DELAY_SAMPLES], &'a mut [i16; LINE_SAMPLES]),
    ) -> Option<Self> {
        let recording = Recording::new(
            SampleFormat::ThreeBit,
            black_box(&THREE_BIT_SAMPLES),
            0.9 * SAMPLE_RATE,
            SAMPLES,
            1,
        );
        Some(Self {
            tracks,
            mixer,
            events,
            state,
            recording: recording.ok()?,
            loops,
            lines,
        })
    }

    /// Prepares `song`, whose blocks follow from 0 to [`BLOCKS`](Self::BLOCKS). With a new
    /// sequencer, what was played before has no effect.
    ///
    /// It takes longer than a block, so it is not for the audio path.
    pub fn start(&mut self, song: PlayedSong, sequencer: SongSequencer<'_>) {
        self.renew();
        self.lines.0.fill(0);
        self.lines.1.fill(0);
        self.set_up(song.song(), sequencer);
    }

    /// Makes everything new, one part after another. A constant of the whole engine would
    /// hold the same track four times and take 45 KiB of the flash.
    #[inline(never)]
    fn renew(&mut self) {
        for track in &mut self.tracks {
            **track = const { Track::new() };
        }
        *self.mixer = Mixer::new();
        self.state.patches.fill(const { Patch::new() });
        *self.events = BlockOutput::new();
        self.state.chops = const { Chops::new() };
        self.state.output = StereoBlock::SILENT;
    }

    /// Plays the block `number` of `song` with everything that both cores do, and reports
    /// its start and the end of each stage: the four tracks, then the four of the mixer.
    /// The result at the end is a digest of the output.
    pub fn play_block(
        &mut self,
        song: PlayedSong,
        sequencer: SongSequencer<'_>,
        number: u32,
        emit: &mut impl FnMut(Event),
    ) {
        self.play(song.song(), sequencer, number, Share::Both, emit);
    }

    /// Plays the next block after the first ones of a chord, whose notes sound on, and runs
    /// each stage `times` times in a row. Every run ends with an event of its own, so the
    /// events show what a stage costs when its code has just run.
    pub fn repeat_stages(
        &mut self,
        sequencer: SongSequencer<'_>,
        times: usize,
        emit: &mut impl FnMut(Event),
    ) {
        self.next_events(sequencer);
        self.render([false; TRACKS], Share::Both, times, emit);
    }

    #[inline(never)]
    fn next_events(&mut self, SongSequencer { clips, sequencer }: SongSequencer<'_>) {
        sequencer.next_block(clips, &self.state.patches, self.events);
    }

    /// Sets a new state up. It plays a block that no event reports, because the first tick
    /// of a new patch costs more than any other.
    fn set_up(&mut self, song: &Song, sequencer: SongSequencer<'_>) {
        let chop = Chop::new(0, 0, SAMPLES);
        let is_set = chop.is_ok_and(|chop| self.state.chops.set(0, Some(chop)).is_ok());
        debug_assert!(is_set, "the chop was refused");
        for (patch, sound) in self.state.patches.iter_mut().zip(song.tracks) {
            set_up(patch, sound);
        }
        self.next_events(sequencer);
        self.render([true; TRACKS], Share::Both, 1, &mut |_| {});
    }

    fn play(
        &mut self,
        song: &Song,
        sequencer: SongSequencer<'_>,
        block: u32,
        share: Share,
        emit: &mut (impl FnMut(Event) + ?Sized),
    ) {
        let loads = self.prepare(song, sequencer, block);
        self.render(loads, share, 1, emit);
        self.check_faults();
    }

    /// Does what comes before the tracks of a block, and returns which of them load a patch.
    fn prepare(&mut self, song: &Song, sequencer: SongSequencer<'_>, block: u32) -> [bool; TRACKS] {
        if block.is_multiple_of(super::BLOCKS_PER_CHORD) {
            start_notes(song, sequencer.sequencer, block);
        }
        if song.moves_mixer {
            move_mixer(self.mixer, block);
        }
        self.next_events(sequencer);
        debug_assert!(
            holds_every_chord(song, self.events, block),
            "a chord lost a note"
        );
        let mut loads = [false; TRACKS];
        if let Some(track) = song.loaded.and_then(|track| loads.get_mut(track)) {
            *track = block + FADE_BLOCKS == super::BLOCKS_PER_CHORD;
        }
        loads
    }

    fn check_faults(&self) {
        for track in &self.tracks {
            let faults = [
                Fault::DroppedNote,
                Fault::RefusedChange,
                Fault::SilentRecording,
            ];
            debug_assert!(
                faults.iter().all(|fault| track.report().count(*fault) == 0),
                "a track counted a fault: {:?}",
                track.report()
            );
        }
    }

    /// Renders a block and reports the parts of `share`, which run after all others. Each
    /// stage runs `times` times.
    #[inline(never)]
    fn render(
        &mut self,
        loads: [bool; TRACKS],
        share: Share,
        times: usize,
        emit: &mut (impl FnMut(Event) + ?Sized),
    ) {
        if share == Share::Cpu1 {
            self.render_tracks(0..CPU0_TRACKS, loads, times, &mut |_| {});
        }
        emit(Event::BlockStart);
        if share != Share::Cpu1 {
            self.render_tracks(0..CPU0_TRACKS, loads, times, emit);
        }
        if share == Share::Cpu0 {
            let mut digest = Digest::new();
            for track in self.tracks.iter().take(CPU0_TRACKS) {
                for sample in track.audio().channels().into_iter().flatten() {
                    digest.add(bits(*sample));
                }
            }
            emit(Event::Result(digest.value()));
        } else {
            self.render_tracks(CPU0_TRACKS..TRACKS, loads, times, emit);
            self.mix_work().run(times, emit);
            emit(Event::Result(self.digest()));
        }
    }

    /// Plays the block `number` of `song` with the first two tracks here and the others on the
    /// second processor, which then runs the mixer too. The result is the same as that of
    /// [`play_block`](Self::play_block). Returns nothing when the second processor does not
    /// finish.
    pub fn play_split_block(
        &mut self,
        song: PlayedSong,
        sequencer: SongSequencer<'_>,
        number: u32,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        now: &mut impl FnMut() -> u32,
    ) -> Option<SplitTimes> {
        let loads = self.prepare(song.song(), sequencer, number);
        let start = now();
        let mut here = 0;
        let shared = Shared::new(self.events, self.state, (self.recording, self.loops), loads);
        let [first, second, third, fourth] = &mut self.tracks;
        let mut there = Job::new(Work::Tracks(TracksWork {
            tracks: [third, fourth],
            shared,
        }));
        let render_here = || {
            shared.render(0, first, 1, &mut |_| {});
            shared.render(1, second, 1, &mut |_| {});
            here = now().wrapping_sub(start);
        };
        if !cores.join(render_here, &mut there) {
            return None;
        }
        let tracks = there.ticks();
        let mut mix = Job::new(Work::Mix(self.mix_work()));
        if !cores.join(|| {}, &mut mix) {
            return None;
        }
        let mix = mix.ticks();
        Some(SplitTimes {
            total: now().wrapping_sub(start),
            here,
            there: tracks,
            mix,
            digest: self.digest(),
        })
    }

    /// Plays the block `number` of `song` as the firmware does, with the drums and the sampler
    /// here and the synthesizers on the second processor. The reverb runs behind the
    /// synthesizers, or behind the drums and the sampler, so its time beside other work can be
    /// compared. The result is the same as that of [`play_block`](Self::play_block). Returns
    /// nothing when the second processor does not finish.
    pub fn play_divided_block(
        &mut self,
        song: PlayedSong,
        sequencer: SongSequencer<'_>,
        number: u32,
        reverb: ReverbPlace,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        now: &mut impl FnMut() -> u32,
    ) -> Option<DividedTimes> {
        let song = song.song();
        let loads = self.prepare(song, sequencer, number);
        let start = now();
        let shared = Shared::new(self.events, self.state, (self.recording, self.loops), loads);
        let is_there = song
            .tracks
            .map(|sound| sound.module.kind() == SYNTHESIZER.kind());
        let work = self.mixer.reverb_work(self.lines.1);
        let [mut here, mut there] = [const { [const { None }; TRACKS] }; 2];
        let places = here.iter_mut().zip(&mut there).zip(is_there);
        for ((number, track), ((here, there), is_there)) in
            self.tracks.iter_mut().enumerate().zip(places)
        {
            *(if is_there { there } else { here }) = Some((number, &mut **track));
        }
        let (mut own, lent) = match reverb {
            ReverbPlace::First => (Some(work), None),
            ReverbPlace::Second => (None, Some(work)),
        };
        let mut job = Job::new(Work::Divided(DividedWork {
            tracks: there,
            shared,
            reverb: lent,
            tracks_end: 0,
        }));
        let (mut first, mut ready) = (0, 0);
        let render_here = || {
            for (number, track) in here.iter_mut().flatten() {
                shared.render(*number, track, 1, &mut |_| {});
            }
            first = now().wrapping_sub(start);
            if let Some(work) = &mut own {
                work.run();
            }
            ready = now().wrapping_sub(start);
        };
        if !cores.join(render_here, &mut job) {
            return None;
        }
        let joined = now().wrapping_sub(start);
        let (job_ticks, second) = job.divided_ticks();
        let audio = self.tracks.each_ref().map(|track| track.audio());
        let (events, line) = (&*self.events, &mut *self.lines.0);
        let output = &mut self.state.output;
        let echoes = Echoes::Rendered;
        self.mixer
            .finish(audio, &Performance::NONE, events, line, echoes, output);
        let total = now().wrapping_sub(start);
        Some(DividedTimes {
            total,
            here: first,
            there: second,
            reverb: match reverb {
                ReverbPlace::First => ready - first,
                ReverbPlace::Second => job_ticks - second,
            },
            wait: joined - ready,
            digest: self.digest(),
        })
    }

    fn render_tracks(
        &mut self,
        wanted: Range<usize>,
        loads: [bool; TRACKS],
        times: usize,
        emit: &mut (impl FnMut(Event) + ?Sized),
    ) {
        let shared = Shared::new(self.events, self.state, (self.recording, self.loops), loads);
        for (number, track) in self.tracks.iter_mut().enumerate() {
            if wanted.contains(&number) {
                shared.render(number, track, times, emit);
            }
        }
    }

    fn mix_work(&mut self) -> MixWork<'_> {
        let (delay_line, reverb_line) = &mut self.lines;
        MixWork {
            tracks: self.tracks.each_ref().map(|track| &**track),
            mixer: self.mixer,
            events: self.events,
            lines: (delay_line, reverb_line),
            output: &mut self.state.output,
        }
    }

    fn digest(&self) -> u32 {
        let mut digest = Digest::new();
        let output = &self.state.output;
        for sample in output.left().iter().chain(output.right()) {
            digest.add(bits(*sample));
        }
        digest.value()
    }
}

/// The times of a block that both processors render.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SplitTimes {
    /// From the start of the block to the end of the mixer.
    pub total: u32,
    /// The first two tracks.
    pub here: u32,
    /// The other tracks, on the second processor.
    pub there: u32,
    /// The mixer, on the second processor.
    pub mix: u32,
    /// The digest of the output.
    pub digest: u32,
}

/// Where [`play_divided_block`](SongPlayer::play_divided_block) renders the reverb.
#[expect(clippy::exhaustive_enums, reason = "the chip has two processors")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbPlace {
    /// On the first processor, after the drums and the sampler.
    First,
    /// On the second processor, after the synthesizers.
    Second,
}

/// The times of a block that both processors render as the firmware does.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct DividedTimes {
    /// From the start of the block to the end of the mixer.
    pub total: u32,
    /// The drums and the sampler.
    pub here: u32,
    /// The synthesizers, on the second processor.
    pub there: u32,
    /// The reverb, on its processor.
    pub reverb: u32,
    /// The time in which the first processor waits for the second one.
    pub wait: u32,
    /// The digest of the output.
    pub digest: u32,
}

/// What every track of a block reads and none changes.
#[derive(Clone, Copy)]
struct Shared<'a> {
    events: &'a BlockOutput,
    patches: &'a [Patch; TRACKS],
    chops: &'a Chops,
    recording: Recording<'static>,
    loops: Loops<'a>,
    loads: [bool; TRACKS],
}

impl<'a> Shared<'a> {
    #[inline]
    const fn new(
        events: &'a BlockOutput,
        state: &'a SongState,
        (recording, loops): (Recording<'static>, Loops<'a>),
        loads: [bool; TRACKS],
    ) -> Self {
        Self {
            events,
            patches: &state.patches,
            chops: &state.chops,
            recording,
            loops,
            loads,
        }
    }

    fn render(
        &self,
        number: usize,
        track: &mut Track,
        times: usize,
        emit: &mut (impl FnMut(Event) + ?Sized),
    ) {
        let recordings = [self.recording];
        let (Some(index), Some(patch)) = (TrackIndex::all().nth(number), self.patches.get(number))
        else {
            return;
        };
        let input = TrackInput::new(index, self.events, patch, &recordings)
            .with_chops(self.chops)
            .with_loops(self.loops);
        let input = if self.loads.get(number) == Some(&true) {
            input.with_load()
        } else {
            input
        };
        for _ in 0..times {
            track.render(&input);
            emit(Event::StageEnd(stage(patch)));
        }
    }
}

/// The tracks that the second processor renders.
pub(crate) struct TracksWork<'a> {
    tracks: [&'a mut Track; TRACKS - CPU0_TRACKS],
    shared: Shared<'a>,
}

impl TracksWork<'_> {
    pub(crate) fn run(&mut self) {
        for (number, track) in (CPU0_TRACKS..).zip(&mut self.tracks) {
            self.shared.render(number, track, 1, &mut |_| {});
        }
    }
}

/// The part of the second processor in a block that is divided as in the firmware.
pub(crate) struct DividedWork<'a> {
    tracks: [Option<(usize, &'a mut Track)>; TRACKS],
    shared: Shared<'a>,
    reverb: Option<ReverbWork<'a>>,
    /// The ticks from the start of the work to the end of the tracks.
    tracks_end: u32,
}

impl DividedWork<'_> {
    pub(crate) fn run(&mut self, start: u32, now: impl Fn() -> u32) {
        for (number, track) in self.tracks.iter_mut().flatten() {
            self.shared.render(*number, track, 1, &mut |_| {});
        }
        self.tracks_end = now().wrapping_sub(start);
        if let Some(reverb) = &mut self.reverb {
            reverb.run();
        }
    }

    pub(crate) const fn tracks_end(&self) -> u32 {
        self.tracks_end
    }
}

/// The whole mixer with its effects.
pub(crate) struct MixWork<'a> {
    tracks: [&'a Track; TRACKS],
    mixer: &'a mut Mixer,
    events: &'a BlockOutput,
    lines: (&'a mut [i16; DELAY_SAMPLES], &'a mut [i16; LINE_SAMPLES]),
    output: &'a mut StereoBlock,
}

impl MixWork<'_> {
    pub(crate) fn run(&mut self, times: usize, emit: &mut (impl FnMut(Event) + ?Sized)) {
        let (sum, delay, reverb, master) = self.mixer.split();
        let (delay_line, reverb_line) = &mut self.lines;
        for _ in 0..times {
            reverb.run(sum.reverb(), reverb_line);
            emit(Event::StageEnd(Stage::Reverb));
        }
        for _ in 0..times {
            sum.run(self.tracks.map(Track::audio), &Performance::NONE);
            emit(Event::StageEnd(Stage::Mix));
        }
        for _ in 0..times {
            delay.run(sum.delay(), self.events, delay_line);
            emit(Event::StageEnd(Stage::Delay));
        }
        for _ in 0..times {
            master.run(
                sum.dry(),
                delay.output(),
                reverb.output(),
                None,
                self.output,
            );
            emit(Event::StageEnd(Stage::Limiter));
        }
    }
}

/// Returns the stage that stands for a whole track with the instrument of `patch`.
fn stage(patch: &Patch) -> Stage {
    let kind = patch.module(Place::Instrument).map(ModuleDescriptor::kind);
    if kind == Some(KIT.kind()) {
        Stage::Drums
    } else if kind == Some(SAMPLER.kind()) {
        Stage::Sampler
    } else {
        Stage::Synthesizer
    }
}
