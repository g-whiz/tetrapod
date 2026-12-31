use core::{array::from_fn, fmt};

use static_cell::ConstStaticCell;
use vave_demo::{Job as SoundJob, Sound};
use vave_engine::{Cores, Division, ReverbPlace};
use vave_kernels::{
    BLOCK_FRAMES, Beside, DividedTimes, Event, Job, PlayedSong, Probes, SongPlayer,
};
use vave_recovery::LoadReport;
use vave_ui::Session;

use super::{
    BLOCKS, MEMORY, PER_REPORT, STAGES, Sum, TRACKS, Times, pack, renew, sequencer, set_up,
};
use crate::{BothCores, clock::Clock};

const PLAYED: [PlayedSong; 5] = PlayedSong::ON_BOTH_CORES;
const SONGS: usize = PLAYED.len();
/// The songs that both processors play only with the fixed division and with the one by the
/// patches. Their numbers follow those of [`PLAYED`].
const COMPARED: [PlayedSong; 3] = PlayedSong::COMPARED;
const ALL_SONGS: usize = SONGS + COMPARED.len();
/// The time of a block on one processor, that on both, the share of each one, and the mixer.
const PARTS: usize = 5;
/// The time of a block that is divided by instrument, the first processor's tracks, those
/// of the second one, the reverb, and the wait of the first one.
const DIVIDED_PARTS: usize = 5;
const BESIDE: [Beside; 4] = [Beside::Nothing, Beside::Ram, Beside::Same, Beside::Other];
const PAIRS: usize = BESIDE.len() * Probes::SHARED;
const ROUNDS: u32 = 8;
/// The blocks of the demo song before the first song, which are about three seconds of music.
const DEMO_BLOCKS: u32 = 1024;
/// The first blocks of the demo song, in which the scene starts and the code runs for the first
/// time.
const START_BLOCKS: u32 = 16;
/// The bytes of RAM that are read again and again: far fewer than a cache holds, and twice as many
/// as the one for constants holds.
const READ_BYTES: [usize; 2] = [4 * 1024, 64 * 1024];

/// The ways in which only the whole block is timed: the fixed division, and the one by the patches.
const WHOLE_WAYS: usize = 2;

const PAIR_VALUES: usize = SONGS * PARTS * 3;
const ALONE_VALUES: usize = PAIR_VALUES + PAIRS * 2;
const WRONG_VALUE: usize = ALONE_VALUES + Probes::SHARED;
const DIVIDED_VALUES: usize = WRONG_VALUE + 1;
const MOVED_WRONG_VALUE: usize = DIVIDED_VALUES + SONGS * 2 * DIVIDED_PARTS * 3;
const TRACK_VALUES: usize = MOVED_WRONG_VALUE + 1;
const DEMO_VALUES: usize = TRACK_VALUES + SONGS * 2 * TRACKS * 3;
const READ_VALUES: usize = DEMO_VALUES + 2;
const WHOLE_VALUES: usize = READ_VALUES + READ_BYTES.len();
const KEPT_VALUES: usize = WHOLE_VALUES + SONGS * WHOLE_WAYS * 3;
const LARGEST_VALUES: usize = KEPT_VALUES + SONGS;
const COMPARED_VALUES: usize = LARGEST_VALUES + 3;
const COMPARED_KEPT_VALUES: usize = COMPARED_VALUES + COMPARED.len() * WHOLE_WAYS * 3;
const VALUES: usize = COMPARED_KEPT_VALUES + COMPARED.len();
const REPORTS: usize = VALUES.div_ceil(PER_REPORT);

static RESULTS: ConstStaticCell<Results> = ConstStaticCell::new(Results::NONE);

/// Everything that was timed, which is zero at the start and so takes no flash.
struct Results {
    songs: [[Times; PARTS]; SONGS],
    /// Each song with the reverb on the first processor, and then on the second one.
    divided: [[[Times; DIVIDED_PARTS]; 2]; SONGS],
    /// The digests of the blocks that one processor has rendered.
    digests: [u32; BLOCKS],
    /// The time of the first processor, and the work of the second one meanwhile.
    pairs: [[Sum; 2]; PAIRS],
    /// The first processor after the second one was held.
    alone: [Sum; Probes::SHARED],
    /// The blocks that both processors rendered in another way than one.
    wrong: u32,
    /// Those of them in which every track had just changed its processor.
    moved_wrong: u32,
    /// Each track of each song on the first processor, and then on the second one, while it
    /// changes the processor in every block.
    tracks: [[[Times; TRACKS]; 2]; SONGS],
    /// What the demo song does before its tracks can start.
    before: Before,
    reads: [Sum; READ_BYTES.len()],
    /// The whole block of each song in the ways that time nothing else.
    whole: [[Times; WHOLE_WAYS]; ALL_SONGS],
    /// The number of the division by the patches, plus one, or 0 before it is known.
    kept: [u8; ALL_SONGS],
}

