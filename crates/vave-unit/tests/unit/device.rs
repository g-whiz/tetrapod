//! A simulated unit that takes every decision of the recovery core from the real
//! `Supervisor`, with the watchdog, the resets, and the test commands around it.

extern crate alloc;

use alloc::rc::Rc;
use core::cell::RefCell;

use vave_recovery::{
    Bridge, FailingStarts, Parameters, Path, Progress, Reason, Record, StartDecision, Supervisor,
    TICKS_PER_MS, TestCommand,
};

use crate::fake::{Fake, KEEP_ALIVE, STATUS_REQUEST, TEST_STATUS, World};

const STEP_MS: u32 = 5;
const WATCHDOG_MS: u32 = 8000;
const START_MS: u32 = 1000;
const ROM_START_MS: u64 = 2000;
const POWER_ON: u8 = 1;
const WATCHDOG: u8 = 1 << 2;

#[derive(Clone, Copy, Debug)]
enum MainLoop {
    Runs,
    Stopped,
    HeldUntil(u32),
}

/// What runs on the unit.
#[derive(Debug)]
enum State {
    Firmware(Box<Supervisor>, MainLoop),
    /// Interrupts are masked, so the core does not run either.
    Masked,
    /// Off, in download mode, or before the start of the firmware.
    Nothing,
}

#[derive(Debug)]
pub(crate) struct Device {
    now: u32,
    started: u32,
    fed: u32,
    state: State,
    record: Option<Record>,
    failing_starts: u32,
    progress: Progress,
}

type Shared = Rc<RefCell<Device>>;

/// Returns a computer with a unit that was switched on `uptime_ms` ago and has
/// not exchanged a keep-alive message yet.
pub(crate) fn switched_on_before(uptime_ms: u32) -> Fake {
    unit_switched_on_before(uptime_ms).0
}

/// Returns the unit too, for a person who switches it off and on.
pub(crate) fn unit_switched_on_before(uptime_ms: u32) -> (Fake, Switch) {
    let device = Rc::new(RefCell::new(Device {
        now: 0,
        started: 0,
        fed: 0,
        state: State::Nothing,
        record: None,
        failing_starts: 0,
        progress: Progress::default(),
    }));
    let unit = Rc::clone(&device);
    let fake = Fake::new("vave-breaker", move |world, message| {
        receive(&unit, world, message);
    });
    let mut world = fake.world();
    start(&device, &mut world, POWER_ON);
    while device.borrow().now < uptime_ms {
        step(&device, &mut world);
    }
    let switch = Switch(Rc::clone(&device));
    run_on(&mut world, device);
    drop(world);
    (fake, switch)
}

/// What a person can do to the unit. Its RAM keeps the boot record.
#[derive(Clone, Debug)]
pub(crate) struct Switch(Shared);

impl Switch {
    pub(crate) fn off(&self, world: &mut World) {
        self.0.borrow_mut().state = State::Nothing;
        world.names.clear();
        world.downloads.clear();
    }

    pub(crate) fn on(&self, world: &mut World) {
        start(&self.0, world, POWER_ON);
    }

    /// Lets M-Bootloader enter download mode, so nothing of the firmware runs.
    pub(crate) fn on_with_rec(world: &mut World) {
        world.after(ROM_START_MS, |world| world.downloads = vec!["1-1 9"]);
    }

    /// Returns the reason and the count in the boot record.
    pub(crate) fn record(&self) -> Option<(u32, u32)> {
        let record = self.0.borrow().record;
        record.map(|record| (record.reason(), record.count()))
    }
}

fn run_on(world: &mut World, device: Shared) {
    world.after(u64::from(STEP_MS), move |world| {
        step(&device, world);
        run_on(world, device);
    });
}

