use core::{fmt, hint::black_box, iter::zip};

use static_cell::{ConstStaticCell, StaticCell};
use vave_demo::Sound;
use vave_kernels::{
    BlockOutput, Event, Mixer, PlayedSong, Probes, SongPlayer, SongSequencer, SongState, Track,
    load::DELAY_SAMPLES,
};
use vave_recovery::LoadReport;
use vave_ui::Session;

use crate::clock::Clock;

const BLOCKS: usize = SongPlayer::BLOCKS as usize;
const SONGS: usize = PlayedSong::ALL.len();

/// The four tracks, and then the mix, the delay, the reverb, and the limiter.
const STAGES: usize = 8;
/// The number of stages that CPU0 renders, which are the first ones.
const CPU0_STAGES: usize = 2;
/// The share of CPU0, that of CPU1, both together, and then each stage.
const PARTS: usize = 3 + STAGES;
/// How often each stage runs in a row to show what the cache changes.
const REPEATS: usize = 3;

/// The songs whose tracks are the usual ones with fewer parts.
const PARTIAL: [PlayedSong; 2] = [PlayedSong::Synthesizers, PlayedSong::Others];
const TRACKS: usize = 4;
/// The calls that a case waits for a transfer to the display, which never starts without a
/// working display.
const PATIENCE: u32 = 200;

/// The rounds after which the times stay as they are.
const ROUNDS: u32 = 400;

/// The mean times are in sixteenths of a tick.
const FRACTION: u32 = 16;

/// The numbers of the first groups of three values that do not belong to a part of a song.
const LOOP_GROUP: usize = SONGS * PARTS;
const REPEATED_GROUP: usize = LOOP_GROUP + 1;
const PAIR_GROUP: usize = REPEATED_GROUP + STAGES;
/// The numbers of the first values of the cases.
const PROBE_VALUES: usize = (PAIR_GROUP + 1) * 3;
const TRANSFER_VALUES: usize = PROBE_VALUES + Probes::COUNT;
const PARTIAL_VALUES: usize = TRANSFER_VALUES + Probes::BESIDE_TRANSFER.len();
/// The numbers of the smallest times of the cases.
const SMALLEST_VALUES: usize = PARTIAL_VALUES + PARTIAL.len() * TRACKS * 2;
const VALUES: usize = SMALLEST_VALUES + Probes::COUNT;

/// The values in each report.
const PER_REPORT: usize = 5;
const REPORTS: usize = VALUES.div_ceil(PER_REPORT);

/// The additions of the loop, which take less than the time between two interrupts, so some
/// of its runs are free of them.
const ADDITIONS: u32 = 1_500;
const LOOP_RUNS: u32 = 32;

/// Everything that a [`SongTimer`] keeps outside of the stack.
struct Memory {
    tracks: [StaticCell<Track>; TRACKS],
    mixer: StaticCell<Mixer>,
    events: StaticCell<BlockOutput>,
    state: StaticCell<SongState>,
    delay: ConstStaticCell<[i16; DELAY_SAMPLES]>,
    probes: ConstStaticCell<Probes>,
    results: ConstStaticCell<Results>,
}

/// The memory of the only measurement of a program.
static MEMORY: Memory = Memory {
    tracks: [const { StaticCell::new() }; _],
    mixer: StaticCell::new(),
    events: StaticCell::new(),
    state: StaticCell::new(),
    delay: ConstStaticCell::new([0; _]),
    probes: ConstStaticCell::new(Probes::new()),
    results: ConstStaticCell::new(Results::NONE),
};

