use std::collections::HashMap;

use vave_seq::{
    BLOCK_FRAMES, CLIP_NOTES, Changed, ClipId, ClipSettings, ClipStep, Command, Edit, EditError,
    History, HistoryError, Key, Launch, LaunchQuantization, Level, LiveNote, Mode, Note,
    NoteNumber, NoteSource, OTHER_BYTES, Other, Pitch, RecordQuantization, RecordSettings,
    RecordStatus, STEP_NOTES, StepCount, StepLength, Tempo,
};

use crate::{
    effects::{RULE, choose},
    random::Random,
    stage::{Played, Stage, clip, note, track},
    timing::{Rhythm, frame, next_pulse},
};

const NEVER: i64 = i64::MAX;
const KEYS: u8 = 5;

/// A note in the clip of the model, from the pulse at which the song has it until
/// another one takes its place.
#[derive(Clone, Copy, Debug)]
struct Stored {
    clip: u8,
    step: u8,
    micro_timing: i8,
    number: u8,
    level: u8,
    length: i64,
    from: i64,
    until: i64,
}

/// A key that was pressed and released, in frames.
#[derive(Clone, Copy, Debug)]
struct Press {
    number: u8,
    level: u8,
    start: i64,
    end: i64,
}

/// The part of the test in which a clip plays.
#[derive(Clone, Copy, Debug)]
struct Run {
    rhythm: Rhythm,
    origin: i64,
    end: i64,
}

/// What a track sounds, in the order of frame, number, end, and level.
type Sound = (i64, u8, i64, u8);

/// Returns the last pulse that has played at a frame.
fn pulse_at(at: i64, tempo: Tempo) -> i64 {
    let is_played = |pulse: &i64| frame(*pulse, tempo) <= at;
    (0..=at).rev().find(is_played).unwrap()
}

fn shift(micro_timing: i64, rhythm: Rhythm) -> i64 {
    (micro_timing * i64::from(rhythm.step_length.pulses())).div_euclid(256)
}

/// Finds the place of a press by trying every one near it. Returns the step since the
/// start of the clip, the micro-timing, and the time from which the length counts.
fn place(run: Run, time: i64, quantization: RecordQuantization) -> (i64, i64, i64) {
    let step_length = i64::from(run.rhythm.step_length.pulses());
    let time = time.max(run.origin - step_length / 2) - run.origin;
    let near = time.div_euclid(step_length);
    match quantization {
        RecordQuantization::Step => {
            let distance = |step: &i64| (step * step_length - time).abs();
            let step = [near + 1, near].into_iter().min_by_key(distance).unwrap();
            (step, 0, time)
        }
        RecordQuantization::Off => {
            let all = (near..=near + 1)
                .flat_map(|step| (-128..128).map(move |micro_timing| (step, micro_timing)));
            let at = |(step, timing): (i64, i64)| step * step_length + shift(timing, run.rhythm);
            let best = all
                .filter(|(step, _)| *step >= 0)
                .min_by_key(|place| (at(*place) - time).abs())
                .unwrap();
            (best.0, best.1, at(best))
        }
    }
}

/// Adds a press to the clips of the model, unless no clip plays or is about to.
fn store(
    notes: &mut Vec<Stored>,
    runs: &[Run],
    press: Press,
    given: i64,
    tempo: Tempo,
    quantization: RecordQuantization,
) {
    let pressed = pulse_at(press.start, tempo);
    let is_launched = press.start >= i64::from(BLOCK_FRAMES) * given;
    let is_near = |clip: &usize| {
        let run = runs[*clip];
        let half_step = i64::from(run.rhythm.step_length.pulses()) / 2;
        let is_known = if *clip == 1 {
            is_launched
        } else {
            !is_launched || run.end > run.origin
        };
        is_known && pressed >= run.origin - half_step
    };
    let Some(clip) = (0..runs.len()).rev().find(is_near) else {
        return;
    };
    let run = runs[clip];
    let (step, micro_timing, start) = place(run, pressed, quantization);
    let released = pulse_at(press.end, tempo) - run.origin;
    let played =
        step * i64::from(run.rhythm.step_length.pulses()) + shift(micro_timing, run.rhythm);
    let passed = (run.origin + played).max(run.origin);
    let first_block = u32::try_from(press.end / i64::from(BLOCK_FRAMES)).unwrap() + 1;
    let from = (first_block..first_block + 10_000)
        .map(|block| next_pulse(block, tempo))
        .find(|pulse| *pulse > passed)
        .unwrap();
    let stored = Stored {
        clip: u8::try_from(clip).unwrap(),
        step: u8::try_from(step % i64::from(run.rhythm.steps)).unwrap(),
        micro_timing: i8::try_from(micro_timing).unwrap(),
        number: press.number,
        level: press.level,
        length: (released - start).clamp(1, run.rhythm.pulses()),
        from,
        until: NEVER,
    };
    notes.push(stored);
}

/// Lets each note of the model end where another one takes its place.
fn replace(notes: &mut [Stored]) {
    for index in 0..notes.len() {
        let note = notes[index];
        let is_same = |other: &&Stored| {
            (other.clip, other.step, other.number) == (note.clip, note.step, note.number)
        };
        let next = notes[index + 1..].iter().find(is_same);
        notes[index].until = next.map_or(NEVER, |next| next.from);
    }
}

/// Returns everything that the model plays, each sound up to its own end.
fn sounds(notes: &[Stored], runs: &[Run], given: i64, (until, tempo): (i64, Tempo)) -> Vec<Sound> {
    let mut sounds = Vec::new();
    let launch = runs.get(1).map_or(NEVER, |run| run.origin);
    for note in notes {
        let Some(run) = runs.get(usize::from(note.clip)) else {
            continue;
        };
        let rhythm = run.rhythm;
        let offset = i64::from(note.step) * i64::from(rhythm.step_length.pulses());
        let step = run.origin + offset;
        let timed =
            crate::stage::note(note.step, 1, note.number).with_micro_timing(note.micro_timing);
        let shift = rhythm.shift(timed);
        for pass in 0..=(until - run.origin).max(0) / rhythm.pulses() + 1 {
            let step = step + pass * rhythm.pulses();
            let start = (step + shift).max(run.origin);
            let waits = note.clip == 0 && start >= given && step >= launch;
            if waits || !(note.from..note.until).contains(&start) || start >= run.end.min(until) {
                continue;
            }
            let length = note.length.min(rhythm.pulses());
            let end = (start + length).min(run.end);
            sounds.push((
                frame(start, tempo),
                note.number,
                frame(end, tempo),
                note.level,
            ));
        }
    }
    sounds
}