fn start(device: &Shared, world: &mut World, reset_cause: u8) {
    let mut unit = device.borrow_mut();
    unit.started = unit.now;
    unit.fed = unit.now;
    match StartDecision::new(unit.record, reset_cause) {
        StartDecision::Run(record) => {
            unit.record = Some(record);
            if unit.failing_starts > 0 {
                unit.failing_starts -= 1;
                unit.state = State::Masked;
            } else {
                let parameters = Parameters::new(300, 30).with_exchange_before_clearing();
                unit.state = State::Firmware(
                    Box::new(Supervisor::new(parameters, record, reset_cause, 1)),
                    MainLoop::Runs,
                );
                world.names = vec!["vave-breaker"];
            }
        }
        StartDecision::EnterDownloadMode(reason) => enter_download_mode(&mut unit, world, reason),
    }
}

fn enter_download_mode(unit: &mut Device, world: &mut World, reason: Reason) {
    unit.record = Some(Record::entering_download_mode(reason));
    unit.state = State::Nothing;
    world.names.clear();
    world.after(ROM_START_MS, |world| world.downloads = vec!["1-1 9"]);
}

fn step(device: &Shared, world: &mut World) {
    let mut unit = device.borrow_mut();
    unit.now += STEP_MS;
    let now = unit.now;
    let unit = &mut *unit;
    let mut entered = None;
    match &mut unit.state {
        State::Nothing => return,
        State::Masked => {}
        State::Firmware(supervisor, main_loop) => {
            if matches!(main_loop, MainLoop::HeldUntil(end) if now >= *end) {
                *main_loop = MainLoop::Runs;
            }
            if matches!(main_loop, MainLoop::Runs) {
                unit.progress.report(Path::MainLoop);
            }
            unit.progress.report(Path::Audio);
            unit.progress.report(Path::Usb);
            let ticks = now.wrapping_mul(TICKS_PER_MS);
            let duties = supervisor.tick(ticks, unit.progress.take(), Bridge::Idle);
            if duties.record.is_some() {
                unit.record = duties.record;
            }
            if duties.feed {
                unit.fed = now;
            }
            entered = duties.enter_download_mode;
        }
    }
    if let Some(reason) = entered {
        enter_download_mode(unit, world, reason);
    } else if now - unit.fed >= WATCHDOG_MS {
        unit.state = State::Nothing;
        world.names.clear();
        let device = Rc::clone(device);
        world.after(u64::from(START_MS), move |world| {
            start(&device, world, WATCHDOG);
        });
    }
}

fn receive(device: &Shared, world: &mut World, message: &[u8]) {
    let mut unit = device.borrow_mut();
    let unit = &mut *unit;
    let State::Firmware(supervisor, main_loop) = &mut unit.state else {
        return;
    };
    let mut reason = None;
    for byte in message {
        reason = reason.or(supervisor.receive(*byte));
    }
    if let Some(answer) = supervisor.answer() {
        assert_eq!(message, KEEP_ALIVE);
        supervisor.note_answer_sent();
        world.answer_after(3, &answer);
    }
    if let Some(reason) = reason {
        return enter_download_mode(unit, world, reason);
    }
    if !matches!(main_loop, MainLoop::Runs) {
        return;
    }
    if message == STATUS_REQUEST {
        world.answer_after(3, &status((unit.now - unit.started) / 1000));
        return;
    }
    let command = message.try_into().ok().and_then(TestCommand::from_message);
    match command {
        Some(TestCommand::StopMainLoop) => *main_loop = MainLoop::Stopped,
        Some(TestCommand::HoldMainLoop) => {
            *main_loop = MainLoop::HeldUntil(unit.now + TestCommand::HOLD_SECONDS * 1000);
        }
        Some(TestCommand::FailStartsStopped) if unit.record.map(Record::count) == Some(0) => {
            unit.failing_starts = FailingStarts::MAX_STARTS;
            unit.state = State::Masked;
        }
        _ => {}
    }
}

fn status(uptime_s: u32) -> [u8; 44] {
    let mut answer = TEST_STATUS;
    for (byte, shift) in answer[12..15].iter_mut().zip([14, 7, 0]) {
        *byte = u8::try_from(uptime_s >> shift & 0x7f).expect("seven bits fit");
    }
    answer
}