/// The time of the first processor from the start of a block to the exchange.
#[derive(Clone, Copy)]
struct Before {
    sum: Sum,
    largest: Largest,
    /// The largest time without that of the first [`START_BLOCKS`].
    later: Largest,
}

/// The largest time of some blocks, and the number of its block.
#[derive(Clone, Copy)]
struct Largest {
    ticks: u32,
    block: u32,
}

impl Largest {
    const NONE: Self = Self { ticks: 0, block: 0 };

    const fn add(&mut self, block: u32, ticks: u32) {
        if ticks > self.ticks {
            *self = Self { ticks, block };
        }
    }
}

impl Before {
    const NONE: Self = Self {
        sum: Sum::NONE,
        largest: Largest::NONE,
        later: Largest::NONE,
    };

    fn add(&mut self, block: u32, ticks: u32) {
        self.sum.add(ticks);
        self.largest.add(block, ticks);
        if block >= START_BLOCKS {
            self.later.add(block, ticks);
        }
    }
}

impl Results {
    const NONE: Self = Self {
        songs: [const { [Times::NONE; PARTS] }; SONGS],
        divided: [const { [const { [Times::NONE; DIVIDED_PARTS] }; 2] }; SONGS],
        digests: [0; BLOCKS],
        pairs: [[Sum::NONE; 2]; PAIRS],
        alone: [Sum::NONE; _],
        wrong: 0,
        moved_wrong: 0,
        tracks: [const { [const { [Times::NONE; TRACKS] }; 2] }; SONGS],
        before: Before::NONE,
        reads: [Sum::NONE; _],
        whole: [const { [Times::NONE; WHOLE_WAYS] }; ALL_SONGS],
        kept: [0; ALL_SONGS],
    };

    fn add(&mut self, song: usize, block: usize, part: usize, ticks: u32) {
        let parts = self.songs.get_mut(song);
        if let Some(times) = parts.and_then(|parts| parts.get_mut(part)) {
            times.add(block, ticks);
        }
    }

    fn add_divided(
        &mut self,
        (song, reverb): (usize, ReverbPlace),
        block: usize,
        times: &DividedTimes,
    ) {
        let ways = self.divided.get_mut(song);
        let Some(parts) = ways.and_then(|ways| ways.get_mut(reverb as usize)) else {
            return;
        };
        let all = [
            times.total,
            times.here,
            times.there,
            times.reverb,
            times.wait,
        ];
        for (part, ticks) in parts.iter_mut().zip(all) {
            part.add(block, ticks);
        }
    }

    fn add_whole(&mut self, song: usize, way: usize, block: usize, ticks: u32) {
        let ways = self.whole.get_mut(song);
        if let Some(times) = ways.and_then(|ways| ways.get_mut(way)) {
            times.add(block, ticks);
        }
    }

    /// Returns the division by the patches of a song, which it looks up once.
    fn kept_division(&mut self, song: usize, played: PlayedSong) -> Division {
        let known = self.kept.get_mut(song);
        let number = known.as_ref().and_then(|known| known.checked_sub(1));
        number.and_then(Division::from_number).unwrap_or_else(|| {
            let division = SongPlayer::kept_division(played);
            if let Some(known) = known {
                *known = division.number() + 1;
            }
            division
        })
    }

    fn add_tracks(&mut self, song: usize, block: usize, division: Division, ticks: [u32; TRACKS]) {
        let Some(cores) = self.tracks.get_mut(song) else {
            return;
        };
        let tracks = division.are_second().into_iter().zip(ticks).enumerate();
        for (track, (is_there, ticks)) in tracks {
            let times = cores.get_mut(usize::from(is_there));
            if let Some(times) = times.and_then(|tracks| tracks.get_mut(track)) {
                times.add(block, ticks);
            }
        }
    }