/// Lets each sound end where the next one with its number starts. Of two sounds in
/// one frame, the live one counts.
fn mix(clips: Vec<Sound>, presses: &[Press], frames: i64) -> Vec<Sound> {
    let mut by_number: HashMap<u8, HashMap<i64, (i64, u8)>> = HashMap::new();
    let live = presses
        .iter()
        .map(|press| (press.start, press.number, press.end, press.level));
    for (start, number, end, level) in clips.into_iter().chain(live) {
        let sounds = by_number.entry(number).or_default();
        sounds.insert(start, (end, level));
    }
    let mut mixed = Vec::new();
    for (number, sounds) in by_number {
        for (start, (end, level)) in &sounds {
            let next = sounds.keys().filter(|next| *next > start).min();
            let end = (*end).min(next.copied().unwrap_or(NEVER));
            let end = if end < frames { end } else { NEVER };
            mixed.push((*start, number, end, *level));
        }
    }
    mixed.sort_unstable();
    mixed
}

fn heard(played: &Played) -> Vec<Sound> {
    let mut ends = HashMap::new();
    for (frame, end) in &played.ends {
        ends.insert(end.id(), i64::from(*frame));
    }
    let mut heard: Vec<Sound> = played
        .starts
        .iter()
        .map(|(frame, start)| {
            let end = ends.get(&start.id()).copied().unwrap_or(NEVER);
            let number = start.number().number();
            (i64::from(*frame), number, end, start.level().number())
        })
        .collect();
    heard.sort_unstable();
    heard
}

fn store_all(stage: &mut Stage, history: &mut History) {
    while let Some(result) = history.store_recorded(&mut stage.song, &mut stage.sequencer) {
        result.unwrap();
    }
}

/// Returns the command that sets how a take records, without a metronome.
fn record_settings(quantization: RecordQuantization, has_count_in: bool) -> Command {
    let settings = RecordSettings::DEFAULT.with_quantization(quantization);
    Command::RecordSettings(settings.with_count_in(has_count_in))
}

fn press_with_level(stage: &mut Stage, key: u8, number: u8, level: u8, at: u32) {
    let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
    let note = LiveNote::new(NoteSource::Key(key), pitch, Level::new(level).unwrap());
    let arrival = stage.arrival(at);
    stage.sequencer.note_on(track(0), note, arrival).unwrap();
}

/// A track that plays one of two random clips and records.
struct Case {
    stage: Stage,
    tempo: Tempo,
    quantization: RecordQuantization,
    rhythms: Vec<Rhythm>,
    /// The pulse at which the song begins.
    begin: i64,
    notes: Vec<Stored>,
    history: History,
}

impl Case {
    fn random(random: &mut Random) -> Self {
        let mut stage = Stage::new();
        let has_count_in = random.below(3) == 0;
        let tempo = if has_count_in {
            Tempo::new(24_000 + 1_000 * u16::from(random.byte_below(7))).unwrap()
        } else {
            random.tempo()
        };
        let mut notes: Vec<Stored> = Vec::new();
        let mut rhythms = Vec::new();
        for place in 0..2 {
            let rhythm = Rhythm::random(random);
            let id = ClipId::new(track(0), clip(place));
            stage.edit(Edit::Settings(id, rhythm.settings()));
            for step in 0..random.byte_below(usize::from(rhythm.steps) + 1) {
                let number = 38 + random.byte_below(4);
                let any = i8::from_le_bytes([random.byte_below(256)]);
                let micro_timing = random.item(&[0, i8::MAX, any]);
                let old = note(step, 100, number).with_micro_timing(micro_timing);
                stage.add_notes(0, place, [old]);
                notes.push(Stored {
                    clip: place,
                    step,
                    micro_timing,
                    number,
                    level: Level::FULL.number(),
                    length: 100,
                    from: 0,
                    until: NEVER,
                });
            }
            rhythms.push(rhythm);
        }
        let quantization = random.item(&[RecordQuantization::Off, RecordQuantization::Step]);
        for command in [
            Command::Tempo(tempo),
            Command::Quantization(LaunchQuantization::Sixteenth),
            record_settings(quantization, has_count_in),
            Command::Record(track(0)),
        ] {
            stage.sequencer.command(command);
        }
        stage.play(1);
        Self {
            stage,
            tempo,
            quantization,
            rhythms,
            begin: if has_count_in { 3_840 } else { 0 },
            notes,
            history: History::new(),
        }
    }

    /// Plays random keys while the first [`RECORDED`] blocks are recorded, launches the
    /// other clip before the block `given`, and returns the keys and the sounds.
    fn play(&mut self, random: &mut Random, given: u32) -> (Vec<Press>, Played) {
        let Self { stage, history, .. } = self;
        let mut held: [Option<Press>; KEYS as usize] = [None; KEYS as usize];
        let mut presses = Vec::new();
        let mut played = Played::default();
        for block in 0..BLOCKS {
            if block == given {
                stage.launch(0, 1);
            }
            if block == RECORDED {
                stage.sequencer.command(Command::EndRecording);
            }
            let mut at = 0;
            for _ in 0..random.below(3) {
                at += 1 + random.below(60);
                let key = random.byte_below(KEYS.into());
                let start = i64::from(block * u32::from(BLOCK_FRAMES) + at);
                let place = &mut held[usize::from(key)];
                if let Some(press) = place {
                    if random.below(8) == 0 || block >= RECORDED {
                        presses.push(Press {
                            end: start,
                            ..*press
                        });
                        *place = None;
                        stage.release(NoteSource::Key(key), at).unwrap();
                    }
                } else if block < RECORDED && random.below(8) == 0 {
                    let (number, level) = (40 + key, 1 + random.byte_below(128));
                    *place = Some(Press {
                        number,
                        level,
                        start,
                        end: NEVER,
                    });
                    press_with_level(stage, key, number, level, at);
                }
            }
            let [track, ..] = stage.block();
            played.starts.extend(track.starts);
            played.ends.extend(track.ends);
            store_all(stage, history);
        }
        assert!(held.iter().all(Option::is_none));
        presses.sort_by_key(|press| press.start);
        (presses, played)
    }

    /// Compares the notes of the two clips with those of the model.
    fn check_song(&self, seed: u32) {
        for place in 0..2 {
            let view = self.stage.song.clip(ClipId::new(track(0), clip(place)));
            let mut stored: Vec<_> = view
                .notes()
                .map(|note| {
                    let Pitch::Note(number) = note.pitch() else {
                        panic!("{note:?}")
                    };
                    let (step, length) = (note.step().number(), note.length().number());
                    let level = note.level().number();
                    let place = (step, number.number(), note.micro_timing());
                    (place, i64::from(length), level)
                })
                .collect();
            let is_left = |note: &&Stored| note.clip == place && note.until == NEVER;
            let left = self.notes.iter().filter(is_left).map(|note| {
                let place = (note.step, note.number, note.micro_timing);
                (place, note.length, note.level)
            });
            let mut expected: Vec<_> = left.collect();
            stored.sort_unstable();
            expected.sort_unstable();
            assert_eq!(stored, expected, "seed {seed}, clip {place}");
        }
    }
}

