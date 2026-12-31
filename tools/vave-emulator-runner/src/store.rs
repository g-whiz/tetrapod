extern crate alloc;

use alloc::collections::BTreeMap;
use core::{cmp::Reverse, error::Error, fmt};

use fm1_core::Bus as _;
use vave_hal::{
    Refusal,
    simulated::{CHIP_BYTES, Command, ERASE_REQUEST, Extent, FlashPort, PROGRAM_REQUEST, Variant},
    store_range::{Unit, address},
};
use vave_store_check::{
    ANSWER, AUDIO_STOPS, Answer, Command as Request, DETAIL, FACTS, FEED_STOPS, FLAGS, LARGE,
    MAILBOX, SOUNDS, USB_STOPS,
};

use crate::{
    block::names_feature,
    board::{Board, Call, Stop},
    bus::{AUDIO_MEMORY, COPY_CONTROL, DOWNLOAD_MODE, FLASH_CONTROL},
    cpu1::{CPU1_CONTROL, EXCEPTION_VECTOR},
    flash_sector,
    jumps::{
        Early, Jumps, Purpose, SPI_ENABLE, Start, Wrong, all_targets, few_targets, try_in_threads,
    },
    machine::{FLASH_WINDOW, describe_log},
    saving,
    store_board::{
        APPLICATION_AREA_END, BYTE_IS_SENT, CACHE, Checked, FLASH_BASE, OLD_DATA, Scenario,
        SpiFault, StoreBoard, Use, VARIANT, WrongControl, chip, ensure, index, size_of_image,
        store_places,
    },
};

const MHZ: u32 = 240;
const INSTRUCTIONS_PER_STEP: u32 = 2_000;
/// More instructions than any request takes.
const MOST_INSTRUCTIONS: u32 = 60_000_000;

const HOLDS_CPU1: u32 = 1 << 1;

/// Why the image that saves projects fails its check.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreError {
    scenario: String,
    reason: String,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.scenario, self.reason)
    }
}

impl Error for StoreError {}

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Answer(Answer, u32),
    Reset,
}

const DONE: End = End::Answer(Answer::Done, 0);

const fn refused(refusal: Refusal) -> End {
    End::Answer(Answer::Refused, refusal as u32)
}

const fn save(slot: u8, letter: u8, is_large: bool) -> Request {
    Request::Save {
        slot,
        letter,
        is_large,
    }
}

const fn loaded(letter: u8, is_large: bool) -> End {
    let large = if is_large { LARGE << 8 } else { 0 };
    End::Answer(Answer::Done, letter as u32 | large)
}

struct Saver {
    image: Vec<u8>,
    board: Board,
    first: Vec<u8>,
}

impl Saver {
    /// Switches a unit on whose flash holds `memory`, and stops before its first instruction.
    fn power_on(image: &[u8], memory: Vec<u8>, port: FlashPort) -> Self {
        let first = memory.clone();
        let mut store = StoreBoard::new(FACTS, Use::Saves, port, memory);
        store.fixed.insert(CPU1_CONTROL, HOLDS_CPU1);
        Self {
            image: image.to_vec(),
            board: Board::power_on_with_store(image, MHZ, store),
            first,
        }
    }

    /// Switches a unit on whose flash holds `memory`, after a change, and waits until the image
    /// has looked at the store.
    fn start(
        image: &[u8],
        memory: Vec<u8>,
        port: FlashPort,
        change: impl FnOnce(&mut Board),
    ) -> Checked<(Self, End)> {
        let mut unit = Self::power_on(image, memory, port);
        change(&mut unit.board);
        let end = unit.await_answer()?;
        Ok((unit, end))
    }

    fn new(image: &[u8]) -> Checked<Self> {
        let port = FlashPort::new(VARIANT, FACTS.status);
        let (unit, end) = Self::start(image, chip(image, size_of_image(image)), port, |_| ())?;
        ensure(end == DONE, || format!("the start ended with {end:?}"))?;
        Ok(unit)
    }

    fn store(&mut self) -> Checked<&mut StoreBoard> {
        self.board.bus().store_board()
    }

    /// Switches the power off, after a part of an operation that was cut, and on again.
    fn restart(mut self, extent: Extent) -> Checked<Self> {
        let now = self.board.soc().periph.cycles;
        let (port, memory) = self.store()?.lose_power(now, VARIANT, extent);
        let (unit, end) = Self::start(&self.image, memory, port, |_| ())?;
        ensure(end == DONE, || format!("a restart ended with {end:?}"))?;
        Ok(unit)
    }

    /// Resets the cores right after the operation that was cut has begun, and starts the image
    /// again when the chip has finished, because a start takes longer than that.
    fn restart_cores(mut self) -> Checked<Self> {
        let cut = self.store()?.cut.take();
        let (mut port, mut memory, _) = cut.ok_or_else(|| "nothing was cut".to_owned())?;
        port.settle(u64::MAX, &mut memory);
        port.reset_processor();
        let (unit, end) = Self::start(&self.image, memory, port, |_| ())?;
        ensure(end == DONE, || {
            format!("a start after a reset ended with {end:?}")
        })?;
        Ok(unit)
    }

    fn word(&mut self, address: u32) -> u32 {
        self.board.bus().soc.read32(address)
    }

