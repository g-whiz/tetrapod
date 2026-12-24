use vave_engine::{
    SOUNDING_HITS,
    voices::{Placement, Voices},
};
use vave_mod::{Patch, TICK_FRAMES, VOICES};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Event, Frames, Level, LiveNote, NoteNumber, NoteSource, Pitch,
    Sequencer, Song, TICKS, TRACKS, TickIndex, TrackIndex,
};

use crate::{model::Rule, random::Random};

const BLOCKS: u32 = 400;

/// A key that is pressed or released at a frame of the song.
#[derive(Clone, Copy, Debug)]
struct Press {
    frame: u32,
    key: u8,
    level: Option<u8>,
}

/// Returns presses of a few keys, at most a few in each block.
fn presses(seed: u32) -> Vec<Press> {
    let mut random = Random::new(seed);
    let mut down = [false; 12];
    let mut presses = Vec::new();
    let mut frame = 0;
    while frame < (BLOCKS - 8) * u32::from(BLOCK_FRAMES) {
        frame += random.below(60);
        let key = random.byte_below(12);
        let is_down = &mut down[usize::from(key)];
        *is_down = !*is_down;
        let level = is_down.then(|| 1 + random.byte_below(128));
        presses.push(Press { frame, key, level });
    }
    presses
}

/// What a voice does in one tick, with the ticks counted from the first press.
type History = Vec<(u32, Vec<Placement>, String)>;

/// Plays `presses` with a sequencer, `shift` ticks later.
fn play(rule: Rule, presses: &[Press], shift: u32) -> History {
    let track = TrackIndex::new(2).unwrap();
    let (song, patches) = (Song::new(), [const { Patch::new() }; TRACKS]);
    let (mut sequencer, mut output) = (Sequencer::new(), BlockOutput::new());
    let mut voices = Voices::new();
    let mut history = History::new();
    let mut rest = presses.iter().peekable();
    let block_frames = u32::from(BLOCK_FRAMES);
    for block in 0..BLOCKS {
        let end = (block + 1) * block_frames;
        let shifted = |press: &Press| press.frame + shift * u32::from(TICK_FRAMES);
        while let Some(press) = rest.next_if(|press| shifted(press) < end) {
            let arrival = Frames::new(shifted(press).wrapping_sub(block_frames));
            let source = NoteSource::Key(press.key);
            match press.level {
                Some(level) => {
                    let pitch = Pitch::Note(NoteNumber::new(press.key).unwrap());
                    let note = LiveNote::new(source, pitch, Level::new(level).unwrap());
                    sequencer.note_on(track, note, arrival).unwrap();
                }
                None => sequencer.note_off(source, arrival).unwrap(),
            }
        }
        sequencer.next_block(&song, &patches, &mut output);
        for (tick, index) in (block * u32::try_from(TICKS).unwrap()..).zip(TickIndex::all()) {
            let loudness =
                core::array::from_fn(|place| loudness_at(tick.wrapping_sub(shift), place));
            let mut placements = Vec::new();
            for event in output.events(track, index) {
                match event {
                    Event::NoteStart(start) => {
                        let limit = u8::try_from(SOUNDING_HITS).unwrap();
                        placements.push(rule.start(&mut voices, start, limit, loudness));
                    }
                    Event::NoteEnd(end) => {
                        voices.note_off(end);
                    }
                    _ => {}
                }
            }
            if !placements.is_empty() {
                let frames: Vec<_> = vave_mod::VoiceIndex::all()
                    .map(|voice| voices.frames(voice))
                    .collect();
                history.push((tick - shift, placements, format!("{frames:?}")));
            }
            voices.finish_tick();
        }
    }
    history
}

fn loudness_at(tick: u32, place: usize) -> f32 {
    let place = u32::try_from(place % VOICES).unwrap();
    f32::from(Random::new(tick.wrapping_mul(31).wrapping_add(place)).byte_below(5))
}

#[test]
fn a_song_that_starts_some_ticks_later_gets_the_same_voices() {
    for rule in Rule::ALL {
        for seed in 1..6 {
            let presses = presses(seed);
            let expected = play(rule, &presses, 0);
            assert!(expected.len() > 400, "{}", expected.len());
            for shift in 1..=u32::try_from(TICKS + 1).unwrap() {
                assert!(
                    play(rule, &presses, shift) == expected,
                    "{rule:?} with the seed {seed}, {shift} ticks later"
                );
            }
        }
    }
}