/// The blocks that a case plays, and those of them in which it records.
const BLOCKS: u32 = 900;
const RECORDED: u32 = 400;

/// Plays random keys into a clip, perhaps across the launch of another one, and lets
/// the clips play what they hold.
fn run(seed: u32) {
    let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9));
    let mut case = Case::random(&mut random);
    let tempo = case.tempo;
    let block = 1 + random.below(RECORDED);
    let given = random.item(&[block, BLOCKS]);
    let launch = ((next_pulse(given, tempo) + 239) / 240 * 240).max(case.begin);
    let mut runs = vec![Run {
        rhythm: case.rhythms[0],
        origin: case.begin,
        end: launch,
    }];
    if given < BLOCKS {
        runs.push(Run {
            rhythm: case.rhythms[1],
            origin: launch,
            end: NEVER,
        });
    }
    let (presses, played) = case.play(&mut random, given);

    let mut recorded = Vec::new();
    for press in &presses {
        let given = given.into();
        store(
            &mut recorded,
            &runs,
            *press,
            given,
            tempo,
            case.quantization,
        );
    }
    recorded.sort_by_key(|note| note.from);
    let before = case.notes.clone();
    case.notes.extend(recorded);
    replace(&mut case.notes);
    case.check_song(seed);

    let until = next_pulse(BLOCKS, tempo);
    let given = next_pulse(given, tempo);
    let clips = sounds(&case.notes, &runs, given, (until, tempo));
    let frames = i64::from(BLOCKS) * i64::from(BLOCK_FRAMES);
    let expected = mix(clips, &presses, frames);
    let heard = heard(&played);
    for (heard, expected) in heard.iter().zip(&expected) {
        assert_eq!(heard, expected, "seed {seed}");
    }
    assert_eq!(heard.len(), expected.len(), "seed {seed}");
    assert_eq!(case.stage.sequencer.lost_notes(), 0);

    if !presses.is_empty() {
        case.history.undo(&mut case.stage.song, Other::value);
        case.notes = before;
        case.check_song(seed);
    }
}

fn run_all(seeds: u32) {
    std::thread::scope(|scope| {
        for first in 0..4 {
            scope.spawn(move || (first..seeds).step_by(4).for_each(run));
        }
    });
}

#[test]
fn recorded_notes_play_as_in_a_simple_model() {
    run_all(200);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_recorded_notes_play_as_in_a_simple_model() {
    run_all(20_000);
}

/// A stage at 120 BPM whose first track plays clip 0, with a history.
struct Take {
    stage: Stage,
    history: History,
    /// The frames in which notes have started.
    starts: Vec<u32>,
}

impl Take {
    /// Starts the clip, which has `steps` sixteenth notes, and a take.
    fn new(steps: u8, quantization: RecordQuantization) -> Self {
        let mut stage = Stage::new();
        let steps = StepCount::new(steps).unwrap();
        let settings = ClipSettings::new(steps, StepLength::Sixteenth);
        stage.edit(Edit::Settings(Self::clip(), settings));
        stage.play(1);
        stage.sequencer.command(record_settings(quantization, true));
        stage.sequencer.command(Command::Record(track(0)));
        Self {
            stage,
            history: History::new(),
            starts: Vec::new(),
        }
    }

    fn clip() -> ClipId {
        ClipId::new(track(0), clip(0))
    }

    /// Plays until the block that contains a frame, and returns the frame in it.
    fn go_to(&mut self, frame: u32) -> u32 {
        let block = u32::from(BLOCK_FRAMES);
        while self.stage.frame + block <= frame {
            let [played, ..] = self.stage.block();
            self.starts
                .extend(played.starts.iter().map(|(frame, _)| *frame));
            store_all(&mut self.stage, &mut self.history);
        }
        frame - self.stage.frame
    }

    fn press(&mut self, number: u8, frame: u32) {
        let at = self.go_to(frame);
        let source = NoteSource::Key(number);
        self.stage.press(0, source, number, at).unwrap();
    }

    fn release(&mut self, number: u8, frame: u32) {
        let at = self.go_to(frame);
        self.stage.release(NoteSource::Key(number), at).unwrap();
    }

    fn play(&mut self, number: u8, (start, end): (u32, u32)) {
        self.press(number, start);
        self.release(number, end);
    }

    /// Returns the step, the micro-timing, the length, and the pitch of each note.
    fn notes(&self) -> Vec<(u8, i8, u16, u8)> {
        let clip = self.stage.song.clip(Self::clip());
        let number = |pitch| match pitch {
            Pitch::Note(number) => number.number(),
            Pitch::Degree(degree) => panic!("{degree:?} was not played"),
        };
        clip.notes()
            .map(|note| {
                let (step, length) = (note.step().number(), note.length().number());
                (step, note.micro_timing(), length, number(note.pitch()))
            })
            .collect()
    }

    fn numbers(&self) -> Vec<u8> {
        self.notes().iter().map(|note| note.3).collect()
    }

    fn undo_recorded(&mut self) -> Option<Changed> {
        let Stage {
            song, sequencer, ..
        } = &mut self.stage;
        self.history.undo_recorded(song, sequencer, Other::value)
    }

    fn undo(&mut self) {
        let changed = self.history.undo(&mut self.stage.song, Other::value);
        assert!(changed.is_some());
    }
}

/// The frames of a sixteenth note at 120 BPM, rounded up.
const STEP: u32 = 5_515;

#[test]
fn a_quantized_note_that_comes_early_sounds_once_in_its_pass() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (STEP - 900, STEP - 200));
    take.go_to(4 * STEP);
    assert_eq!(take.starts, [STEP - 900]);
    assert_eq!(take.notes(), [(1, 0, 31, 60)]);
    take.go_to(8 * STEP);
    let second = frame(5 * 240, Tempo::new(12_000).unwrap());
    assert_eq!(take.starts.len(), 2);
    assert_eq!(i64::from(take.starts[1]), second);
}

#[test]
fn a_short_hit_sounds_once_and_replaces_a_waiting_note_of_its_step() {
    let mut take = Take::new(4, RecordQuantization::Off);
    let waiting = note(1, 100, 60).with_micro_timing(127);
    take.stage.add_notes(0, 0, [waiting]);
    take.play(60, (STEP + 200, STEP + 600));
    take.go_to(4 * STEP);
    assert_eq!(take.starts, [STEP + 200]);
    let [(step, micro_timing, _, _)] = take.notes()[..] else {
        panic!("{:?}", take.notes());
    };
    assert_eq!((step, micro_timing), (1, 9));
}

