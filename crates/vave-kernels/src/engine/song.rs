use core::{array::from_fn, hint::black_box, ops::Range};

use vave_dsp::{
    FadeOut, SAMPLE_RATE,
    drums::metal::{LOOP_SAMPLES, Loops},
};
use vave_engine::{
    BlockCosts, CHANNEL, CorePart, Cores, DISTORTION, Division, EQ, Engine, FILTER, Fault, KIT,
    Recording, ReverbPlace, SAMPLER, SYNTHESIZER, SampleFormat, StereoBlock, Track, TrackInput,
    chops::{Chop, ChopSettings, ChopSpeed, Chops},
    kit::model_descriptor,
    mixer::{DELAY_SAMPLES, Echoes, Lines, Mixer, MixerChange, Performance, ReverbWork},
    overload::{Cycles, patch_cost},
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
    BLOCKS, EVERY_MODULATOR, PULSE, VOICES,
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
    /// The notes of each block, instead of a chord every few blocks.
    turns: Option<&'static Turns>,
    /// Whether the levels and the times of the mixer move in each block.
    moves_mixer: bool,
    chops: SongChops,
    /// The track whose whole patch is loaded in the block of the second beat, when its old
    /// instrument has faded out.
    loaded: Option<usize>,
}

/// The chops of the samplers of a song.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SongChops {
    /// One chop at the speed of its recording, which each note starts anew.
    Plain,
    /// The same with the dearest time-stretch.
    Stretched,
    /// Two such chops at once, of which a third one replaces one, whose tail fades out.
    Pair,
}

impl SongChops {
    /// The numbers of the chops that start together, first and every other time.
    const fn numbers(self, is_first: bool) -> &'static [u8] {
        match (self, is_first) {
            (Self::Pair, true) => &[0, 1],
            (Self::Pair, false) => &[2],
            (Self::Plain | Self::Stretched, _) => &[0],
        }
    }

    /// Returns the chops, which all play the whole recording.
    fn chops(self) -> Chops {
        let settings = if self == Self::Plain {
            ChopSettings::DEFAULT
        } else {
            ChopSettings::DEFAULT
                .with_speed(ChopSpeed::Free)
                .with(ChopSettings::PITCH, Norm::ONE)
                .with(ChopSettings::CYCLE, Norm::ZERO)
                .with(ChopSettings::CHOKE, Norm::ZERO)
        };
        let mut chops = const { Chops::new() };
        let chop = Chop::new(0, 0, SAMPLES).map(|chop| chop.with_settings(settings));
        let count = if self == Self::Pair { 3 } else { 1 };
        for number in 0..count {
            let is_set = chop.is_ok_and(|chop| chops.set(number, Some(chop)).is_ok());
            debug_assert!(is_set, "the chop was refused");
        }
        chops
    }
}

/// What each track does at the start of each block of a song: its notes go on, or they all end
/// and this many others start.
type Turns = [[Option<u8>; TRACKS]; BLOCKS as usize];

/// The insert effects of a track.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Inserts {
    /// Empty slots.
    None,
    /// A distortion without its options, a filter, and another such distortion.
    Usual,
    /// A steep filter, a distortion with all of its options, and an equalizer that moves.
    Dear,
}

/// What a track plays.
struct Sound {
    module: &'static ModuleDescriptor,
    modulators: &'static [ModulatorKind],
    settings: &'static [(u8, Norm)],
    /// What the modulators move, one after another.
    moved: &'static [(Part, u8)],
    inserts: Inserts,
    /// Whether the track gets any note.
    plays: bool,
}

#[derive(Clone, Copy)]
enum Part {
    Instrument,
    Insert(u8),
    Channel,
}

