use vave_demo::{Breaks, ComputedBreaks, Dividing, Frame, Job, Memory, Sound};
use vave_engine::{BlockCosts, Cores, Division, OneCore, ReverbPlace, overload::patch_cost};
use vave_mod::SlotIndex;
use vave_seq::{ClipIndex, Command, Launch, TRACKS, TrackIndex};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Session, Time};

use crate::{mixer_key, peak, press, tap};

const BLOCK: usize = 128;

/// The demo song with a throw of each track to the reverb.
struct Stage {
    sound: Sound,
    /// How it divides the blocks, unless a new sound decides.
    dividing: Option<Dividing>,
    session: Box<Session>,
    interface: Interface,
}

impl Stage {
    fn new() -> Self {
        let mut session = Box::new(Session::new());
        let memory = Box::leak(Box::new(Memory::new()));
        let breaks = Breaks::Computed(Box::leak(Box::new(ComputedBreaks::new())));
        let (sound, filled) = Sound::with_demo(memory, breaks, &mut session);
        filled.unwrap();
        for track in TrackIndex::all() {
            let launch = Launch::Start(ClipIndex::new(0).unwrap());
            session.command(Command::Launch(track, launch));
        }
        session.command(Command::Start);
        let mut stage = Self {
            sound,
            dividing: None,
            session,
            interface: Interface::new(),
        };
        let mut send = |event| stage.send(event);
        press(&mut send, Key::black(1).unwrap());
        for track in 0..4 {
            send(Event::Press(Control::Key(mixer_key(track, 3))));
        }
        stage
    }

    fn send(&mut self, event: Event) {
        let now = Time::from_millis(0);
        self.interface.handle(event, &mut self.session, now);
    }

    fn render(&mut self, cores: &mut impl for<'a> Cores<Job<'a>>) -> [Frame; BLOCK] {
        let mut frames = [[0; 2]; BLOCK];
        let (sound, session) = (&mut self.sound, &mut self.session);
        match self.dividing {
            None => sound.render_on(cores, session, &mut frames),
            Some(dividing) => sound.render_divided(dividing, cores, session, &mut frames),
        }
        assert!(!self.sound.take_refusal());
        frames
    }

    /// Does in some blocks what a performer does: another clip, a sound, and a level.
    fn perform(&mut self, block: usize) {
        match block % 60 {
            20 => {
                let track = TrackIndex::new(u8::try_from(block / 60 % TRACKS).unwrap()).unwrap();
                let launch = Launch::Start(ClipIndex::new(1).unwrap());
                self.session.command(Command::Launch(track, launch));
            }
            40 => {
                let mut send = |event| self.send(event);
                tap(&mut send, Button::Edit);
                send(Event::Turn(Knob::One, 3));
            }
            50 => self.send(Event::Turn(Knob::Two, -2)),
            _ => {}
        }
    }
}

/// Runs the job before or after the work of the first processor, and counts the jobs.
struct Order {
    is_job_first: bool,
    jobs: usize,
}

impl Cores<Job<'_>> for Order {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_>) -> bool {
        self.jobs += 1;
        if self.is_job_first {
            there.run();
            here();
        } else {
            here();
            there.run();
        }
        true
    }
}

/// Loses the second processor in one job, which it has not begun or has done without telling.
struct Losing {
    jobs_before: usize,
    has_run: bool,
    is_lost: bool,
}

impl Cores<Job<'_>> for Losing {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_>) -> bool {
        assert!(!self.is_lost, "a lost processor is asked again");
        self.is_lost = self.jobs_before == 0;
        self.jobs_before = self.jobs_before.saturating_sub(1);
        here();
        if !self.is_lost || self.has_run {
            there.run();
        }
        !self.is_lost
    }
}

fn division(number: usize) -> Division {
    Division::from_number(u8::try_from(number).unwrap()).unwrap()
}