    /// Returns the number of the division by the patches of a song, or 0 before it is known.
    fn kept_number(&self, song: usize) -> u32 {
        let known = self.kept.get(song);
        known.map_or(0, |known| known.saturating_sub(1).into())
    }

    /// Returns the value with this number, or 0 after the last one.
    fn value(&self, number: usize) -> u32 {
        let mut parts = self.songs.iter().flatten();
        if let Some(times) = parts.nth(number / 3) {
            let [first, second, third] = times.report();
            return [first, second, third][number % 3];
        }
        if number == WRONG_VALUE {
            return self.wrong;
        }
        if let Some(number) = number.checked_sub(COMPARED_KEPT_VALUES) {
            return self.kept_number(SONGS + number);
        }
        if let Some(number) = number.checked_sub(COMPARED_VALUES) {
            let mut times = self.whole.iter().skip(SONGS).flatten();
            return times
                .nth(number / 3)
                .map_or(0, |times| times.report()[number % 3]);
        }
        if let Some(number) = number.checked_sub(LARGEST_VALUES) {
            let Before { largest, later, .. } = self.before;
            let values = [largest.block, later.ticks, later.block];
            return values.get(number).copied().unwrap_or(0);
        }
        if let Some(number) = number.checked_sub(KEPT_VALUES) {
            return self.kept_number(number);
        }
        if let Some(number) = number.checked_sub(WHOLE_VALUES) {
            let times = self.whole.iter().flatten().nth(number / 3);
            return times.map_or(0, |times| times.report()[number % 3]);
        }
        if let Some(number) = number.checked_sub(READ_VALUES) {
            return self.reads.get(number).map_or(0, |sum| sum.mean());
        }
        if let Some(number) = number.checked_sub(DEMO_VALUES) {
            return [self.before.sum.mean(), self.before.largest.ticks][number % 2];
        }
        if let Some(number) = number.checked_sub(TRACK_VALUES) {
            let times = self.tracks.iter().flatten().flatten().nth(number / 3);
            return times.map_or(0, |times| times.report()[number % 3]);
        }
        if number == MOVED_WRONG_VALUE {
            return self.moved_wrong;
        }
        if let Some(number) = number.checked_sub(DIVIDED_VALUES) {
            let times = self.divided.iter().flatten().flatten().nth(number / 3);
            return times.map_or(0, |times| times.report()[number % 3]);
        }
        let mut sums = self.pairs.iter().flatten().chain(&self.alone);
        sums.nth(number - PAIR_VALUES).map_or(0, |sum| sum.mean())
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Prepares the song with this number.
    Start(usize, Way),
    /// Times a block of it.
    Block(usize, Way, u32),
    /// Times the reads of RAM.
    Reads,
    /// Times the work with this number beside other work of the second processor.
    Pair(usize),
    /// The second processor is held, or was lost.
    Alone(usize),
}

/// Who renders a song.
#[derive(Clone, Copy, Debug)]
enum Way {
    One,
    Both,
    /// Both, with the tracks divided by instrument and the reverb in this place.
    Divided(ReverbPlace),
    /// Both, with the first two tracks on the first processor, and the others and the reverb on
    /// the second one.
    Fixed,
    /// Both, with the division by the patches.
    Kept,
    /// Both, and every track and the reverb change the processor in every block.
    Moving,
}

/// The demo song before the measurement of the other songs.
#[derive(Debug)]
pub(in crate::app) struct Demo {
    /// Whoever holds them is the only measurement of the program.
    probes: Option<&'static mut Probes>,
    clock: Clock,
    before: Before,
    blocks: u32,
}

impl fmt::Debug for Before {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Before").finish_non_exhaustive()
    }
}

impl Demo {
    /// Returns nothing when this program has already begun a measurement.
    pub(in crate::app) fn start(clock: Clock) -> Option<Self> {
        Some(Self {
            probes: Some(MEMORY.probes.try_take()?),
            clock,
            before: Before::NONE,
            blocks: 0,
        })
    }