fn track(cell: &'static StaticCell<Track>) -> &'static mut Track {
    cell.init_with(|| const { Track::new() })
}

/// Returns before the next part is set up, so that its temporary copy leaves the stack.
#[inline(never)]
fn mixer(cell: &'static StaticCell<Mixer>) -> &'static mut Mixer {
    cell.init_with(Mixer::new)
}

#[inline(never)]
fn events(cell: &'static StaticCell<BlockOutput>) -> &'static mut BlockOutput {
    cell.init_with(BlockOutput::new)
}

#[inline(never)]
fn state(cell: &'static StaticCell<SongState>) -> &'static mut SongState {
    cell.init_with(SongState::new)
}

/// Makes the sequencer of the instrument new. The project is lost with it.
#[inline(never)]
fn renew(session: &mut Session) {
    *session = const { Session::new() };
}

fn sequencer(session: &mut Session) -> SongSequencer<'_> {
    let (song, sequencer) = session.split();
    SongSequencer::new(song, sequencer)
}

/// The sum of some times in ticks.
#[derive(Clone, Copy, Debug)]
struct Sum {
    ticks: u32,
    count: u32,
}

impl Sum {
    const NONE: Self = Self { ticks: 0, count: 0 };

    const fn add(&mut self, ticks: u32) {
        self.ticks = self.ticks.saturating_add(ticks);
        self.count += 1;
    }

    /// Returns the mean in sixteenths of a tick, or 0 without a time.
    fn mean(self) -> u32 {
        let whole = self.ticks.checked_div(self.count).unwrap_or(0);
        let rest = self.ticks.checked_rem(self.count).unwrap_or(0);
        whole * FRACTION + (rest * FRACTION).checked_div(self.count).unwrap_or(0)
    }
}

/// The times of one part of a song.
#[derive(Clone, Copy, Debug)]
struct Times {
    /// The times of all rounds for each block of the song.
    blocks: [Sum; BLOCKS],
    largest: u32,
}

impl Times {
    const NONE: Self = Self {
        blocks: [Sum::NONE; BLOCKS],
        largest: 0,
    };

    fn add(&mut self, block: usize, ticks: u32) {
        if let Some(sum) = self.blocks.get_mut(block) {
            sum.add(ticks);
        }
        self.largest = self.largest.max(ticks);
    }

    /// Returns the mean of all blocks, that of the block with the largest one, and the
    /// largest single time.
    fn report(&self) -> [u32; 3] {
        let means = self.blocks.map(Sum::mean);
        let slowest = means.into_iter().fold(0, u32::max);
        [
            means.into_iter().sum::<u32>() / SongPlayer::BLOCKS,
            slowest,
            self.largest,
        ]
    }
}

/// The times of the loop, whose instructions never change.
#[derive(Clone, Copy, Debug)]
struct LoopTimes {
    sum: Sum,
    /// Nothing before the first run.
    smallest: Option<u32>,
    largest: u32,
}

/// Everything that was timed, which is zero at the start and so takes no flash.
struct Results {
    songs: [[Times; PARTS]; SONGS],
    of_loop: LoopTimes,
    /// The first and each later run of every stage.
    repeated: [[Sum; REPEATS]; STAGES],
    /// A block after the rest of the main loop, and the next one directly after it.
    pair: [Sum; 2],
    probes: [Sum; Probes::COUNT],
    /// Nothing before the first run. A case that is shorter than the time between two
    /// interrupts has runs without any.
    smallest: [Option<u32>; Probes::COUNT],
    /// Some of the cases again during a transfer to the display.
    beside_transfer: [Sum; Probes::BESIDE_TRANSFER.len()],
    /// The first and the last run of each track of the songs with fewer parts.
    partial: [[[Sum; 2]; TRACKS]; PARTIAL.len()],
}

impl Results {
    const NONE: Self = Self {
        songs: [const { [Times::NONE; PARTS] }; SONGS],
        of_loop: LoopTimes {
            sum: Sum::NONE,
            smallest: None,
            largest: 0,
        },
        repeated: [[Sum::NONE; REPEATS]; STAGES],
        pair: [Sum::NONE; 2],
        probes: [Sum::NONE; _],
        smallest: [None; _],
        beside_transfer: [Sum::NONE; _],
        partial: [[[Sum::NONE; 2]; TRACKS]; _],
    };

    fn add_block(&mut self, song: usize, block: u32, ends: [u32; STAGES]) {
        let (Some(times), Ok(block)) = (self.songs.get_mut(song), usize::try_from(block)) else {
            return;
        };
        let [cpu0, cpu1, both, stages @ ..] = times;
        let (first, last) = (ends[CPU0_STAGES - 1], ends[STAGES - 1]);
        cpu0.add(block, first);
        cpu1.add(block, last - first);
        both.add(block, last);
        for (stage, ticks) in zip(stages, differences(ends)) {
            stage.add(block, ticks);
        }
    }

    /// Returns the value with this number, or 0 after the last one.
    fn value(&self, number: usize) -> u32 {
        if number < PROBE_VALUES {
            let [first, second, third] = self.group(number / 3);
            return match number % 3 {
                0 => first,
                1 => second,
                _ => third,
            };
        }
        if let Some(smallest) = number
            .checked_sub(SMALLEST_VALUES)
            .and_then(|case| self.smallest.get(case))
        {
            return smallest.unwrap_or(0) * FRACTION;
        }
        let others = self.probes.iter().chain(&self.beside_transfer);
        let partial = self.partial.iter().flatten().flatten();
        let mut sums = others.chain(partial).skip(number - PROBE_VALUES);
        sums.next().map_or(0, |sum| sum.mean())
    }

    fn group(&self, number: usize) -> [u32; 3] {
        let song = self.songs.get(number / PARTS);
        if let Some(part) = song.and_then(|parts| parts.get(number % PARTS)) {
            return part.report();
        }
        if number == LOOP_GROUP {
            let times = &self.of_loop;
            let smallest = times.smallest.unwrap_or(0) * FRACTION;
            return [times.sum.mean(), smallest, times.largest];
        }
        let stage = number.checked_sub(REPEATED_GROUP);
        if let Some(runs) = stage.and_then(|stage| self.repeated.get(stage)) {
            return runs.map(Sum::mean);
        }
        let [first, second] = self.pair.map(Sum::mean);
        [first, second, 0]
    }
}

/// Returns the smaller one of two times, of which the first may be missing.
fn smaller(smallest: Option<u32>, ticks: u32) -> u32 {
    smallest.map_or(ticks, |least| least.min(ticks))
}

/// Returns the time from each end to the next one.
fn differences<const COUNT: usize>(ends: [u32; COUNT]) -> [u32; COUNT] {
    let mut start = 0;
    ends.map(|end| end - core::mem::replace(&mut start, end))
}

/// What the timer does next.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Prepares the song with this number, or goes on to the repeated stages.
    Start(usize),
    /// Times a block of a song.
    Block(usize, u32),
    /// Plays the first block of the busy song again, so that the rest of the main loop runs
    /// before the next one.
    BeginPair,
    /// Times the next two blocks, the second one directly after the first.
    Pair,
    /// Times each stage of a block several times in a row.
    Repeat,
    Loop,
    /// Runs the case with this number.
    Probe(usize),
    /// Waits for a transfer to the display to run this case beside it.
    Transfer(usize, u32),
    /// Prepares the song with this number whose tracks have fewer parts.
    StartPartial(usize),
    /// Plays its first notes.
    BeginPartial(usize),
    /// Times its tracks.
    Partial(usize),
}

impl Step {
    /// Returns the step for this case beside a transfer, or the one after the last.
    const fn transfer(case: usize) -> Self {
        if case < Probes::BESIDE_TRANSFER.len() {
            Self::Transfer(case, 0)
        } else {
            Self::StartPartial(0)
        }
    }
}

/// Times the songs of the kernels `song-*` with the real engine, one block at a time, and
/// then small pieces of work that show what the chip costs.
pub(super) struct SongTimer {
    player: SongPlayer<'static>,
    probes: &'static mut Probes,
    clock: Clock,
    results: &'static mut Results,
    step: Step,
    rounds: u32,
    next_report: usize,
}

impl fmt::Debug for SongTimer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("SongTimer").finish_non_exhaustive()
    }
}