#[test]
fn a_release_starts_no_note_while_its_step_waits_again() {
    let mut take = Take::new(4, RecordQuantization::Off);
    let waiting = note(1, 100, 60).with_micro_timing(127);
    take.stage.add_notes(0, 0, [waiting]);
    let old = u32::try_from(frame(240 + 119, Tempo::new(12_000).unwrap())).unwrap();
    take.play(60, (STEP + 200, 5 * STEP + 1_000));
    take.go_to(8 * STEP);
    assert_eq!(take.starts, [STEP + 200, old]);
    take.go_to(12 * STEP);
    assert_eq!(take.starts.len(), 3);
}

/// The key goes up while the old note waits for the third pass.
#[test]
fn a_note_that_replaces_an_equal_one_plays_in_the_next_pass() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.stage.add_notes(0, 0, [note(0, 960, 60)]);
    let before = take.notes();
    take.play(60, (200, 8 * STEP - 1_000));
    take.go_to(9 * STEP);
    assert_eq!(take.notes(), before);
    assert_eq!(take.starts.len(), 4);
}

#[test]
fn a_replaced_note_lets_no_other_step_play_again() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let [first, third] = [note(0, 20, 60), note(2, 20, 60)];
    take.stage.add_notes(0, 0, [first, third]);
    take.play(60, (200, 2 * STEP + 300));
    take.go_to(2 * STEP + 600);
    assert_eq!(take.starts.len(), 3);
    assert_ne!(take.notes()[0].2, 20, "the played note took the place");
    let later = third.with_micro_timing(100);
    take.stage.edit(Edit::Note(Take::clip(), later));
    take.go_to(3 * STEP);
    assert_eq!(take.starts.len(), 3);
}

#[test]
fn a_replaced_note_lets_no_other_pitch_of_its_step_play_again() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let [replaced, other] = [note(1, 20, 60), note(1, 20, 61)];
    take.stage.add_notes(0, 0, [replaced, other]);
    take.play(60, (STEP + 200, STEP + 400));
    take.go_to(STEP + 700);
    assert_eq!(take.starts.len(), 3);
    assert_eq!(take.notes().len(), 2);
    let later = other.with_micro_timing(100);
    take.stage.edit(Edit::Note(Take::clip(), later));
    take.go_to(2 * STEP);
    assert_eq!(take.starts.len(), 3);
}

#[test]
fn a_replaced_note_lets_no_note_of_another_clip_play_again() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let quantization = Command::Quantization(LaunchQuantization::Sixteenth);
    take.stage.sequencer.command(quantization);
    let same = note(1, 20, 60);
    take.stage.add_notes(0, 0, [same]);
    take.stage.add_notes(0, 1, [same]);
    take.press(60, STEP + 200);
    take.stage.launch(0, 1);
    take.release(60, 3 * STEP + 300);
    take.go_to(3 * STEP + 600);
    assert_eq!(take.starts.len(), 3);
    assert_ne!(take.notes()[0].2, 20, "the played note took the place");
    let id = ClipId::new(track(0), clip(1));
    let later = same.with_micro_timing(100);
    take.stage.edit(Edit::Note(id, later));
    take.go_to(4 * STEP);
    assert_eq!(take.starts.len(), 3);
}

#[test]
fn a_key_just_before_the_loop_belongs_to_its_first_step() {
    for (quantization, timing) in [
        (RecordQuantization::Step, 0),
        (RecordQuantization::Off, -46),
    ] {
        let mut take = Take::new(4, quantization);
        take.play(60, (4 * STEP - 1_000, 4 * STEP + 3_000));
        take.go_to(5 * STEP);
        let [(step, micro_timing, _, _)] = take.notes()[..] else {
            panic!("{:?}", take.notes());
        };
        assert_eq!((step, micro_timing), (0, timing));
    }
}

#[test]
fn a_note_that_is_held_too_long_is_as_long_as_the_clip() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.press(60, 2 * STEP);
    take.go_to(11 * STEP);
    assert_eq!(take.notes(), [], "a held note has no length yet");
    take.release(60, 11 * STEP);
    take.go_to(12 * STEP);
    assert_eq!(take.notes(), [(2, 0, 960, 60)]);
}

#[test]
fn a_chord_goes_to_one_step() {
    let mut take = Take::new(4, RecordQuantization::Step);
    for (number, place) in (60..).zip([0, 200, 500, 900]) {
        take.press(number, STEP - 400 + place);
    }
    for number in 60..64 {
        take.release(number, 2 * STEP);
    }
    take.go_to(3 * STEP);
    let steps: Vec<u8> = take.notes().iter().map(|note| note.0).collect();
    assert_eq!(steps, [1; 4]);
}

#[test]
fn one_undo_takes_back_the_whole_take() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let pass = 4 * STEP;
    take.play(60, (100, 2_000));
    take.play(61, (STEP, STEP + 2_000));
    take.press(64, 3 * STEP);
    take.play(62, (pass + 100, pass + 2_000));
    take.release(64, pass + STEP);
    take.play(63, (3 * pass + 100, 3 * pass + 2_000));
    take.history.end_step(&take.stage.song);
    take.go_to(4 * pass);
    assert_eq!(take.numbers(), [60, 61, 62, 64, 63]);
    take.undo();
    assert_eq!(take.numbers(), []);
    take.history.redo(&mut take.stage.song, Other::value);
    assert_eq!(take.numbers(), [60, 61, 62, 64, 63]);
}

#[test]
fn an_undo_brings_back_the_notes_that_a_take_replaced() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let old = note(1, 100, 60).with_level(Level::new(9).unwrap());
    take.stage.add_notes(0, 0, [old]);
    for pass in 1..4 {
        let start = (4 * pass + 1) * STEP;
        take.play(60, (start, start + 300 * pass));
    }
    take.go_to(16 * STEP);
    assert_ne!(take.notes(), [(1, 0, 100, 60)]);
    take.undo();
    let clip = take.stage.song.clip(Take::clip());
    assert!(clip.notes().eq([old]));
}