    fn set_word(&mut self, address: u32, value: u32) {
        self.board.bus().soc.write32(address, value);
    }

    /// Runs until the image has answered or reset the cores.
    fn await_answer(&mut self) -> Checked<End> {
        for _ in 0..MOST_INSTRUCTIONS / INSTRUCTIONS_PER_STEP {
            let answer = self.word(ANSWER);
            if answer != 0 && self.word(MAILBOX) == 0 {
                let detail = self.word(DETAIL);
                let answer = Answer::from_word(answer);
                let answer = answer.ok_or_else(|| "the image gives no answer".to_owned())?;
                return Ok(End::Answer(answer, detail));
            }
            match self.board.run(INSTRUCTIONS_PER_STEP)? {
                Stop::Budget | Stop::Waited => {}
                Stop::CoreReset {
                    state,
                    interrupts_enabled,
                } => {
                    ensure(!interrupts_enabled, || {
                        "interrupts are enabled at the reset".to_owned()
                    })?;
                    ensure(state.text != *DOWNLOAD_MODE, || {
                        "the reset asks for download mode".to_owned()
                    })?;
                    return Ok(End::Reset);
                }
                Stop::ResetDue => return Err("the chip is reset".to_owned()),
            }
            let log = &self.board.soc().console;
            ensure(log.is_empty(), || describe_log(log))?;
        }
        Err(format!("no answer within {MOST_INSTRUCTIONS} instructions"))
    }

    /// Lets the image run for some milliseconds without a request.
    fn pass(&mut self, millis: u64) -> Checked {
        let end = self.board.soc().periph.ms() + millis;
        while self.board.soc().periph.ms() < end {
            self.board.run(INSTRUCTIONS_PER_STEP)?;
        }
        Ok(())
    }

    fn begin(&mut self, request: Request) {
        self.set_word(ANSWER, 0);
        self.set_word(MAILBOX, request.to_word());
    }

    /// Gives the image a request and checks everything that holds after each one.
    fn ask(&mut self, request: Request) -> Checked<(End, Vec<Command>)> {
        self.begin(request);
        let end = self.await_answer()?;
        let log = self.check(end)?;
        Ok((end, log))
    }

    fn check(&mut self, end: End) -> Checked<Vec<Command>> {
        let log = self.store()?.take_log()?;
        if end == End::Reset {
            let store = self.store()?;
            ensure(!store.has_window() || store.wrong_control.is_some(), || {
                "the window is on at the reset".to_owned()
            })?;
        } else {
            let store = self.store()?;
            ensure(store.has_window(), || "the window stays off".to_owned())?;
            for address in store.ram_code.clone().step_by(4) {
                let word = self.word(address & !3);
                ensure(word == 0, || {
                    format!("the routine stays in RAM at {address:#010x}")
                })?;
            }
        }
        ensure(!self.board.emulator_flash_has_changed(), || {
            "the emulator has written flash itself".to_owned()
        })?;
        let first = core::mem::take(&mut self.first);
        let memory = &self.store()?.memory;
        let is_same = (0..CHIP_BYTES)
            .filter(|place| !store_places().contains(place))
            .all(|place| memory[place] == first[place]);
        self.first = first;
        ensure(is_same, || "flash outside the store has changed".to_owned())?;
        Ok(log)
    }

    fn expect(&mut self, request: Request, expected: End) -> Checked<Vec<Command>> {
        let (end, log) = self.ask(request)?;
        ensure(end == expected, || {
            format!("{request:?} ended with {end:?}, expected {expected:?}")
        })?;
        Ok(log)
    }
}

fn has_code(log: &[Command], codes: &[u8]) -> bool {
    log.iter().any(|command| codes.contains(&command.code))
}

/// Returns whether the driver has ended the last erase or program of a log: it has taken the
/// permission back, and then read the whole identifier. A refusal of the next one is no fault.
fn has_ended_writes(log: &[Command]) -> bool {
    let last = log
        .iter()
        .rposition(|command| WRITES.contains(&command.code));
    let Some(after) = last.and_then(|last| log.get(last + 1..)) else {
        return true;
    };
    after
        .iter()
        .skip_while(|command| command.code != 0x04)
        .any(|command| (command.code, command.bytes) == (0x9f, 4))
}

const WRITES: [u8; 2] = [0x02, 0x20];
/// The commands that let the chip change something.
const CHANGING_COMMANDS: [u8; 7] = [0x01, 0x02, 0x06, 0x11, 0x20, 0x31, 0x50];

/// Starts with what other firmware has left in the store, and saves there.
fn old_data(image: &[u8]) -> Checked {
    for fill in OLD_DATA {
        let mut memory = chip(image, size_of_image(image));
        fill(&mut memory[store_places()]);
        let port = FlashPort::new(VARIANT, FACTS.status);
        let (mut unit, end) = Saver::start(image, memory.clone(), port, |_| ())?;
        ensure(end == DONE && unit.store()?.memory == memory, || {
            format!("the start ended with {end:?}, or changed the flash")
        })?;
        for slot in 0..4 {
            unit.expect(Request::Load(slot), End::Answer(Answer::Empty, 0))?;
        }
        for slot in 0..4 {
            unit.expect(save(slot, b'A' + slot, slot == 1), DONE)?;
        }
        unit = unit.restart(Extent::Full)?;
        for slot in 0..4 {
            unit.expect(Request::Load(slot), loaded(b'A' + slot, slot == 1))?;
        }
    }
    Ok(())
}

