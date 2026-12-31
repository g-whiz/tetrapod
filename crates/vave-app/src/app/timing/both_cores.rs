use core::fmt;

use static_cell::ConstStaticCell;
use vave_demo::Sound;
use vave_engine::Cores;
use vave_kernels::{Beside, DividedTimes, Event, Job, PlayedSong, Probes, ReverbPlace, SongPlayer};
use vave_recovery::LoadReport;
use vave_ui::Session;

use super::{BLOCKS, PER_REPORT, SONGS, STAGES, Sum, Times, pack, renew, sequencer, set_up};
use crate::{BothCores, clock::Clock};

/// The time of a block on one processor, that on both, the share of each one, and the mixer.
const PARTS: usize = 5;
/// The time of a block that is divided as in the firmware, the first processor's tracks, those
/// of the second one, the reverb, and the wait of the first one.
const DIVIDED_PARTS: usize = 5;
const BESIDE: [Beside; 4] = [Beside::Nothing, Beside::Ram, Beside::Same, Beside::Other];
const PAIRS: usize = BESIDE.len() * Probes::SHARED;
const ROUNDS: u32 = 20;

const PAIR_VALUES: usize = SONGS * PARTS * 3;
const ALONE_VALUES: usize = PAIR_VALUES + PAIRS * 2;
const WRONG_VALUE: usize = ALONE_VALUES + Probes::SHARED;
const DIVIDED_VALUES: usize = WRONG_VALUE + 1;
const VALUES: usize = DIVIDED_VALUES + SONGS * 2 * DIVIDED_PARTS * 3;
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
}

impl Results {
    const NONE: Self = Self {
        songs: [const { [Times::NONE; PARTS] }; SONGS],
        divided: [const { [const { [Times::NONE; DIVIDED_PARTS] }; 2] }; SONGS],
        digests: [0; BLOCKS],
        pairs: [[Sum::NONE; 2]; PAIRS],
        alone: [Sum::NONE; _],
        wrong: 0,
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
    /// Both, with the tracks and the reverb where the firmware has them, or with the reverb
    /// on the first processor.
    Divided(ReverbPlace),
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
    /// Sets the measurement up. Returns nothing when this program has already set one up.
    #[inline(never)]
    pub(in crate::app) fn start(sound: &mut Option<Sound>, clock: Clock) -> Option<Self> {
        let (player, probes) = set_up(sound)?;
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
                if let Some(played) = PlayedSong::ALL.get(song) {
                    renew(session);
                    self.player.start(*played, sequencer(session));
                }
                Some(Step::Block(song, way, 0))
            }
            Step::Block(song, way, block) => {
                let is_timed = PlayedSong::ALL.get(song).is_none_or(|played| {
                    let song = (song, *played);
                    let reverb = match way {
                        Way::One => {
                            self.time_one(session, song, block);
                            return true;
                        }
                        Way::Both => None,
                        Way::Divided(reverb) => Some(reverb),
                    };
                    self.time_both(session, song, block, reverb, cores)
                });
                is_timed.then(|| after_block(song, way, block))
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
    /// The last values belong to the songs with the tracks where the firmware has them, first
    /// with the reverb on the first processor and then on the second one. The parts are the
    /// whole block, the tracks of the first processor, those of the second one, the reverb, and
    /// the wait of the first processor.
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

    /// Times a block on both processors, with the tracks and the reverb as in the firmware if
    /// `reverb` gives a place. Returns whether the second processor finished.
    fn time_both(
        &mut self,
        session: &mut Session,
        (song, played): (usize, PlayedSong),
        block: u32,
        reverb: Option<ReverbPlace>,
        cores: &mut impl for<'job> Cores<Job<'job>>,
    ) -> bool {
        let clock = self.clock;
        let now = &mut || clock.now();
        let sequencer = sequencer(session);
        let results = &mut *self.results;
        let place = block as usize;
        let digest = if let Some(reverb) = reverb {
            let times = self
                .player
                .play_divided_block(played, sequencer, block, reverb, cores, now);
            times.map(|times| {
                results.add_divided((song, reverb), place, &times);
                times.digest
            })
        } else {
            let times = self
                .player
                .play_split_block(played, sequencer, block, cores, now);
            times.map(|times| {
                let parts = [times.total, times.here, times.there, times.mix];
                for (part, ticks) in (1..).zip(parts) {
                    results.add(song, place, part, ticks);
                }
                times.digest
            })
        };
        let Some(digest) = digest else {
            return false;
        };
        if results.digests.get(place) != Some(&digest) {
            results.wrong += 1;
        }
        true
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

/// Returns the step after a block. Each song is played by one processor, and then by both in
/// three ways.
const fn after_block(song: usize, way: Way, block: u32) -> Step {
    if block + 1 < SongPlayer::BLOCKS {
        return Step::Block(song, way, block + 1);
    }
    match way {
        Way::One => Step::Start(song, Way::Both),
        Way::Both => Step::Start(song, Way::Divided(ReverbPlace::First)),
        Way::Divided(ReverbPlace::First) => Step::Start(song, Way::Divided(ReverbPlace::Second)),
        Way::Divided(ReverbPlace::Second) if song + 1 < SONGS => Step::Start(song + 1, Way::One),
        Way::Divided(ReverbPlace::Second) => Step::Pair(0),
    }
}