/// Fills clips of 16 steps one after the other, 8 notes on each step.
fn fill_clips(take: &mut Take, clips: u8) {
    for place in 0..clips {
        let start = 16 * STEP * u32::from(place);
        take.go_to(start);
        for step in 0..16 {
            let at = take.go_to(start + step * STEP + 200);
            for number in 0..8 {
                let source = NoteSource::Key(number);
                take.stage.press(0, source, 40 + number, at).unwrap();
            }
            let at = take.go_to(start + step * STEP + 2_000);
            for number in 0..8 {
                take.stage.release(NoteSource::Key(number), at).unwrap();
            }
            if step == 8 && place + 1 < clips {
                take.stage.launch(0, place + 1);
            }
        }
    }
    take.go_to(16 * STEP * u32::from(clips) + STEP);
}

fn counts<const N: usize>(take: &Take) -> [usize; N] {
    core::array::from_fn(|place| {
        let place = clip(u8::try_from(place).unwrap());
        take.stage
            .song
            .clip(ClipId::new(track(0), place))
            .notes()
            .count()
    })
}

#[test]
fn a_take_that_fills_two_clips_is_one_step() {
    let mut take = Take::new(16, RecordQuantization::Step);
    fill_clips(&mut take, 2);
    assert_eq!(counts(&take), [CLIP_NOTES; 2]);
    take.undo();
    assert_eq!(counts(&take), [0; 2]);
    take.history.redo(&mut take.stage.song, Other::value);
    assert_eq!(counts(&take), [CLIP_NOTES; 2]);
}

#[test]
fn the_step_of_a_very_long_take_keeps_its_last_256_places() {
    let mut take = Take::new(16, RecordQuantization::Step);
    fill_clips(&mut take, 3);
    assert_eq!(counts(&take), [CLIP_NOTES; 3]);
    assert_eq!(take.stage.sequencer.lost_notes(), 0);
    take.undo();
    assert_eq!(counts(&take), [CLIP_NOTES, 0, 0]);
    let more = take.history.undo(&mut take.stage.song, Other::value);
    assert_eq!(more, None);
    take.history.redo(&mut take.stage.song, Other::value);
    assert_eq!(counts(&take), [CLIP_NOTES; 3]);
}

#[test]
fn an_undo_during_a_take_leaves_nothing_of_what_was_played_before() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (100, 1_000));
    take.press(61, 2 * STEP);
    take.play(62, (3 * STEP - 900, 3 * STEP - 500));
    assert_eq!(take.numbers(), [60]);
    let changed = take.undo_recorded();
    assert_eq!(changed, Some(Changed::Clip(Take::clip())));
    take.release(61, 3 * STEP);
    take.go_to(6 * STEP);
    assert_eq!(take.numbers(), []);
    assert_eq!(take.stage.sequencer.lost_notes(), 0);

    take.play(63, (6 * STEP, 6 * STEP + 1_000));
    take.play(64, (11 * STEP, 11 * STEP + 1_000));
    take.go_to(13 * STEP);
    assert_eq!(take.numbers(), [63, 64]);
    take.undo();
    assert_eq!(take.numbers(), []);
}

#[test]
fn an_undo_that_finds_only_a_waiting_note_leaves_older_steps_alone() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let edit = Edit::Note(Take::clip(), note(3, 100, 40));
    take.history.apply(&mut take.stage.song, &edit).unwrap();
    take.press(60, 100);
    take.go_to(1_000);
    assert_eq!(take.undo_recorded(), Some(Changed::Clip(Take::clip())));
    take.release(60, 2_000);
    take.go_to(STEP);
    assert_eq!(take.numbers(), [40]);
    assert!(take.undo_recorded().is_some());
    assert_eq!(take.numbers(), []);
    assert_eq!(take.undo_recorded(), None);
}

#[test]
fn an_undo_leaves_the_notes_of_an_ended_take_alone_after_another_begins() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.press(60, 100);
    take.go_to(1_000);
    take.stage.sequencer.command(Command::Record(track(0)));
    take.press(61, STEP);
    take.go_to(STEP + 1_000);
    assert!(take.undo_recorded().is_some());
    take.release(60, 2 * STEP);
    take.release(61, 2 * STEP);
    take.go_to(3 * STEP);
    assert_eq!(take.numbers(), [60]);
}

/// The second key is held before its step, so the song cannot have its note yet.
#[test]
fn an_undo_after_a_new_take_begins_drops_the_waiting_note_of_the_one_before() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (100, 1_000));
    take.press(61, 2 * STEP - 1_500);
    take.go_to(2 * STEP - 1_000);
    assert_eq!(take.numbers(), [60]);
    take.stage.sequencer.command(Command::Record(track(0)));
    assert_eq!(take.undo_recorded(), Some(Changed::Clip(Take::clip())));
    assert_eq!(take.numbers(), []);
    take.release(61, 3 * STEP);
    take.go_to(6 * STEP);
    assert_eq!(take.numbers(), []);
    assert_eq!(take.undo_recorded(), None);
}

#[test]
fn a_new_take_ends_the_held_notes_of_the_one_before_and_is_one_step() {
    let mut take = Take::new(16, RecordQuantization::Step);
    take.press(60, 100);
    take.go_to(STEP);
    take.stage.sequencer.command(Command::Record(track(0)));
    take.play(61, (STEP + 200, STEP + 1_000));
    take.play(62, (2 * STEP, 2 * STEP + 1_000));
    take.release(60, 3 * STEP);
    take.play(63, (4 * STEP, 4 * STEP + 1_000));
    take.go_to(6 * STEP);
    assert_eq!(take.numbers(), [60, 61, 62, 63]);
    let length = take.notes()[0].2;
    assert!((230..=240).contains(&length), "{length}");
    take.undo();
    assert_eq!(take.numbers(), [60]);
    take.undo();
    assert_eq!(take.numbers(), []);
}

/// The note of the first take waits for its step, and that of the second one could go
/// into the song before it.
#[test]
fn the_notes_of_a_take_come_after_those_of_the_one_before() {
    let mut take = Take::new(16, RecordQuantization::Step);
    take.play(60, (2 * STEP - 2_000, 2 * STEP - 1_800));
    let as_played = record_settings(RecordQuantization::Off, true);
    take.go_to(2 * STEP - 1_600);
    take.stage.sequencer.command(as_played);
    take.stage.sequencer.command(Command::Record(track(0)));
    take.play(61, (2 * STEP - 1_400, 2 * STEP - 1_200));
    take.go_to(2 * STEP - 600);
    assert_eq!(take.numbers(), []);
    take.go_to(3 * STEP);
    assert_eq!(take.numbers(), [60, 61]);
    take.undo();
    assert_eq!(take.numbers(), [60]);
}