/// A pulse beside a triangle, a resonance, and a long glide that settles.
const SYNTHESIZER_SETTINGS: &[(u8, Norm)] = &[
    (1, Norm::HALF),
    (2, PULSE),
    (3, Norm::HALF),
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

/// The parameters of an instrument, and some of the dear insert effects.
macro_rules! dear {
    ($($number:literal)*) => {
        &[
            $((Part::Instrument, $number),)*
            (Part::Insert(0), 2),
            (Part::Insert(1), 2),
            (Part::Insert(2), 2),
            (Part::Insert(2), 4),
            (Part::Insert(2), 7),
            (Part::Insert(2), 10),
        ]
    };
}

/// Every parameter of the synthesizer that a modulator can move.
const FULL_SYNTHESIZER: Sound = Sound {
    module: &SYNTHESIZER,
    modulators: &EVERY_MODULATOR,
    settings: SYNTHESIZER_SETTINGS,
    moved: moved![1 3 4 5 6 8 9 19 20 1 3 4 5 6 8 9 10 11 12 13 16 22],
    inserts: Inserts::Usual,
    plays: true,
};

/// The same with key tracking of the filter, which moves too.
const TRACKING_SYNTHESIZER: Sound = Sound {
    moved: moved![1 3 4 5 6 8 9 19 20 24 3 4 5 6 8 9 10 11 12 13 16 22],
    ..FULL_SYNTHESIZER
};

/// The brightness, the levels, the frequency, and the decay of each hit.
const FULL_KIT: Sound = Sound {
    module: &KIT,
    modulators: &EVERY_MODULATOR,
    settings: &[],
    moved: moved![1 2 3 4 9 12 17 18 19 20 25 28 33 34 35 36 41 44 49 50 51 52],
    inserts: Inserts::Usual,
    plays: true,
};

/// The chords of a usual patch: an LFO moves the width of the pulse, and an
/// envelope opens the filter.
const PLAIN_SYNTHESIZER: Sound = Sound {
    module: &SYNTHESIZER,
    modulators: &[ModulatorKind::Lfo, ModulatorKind::Envelope],
    settings: &[(2, PULSE), (3, Norm::HALF), (9, Norm::saturating(12_000))],
    moved: &[(Part::Instrument, 3), (Part::Instrument, 8)],
    inserts: Inserts::Usual,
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
    inserts: Inserts::Usual,
    plays: true,
};

/// An LFO moves the pitch, and an envelope the level.
const PLAIN_SAMPLER: Sound = Sound {
    module: &SAMPLER,
    modulators: &[ModulatorKind::Lfo, ModulatorKind::Envelope],
    settings: &[],
    moved: &[(Part::Instrument, 1), (Part::Instrument, 0)],
    inserts: Inserts::Usual,
    plays: true,
};

/// The usual synthesizer with one part less in each step: no inserts, then no modulation
/// either, and then no notes.
const BARE_SYNTHESIZERS: [Sound; 3] = {
    const NO_INSERTS: Sound = Sound {
        inserts: Inserts::None,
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
    inserts: Inserts::None,
    ..PLAIN_SAMPLER
};

/// The usual kit without inserts, and then without hits.
const BARE_KITS: [Sound; 2] = {
    const NO_INSERTS: Sound = Sound {
        inserts: Inserts::None,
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
    turns: None,
    moves_mixer: true,
    chops: SongChops::Plain,
    loaded: None,
};

/// The same while the key tracking of the filters moves too.
pub(super) const TRACKING: Song = Song {
    tracks: [
        &TRACKING_SYNTHESIZER,
        &TRACKING_SYNTHESIZER,
        &FULL_KIT,
        &FULL_KIT,
    ],
    ..SLOWEST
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
    turns: None,
    moves_mixer: false,
    chops: SongChops::Plain,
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
    turns: None,
    moves_mixer: false,
    chops: SongChops::Plain,
    loaded: None,
};

/// The synthesizer with the dear insert effects, all of which move.
const DEAR_SYNTHESIZER: Sound = Sound {
    settings: &[
        (2, Norm::ONE),
        (16, Norm::HALF),
        (17, Norm::ONE),
        (9, Norm::saturating(12_000)),
        (13, Norm::ZERO),
    ],
    inserts: Inserts::Dear,
    moved: dear![1 3 4 5 6 8 9 19 20],
    ..FULL_SYNTHESIZER
};

/// The kit with the same insert effects.
const DEAR_KIT: Sound = Sound {
    inserts: Inserts::Dear,
    moved: dear![1 2 3 4 17 18 19 20 33 34 35 36 49 50 51 52],
    ..FULL_KIT
};

/// The same with hits that are over soon.
const SHORT_KIT: Sound = Sound {
    settings: &[
        (9, Norm::ZERO),
        (12, Norm::ZERO),
        (25, Norm::ZERO),
        (28, Norm::ZERO),
        (41, Norm::ZERO),
        (44, Norm::ZERO),
        (57, Norm::ZERO),
        (60, Norm::ZERO),
    ],
    ..DEAR_KIT
};

/// Every parameter of the sampler moves, with the usual insert effects.
const FULL_SAMPLER: Sound = Sound {
    module: &SAMPLER,
    modulators: &EVERY_MODULATOR,
    settings: &[],
    moved: moved![1 0 2 3 4],
    inserts: Inserts::Usual,
    plays: true,
};

const DEAR_SAMPLER: Sound = Sound {
    moved: dear![1 0 2 3 4],
    inserts: Inserts::Dear,
    ..FULL_SAMPLER
};

/// The notes of a track go on.
const ON: Option<u8> = None;

/// Expensive sounds whose notes change in most blocks and are over soon, so another core is the
/// busier one from block to block.
const CHANGING: Song = Song {
    tracks: [&DEAR_SYNTHESIZER, &DEAR_SYNTHESIZER, &SHORT_KIT, &SHORT_KIT],
    drums: [ALL_HITS; 2],
    level: 128,
    turns: Some(&[
        [Some(4), Some(4), Some(1), Some(0)],
        [ON, ON, ON, ON],
        [Some(1), ON, Some(4), Some(4)],
        [ON, Some(0), ON, ON],
        [Some(4), Some(1), Some(0), Some(4)],
        [ON, Some(4), ON, ON],
        [Some(0), ON, Some(4), Some(1)],
        [ON, Some(1), Some(4), ON],
    ]),
    moves_mixer: false,
    chops: SongChops::Plain,
    loaded: None,
};

/// The sounds of the busy song around a sampler that plays as much as it can.
const TWO_CHOPS: Song = Song {
    tracks: [
        &PLAIN_KIT,
        &FULL_SAMPLER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_SYNTHESIZER,
    ],
    drums: [ALL_HITS; 2],
    chops: SongChops::Pair,
    ..BUSY
};

/// Three expensive kits and an expensive sampler. Two of the kits play more hits in the first half,
/// and the third one in the second half, so no division fits both.
const THREE_KITS: Song = Song {
    tracks: [&DEAR_KIT, &DEAR_KIT, &DEAR_KIT, &DEAR_SAMPLER],
    turns: Some(&[
        [Some(4), Some(4), Some(1), Some(1)],
        [ON; TRACKS],
        [ON; TRACKS],
        [ON; TRACKS],
        [Some(1), Some(1), Some(4), Some(1)],
        [ON; TRACKS],
        [ON; TRACKS],
        [ON; TRACKS],
    ]),
    chops: SongChops::Stretched,
    ..BUSY
};

/// An expensive kit and an expensive sampler whose notes start again together, while the chords
/// of two synthesizers go on.
const KIT_WITH_CHOP: Song = Song {
    tracks: [
        &DEAR_KIT,
        &DEAR_SAMPLER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_SYNTHESIZER,
    ],
    turns: Some(&[
        [Some(4), Some(1), Some(4), Some(4)],
        [ON; TRACKS],
        [ON; TRACKS],
        [ON; TRACKS],
        [Some(4), Some(1), ON, ON],
        [ON; TRACKS],
        [ON; TRACKS],
        [ON; TRACKS],
    ]),
    chops: SongChops::Stretched,
    ..BUSY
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
    /// The same while the key tracking of the filters moves too. Only a kernel plays it.
    Tracking,
    /// Two synthesizers and two drum kits with expensive patches, whose notes change in most
    /// blocks. Only the measurement of both processors plays it.
    Changing,
    /// One drum kit and two synthesizers with usual patches, and a sampler that plays two
    /// stretched chops and the tail of a third one. Only the measurement of both processors
    /// plays it and the next two.
    TwoChops,
    /// Three drum kits and a sampler with a stretched chop, all with expensive patches.
    ThreeKits,
    /// A drum kit and a sampler with expensive patches whose notes start in the same block, and
    /// two synthesizers with usual patches whose chords go on.
    KitWithChop,
    /// A synthesizer with a usual patch, the same one without inserts, then also without
    /// modulation, and then also without notes.
    Synthesizers,
    /// A sampler with a usual patch, the same one without inserts, a drum kit without
    /// inserts, and the same one without hits.
    Others,
}

impl PlayedSong {
    /// The songs of which the test build times each stage.
    pub const ALL: [Self; 4] = [Self::Busy, Self::Load, Self::Drums, Self::Slowest];

    /// The songs of the measurement of both processors.
    pub const ON_BOTH_CORES: [Self; 5] = [
        Self::Busy,
        Self::Load,
        Self::Drums,
        Self::Slowest,
        Self::Changing,
    ];

    /// The songs for which that measurement only compares two divisions.
    pub const COMPARED: [Self; 3] = [Self::TwoChops, Self::ThreeKits, Self::KitWithChop];

    /// Returns what each track costs by the table of the engine, as
    /// [`patch_cost`](vave_engine::overload::patch_cost) adds it up, and the stage of its kernel
    /// that times this track and all others with the same instrument.
    #[must_use]
    pub fn track_costs(self) -> [(Stage, Cycles); TRACKS] {
        let song = self.song();
        let chops = song.chops.chops();
        song.tracks.map(|sound| {
            let mut patch = Patch::new();
            set_up(&mut patch, sound);
            (stage(&patch), patch_cost(&patch, &chops))
        })
    }

    const fn song(self) -> &'static Song {
        match self {
            Self::Busy => &BUSY,
            Self::Load => &LOAD,
            Self::Drums => &DRUMS,
            Self::Slowest => &SLOWEST,
            Self::Tracking => &TRACKING,
            Self::Changing => &CHANGING,
            Self::TwoChops => &TWO_CHOPS,
            Self::ThreeKits => &THREE_KITS,
            Self::KitWithChop => &KIT_WITH_CHOP,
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
    let inserts: &[&'static ModuleDescriptor] = match sound.inserts {
        Inserts::None => &[],
        Inserts::Usual => &[&DISTORTION, &FILTER, &DISTORTION],
        Inserts::Dear => &[&FILTER, &DISTORTION, &EQ],
    };
    change(
        patch,
        &PatchChange::Module(Place::Instrument, Some(sound.module)),
    );
    change(patch, &PatchChange::Module(Place::Channel, Some(&CHANNEL)));
    for (index, module) in InsertIndex::all().zip(inserts) {
        change(
            patch,
            &PatchChange::Module(Place::Insert(index), Some(*module)),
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
    if sound.inserts == Inserts::Dear {
        set_up_dear_inserts(patch);
    }
    for send in [6, 7] {
        set(patch, Place::Channel, send, Norm::saturating(25_000));
    }
    connect(patch, sound);
}

/// Switches the insert effects on, with a mix of half the signal where the slot adds it, a slope of
/// 24 dB, and a value of its own for each option of the distortion.
fn set_up_dear_inserts(patch: &mut Patch) {
    let values = [
        (0, 4, Norm::ONE),
        (0, 5, Norm::HALF),
        (1, 1, Norm::for_choice(3, 8)),
        (1, 3, Norm::saturating(20_000)),
        (1, 4, Norm::saturating(20_000)),
        (1, 5, Norm::saturating(20_000)),
        (2, 11, Norm::HALF),
    ];
    for (index, number, value) in values {
        if let Ok(index) = InsertIndex::new(index) {
            set(patch, Place::Insert(index), number, value);
        }
    }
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
            song.chops.numbers(is_first)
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

/// Ends and starts the notes of the block `number`. A note that starts replaces the one before
/// with the same key.
#[inline(never)]
fn take_turns(song: &Song, turns: &Turns, sequencer: &mut Sequencer, number: u32) {
    let (Some(turns), Ok(level)) = (turns.get(number as usize), Level::new(song.level)) else {
        return;
    };
    let arrival = Frames::new(number * u32::from(BLOCK_FRAMES));
    let tracks = TrackIndex::all().zip(song.tracks).zip(turns);
    for ((track, sound), notes) in tracks {
        let Some(notes) = *notes else {
            continue;
        };
        for key in 0..VOICES {
            let source = NoteSource::Key(VOICES * track.number() + key);
            let pitch = if sound.module == &SYNTHESIZER {
                45 + 4 * key + (number % 2) as u8
            } else {
                key
            };
            let result = match NoteNumber::new(pitch) {
                Ok(pitch) if key < notes => {
                    let note = LiveNote::new(source, Pitch::Note(pitch), level);
                    sequencer.note_on(track, note, arrival)
                }
                _ => sequencer.note_off(source, arrival),
            };
            debug_assert!(result.is_ok(), "the note gave {result:?}");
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
        *self.mixer = const { Mixer::new() };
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
        self.state.chops = song.chops.chops();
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
        if let Some(turns) = song.turns {
            take_turns(song, turns, sequencer.sequencer, block);
        } else if block.is_multiple_of(super::BLOCKS_PER_CHORD) {
            start_notes(song, sequencer.sequencer, block);
        }
        if song.moves_mixer {
            move_mixer(self.mixer, block);
        }
        self.next_events(sequencer);
        debug_assert!(
            song.turns.is_some() || holds_every_chord(song, self.events, block),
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

    /// Returns the division of `song` by instrument: the drums and the sampler on the first
    /// processor, and the synthesizers on the second one, with the reverb in this place.
    ///
    /// With the reverb on the second processor, [`Division::FIXED`] is the same one for a song
    /// whose first two tracks are the drums and the sampler, and another one for any other song.
    #[must_use]
    pub fn division_by_instrument(song: PlayedSong, reverb: ReverbPlace) -> Division {
        let tracks = song.song().tracks;
        let are_second = tracks.map(|sound| sound.module.kind() == SYNTHESIZER.kind());
        Division::new(are_second, reverb)
    }

    /// Returns the division that the table of costs gives for the patches of `song`.
    ///
    /// It takes longer than a block, so it is not for the audio path.
    #[inline(never)]
    #[must_use]
    pub fn kept_division(song: PlayedSong) -> Division {
        Division::best(&BlockCosts::of_tracks(
            song.track_costs().map(|(_, cost)| cost),
        ))
    }

    /// Reads one sample of each cache line in the first `bytes` of the line of the delay again
    /// and again, 4096 samples in all, and returns the ticks. `bytes` is a power of two.
    ///
    /// The number of reads and of instructions does not depend on `bytes`, so a longer time for
    /// more memory comes from a cache. The line has room for 64 KiB.
    #[inline(never)]
    pub fn time_reads(&self, bytes: usize, now: &mut impl FnMut() -> u32) -> u32 {
        const READS: usize = 4096;
        const STEP: usize = 64 / size_of::<i16>();

        let mask = black_box(bytes / size_of::<i16>()).wrapping_sub(1);
        let line = black_box(&*self.lines.0);
        let read = || {
            (0..READS).fold(0_i16, |sum, number| {
                sum ^ line.get((number * STEP) & mask).copied().unwrap_or(0)
            })
        };
        black_box(read());
        let start = now();
        black_box(read());
        now().wrapping_sub(start)
    }

    /// Plays the block `number` of `song` with the tracks and the reverb where `division` has
    /// them. The result is the same as that of [`play_block`](Self::play_block). Returns nothing when the second processor does not
    /// finish.
    pub fn play_divided_block(
        &mut self,
        song: PlayedSong,
        sequencer: SongSequencer<'_>,
        number: u32,
        division: Division,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        now: &mut impl FnMut() -> u32,
    ) -> Option<DividedTimes> {
        let loads = self.prepare(song.song(), sequencer, number);
        let start = now();
        let mut times = self.render_divided(loads, division, start, cores, now)?;
        let (reverb, wait) = self.sum_divided(division, start, cores, now)?;
        times.reverb = reverb.unwrap_or(times.reverb);
        times.wait += wait;
        self.mixer
            .end(self.events, Echoes::Rendered, &mut self.state.output);
        times.total = now().wrapping_sub(start);
        times.digest = self.digest();
        Some(times)
    }

    /// Renders the tracks of a block, and the reverb unless it runs beside the sum. The total and
    /// the digest are still 0.
    fn render_divided(
        &mut self,
        loads: [bool; TRACKS],
        division: Division,
        start: u32,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        now: &mut impl FnMut() -> u32,
    ) -> Option<DividedTimes> {
        let shared = Shared::new(self.events, self.state, (self.recording, self.loops), loads);
        let mut numbered = self.tracks.iter_mut().enumerate();
        let tracks = from_fn(|_| {
            numbered
                .next()
                .map(|(number, track)| (number, &mut **track))
        });
        let parts = division.share(tracks, Some(self.mixer.reverb_work(self.lines.1)));
        let CorePart {
            tracks: mut here,
            reverb: mut own,
        } = parts.first;
        let (mut first, mut ready) = (0, 0);
        let mut ends = [0; TRACKS];
        let mut render_here = || {
            for (place, end) in here.iter_mut().zip(&mut ends) {
                if let Some((number, track)) = place {
                    shared.render(*number, track, 1, &mut |_| {});
                    *end = now().wrapping_sub(start);
                }
            }
            first = now().wrapping_sub(start);
            if let Some(work) = &mut own {
                work.run();
            }
            ready = now().wrapping_sub(start);
        };
        let (mut there, mut there_ends, mut lent) = (0, [0; TRACKS], None);
        if let Some(CorePart { tracks, reverb }) = parts.second {
            let is_reverb_lent = reverb.is_some();
            let mut job = Job::new(Work::Divided(DividedWork {
                tracks,
                shared,
                reverb,
                ends: [0; TRACKS],
                tracks_end: 0,
            }));
            if !cores.join(render_here, &mut job) {
                return None;
            }
            if let Work::Divided(work) = job.work() {
                (there, there_ends) = (work.tracks_end, work.ends);
                lent = is_reverb_lent.then(|| job.ticks() - there);
            }
        } else {
            render_here();
        }
        let wait = now().wrapping_sub(start) - ready;
        let mut tracks = durations(ends);
        for (ticks, there) in tracks.iter_mut().zip(durations(there_ends)) {
            *ticks += there;
        }
        Some(DividedTimes {
            total: 0,
            here: first,
            there,
            tracks,
            reverb: lent.unwrap_or(ready - first),
            wait,
            digest: 0,
        })
    }

    /// Adds the tracks and runs the delay. Returns the time of the reverb if it runs beside
    /// this, and how long the first processor then waits for it.
    fn sum_divided(
        &mut self,
        division: Division,
        start: u32,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        now: &mut impl FnMut() -> u32,
    ) -> Option<(Option<u32>, u32)> {
        let audio = self.tracks.each_ref().map(|track| track.audio());
        let mut lines = Lines::new(self.lines.0, self.lines.1);
        let (mut sum, reverb) = self.mixer.works(&mut lines);
        let mut ready = 0;
        let mut sum_here = || {
            sum.run(audio, &Performance::NONE, self.events);
            ready = now().wrapping_sub(start);
        };
        if division.reverb() != ReverbPlace::SecondBesideSum {
            sum_here();
            return Some((None, 0));
        }
        let mut job = Job::new(Work::Reverb(reverb));
        let is_done = cores.join(sum_here, &mut job);
        let wait = now().wrapping_sub(start) - ready;
        is_done.then_some((Some(job.ticks()), wait))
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

/// The times of a block that both processors render as a [`Division`] says.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct DividedTimes {
    /// From the start of the block to the end of the mixer.
    pub total: u32,
    /// The tracks of the first processor.
    pub here: u32,
    /// Those of the second one.
    pub there: u32,
    /// Each track on its processor.
    pub tracks: [u32; TRACKS],
    /// The reverb, on its processor.
    pub reverb: u32,
    /// The time in which the first processor waits for the second one, in all exchanges.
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

/// The part of the second processor in a block that is divided as a [`Division`] says.
pub(crate) struct DividedWork<'a> {
    tracks: [Option<(usize, &'a mut Track)>; TRACKS],
    shared: Shared<'a>,
    reverb: Option<ReverbWork<'a>>,
    /// The ticks from the start of the work to the end of each track that it renders.
    ends: [u32; TRACKS],
    /// The ticks from the start of the work to the end of the tracks.
    tracks_end: u32,
}

impl DividedWork<'_> {
    pub(crate) fn run(&mut self, start: u32, now: impl Fn() -> u32) {
        for (place, end) in self.tracks.iter_mut().zip(&mut self.ends) {
            if let Some((number, track)) = place {
                self.shared.render(*number, track, 1, &mut |_| {});
                *end = now().wrapping_sub(start);
            }
        }
        self.tracks_end = now().wrapping_sub(start);
        if let Some(reverb) = &mut self.reverb {
            reverb.run();
        }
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

/// Returns the time of each track from the ends of those that a processor renders one after
/// another. A track that it does not render has the end 0 and gets the time 0.
fn durations(ends: [u32; TRACKS]) -> [u32; TRACKS] {
    let mut start = 0;
    ends.map(|end| {
        let ticks = end.saturating_sub(start);
        start = end.max(start);
        ticks
    })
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
