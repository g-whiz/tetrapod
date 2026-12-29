use vave_mod::{LANES, TICK_FRAMES};

/// The number of tracks.
pub const TRACKS: usize = 4;

/// The number of clips of a track.
pub const CLIPS: usize = 4;

/// The number of scenes of a song.
pub const SCENES: usize = 4;

/// The number of tunings that a song stores for the user.
pub const USER_TUNINGS: usize = 4;

/// The largest number of steps of a clip.
pub const CLIP_STEPS: usize = 64;

/// The largest number of notes of a clip.
pub const CLIP_NOTES: usize = 128;

/// The largest number of notes on a step.
pub const STEP_NOTES: usize = 8;

/// The largest number of repeats of a note, in which the note itself counts.
pub const NOTE_REPEATS: usize = 8;

/// The number of notes in a chunk, the unit in which clips take room for notes.
pub const NOTES_PER_CHUNK: usize = 8;

/// The number of chunks that all clips share.
pub const NOTE_CHUNKS: usize = 64;

/// The largest number of chunks of a clip.
pub const CLIP_CHUNKS: usize = CLIP_NOTES.div_ceil(NOTES_PER_CHUNK);

/// The number of steps in a page, the unit in which lanes take room for values.
pub const STEPS_PER_PAGE: usize = 16;

/// The number of pages that the lanes of all clips share.
pub const LANE_PAGES: usize = 64;

/// The largest number of pages of a lane.
pub const PAGES_PER_LANE: usize = CLIP_STEPS.div_ceil(STEPS_PER_PAGE);

/// The number of semitones in an octave.
pub const OCTAVE: usize = 12;

/// The number of pulses in a quarter note.
pub const PULSES_PER_QUARTER: u16 = 960;

/// The number of frames in a block.
pub const BLOCK_FRAMES: u16 = 128;

/// The number of control ticks in a block.
pub const TICKS: usize = (BLOCK_FRAMES / TICK_FRAMES) as usize;

const _: () = assert!(
    BLOCK_FRAMES.is_multiple_of(TICK_FRAMES),
    "a block must hold whole ticks"
);

/// The number of MIDI channels.
pub const MIDI_CHANNELS: usize = 16;

/// The largest number of notes that sound on a track at once.
pub const SOUNDING_NOTES: usize = 16;

/// The largest number of notes that start on a track in a block.
pub const NOTE_STARTS: usize = 16;

/// The largest number of notes that end on a track in a block, which are those
/// that sounded before it and those that start in it.
pub const NOTE_ENDS: usize = SOUNDING_NOTES + NOTE_STARTS;

/// The largest number of new segments of a track in a block, two for each lane.
pub const LANE_SEGMENTS: usize = 2 * LANES;

/// The number of notes of a chord from which the next one can glide.
pub const GLIDE_NOTES: usize = 4;

/// The largest number of note messages that wait for a block.
pub const NOTE_MESSAGES: usize = 32;