/// The key goes down in the last half step before the track stops.
#[test]
fn a_note_before_the_stop_of_its_track_goes_into_the_clip_that_plays() {
    let mut take = Take::new(32, RecordQuantization::Off);
    take.go_to(15 * STEP);
    let stop = Command::Launch(track(0), Launch::Stop);
    take.stage.sequencer.command(stop);
    let bar = 16 * STEP;
    take.press(60, bar - 1_500);
    take.go_to(bar + STEP);
    assert_eq!(take.stage.status().track(track(0)).clip(), None);
    assert_eq!(take.numbers(), []);
    take.release(60, bar + 2 * STEP);
    take.go_to(bar + 3 * STEP);
    let [(16, micro_timing, length, 60)] = take.notes()[..] else {
        panic!("{:?}", take.notes());
    };
    assert!((-72..=-66).contains(&micro_timing), "{micro_timing}");
    assert!((540..=550).contains(&length), "{length}");
}

#[test]
fn other_settings_do_not_divide_a_take() {
    let mut take = Take::new(4, RecordQuantization::Off);
    take.play(60, (1_000, 2_000));
    let command = record_settings(RecordQuantization::Step, true);
    take.stage.sequencer.command(command);
    take.play(61, (STEP + 1_000, STEP + 2_000));
    take.go_to(2 * STEP);
    let timings: Vec<i8> = take.notes().iter().map(|note| note.1).collect();
    assert_eq!(timings, [46, 0]);
    take.undo();
    assert_eq!(take.numbers(), []);
}

#[test]
fn a_press_just_before_the_middle_of_a_long_step_goes_to_the_nearest_place() {
    let mut take = Take::new(4, RecordQuantization::Off);
    let steps = StepCount::new(4).unwrap();
    let settings = ClipSettings::new(steps, StepLength::Quarter);
    take.stage.edit(Edit::Settings(Take::clip(), settings));
    let tempo = Tempo::new(12_000).unwrap();
    let at = |pulse| u32::try_from(frame(pulse, tempo)).unwrap();
    take.play(60, (at(479), at(700)));
    take.play(61, (at(960 + 477), at(960 + 700)));
    take.go_to(at(2_000));
    assert_eq!(take.notes(), [(1, -128, 220, 60), (1, 127, 224, 61)]);
}

#[test]
fn an_edit_during_a_take_has_an_undo_of_its_own() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (100, 1_000));
    take.go_to(STEP);
    let edit = Edit::Note(Take::clip(), note(3, 100, 40));
    take.history.apply(&mut take.stage.song, &edit).unwrap();
    take.play(61, (STEP + 200, STEP + 1_000));
    take.go_to(2 * STEP);
    assert_eq!(take.notes().len(), 3);
    take.undo();
    assert_eq!(take.notes(), [(0, 0, 39, 60), (3, 0, 100, 40)]);
    take.undo();
    assert_eq!(take.notes(), [(0, 0, 39, 60)]);
}

#[test]
fn an_edit_without_effect_does_not_divide_a_take() {
    let mut take = Take::new(16, RecordQuantization::Step);
    for number in 40..40 + u8::try_from(STEP_NOTES).unwrap() {
        take.stage.add_notes(0, 0, [note(15, 100, number)]);
    }
    let before = take.notes();
    take.play(60, (100, 1_000));
    take.go_to(STEP);
    let settings = take.stage.song.clip(Take::clip()).settings();
    let edits = [
        (Edit::Settings(Take::clip(), settings), Ok(())),
        (Edit::Clear(ClipId::new(track(0), clip(1))), Ok(())),
        (
            Edit::Note(Take::clip(), note(15, 100, 70)),
            Err(HistoryError::Edit(EditError::StepFull)),
        ),
    ];
    for (edit, expected) in edits {
        assert_eq!(take.history.apply(&mut take.stage.song, &edit), expected);
        let start = take.stage.frame / STEP * STEP + STEP;
        take.play(61, (start + 200, start + 1_000));
        take.go_to(start + STEP);
    }
    assert_eq!(take.notes().len(), STEP_NOTES + 4);
    take.undo();
    assert_eq!(take.notes(), before);
    assert_eq!(
        take.history.undo(&mut take.stage.song, Other::value),
        None,
        "the take is one step"
    );
}

#[test]
fn a_reset_of_the_song_during_a_take_leaves_nothing_to_undo() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (100, 1_000));
    take.go_to(STEP);
    assert_eq!(take.numbers(), [60]);
    take.history
        .apply(&mut take.stage.song, &Edit::Reset)
        .unwrap();
    let undone = take.history.undo(&mut take.stage.song, Other::value);
    assert_eq!((undone, take.numbers()), (None, Vec::new()));
}

#[test]
fn a_value_outside_the_song_has_an_undo_of_its_own_during_a_take() {
    let mut take = Take::new(8, RecordQuantization::Step);
    take.play(60, (100, 1_000));
    take.go_to(STEP);
    let value = Other::new(7, [1; OTHER_BYTES]);
    take.history.record(&take.stage.song, value).unwrap();
    take.play(61, (STEP + 200, STEP + 1_000));
    take.go_to(2 * STEP);
    assert_eq!(take.numbers(), [60, 61]);
    take.undo();
    assert_eq!(take.numbers(), [60]);
    let changed = take.history.undo(&mut take.stage.song, Other::value);
    assert_eq!(changed, Some(Changed::Other(7)));
    assert_eq!(take.numbers(), [60]);
    take.undo();
    assert_eq!(take.numbers(), []);
}

#[test]
fn a_new_take_in_the_same_pass_has_an_undo_of_its_own() {
    let mut take = Take::new(16, RecordQuantization::Step);
    take.play(60, (100, 1_000));
    take.go_to(STEP);
    take.stage.sequencer.command(Command::EndRecording);
    take.play(61, (STEP + 200, STEP + 1_000));
    take.stage.sequencer.command(Command::Record(track(0)));
    take.play(62, (2 * STEP, 2 * STEP + 1_000));
    take.go_to(4 * STEP);
    assert_eq!(take.notes().len(), 2);
    take.undo();
    assert_eq!(take.notes(), [(0, 0, 39, 60)]);
}

/// Presses keys on each of the first steps, and returns the song's answers.
fn fill(take: &mut Take, steps: u32, keys: u8) -> Vec<Result<(), HistoryError>> {
    let mut results = Vec::new();
    for step in 0..steps {
        let at = take.go_to(step * STEP + 200);
        for number in 0..keys {
            let source = NoteSource::Key(number);
            take.stage.press(0, source, 40 + number, at).unwrap();
        }
        let at = take.go_to(step * STEP + 2_000);
        for number in 0..keys {
            take.stage.release(NoteSource::Key(number), at).unwrap();
        }
        take.stage.block();
        let Take { stage, history, .. } = take;
        while let Some(result) = history.store_recorded(&mut stage.song, &mut stage.sequencer) {
            results.push(result);
        }
    }
    results
}