fn saves(image: &[u8]) -> Checked {
    let mut unit = Saver::new(image)?;
    let log = unit.check(DONE)?;
    ensure(
        !log.is_empty() && !has_code(&log, &CHANGING_COMMANDS),
        || "the start does more than read".to_owned(),
    )?;
    for slot in 0..4 {
        unit.expect(save(slot, b'A' + slot, slot % 2 == 1), DONE)?;
    }
    for letter in *b"PQ" {
        unit.expect(save(0, letter, letter == b'P'), DONE)?;
        unit.expect(save(3, letter, letter == b'Q'), DONE)?;
        unit = unit.restart(Extent::Full)?;
        unit.expect(Request::Load(0), loaded(letter, letter == b'P'))?;
        unit.expect(Request::Load(3), loaded(letter, letter == b'Q'))?;
        unit.expect(Request::Load(1), loaded(b'B', true))?;
    }
    unit.expect(Request::Delete(1), DONE)?;
    let status = unit.store()?.port.status();
    ensure(status == FACTS.status, || {
        format!("the status is {status:x?} after a deletion")
    })?;
    unit = unit.restart(Extent::Full)?;
    unit.expect(Request::Load(1), End::Answer(Answer::Empty, 0))?;
    unit.expect(Request::Load(2), loaded(b'C', false))?;
    Ok(())
}

/// A change of the board, and the reason with which the image then refuses.
type Case = (Refusal, fn(&mut Board));

fn with_store(board: &mut Board, change: impl FnOnce(&mut StoreBoard)) {
    if let Some(store) = &mut board.bus().store {
        change(store);
    }
}

fn fix(board: &mut Board, address: u32, value: u32) {
    with_store(board, |store| {
        store.fixed.insert(address, value);
    });
}

fn starts_with_faults(image: &[u8]) -> Checked {
    let cases: [Case; 13] = [
        (Refusal::Timer, |board| {
            with_store(board, |store| store.stopped_timer_reads = 10_050);
        }),
        (Refusal::Controller, |board| fix(board, FLASH_BASE, 0)),
        (Refusal::Controller, |board| {
            fix(board, FLASH_CONTROL, FACTS.control | 0x400);
        }),
        (Refusal::Busy, |board| {
            fix(board, FLASH_CONTROL, FACTS.control | 1 << 31);
        }),
        (Refusal::Busy, |board| fix(board, CACHE, 0)),
        (Refusal::SecondProcessor, |board| {
            fix(board, CPU1_CONTROL, 0);
        }),
        (Refusal::CopyUnit, |board| fix(board, COPY_CONTROL, 0x103)),
        (Refusal::ExceptionEntry, |board| {
            fix(board, EXCEPTION_VECTOR, FLASH_WINDOW + 0x1000);
        }),
        (Refusal::Chip, |board| {
            let identifier = [0x85, 0x60, 0x14];
            let variant = Variant {
                identifier,
                ..VARIANT
            };
            with_store(board, |store| store.port.set_variant(variant));
        }),
        (Refusal::Status, |board| {
            with_store(board, |store| store.port.set_status([0x04, 0x02]));
        }),
        (Refusal::Window, |board| {
            with_store(board, |store| store.ignores_plain_range = true);
        }),
        (Refusal::Bus, |board| {
            with_store(board, |store| store.port.fail_after(Some(0)));
        }),
        (Refusal::Bus, |board| {
            with_store(board, |store| store.port.fail_after(Some(700)));
        }),
    ];
    for (refusal, change) in cases {
        let port = FlashPort::new(VARIANT, FACTS.status);
        let memory = chip(image, size_of_image(image));
        check_refused_start(Saver::start(image, memory, port, change)?, refusal)?;
    }
    let port = FlashPort::new(VARIANT, FACTS.status);
    let memory = chip(image, APPLICATION_AREA_END - 0x3fff);
    let start = Saver::start(image, memory, port, |_| ())?;
    check_refused_start(start, Refusal::Application)
}

fn check_refused_start((mut unit, end): (Saver, End), refusal: Refusal) -> Checked {
    let expected = refused(refusal);
    ensure(end == expected, || {
        format!("the start ended with {end:?}, expected {expected:?}")
    })?;
    let mut log = unit.store()?.take_log()?;
    log.extend(unit.expect(save(0, b'A', false), expected)?);
    log.extend(unit.expect(Request::Delete(0), expected)?);
    ensure(!has_code(&log, &CHANGING_COMMANDS), || {
        format!("a write after the refusal {refusal}")
    })
}