    /// Plays a block that nobody hears, and returns whether another one follows. None does once
    /// the second processor is lost.
    #[inline(never)]
    pub(in crate::app) fn step(
        &mut self,
        sound: &mut Sound,
        session: &mut Session,
        cores: &mut impl for<'job> Cores<SoundJob<'job>>,
    ) -> bool {
        let mut watched = Watched {
            cores,
            clock: self.clock,
            exchange: None,
        };
        let start = self.clock.now();
        let mut block = [[0; 2]; BLOCK_FRAMES];
        sound.render_on(&mut watched, session, &mut block);
        if let Some(exchange) = watched.exchange {
            self.before.add(self.blocks, exchange.wrapping_sub(start));
        }
        self.blocks += 1;
        self.blocks < DEMO_BLOCKS && !sound.is_alone()
    }

    /// Gives the engine of `sound` to the measurement of the other songs. Returns nothing the
    /// second time, or when their recording is refused, and neither happens.
    pub(in crate::app) fn finish(&mut self, sound: &mut Option<Sound>) -> Option<SplitTimer> {
        let timer = SplitTimer::start(sound, self.probes.take()?, self.clock)?;
        timer.results.before = self.before;
        Some(timer)
    }
}

/// Notes when a block passes its first work on.
struct Watched<'a, C> {
    cores: &'a mut C,
    clock: Clock,
    exchange: Option<u32>,
}

impl<'b, C: for<'a> Cores<SoundJob<'a>>> Cores<SoundJob<'b>> for Watched<'_, C> {
    fn join(&mut self, here: impl FnOnce(), there: &mut SoundJob<'b>) -> bool {
        let clock = self.clock;
        self.exchange.get_or_insert_with(|| clock.now());
        self.cores.join(here, there)
    }
}

/// Times the songs on one processor and on both, and then how much each one slows the other
/// one down through the caches.
pub(in crate::app) struct SplitTimer {
    player: SongPlayer<'static>,
    probes: &'static mut Probes,
    clock: Clock,
    results: &'static mut Results,
    step: Step,
    rounds: u32,
    alone_rounds: u32,
    next_report: usize,
}

impl fmt::Debug for SplitTimer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("SplitTimer").finish_non_exhaustive()
    }
}

impl SplitTimer {
    #[inline(never)]
    fn start(sound: &mut Option<Sound>, probes: &'static mut Probes, clock: Clock) -> Option<Self> {
        let player = set_up(sound)?;
        Some(Self {
            player,
            probes,
            clock,
            results: RESULTS.take(),
            step: Step::Start(0, Way::One),
            rounds: 0,
            alone_rounds: 0,
            next_report: 0,
        })
    }

    /// Takes one step, and returns whether another one needs the second processor. Once none
    /// does, or once it is lost, the caller holds it, and each further call only times the first
    /// one.
    #[inline(never)]
    pub(in crate::app) fn step(
        &mut self,
        session: &mut Session,
        cores: &mut impl for<'job> Cores<Job<'job>>,
    ) -> BothCores {
        let next = match self.step {
            Step::Start(song, way) => {
                if let Some(played) = played(song) {
                    if matches!(way, Way::Kept) {
                        self.results.kept_division(song, played);
                    }
                    renew(session);
                    self.player.start(played, sequencer(session));
                }
                Some(Step::Block(song, way, 0))
            }
            Step::Block(song, way, block) => {
                let is_timed = played(song).is_none_or(|played| {
                    let song = (song, played);
                    match way {
                        Way::One => {
                            self.time_one(session, song, block);
                            true
                        }
                        Way::Both => self.time_split(session, song, block, cores),
                        Way::Divided(_) | Way::Fixed | Way::Kept | Way::Moving => {
                            self.time_divided(session, song, block, way, cores)
                        }
                    }
                });
                is_timed.then(|| after_block(song, way, block))
            }
            Step::Reads => {
                let clock = self.clock;
                for (sum, bytes) in self.results.reads.iter_mut().zip(READ_BYTES) {
                    sum.add(self.player.time_reads(bytes, &mut || clock.now()));
                }
                Some(Step::Pair(0))
            }
            Step::Pair(number) => self.time_pair(number, cores).then(|| {
                if number + 1 < PAIRS {
                    return Step::Pair(number + 1);
                }
                self.rounds += 1;
                if self.rounds < ROUNDS {
                    Step::Start(0, Way::One)
                } else {
                    Step::Alone(0)
                }
            }),
            Step::Alone(number) => {
                self.time_alone(number, cores);
                Some(Step::Alone((number + 1) % Probes::SHARED))
            }
        };
        self.step = next.unwrap_or(Step::Alone(0));
        match self.step {
            Step::Alone(_) => BothCores::Ended {
                wrong_blocks: self.results.wrong,
            },
            _ => BothCores::Runs,
        }
    }