#[test]
fn a_note_without_room_is_counted() {
    let mut take = Take::new(64, RecordQuantization::Step);
    let results = fill(&mut take, 1, 10);
    let full = |reason| Err(HistoryError::Edit(reason));
    assert_eq!(results[..STEP_NOTES], [Ok(()); STEP_NOTES]);
    assert_eq!(results[STEP_NOTES..], [full(EditError::StepFull); 2]);
    assert_eq!(take.stage.sequencer.lost_notes(), 2);

    let mut take = Take::new(64, RecordQuantization::Step);
    let results = fill(&mut take, 17, 8);
    let stored = results.iter().filter(|result| result.is_ok()).count();
    assert_eq!(stored, CLIP_NOTES);
    assert_eq!(results[CLIP_NOTES..], [full(EditError::ClipFull); 8]);
    assert_eq!(take.stage.sequencer.lost_notes(), 8);
    take.undo();
    assert_eq!(
        take.notes(),
        [],
        "a full clip fits into one step of the undo"
    );
}

#[test]
fn a_note_that_the_caller_leaves_too_long_is_counted() {
    let mut take = Take::new(64, RecordQuantization::Off);
    let mut pressed = 0;
    for _ in 0..5 {
        for number in 0..8 {
            let at = 2 * u32::from(number);
            let source = NoteSource::Key(number);
            take.stage.press(0, source, 40 + number, at).unwrap();
            take.stage.release(source, at + 1).unwrap();
            pressed += 1;
        }
        take.stage.block();
    }
    let Take { stage, history, .. } = &mut take;
    let mut count = 0;
    while history
        .store_recorded(&mut stage.song, &mut stage.sequencer)
        .is_some()
    {
        count += 1;
    }
    assert_eq!((pressed, count), (40, 32));
    assert_eq!(stage.sequencer.lost_notes(), 8);
}

#[test]
fn a_second_note_in_the_same_place_replaces_the_first() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (100, 600));
    take.play(60, (1_200, 2_400));
    take.go_to(STEP);
    assert_eq!(take.notes().len(), 1);
    assert_eq!(take.stage.sequencer.lost_notes(), 0);
}

#[test]
fn only_notes_that_sound_on_the_track_of_the_take_are_recorded() {
    let mut take = Take::new(4, RecordQuantization::Step);
    choose(&mut take.stage.patches[0], RULE, 2, 3);
    let mode = Command::Mode(Key::C, Mode::Major);
    take.stage.sequencer.command(mode);
    take.play(60, (100, 1_000));
    take.play(61, (STEP, STEP + 1_000));
    let quantization = Command::Quantization(LaunchQuantization::Off);
    take.stage.sequencer.command(quantization);
    take.stage.launch(1, 0);
    let at = take.go_to(2 * STEP);
    let source = NoteSource::Key(90);
    take.stage.press(1, source, 64, at).unwrap();
    take.stage.release(source, at + 1).unwrap();
    take.go_to(3 * STEP);
    assert_eq!(take.notes(), [(0, 0, 39, 60)]);
    let other = ClipId::new(track(1), clip(0));
    assert_eq!(take.stage.song.clip(other).notes().count(), 0);
}

#[test]
fn a_note_that_the_block_refuses_is_not_recorded() {
    let mut take = Take::new(64, RecordQuantization::Step);
    let answers = fill(&mut take, 1, 16).len();
    assert_eq!(answers, 16);
    let at = take.go_to(2 * STEP);
    for number in 0..17 {
        let source = NoteSource::Key(number);
        take.stage.press(0, source, 60 + number, at).unwrap();
    }
    take.stage.block();
    assert_eq!(take.stage.sequencer.refused_starts(track(0)), 1);
    take.stage.sequencer.command(Command::Stop);
    let Take { stage, history, .. } = &mut take;
    let mut answers = 0;
    while history
        .store_recorded(&mut stage.song, &mut stage.sequencer)
        .is_some()
    {
        answers += 1;
    }
    assert_eq!(answers, 16);
}

#[test]
fn a_key_while_the_song_is_stopped_is_not_recorded() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.go_to(STEP);
    take.stage.sequencer.command(Command::Stop);
    take.stage.sequencer.command(Command::Record(track(0)));
    take.play(60, (2 * STEP, 3 * STEP));
    take.go_to(4 * STEP);
    assert_eq!(take.notes(), []);
}

#[test]
fn the_status_tells_whether_notes_are_recorded() {
    let mut stage = Stage::new();
    let record = Command::Record(track(2));
    let without_count_in = record_settings(RecordQuantization::Step, false);
    stage.sequencer.command(without_count_in);
    let recording = |stage: &Stage| stage.status().recording();
    assert_eq!(recording(&stage), RecordStatus::Off);
    stage.sequencer.command(record);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(2)));
    stage.play(2);
    stage.blocks(10);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(2)));
    let quantization = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(quantization);
    stage.launch(2, 1);
    stage.block();
    assert_eq!(recording(&stage), RecordStatus::Recording(track(2)));
    stage.sequencer.command(Command::Start);
    assert_eq!(recording(&stage), RecordStatus::Waiting(track(2)));
    stage.block();
    assert_eq!(recording(&stage), RecordStatus::Recording(track(2)));
    stage.sequencer.command(Command::EndRecording);
    assert_eq!(recording(&stage), RecordStatus::Off);
    stage.sequencer.command(record);
    stage.sequencer.command(Command::Stop);
    assert_eq!(recording(&stage), RecordStatus::Off);
    stage.sequencer.command(record);
    stage.sequencer.reset();
    assert_eq!(recording(&stage), RecordStatus::Off);
}

#[test]
fn a_stop_ends_the_held_notes_of_a_take() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.press(60, 100);
    take.go_to(STEP);
    take.stage.sequencer.command(Command::Stop);
    store_all(&mut take.stage, &mut take.history);
    let [(0, 0, length, 60)] = take.notes()[..] else {
        panic!("{:?}", take.notes());
    };
    assert!((235..=240).contains(&length), "{length}");
}

#[test]
fn release_all_ends_the_held_notes_of_its_track() {
    let mut take = Take::new(16, RecordQuantization::Step);
    take.press(60, 100);
    take.go_to(STEP);
    take.stage.sequencer.release_all(track(1));
    take.go_to(2 * STEP);
    take.stage.sequencer.release_all(track(0));
    take.release(60, 4 * STEP);
    take.go_to(5 * STEP);
    let [(0, 0, length, 60)] = take.notes()[..] else {
        panic!("{:?}", take.notes());
    };
    assert!((470..=480).contains(&length), "{length}");
}