fn all() -> impl Iterator<Item = Division> {
    (0..usize::from(Division::COUNT)).map(division)
}

/// Returns the number of jobs in each block with a division.
fn jobs(division: Division) -> usize {
    let is_beside = division.reverb() == ReverbPlace::SecondBesideSum;
    let has_tracks = division.are_second().contains(&true);
    usize::from(has_tracks || division.reverb() == ReverbPlace::Second) + usize::from(is_beside)
}

#[test]
fn another_division_in_each_block_changes_no_bit_while_the_song_changes() {
    for is_job_first in [false, true] {
        let (mut one, mut both) = (Stage::new(), Stage::new());
        let mut cores = Order {
            is_job_first,
            jobs: 0,
        };
        let mut expected_jobs = 0;
        let mut loudest = 0;
        for block in 0..480 {
            one.perform(block);
            both.perform(block);
            let division = division(block * 17 % 48);
            both.dividing = Some(Dividing::Always(division));
            expected_jobs += jobs(division);
            let expected = one.render(&mut OneCore);
            assert!(both.render(&mut cores) == expected, "block {block}");
            loudest = loudest.max(peak(&expected));
        }
        assert_eq!(cores.jobs, expected_jobs);
        assert!(loudest > 1 << 16);
        assert!(!both.sound.is_alone());
    }
}

#[test]
fn a_division_by_the_patches_changes_no_bit_while_the_song_changes() {
    let (mut one, mut both) = (Stage::new(), Stage::new());
    both.dividing = Some(Dividing::ByPatches);
    let mut cores = Order {
        is_job_first: true,
        jobs: 0,
    };
    for block in 0..240 {
        one.perform(block);
        both.perform(block);
        let expected = one.render(&mut OneCore);
        assert!(both.render(&mut cores) == expected, "block {block}");
    }
    assert!(cores.jobs > 0);
}

/// Which tracks the second processor had shows when it is lost.
#[test]
fn a_division_by_the_patches_follows_a_change_of_a_patch() {
    let divide = |is_changed| {
        let mut stage = Stage::new();
        stage.dividing = Some(Dividing::ByPatches);
        let mut cores = Order {
            is_job_first: false,
            jobs: 0,
        };
        for block in 0..10 {
            if block == 5 && is_changed {
                let mut send = |event| stage.send(event);
                tap(&mut send, Button::Home);
                send(Event::Turn(Knob::Select, 3));
                (0..2).for_each(|_| tap(&mut send, Button::Edit));
                (0..5).for_each(|_| tap(&mut send, Button::OctaveUp));
                send(Event::Turn(Knob::One, -1));
            }
            let _: [Frame; BLOCK] = stage.render(&mut cores);
        }
        let patches = stage.sound.patches().each_ref();
        let costs = patches.map(|patch| patch_cost(patch, stage.session.chops()));
        let best = Division::best(&BlockCosts::of_tracks(costs));
        let _: [Frame; BLOCK] = stage.render(&mut Losing {
            jobs_before: 0,
            has_run: false,
            is_lost: false,
        });
        let lost: Vec<_> = stage.sound.lost_tracks().collect();
        for (track, is_second) in TrackIndex::all().zip(best.are_second()) {
            assert!(!is_second || lost.contains(&track), "{best:?}, {lost:?}");
        }
        best
    };
    assert_ne!(divide(false), divide(true));
}

/// The jobs of a new sound are those of the fixed division: one for each block, which has the
/// last two tracks.
#[test]
fn a_new_sound_never_moves_a_track() {
    let mut stage = Stage::new();
    let mut cores = Order {
        is_job_first: false,
        jobs: 0,
    };
    for _ in 0..8 {
        let _: [Frame; BLOCK] = stage.render(&mut cores);
    }
    assert_eq!(cores.jobs, 8);
    let _: [Frame; BLOCK] = stage.render(&mut Losing {
        jobs_before: 0,
        has_run: false,
        is_lost: false,
    });
    let lost: Vec<u8> = stage.sound.lost_tracks().map(TrackIndex::number).collect();
    assert_eq!(lost, [2, 3]);
}