fn refusals(image: &[u8]) -> Checked {
    let flags = [
        (Refusal::Sound, SOUNDS, 20),
        (Refusal::Reports, AUDIO_STOPS, 20),
        (Refusal::Reports, USB_STOPS, 20),
        (Refusal::Reports, FEED_STOPS, 1_100),
    ];
    let words = [
        (Refusal::SecondProcessor, CPU1_CONTROL, 0),
        (Refusal::CopyUnit, COPY_CONTROL, 0x103),
        (
            Refusal::ExceptionEntry,
            EXCEPTION_VECTOR,
            FLASH_WINDOW + 0x1000,
        ),
        (Refusal::Busy, CACHE, 0),
    ];
    let mut unit = Saver::new(image)?;
    unit.expect(save(0, b'A', false), DONE)?;
    let mut expected = Saver::new(image)?;
    expected.expect(save(0, b'A', false), DONE)?;
    let mut letter = b'B';
    let mut check = |unit: &mut Saver, refusal, undo: &dyn Fn(&mut Saver) -> Checked| {
        let log = unit.expect(save(0, letter, false), refused(refusal))?;
        ensure(!has_code(&log, &WRITES), || {
            format!("a write after the refusal {refusal}")
        })?;
        undo(unit)?;
        for unit in [unit, &mut expected] {
            unit.expect(save(0, letter, false), DONE)?;
        }
        letter += 1;
        Ok::<_, String>(())
    };
    for (refusal, flag, millis) in flags {
        unit.set_word(FLAGS, flag);
        unit.pass(millis)?;
        check(&mut unit, refusal, &|unit| {
            unit.set_word(FLAGS, 0);
            unit.pass(20)
        })?;
    }
    for (refusal, address, value) in words {
        let old = unit.store()?.fixed.insert(address, value);
        check(&mut unit, refusal, &|unit| {
            with_store(&mut unit.board, |store| {
                match old {
                    Some(old) => store.fixed.insert(address, old),
                    None => store.fixed.remove(&address),
                };
            });
            Ok(())
        })?;
    }
    let memory = unit.store()?.memory.clone();
    ensure(memory == expected.store()?.memory, || {
        "a refusal has led to another place".to_owned()
    })
}

impl Saver {
    /// Runs until the image calls a routine in RAM, and returns `None` if it answers before.
    fn next_call(&mut self) -> Checked<Option<Call>> {
        let is_in_ram = |pc: u32| pc < FLASH_WINDOW;
        while is_in_ram(self.board.cpu().pc) {
            self.step()?;
        }
        for _ in 0..MOST_INSTRUCTIONS {
            self.step()?;
            if is_in_ram(self.board.cpu().pc) {
                return Ok(Some(self.board.this_call()));
            }
            if self.word(MAILBOX) == 0 {
                return Ok(None);
            }
        }
        Err("no call of a routine".to_owned())
    }

    fn step(&mut self) -> Checked {
        self.board.next_instruction()
    }
}

/// Returns pairs of numbers for a routine: some places with every number of a byte, with single
/// bits, and with others, and the other way round.
pub(crate) fn pairs_of_numbers() -> Vec<(u32, u32)> {
    let few = [0, 3, 4, 5, 63, 64, 255];
    let bits = (0..32).map(|bit| 1 << bit).chain([u32::MAX, 0x0001_0100]);
    let all: Vec<u32> = (0..=255).chain(bits).collect();
    few.iter()
        .flat_map(|few| all.iter().flat_map(move |all| [(*few, *all), (*all, *few)]))
        .collect()
}

fn wrong_numbers(image: &[u8]) -> Checked {
    let mut unit = Saver::new(image)?;
    unit.begin(save(0, b'A', false));
    let mut kinds = Vec::new();
    while kinds.len() < 2 {
        let call = unit.next_call()?;
        let call = call.ok_or_else(|| "the save ended too early".to_owned())?;
        let job = call.registers[0];
        let words = [0, 4, 8].map(|offset| unit.word(job + offset));
        let kind = match words[0] {
            ERASE_REQUEST => Unit::Sector,
            PROGRAM_REQUEST => Unit::Page,
            _ => continue,
        };
        if kinds.contains(&words[0]) {
            continue;
        }
        kinds.push(words[0]);
        unit.store()?.log.clear();
        for (place, number) in pairs_of_numbers() {
            if address(place, kind, number).is_some() {
                continue;
            }
            unit.set_word(job + 4, place);
            unit.set_word(job + 8, number);
            let result = unit.board.call(&call)?;
            ensure(result == Refusal::Address as u32, || {
                format!("the numbers {place} and {number} gave {result}")
            })?;
        }
        let log = unit.store()?.take_log()?;
        ensure(!has_code(&log, &CHANGING_COMMANDS), || {
            "a write with a wrong number".to_owned()
        })?;
        for (offset, word) in [(4, words[1]), (8, words[2])] {
            unit.set_word(job + offset, word);
        }
        let result = unit.board.call(&call)?;
        ensure(result == 0, || format!("the right numbers gave {result}"))?;
    }
    let end = unit.await_answer()?;
    ensure(end == DONE, || format!("the save ended with {end:?}"))
}