impl SongTimer {
    /// Sets the measurement up, which takes the memory of the delay and the reverb from
    /// `sound`: for the reverb of the songs and for the loops of the metal oscillators.
    /// Returns nothing when this program has already set one up, or when the recording of the
    /// sampler is refused, which does not happen.
    #[inline(never)]
    pub(super) fn start(sound: &mut Sound, clock: Clock) -> Option<Self> {
        let probes = MEMORY.probes.try_take()?;
        let lines = sound.take_lines()?;
        let loops = lines.delay.first_chunk_mut()?;
        loops.fill(0);
        lines.reverb.fill(0);
        let tracks = MEMORY.tracks.each_ref().map(track);
        let mixer = mixer(&MEMORY.mixer);
        let events = events(&MEMORY.events);
        let state = state(&MEMORY.state);
        let lines = (MEMORY.delay.take(), &mut lines.reverb);
        let player = SongPlayer::new(tracks, mixer, events, state, loops, lines)?;
        Some(Self {
            player,
            probes,
            clock,
            results: MEMORY.results.take(),
            step: Step::Start(0),
            rounds: 0,
            next_report: 0,
        })
    }

    /// Returns whether the next step waits for a transfer to the display that has just begun.
    pub(super) const fn needs_transfer(&self) -> bool {
        matches!(self.step, Step::Transfer(..))
    }