    /// Returns `report` with the next five values in the form of the measurement of the songs.
    ///
    /// Three values belong to each part of a song: the mean time of a block, the mean time of
    /// its slowest block, and the largest time. The parts are the whole block on one
    /// processor, the whole block on both, the first two tracks, the other two, and the
    /// mixer. Two follow for each piece of work and each kind of work beside it: the mean time
    /// of a run, and how often the second processor did its work during one, both in units of 1/256.
    /// Then come the mean times without the second processor, and the number of blocks that
    /// both processors rendered in another way than one.
    ///
    /// The next values belong to the songs with their tracks divided by instrument, first with the
    /// reverb on the first processor and then on the second one. The parts are the whole block, the
    /// tracks of the first processor, those of the second one, the reverb, and the wait of the first
    /// processor.
    ///
    /// The following values belong to the songs whose tracks and reverb change the processor in every
    /// block. First comes the number of these blocks that differ from those of one processor,
    /// which the other number also counts. Then come three values for each track on the first
    /// processor, and for each one on the second. The mean and the largest time follow that the
    /// demo song takes before its tracks can start, and the mean times of the same number of
    /// reads from 4 KiB and from 64 KiB of RAM. Last come three values for the whole block of each
    /// song with the fixed division, three with the division by the patches, and then the
    /// number of that division for each song. The next three belong to the demo song again: the
    /// number of its block with the largest time, the largest time after the first 16 blocks, and
    /// the number of that block.
    ///
    /// The last ones belong to the songs that only compare two divisions: for each song three
    /// values for the whole block with the fixed division and three with the one by the patches, and
    /// then the number of the latter for each song.
    pub(in crate::app) fn take_report(&mut self, report: LoadReport) -> LoadReport {
        let number = self.next_report;
        self.next_report = (number + 1) % REPORTS;
        pack(report, self.rounds, number, |place| {
            self.results.value(place)
        })
    }

    fn time_one(&mut self, session: &mut Session, (song, played): (usize, PlayedSong), block: u32) {
        let clock = self.clock;
        let (mut start, mut stages, mut ticks, mut digest) = (0, 0, 0, 0);
        let mut note = |event| match event {
            Event::BlockStart => start = clock.now(),
            Event::StageEnd(_) => {
                stages += 1;
                if stages == STAGES {
                    ticks = clock.since(start);
                }
            }
            Event::Result(value) => digest = value,
            Event::CallEnd(_) => {}
        };
        self.player
            .play_block(played, sequencer(session), block, &mut note);
        let block = block as usize;
        self.results.add(song, block, 0, ticks);
        if let Some(place) = self.results.digests.get_mut(block) {
            *place = digest;
        }
    }

    /// Times a block whose tracks both processors render and whose mixer the second one runs
    /// afterwards. Returns whether the second processor finished.
    fn time_split(
        &mut self,
        session: &mut Session,
        (song, played): (usize, PlayedSong),
        block: u32,
        cores: &mut impl for<'job> Cores<Job<'job>>,
    ) -> bool {
        let clock = self.clock;
        let now = &mut || clock.now();
        let sequencer = sequencer(session);
        let times = self
            .player
            .play_split_block(played, sequencer, block, cores, now);
        let Some(times) = times else {
            return false;
        };
        let parts = [times.total, times.here, times.there, times.mix];
        for (part, ticks) in (1..).zip(parts) {
            self.results.add(song, block as usize, part, ticks);
        }
        self.check(block as usize, times.digest);
        true
    }

    /// Times a block with the tracks and the reverb as `way` divides them. Returns whether the
    /// second processor finished.
    fn time_divided(
        &mut self,
        session: &mut Session,
        (song, played): (usize, PlayedSong),
        block: u32,
        way: Way,
        cores: &mut impl for<'job> Cores<Job<'job>>,
    ) -> bool {
        let clock = self.clock;
        let now = &mut || clock.now();
        let sequencer = sequencer(session);
        let division = match way {
            Way::Divided(reverb) => SongPlayer::division_by_instrument(played, reverb),
            Way::Fixed => Division::FIXED,
            Way::Kept => self.results.kept_division(song, played),
            Way::One | Way::Both | Way::Moving => moving_division(self.rounds, block),
        };
        let times = self
            .player
            .play_divided_block(played, sequencer, block, division, cores, now);
        let Some(times) = times else {
            return false;
        };
        let place = block as usize;
        let is_right = self.check(place, times.digest);
        match way {
            Way::Divided(reverb) => self.results.add_divided((song, reverb), place, &times),
            Way::Fixed => self.results.add_whole(song, 0, place, times.total),
            Way::Kept => self.results.add_whole(song, 1, place, times.total),
            Way::One | Way::Both | Way::Moving => {
                self.results.add_tracks(song, place, division, times.tracks);
                self.results.moved_wrong += u32::from(!is_right);
            }
        }
        true
    }