/// Changes a bit of the routine while it waits for its next call, and then lets a sound come
/// between the check in flash and the start of the routine. The sound stays in the buffer until
/// the audio path has filled it again.
fn changed_routine(image: &[u8]) -> Checked {
    let mut unit = Saver::new(image)?;
    unit.expect(save(0, b'A', false), DONE)?;
    unit.begin(save(0, b'B', false));
    unit.next_call()?;
    let code = unit.store()?.ram_code.clone();
    while unit.board.cpu().pc < FLASH_WINDOW {
        unit.step()?;
    }
    let middle = u32::midpoint(code.start, code.end) & !3;
    let word = unit.word(middle);
    unit.set_word(middle, word ^ 0x10);
    let end = unit.await_answer()?;
    ensure(end == refused(Refusal::Routine), || {
        format!("a changed routine ended with {end:?}")
    })?;
    let log = unit.check(end)?;
    let writes = log.iter().filter(|command| WRITES.contains(&command.code));
    ensure(writes.count() == 1, || {
        "a changed routine has written".to_owned()
    })?;
    unit.expect(save(0, b'B', false), DONE)?;

    unit.begin(save(0, b'C', false));
    for _ in 0..3 {
        unit.next_call()?;
    }
    let buffer = unit.word(AUDIO_MEMORY);
    unit.set_word(buffer + 0x100, 1);
    let end = unit.await_answer()?;
    ensure(end == refused(Refusal::Sound), || {
        format!("a late sound ended with {end:?}")
    })?;
    unit.check(end)?;
    unit.pass(10)?;
    unit.expect(save(0, b'C', false), DONE)?;
    Ok(())
}

/// Saves a project on a unit with a fault that resets the cores, and starts again without it.
fn check_reset(
    image: &[u8],
    what: &str,
    change: impl FnOnce(&mut StoreBoard),
) -> Checked<Vec<Command>> {
    let mut unit = Saver::new(image)?;
    unit.expect(save(0, b'A', false), DONE)?;
    change(unit.store()?);
    let (end, log) = unit.ask(save(0, b'B', false))?;
    ensure(end == End::Reset, || format!("{what} ended with {end:?}"))?;
    let is_stuck = unit.store()?.port.is_busy(u64::MAX - 1);
    ensure(!is_stuck, || format!("the chip still works after {what}"))?;
    let mut unit = unit.restart(Extent::Full)?;
    let (end, _) = unit.ask(Request::Load(0))?;
    ensure(
        [loaded(b'A', false), loaded(b'B', false)].contains(&end),
        || format!("the project is lost after {what}, {end:?}"),
    )?;
    unit.expect(save(0, b'C', true), DONE)?;
    unit.expect(Request::Load(0), loaded(b'C', true))?;
    Ok(log)
}

fn faults(image: &[u8]) -> Checked {
    let endless = [
        Variant {
            erase_time: None,
            ..VARIANT
        },
        Variant {
            program_time: None,
            ..VARIANT
        },
    ];
    for variant in endless {
        let log = check_reset(image, "an endless operation", |store| {
            store.port.set_variant(variant);
        })?;
        let last: Vec<u8> = log
            .iter()
            .rev()
            .take(2)
            .map(|command| command.code)
            .collect();
        ensure(last == [0x99, 0x66], || {
            format!("the last commands to a busy chip are {last:x?}")
        })?;
    }
    let spi_faults: [(&str, SpiFault); 2] = [
        ("an SPI0 that is off", |control| control & !SPI_ENABLE),
        ("an old end of a byte", |control| control | BYTE_IS_SENT),
    ];
    for (what, fault) in spi_faults {
        let log = check_reset(image, what, |store| store.spi_fault = Some(fault))?;
        ensure(log.iter().all(|command| command.bytes == 0), || {
            format!("the chip gets a byte from {what}: {log:?}")
        })?;
    }
    check_reset(image, "a wrong controller", |store| {
        store.wrong_control = Some(WrongControl {
            bits: 1 << 21,
            reads: u32::MAX,
        });
    })?;
    Ok(())
}

/// Lets the bus fail at bytes from the start of a save on.
fn bus_faults(image: &[u8]) -> Checked {
    let mut resets = 0;
    let mut refusals = 0;
    for bytes in (0..60).chain((60..700).step_by(29)) {
        let mut unit = Saver::new(image)?;
        unit.expect(save(0, b'A', false), DONE)?;
        let store = unit.store()?;
        store.port.fail_after(Some(bytes));
        store.has_bus_fault = true;
        let (end, log) = unit.ask(save(0, b'B', false))?;
        match end {
            End::Reset => resets += 1,
            _ if end == refused(Refusal::Bus) => {
                refusals += 1;
                ensure(has_ended_writes(&log), || {
                    format!("a refusal in the middle of a write, at byte {bytes}: {log:x?}")
                })?;
                unit.store()?.port.fail_after(None);
                let log = unit.expect(save(0, b'B', false), refused(Refusal::Bus))?;
                ensure(log.is_empty(), || "the driver goes on".to_owned())?;
            }
            End::Answer(..) => return Err(format!("a fault at byte {bytes} ended with {end:?}")),
        }
        let mut unit = unit.restart(Extent::Full)?;
        let (end, _) = unit.ask(Request::Load(0))?;
        ensure(
            [loaded(b'A', false), loaded(b'B', false)].contains(&end),
            || format!("the project is lost after a fault at byte {bytes}, {end:?}"),
        )?;
    }
    ensure(resets > 10 && refusals > 3, || {
        format!("{resets} resets and {refusals} refusals")
    })
}