    /// Takes one step, of which the longest one plays a block with every stage three times.
    /// When it needs a transfer, it only waits, and gives up in the end.
    #[inline(never)]
    pub(super) fn step(&mut self, session: &mut Session) {
        if self.rounds < ROUNDS {
            self.take_step(session);
        }
    }

    /// Takes the step that needs a transfer, directly after the begin of one.
    pub(super) fn step_beside_transfer(&mut self) {
        if let Step::Transfer(case, _) = self.step {
            if let Some(number) = Probes::BESIDE_TRANSFER.get(case) {
                let ticks = self.time_probe(*number);
                if let Some(sum) = self.results.beside_transfer.get_mut(case) {
                    sum.add(ticks);
                }
            }
            self.step = Step::transfer(case + 1);
        }
    }

    /// Returns `report` with the next five values, and starts again after the last ones.
    ///
    /// The first of the four numbers of `report` holds the number of the report in its lower
    /// 8 bits, and above them the finished rounds. The values are in the other three, in the
    /// blocks, and in the mean and the slowest time, which hold 14 bits each with the higher
    /// ones first. Mean times are in sixteenths of a tick, and single ones in ticks.
    ///
    /// Three values belong to each of these:
    ///
    /// - A part of a song: the mean time of a block, the mean time of its slowest block, and
    ///   the largest time.
    /// - The loop: its mean time, its smallest one in sixteenths, and the largest one.
    /// - A repeated stage: the mean time of each run.
    /// - The pair: the mean time of both blocks.
    ///
    /// After them comes one mean time for each case, for each one beside a transfer, and for
    /// the first and the last run of each track with fewer parts. The last values are the
    /// smallest time of each case in sixteenths.
    pub(super) fn take_report(&mut self, report: LoadReport) -> LoadReport {
        let number = self.next_report;
        self.next_report = (number + 1) % REPORTS;
        let [first, second, third, blocks, times] =
            core::array::from_fn(|place| self.results.value(number * PER_REPORT + place));
        let number = u32::try_from(number).unwrap_or(u32::MAX);
        LoadReport {
            mean_permille: half(times >> HALF_BITS),
            slowest_permille: half(times),
            blocks,
            values: [self.rounds << 8 | number, first, second, third],
            ..report
        }
    }

    fn take_step(&mut self, session: &mut Session) {
        self.step = match self.step {
            Step::Start(number) => {
                let song = PlayedSong::ALL.get(number).copied();
                let song_to_start = song.unwrap_or(PlayedSong::Busy);
                renew(session);
                self.player.start(song_to_start, sequencer(session));
                song.map_or(Step::BeginPair, |_| Step::Block(number, 0))
            }
            Step::Block(number, block) => {
                if let Some(song) = PlayedSong::ALL.get(number) {
                    let ends = self.time_block(session, *song, block);
                    self.results.add_block(number, block, ends);
                }
                if block + 1 < SongPlayer::BLOCKS {
                    Step::Block(number, block + 1)
                } else {
                    Step::Start(number + 1)
                }
            }
            Step::BeginPair => {
                self.time_block(session, PlayedSong::Busy, 0);
                Step::Pair
            }
            Step::Pair => {
                let ends = [1, 2].map(|block| self.time_block(session, PlayedSong::Busy, block));
                for (sum, ends) in zip(&mut self.results.pair, ends) {
                    sum.add(ends[STAGES - 1]);
                }
                Step::Repeat
            }
            Step::Repeat => {
                self.time_repeated_stages(session);
                Step::Loop
            }
            Step::Loop => {
                self.time_loop();
                Step::Probe(0)
            }
            Step::Probe(number) => {
                let ticks = self.time_probe(number);
                if let Some(sum) = self.results.probes.get_mut(number) {
                    sum.add(ticks);
                }
                if let Some(smallest) = self.results.smallest.get_mut(number) {
                    *smallest = Some(smaller(*smallest, ticks));
                }
                if number + 1 < Probes::COUNT {
                    Step::Probe(number + 1)
                } else {
                    Step::transfer(0)
                }
            }
            Step::Transfer(case, PATIENCE..) => Step::transfer(case + 1),
            Step::Transfer(case, calls) => Step::Transfer(case, calls + 1),
            Step::StartPartial(number) => {
                if let Some(song) = PARTIAL.get(number) {
                    renew(session);
                    self.player.start(*song, sequencer(session));
                    Step::BeginPartial(number)
                } else {
                    self.rounds += 1;
                    Step::Start(0)
                }
            }
            Step::BeginPartial(number) => {
                if let Some(song) = PARTIAL.get(number) {
                    self.time_block(session, *song, 0);
                }
                Step::Partial(number)
            }
            Step::Partial(number) => {
                self.time_partial(session, number);
                Step::StartPartial(number + 1)
            }
        };
    }