/// Loses the processor in a job of the block 40, and compares the output with that of a
/// processor that has done the job without telling. Both are equal only if nothing reads what
/// was lost.
#[track_caller]
fn assert_nothing_reads_what_a_loss_leaves(reverb: ReverbPlace, job: usize) {
    const BEFORE: usize = 40;
    const AFTER: usize = 20;
    for division in all().filter(|division| division.reverb() == reverb) {
        if job < jobs(division) {
            let render = |has_run| {
                let mut stage = Stage::new();
                stage.dividing = Some(Dividing::Always(division));
                let mut cores = Losing {
                    jobs_before: BEFORE * jobs(division) + job,
                    has_run,
                    is_lost: false,
                };
                let blocks = (0..BEFORE + AFTER).map(|_| stage.render(&mut cores));
                let frames = blocks.collect::<Vec<_>>().concat();
                assert!(stage.sound.is_alone());
                (stage, frames)
            };
            let (stage, frames) = render(false);
            assert!(render(true).1 == frames, "{division:?}, job {job}");
            assert!(peak(&frames[BEFORE * BLOCK..]) > 1 << 12, "{division:?}");

            let is_reverb_alone = job == 1 || !division.are_second().contains(&true);
            let mut expected = if is_reverb_alone {
                [false; TRACKS]
            } else {
                division.are_second()
            };
            for track in (0..TRACKS).rev() {
                if expected.iter().filter(|is_lost| !**is_lost).count() > 2 {
                    expected[track] = true;
                }
            }
            let lost: Vec<_> = stage.sound.lost_tracks().collect();
            for (track, is_lost) in TrackIndex::all().zip(expected) {
                assert_eq!(lost.contains(&track), is_lost, "{division:?}, job {job}");
                let has_position = SlotIndex::all()
                    .any(|slot| stage.session.modulator_position(track, slot).is_some());
                assert_eq!(has_position, !is_lost, "{division:?}, job {job}");
            }
        }
    }
}

#[test]
fn nothing_reads_what_a_loss_leaves_with_the_reverb_on_the_first_processor() {
    assert_nothing_reads_what_a_loss_leaves(ReverbPlace::First, 0);
}

#[test]
fn nothing_reads_what_a_loss_leaves_with_the_reverb_on_the_second_processor() {
    assert_nothing_reads_what_a_loss_leaves(ReverbPlace::Second, 0);
}

#[test]
fn nothing_reads_what_a_loss_leaves_in_the_first_job_with_the_reverb_beside_the_sum() {
    assert_nothing_reads_what_a_loss_leaves(ReverbPlace::SecondBesideSum, 0);
}

#[test]
fn nothing_reads_what_a_loss_leaves_in_the_second_job_with_the_reverb_beside_the_sum() {
    assert_nothing_reads_what_a_loss_leaves(ReverbPlace::SecondBesideSum, 1);
}

/// The processor is lost with four tracks, so only the reverb of the last blocks and the
/// repeats of the delay are left, or only the repeats.
#[test]
fn a_reverb_that_was_not_lent_rings_on() {
    let render = |reverb| {
        let mut stage = Stage::new();
        let division = Division::new([true; TRACKS], reverb);
        stage.dividing = Some(Dividing::Always(division));
        let mut cores = Losing {
            jobs_before: 180 * jobs(division),
            has_run: false,
            is_lost: false,
        };
        let blocks = (0..200).map(|_| stage.render(&mut cores));
        blocks.collect::<Vec<_>>().concat().split_off(180 * BLOCK)
    };
    let [first, second, beside] = ReverbPlace::ALL.map(render);
    assert!(first == beside, "the first processor renders it alone");
    assert!(first != second, "the lost one had it");
}