/// Lets the chip answer with the same byte from the start of an erase or a program on, as a bus
/// with a broken line would.
fn wrong_answers(image: &[u8]) -> Checked {
    for (answer, operation) in [0x00, 0x02, 0xff]
        .into_iter()
        .flat_map(|answer| (1..=4).map(move |operation| (answer, operation)))
    {
        let what = format!("the answer {answer:#04x} in write {operation}");
        check_reset(image, &what, |store| {
            let stuck_answer = Some((store.port.operations() + operation, answer));
            store.port.set_variant(Variant {
                stuck_answer,
                ..VARIANT
            });
        })?;
    }
    for answer in [0x00, 0x02, 0xff] {
        let mut unit = Saver::new(image)?;
        unit.store()?.port.set_variant(Variant {
            stuck_answer: Some((0, answer)),
            ..VARIANT
        });
        let log = unit.expect(save(0, b'A', false), refused(Refusal::Chip))?;
        ensure(!has_code(&log, &CHANGING_COMMANDS), || {
            format!("a write to a chip that answers {answer:#04x}")
        })?;
    }
    let mut unit = Saver::new(image)?;
    unit.expect(save(0, b'A', false), DONE)?;
    unit.store()?.port.set_variant(Variant {
        is_worn: true,
        ..VARIANT
    });
    let (end, _) = unit.ask(save(0, b'B', false))?;
    ensure(end != DONE && end != End::Reset, || {
        format!("a save on a chip that changes nothing ended with {end:?}")
    })?;
    let mut unit = unit.restart(Extent::Full)?;
    unit.expect(Request::Load(0), loaded(b'A', false))?;
    Ok(())
}

/// Lets the second processor run from one of the looks at it on.
fn late_second_core(image: &[u8]) -> Checked {
    for looks in 0..6 {
        let mut unit = Saver::new(image)?;
        unit.expect(save(0, b'A', false), DONE)?;
        let store = unit.store()?;
        store.held_looks = Some(looks);
        let begun = store.port.operations();
        let log = unit.expect(save(0, b'B', false), refused(Refusal::SecondProcessor))?;
        let store = unit.store()?;
        ensure(store.held_looks == Some(0), || "no look at it".to_owned())?;
        let writes = store.port.operations() - begun;
        ensure(
            looks > 2 || !has_code(&log, &CHANGING_COMMANDS) && writes == 0,
            || format!("{writes} writes beside the second processor"),
        )?;
        store.held_looks = None;
        unit.expect(save(0, b'B', false), DONE)?;
        unit.expect(Request::Load(0), loaded(b'B', false))?;
    }
    Ok(())
}

fn control_word(image: &[u8]) -> Checked {
    for (bits, reads) in [(1 << 21, 2), (1 << 16, u32::MAX)] {
        let mut unit = Saver::new(image)?;
        unit.store()?.wrong_control = Some(WrongControl { bits, reads });
        unit.expect(save(0, b'A', false), DONE)?;
    }
    Ok(())
}

fn exception(image: &[u8]) -> Checked {
    let mut unit = Saver::new(image)?;
    unit.begin(save(0, b'A', false));
    unit.next_call()?;
    while unit.store()?.has_window() {
        unit.step()?;
    }
    let entry = unit.word(EXCEPTION_VECTOR);
    ensure(entry < FLASH_WINDOW, || {
        format!("exceptions lead to {entry:#010x}")
    })?;
    unit.store()?.set_exception_entry(entry);
    unit.board.cpu().pc = entry;
    for _ in 0..1_000 {
        unit.step()?;
    }
    let pc = unit.board.cpu().pc;
    ensure((entry..entry + 16).contains(&pc), || {
        format!("the entry of exceptions leads to {pc:#010x}")
    })
}

/// Cuts the power in each erase and program of a save and of a deletion.
fn power_cuts(image: &[u8]) -> Checked {
    interruptions(image, |unit, operation| {
        let extents = [Extent::Half, Extent::None, Extent::Full];
        unit.restart(extents[index(operation) % extents.len()])
    })
}

/// Lets the watchdog reset the cores in each erase and program of a save and of a deletion.
/// The chip keeps its power and goes on.
fn watchdog_resets(image: &[u8]) -> Checked {
    interruptions(image, |unit, _| unit.restart_cores())
}

fn interruptions(image: &[u8], interrupt: impl Fn(Saver, u32) -> Checked<Saver>) -> Checked {
    let mut unit = Saver::new(image)?;
    for slot in 0..4 {
        unit.expect(save(slot, b'A', false), DONE)?;
    }
    let memory = unit.store()?.memory.clone();
    for (request, new, least) in [
        (save(2, b'B', true), loaded(b'B', true), 30),
        (Request::Delete(2), End::Answer(Answer::Empty, 0), 2),
    ] {
        for operation in 1.. {
            let port = FlashPort::new(VARIANT, FACTS.status);
            let (mut unit, _) = Saver::start(image, memory.clone(), port, |_| ())?;
            unit.store()?.cut_in = Some(operation);
            unit.expect(request, DONE)?;
            if unit.store()?.cut.is_none() {
                ensure(operation > least, || {
                    format!("{request:?} makes only {operation} writes")
                })?;
                break;
            }
            let mut unit = interrupt(unit, operation)?;
            let (end, _) = unit.ask(Request::Load(2))?;
            ensure(end == loaded(b'A', false) || end == new, || {
                format!("a cut in write {operation} of {request:?} left {end:?}")
            })?;
            for other in [0, 1, 3] {
                unit.expect(Request::Load(other), loaded(b'A', false))?;
            }
        }
    }
    Ok(())
}