    fn time_probe(&mut self, number: usize) -> u32 {
        let clock = self.clock;
        self.probes.run(number, &mut || clock.now())
    }

    /// Returns the ticks from the start of the block to the end of each stage.
    fn time_block(&mut self, session: &mut Session, song: PlayedSong, block: u32) -> [u32; STAGES] {
        let mut ends = Ends::new(self.clock);
        self.player
            .play_block(song, sequencer(session), block, &mut |event| {
                ends.take(event);
            });
        ends.ticks
    }

    fn time_repeated_stages(&mut self, session: &mut Session) {
        let stages = self.repeat_stages(session);
        for (sums, runs) in zip(&mut self.results.repeated, stages) {
            for (sum, ticks) in zip(sums, runs) {
                sum.add(ticks);
            }
        }
    }

    fn time_partial(&mut self, session: &mut Session, number: usize) {
        let stages = self.repeat_stages(session);
        let Some(tracks) = self.results.partial.get_mut(number) else {
            return;
        };
        for ([first, last], [run, .., last_run]) in zip(tracks, stages) {
            first.add(run);
            last.add(last_run);
        }
    }

    /// Returns the ticks of each run of every stage.
    fn repeat_stages(&mut self, session: &mut Session) -> [[u32; REPEATS]; STAGES] {
        let mut ends = Ends::<{ STAGES * REPEATS }>::new(self.clock);
        self.player
            .repeat_stages(sequencer(session), REPEATS, &mut |event| ends.take(event));
        let times = differences(ends.ticks);
        let mut stages = [[0; REPEATS]; STAGES];
        for (stage, runs) in zip(&mut stages, times.as_chunks::<REPEATS>().0) {
            *stage = *runs;
        }
        stages
    }

    fn time_loop(&mut self) {
        for _ in 0..LOOP_RUNS {
            let start = self.clock.now();
            for number in 0..ADDITIONS {
                black_box(number);
            }
            let ticks = self.clock.since(start);
            let times = &mut self.results.of_loop;
            times.sum.add(ticks);
            times.smallest = Some(smaller(times.smallest, ticks));
            times.largest = times.largest.max(ticks);
        }
    }
}

const HALF_BITS: u32 = 14;

/// Returns the lower half of a value of 28 bits.
const fn half(value: u32) -> u16 {
    (value & ((1 << HALF_BITS) - 1)) as u16
}

/// Notes the ticks at which the stages of a block end.
struct Ends<const COUNT: usize> {
    clock: Clock,
    start: u32,
    ticks: [u32; COUNT],
    count: usize,
}

impl<const COUNT: usize> Ends<COUNT> {
    const fn new(clock: Clock) -> Self {
        Self {
            clock,
            start: 0,
            ticks: [0; COUNT],
            count: 0,
        }
    }

    fn take(&mut self, event: Event) {
        match event {
            Event::BlockStart => self.start = self.clock.now(),
            Event::StageEnd(_) => {
                if let Some(end) = self.ticks.get_mut(self.count) {
                    *end = self.clock.since(self.start);
                }
                self.count += 1;
            }
            Event::Result(digest) => {
                black_box(digest);
            }
            Event::CallEnd(_) => {}
        }
    }
}