    /// Returns whether a block has the digest that one processor gave it, and counts it if not.
    fn check(&mut self, block: usize, digest: u32) -> bool {
        let is_right = self.results.digests.get(block) == Some(&digest);
        self.results.wrong += u32::from(!is_right);
        is_right
    }

    fn time_pair(&mut self, number: usize, cores: &mut impl for<'job> Cores<Job<'job>>) -> bool {
        let clock = self.clock;
        let Some(beside) = BESIDE.get(number / Probes::SHARED) else {
            return true;
        };
        let work = number % Probes::SHARED;
        let times = self
            .probes
            .run_beside(work, *beside, cores, &mut || clock.now());
        let (Some(sums), Some(times)) = (self.results.pairs.get_mut(number), times) else {
            return false;
        };
        for (sum, value) in sums.iter_mut().zip(times) {
            sum.add(value);
        }
        true
    }

    fn time_alone(&mut self, number: usize, cores: &mut impl for<'job> Cores<Job<'job>>) {
        if self.alone_rounds >= ROUNDS {
            return;
        }
        let clock = self.clock;
        let times = self
            .probes
            .run_beside(number, Beside::Nothing, cores, &mut || clock.now());
        if let (Some([ticks, _]), Some(sum)) = (times, self.results.alone.get_mut(number)) {
            sum.add(ticks);
        }
        if number + 1 == Probes::SHARED {
            self.alone_rounds += 1;
        }
    }
}

/// Returns the division of a block whose tracks and reverb were all on the other processor in
/// the block before. The rounds go through all divisions of the tracks, and the reverb alternates
/// between both of its places on the second one.
fn moving_division(round: u32, block: u32) -> Division {
    /// One of each two opposite divisions. Each track is on either processor in half of them, so
    /// every block has times of it on both.
    const TRACKS_OF_ROUND: [u8; ROUNDS as usize] = [
        0b0000, 0b1110, 0b1101, 0b1011, 0b1000, 0b0011, 0b0101, 0b0110,
    ];

    let is_flipped = !block.is_multiple_of(2);
    let tracks = TRACKS_OF_ROUND.get(round as usize).copied().unwrap_or(0);
    let are_second = from_fn(|track| (tracks >> track & 1 == 1) != is_flipped);
    let reverb = match (is_flipped, (round + block / 2).is_multiple_of(2)) {
        (false, _) => ReverbPlace::First,
        (true, false) => ReverbPlace::Second,
        (true, true) => ReverbPlace::SecondBesideSum,
    };
    Division::new(are_second, reverb)
}

fn played(song: usize) -> Option<PlayedSong> {
    PLAYED.iter().chain(&COMPARED).nth(song).copied()
}

/// Returns the step after a block. Each song is played by one processor, and then by both in
/// six ways, or in two if it only compares divisions.
const fn after_block(song: usize, way: Way, block: u32) -> Step {
    if block + 1 < SongPlayer::BLOCKS {
        return Step::Block(song, way, block + 1);
    }
    let is_compared = song >= SONGS;
    let next = match way {
        Way::One if is_compared => Way::Fixed,
        Way::One => Way::Both,
        Way::Both => Way::Divided(ReverbPlace::First),
        Way::Divided(ReverbPlace::First) => Way::Divided(ReverbPlace::Second),
        Way::Divided(_) => Way::Fixed,
        Way::Fixed => Way::Kept,
        Way::Kept if !is_compared => Way::Moving,
        Way::Kept | Way::Moving if song + 1 < ALL_SONGS => {
            return Step::Start(song + 1, Way::One);
        }
        Way::Kept | Way::Moving => return Step::Reads,
    };
    Step::Start(song, next)
}