/// Runs until one of the routines has turned the window off, and returns its start. The end of an
/// interrupt also leads from the flash to RAM, so only a call counts.
fn next_start(board: &mut Board, image: &[u8]) -> Checked<Start> {
    const LONGEST_CALL: u32 = 6;
    let mut start = None;
    let mut last = board.cpu().pc;
    for _ in 0..MOST_INSTRUCTIONS {
        let (pc, back) = (board.cpu().pc, board.cpu().rets);
        let is_call = back.wrapping_sub(last) <= LONGEST_CALL;
        if last >= FLASH_WINDOW && pc < FLASH_WINDOW && is_call {
            let port = board.bus().store_board()?.port.clone();
            start = Some(Start::take(board.cpu(), port));
        }
        last = pc;
        if board.bus().store_board()?.is_window_off() {
            let start = start.ok_or_else(|| "no routine in RAM".to_owned())?;
            let memory = board.bus().store_board()?.memory.clone();
            let cycles = board.soc().periph.cycles;
            let control = board.bus().store_board()?.facts.control;
            return start.read(board.bus(), image, &memory, cycles, control);
        }
        board.run(1)?;
    }
    Err("the window stays on".to_owned())
}

/// Runs an image that is about to write, and returns the start of its next erase and of its next
/// program.
pub(crate) fn next_changes(board: &mut Board, image: &[u8]) -> Checked<Vec<Begun>> {
    const LONGEST: usize = 100;
    let kinds = [
        ("erase", ERASE_REQUEST, Unit::Sector),
        ("program", PROGRAM_REQUEST, Unit::Page),
    ];
    let mut starts: Vec<Begun> = Vec::new();
    for _ in 0..LONGEST {
        while board.bus().store_board()?.is_window_off() {
            board.next_instruction()?;
        }
        let start = next_start(board, image)?;
        let job = start.registers[0];
        let words = [0, 4, 8].map(|offset| board.bus().read32(job + offset));
        let kind = kinds.iter().find(|(_, request, _)| *request == words[0]);
        if let Some((name, _, unit)) = kind
            && starts.iter().all(|(other, ..)| other != name)
        {
            let place = address(words[1], *unit, words[2]);
            let place = place.ok_or_else(|| "a wrong place".to_owned())?;
            starts.push((name, Some((*unit, place)), start));
        }
        if starts.len() == kinds.len() {
            return Ok(starts);
        }
    }
    Err("the image does not both erase and program".to_owned())
}

/// The name of an operation, what it changes, and its start.
pub(crate) type Begun = (&'static str, Purpose, Start);

/// From here on, the second byte of an address has other bits.
const LATER_PLACES: u32 = 0xf_0000;

/// Adds each write again for a place behind [`LATER_PLACES`].
fn with_later_place(mut starts: Vec<Begun>) -> Checked<Vec<Begun>> {
    const LATER_PLACE: u32 = 2;
    let mut others = Vec::new();
    for (name, purpose, start) in &starts {
        if let Some((unit, _)) = purpose {
            let place = address(LATER_PLACE, *unit, 0);
            let place = place.ok_or_else(|| "a wrong place".to_owned())?;
            let mut start = start.clone();
            let job = start.registers[0];
            start.set_word(job + 4, LATER_PLACE);
            start.set_word(job + 8, 0);
            others.push((*name, Some((*unit, place)), start));
        }
    }
    starts.extend(others);
    Ok(starts)
}

/// Returns the starts of an erase and of a program, and those of the routine that reads in the image
/// `vave-store-check`.
///
/// A save in an empty store erases nothing, so the first of two makes the second one, which
/// takes the next place, erase a sector.
fn starts(image: &[u8]) -> Checked<Vec<Begun>> {
    if names_feature(image, "store-sector") {
        return flash_sector::with_write(image, |board| next_changes(board, image));
    }
    if names_feature(image, "store") {
        let starts = saving::with_save(image, |board| next_changes(board, image));
        return starts.and_then(with_later_place);
    }
    let port = FlashPort::new(VARIANT, FACTS.status);
    let mut unit = Saver::power_on(image, chip(image, size_of_image(image)), port);
    let mut starts = vec![("look", None, next_start(&mut unit.board, image)?)];
    let mut unit = Saver::new(image)?;
    unit.expect(save(0, b'A', false), DONE)?;
    unit.begin(save(0, b'B', false));
    starts.extend(next_changes(&mut unit.board, image)?);
    with_later_place(starts)
}

fn describe_jumps(name: &str, start: &Start, purpose: Purpose, jumps: &Jumps) -> String {
    let mut wrong = BTreeMap::new();
    let mut places = BTreeMap::new();
    for hit in &jumps.hits {
        *wrong.entry(hit.wrong).or_insert(0) += 1;
        let command = hit.command;
        let command = command.map(|it| (it.code, it.address, it.bytes.min(5)));
        let place = places.entry((hit.wrong, command));
        place.or_insert_with(|| (hit.jump, 0)).1 += 1;
    }
    let place = purpose.map_or_else(String::new, |(_, place)| format!(" at {place:#07x}"));
    let mut lines = vec![format!(
        "{name}{place}: {} jumps from {} places in {} bytes, {} to the right place, {} with an early byte, {} wrong",
        jumps.tried,
        jumps.sources,
        start.code.len(),
        jumps.right,
        jumps.early,
        jumps.hits.len(),
    )];
    let ends = jumps.ends.iter().map(|(end, count)| {
        let jump = jumps.examples.get(end);
        let place = jump.map(|jump| format!("{:#x} to {:#x}", jump.from, jump.to));
        format!(
            "  {count} ended with {end:?}, first {}",
            place.unwrap_or_default()
        )
    });
    lines.extend(ends);
    if !jumps.unknown.is_empty() {
        let mut unknown: Vec<_> = jumps.unknown.iter().collect();
        unknown.sort_by_key(|(_, count)| Reverse(**count));
        let most = unknown.iter().take(5);
        let most: Vec<_> = most
            .map(|(address, count)| format!("{address:#x} in {count}"))
            .collect();
        lines.push(format!(
            "  {} used one of {} addresses that the trial does not know, such as {}",
            jumps.unknown.values().sum::<usize>(),
            unknown.len(),
            most.join(", ")
        ));
    }
    let wrong = wrong.iter();
    lines.extend(wrong.map(|(wrong, count)| format!("  {count} with {}", wrong.text())));
    for ((wrong, command), (jump, count)) in places {
        let command = command.map_or_else(
            || "no command".to_owned(),
            |(code, address, bytes)| format!("{code:#04x} and {bytes} bytes at {address:x?}"),
        );
        lines.push(format!(
            "    {count} with {}, {command}, first from {:#x} after {} bytes to {:#x}",
            wrong.text(),
            jump.from,
            jump.bytes,
            jump.to
        ));
    }
    lines.join("\n")
}

/// Lets the processor jump from each instruction of the routines at which the chip may write to
/// each halfword of them, and returns a line for each routine.
///
/// # Errors
///
/// Returns a [`StoreError`] if a jump changes another place than the right one or gives the window
/// or the interrupts back while the chip is at work, or if the emulator does not know an
/// instruction.
pub fn try_all_jumps(image: &[u8]) -> Result<Vec<String>, StoreError> {
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(8));
    starts(image)
        .and_then(|starts| jump_everywhere(&starts, (all_targets, 1), threads))
        .map_err(|reason| StoreError {
            scenario: "jumps".to_owned(),
            reason,
        })
}