#[test]
fn the_end_of_a_take_waits_for_the_held_notes() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.press(60, 0);
    take.go_to(STEP);
    take.stage.sequencer.command(Command::EndRecording);
    take.press(61, STEP + 200);
    take.release(61, 2 * STEP);
    take.release(60, 2 * STEP);
    take.go_to(3 * STEP);
    assert_eq!(take.notes(), [(0, 0, 480, 60)]);
}

#[test]
fn a_restart_and_a_reset_leave_no_note_behind() {
    let mut take = Take::new(16, RecordQuantization::Step);
    take.press(60, 9 * STEP);
    take.go_to(10 * STEP);
    take.stage.sequencer.command(Command::Start);
    store_all(&mut take.stage, &mut take.history);
    assert_eq!(take.notes().len(), 1);

    take.stage.press(0, NoteSource::Key(61), 61, 0).unwrap();
    take.stage.block();
    take.stage.sequencer.reset();
    store_all(&mut take.stage, &mut take.history);
    assert_eq!(take.notes().len(), 1);
}

#[test]
fn a_restart_goes_on_with_the_step_of_the_undo() {
    let mut take = Take::new(4, RecordQuantization::Step);
    take.play(60, (4 * STEP, 4 * STEP + 1_000));
    take.go_to(5 * STEP);
    take.stage.sequencer.command(Command::Start);
    take.stage.block();
    let start = take.stage.frame;
    take.play(61, (start + STEP, start + STEP + 1_000));
    take.go_to(start + 3 * STEP);
    assert_eq!(take.notes().len(), 2);
    take.undo();
    assert_eq!(take.numbers(), []);
}

#[test]
fn a_scale_degree_is_recorded_as_one() {
    let mut take = Take::new(4, RecordQuantization::Step);
    let degree = Pitch::Degree(vave_seq::Degree::new(3).unwrap());
    let source = NoteSource::Key(1);
    let level = Level::new(77).unwrap();
    let arrival = take.stage.arrival(0);
    let note = LiveNote::new(source, degree, level);
    take.stage
        .sequencer
        .note_on(track(0), note, arrival)
        .unwrap();
    take.go_to(1_000);
    take.stage.release(source, 0).unwrap();
    take.go_to(2_000);
    let clip = take.stage.song.clip(Take::clip());
    let note: Note = clip.notes().next().unwrap();
    let step = ClipStep::new(0).unwrap();
    assert_eq!(
        (note.step(), note.pitch(), note.level()),
        (step, degree, level)
    );
}

/// Gives a sequencer a random command.
fn random_command(random: &mut Random) -> Command {
    let on = track(random.byte_below(2));
    match random.below(10) {
        0 => Command::Start,
        1 => Command::Stop,
        2 => Command::Tempo(random.tempo()),
        3 | 4 => Command::Launch(on, Launch::Start(clip(random.byte_below(4)))),
        5 => Command::CancelLaunch(on),
        6 => Command::EndRecording,
        7 => {
            let quantizations = [RecordQuantization::Off, RecordQuantization::Step];
            record_settings(random.item(&quantizations), random.below(2) == 0)
        }
        _ => Command::Record(on),
    }
}

#[test]
fn a_take_leaves_no_note_waiting_whatever_happens() {
    let mut answers = 0;
    for seed in 0..60 {
        let mut random = Random::new(seed * 7_919);
        let (mut stage, mut history) = (Stage::new(), History::new());
        let quantization = Command::Quantization(LaunchQuantization::Sixteenth);
        stage.sequencer.command(quantization);
        stage.play(2);
        for _ in 0..600 {
            if random.below(12) == 0 {
                stage.sequencer.command(random_command(&mut random));
            }
            if random.below(40) == 0 {
                let rhythm = Rhythm::random(&mut random);
                let id = ClipId::new(track(0), clip(random.byte_below(4)));
                let settings = Edit::Settings(id, rhythm.settings());
                history.apply(&mut stage.song, &settings).unwrap();
            }
            match random.below(60) {
                0 => {
                    let Stage {
                        song, sequencer, ..
                    } = &mut stage;
                    history.undo_recorded(song, sequencer, Other::value);
                }
                1 => drop(history.redo(&mut stage.song, Other::value)),
                _ => {}
            }
            for _ in 0..random.below(3) {
                let source = NoteSource::Key(random.byte_below(12));
                let number = 40 + random.byte_below(12);
                let (on, at) = (random.byte_below(2), random.below(128));
                if random.below(2) == 0 {
                    stage.press(on, source, number, at).unwrap();
                } else {
                    stage.release(source, at).unwrap();
                }
            }
            stage.block();
            let (song, sequencer) = (&mut stage.song, &mut stage.sequencer);
            answers += u32::from(history.store_recorded(song, sequencer).is_some());
        }
        stage.sequencer.command(Command::Stop);
        let (song, sequencer) = (&mut stage.song, &mut stage.sequencer);
        while history.store_recorded(song, sequencer).is_some() {}
        stage.sequencer.command(Command::Stop);
        stage.block();

        let lost = stage.sequencer.lost_notes();
        let without_count_in = record_settings(RecordQuantization::Off, false);
        stage.sequencer.command(without_count_in);
        stage.sequencer.command(Command::Record(track(0)));
        stage
            .sequencer
            .command(Command::Launch(track(0), Launch::Start(clip(0))));
        stage.sequencer.command(Command::Start);
        for _ in 0..2 {
            for number in 0..16 {
                stage
                    .press(0, NoteSource::Key(number), 40 + number, 0)
                    .unwrap();
            }
            for number in 0..16 {
                stage.release(NoteSource::Key(number), 1).unwrap();
            }
            stage.block();
        }
        assert_eq!(stage.sequencer.lost_notes(), lost, "seed {seed}");
        stage.sequencer.command(Command::Stop);
        let (song, sequencer) = (&mut stage.song, &mut stage.sequencer);
        let mut recorded = 0;
        while history.store_recorded(song, sequencer).is_some() {
            recorded += 1;
        }
        assert_eq!(recorded, 32, "seed {seed}");
    }
    assert!(answers > 1_000, "{answers}");
}

#[test]
fn the_settings_have_a_bit_each_and_come_back_from_them() {
    for bits in 0..8 {
        let settings = RecordSettings::from_bits(bits).unwrap();
        assert_eq!(settings.to_bits(), bits);
        let snaps = settings.quantization() == RecordQuantization::Step;
        let parts = [snaps, settings.has_count_in(), settings.has_metronome()];
        assert_eq!(parts, [1, 2, 4].map(|bit| bits & bit != 0));
    }
    for bits in 8..=u8::MAX {
        assert_eq!(RecordSettings::from_bits(bits), None);
    }
    assert_eq!(RecordSettings::DEFAULT.to_bits(), 2);
}