/// Tries the jumps in the two routines that write to the places where one is most likely to do
/// harm, and to some others, from a part of the instructions.
fn few_jumps(image: &[u8]) -> Checked {
    /// A missing check of a transfer shows after a jump from most instructions, so that a part of
    /// them finds it.
    const SHARE: usize = 7;
    let mut starts = starts(image)?;
    starts.retain(|(_, purpose, _)| purpose.is_some_and(|(_, place)| place >= LATER_PLACES));
    let targets = few_targets(starts.iter().map(|(_, purpose, start)| (start, *purpose)))?;
    jump_everywhere(&starts, (|_: &Start| targets.clone(), SHARE), 2).map(|_| ())
}

fn jump_everywhere(
    starts: &[Begun],
    (targets, share): (impl Fn(&Start) -> Vec<u32>, usize),
    threads: usize,
) -> Checked<Vec<String>> {
    let mut lines = Vec::new();
    let mut is_wrong = false;
    for (name, purpose, start) in starts {
        let targets = targets(start);
        let jumps = try_in_threads(start, *purpose, (&targets, share), threads)?;
        for (early, jumps) in Early::ALL.into_iter().zip(jumps) {
            is_wrong |= jumps.hits.iter().any(|hit| hit.wrong != Wrong::Foreign);
            if purpose.is_some() {
                is_wrong |= !jumps.has_good_ends();
                ensure(jumps.right > 0, || {
                    format!("no jump in the {name} left it whole, so the trial shows nothing")
                })?;
            }
            let text = describe_jumps(name, start, *purpose, &jumps);
            lines.push(format!("early byte {early:?}, {text}"));
        }
    }
    ensure(!is_wrong, || lines.join("\n"))?;
    Ok(lines)
}

/// Boots the image that saves projects with a model of the flash chip, and checks each erase,
/// each program, and what the driver does after a fault.
///
/// The model shows a write in the flash window only after the image has discarded the lines, and
/// noise where the image has not turned the key off. While the window is off, all code and data
/// have to come from RAM, with interrupts masked.
///
/// # Errors
///
/// Returns the first [`StoreError`] of the scenarios.
pub fn check_store(image: &[u8]) -> Result<(), StoreError> {
    let scenarios: [Scenario; 15] = [
        ("saves, deletions, and restarts", saves),
        ("old data in the store", old_data),
        ("faults at the start", starts_with_faults),
        ("refusals", refusals),
        ("wrong numbers", wrong_numbers),
        ("changes before a call", changed_routine),
        ("faults of the chip", faults),
        ("faults of the bus", bus_faults),
        ("wrong answers of the chip", wrong_answers),
        ("a late second processor", late_second_core),
        ("the control word", control_word),
        ("an exception", exception),
        ("losses of power", power_cuts),
        ("resets by the watchdog", watchdog_resets),
        ("jumps", few_jumps),
    ];
    std::thread::scope(|scope| {
        let running =
            scenarios.map(|(scenario, check)| (scenario, scope.spawn(move || check(image))));
        for (scenario, thread) in running {
            let result = thread
                .join()
                .unwrap_or_else(|_| Err("the check panicked".to_owned()));
            result.map_err(|reason| StoreError {
                scenario: scenario.to_owned(),
                reason,
            })?;
        }
        Ok(())
    })
}
