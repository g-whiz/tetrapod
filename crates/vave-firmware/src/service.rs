//! The service interrupt, which reads a column of the panel 5,000 times a second, and polls
//! USB and calls the recovery core after every fifth one.

use core::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "recovery-test")]
use {core::sync::atomic::AtomicU32, fm1::time::cycles};

use fm1::{
    panel::Play,
    time::{Alarm, Timer2},
    usb_midi::{EventPacket, Identity, MidiDevice, PacketBuffer, SysExPackets, UsbPort},
};
use vave_recovery::{ANSWER_BYTES, Connection, PacketQueue, Path, STATUS_BYTES, sysex_bytes};

use crate::{
    recovery::{self, Core},
    scanner::Scanner,
    status,
    vector::{self, HandlerCell},
};

const SCANS_PER_POLL: u32 = 5;

const IDENTITY: Identity = Identity {
    vendor_id: 0x1209,
    product_id: 0x0001,
    manufacturer: "vave-breaker",
    product: "vave-breaker",
};

pub(crate) const RECEIVED_PACKETS: usize = 64;

/// The packets that the host has sent, for the main loop.
pub(crate) static RECEIVED: PacketQueue<RECEIVED_PACKETS> = PacketQueue::new();

/// Whether a USB host has a connection, for the main loop.
static HAS_HOST: AtomicBool = AtomicBool::new(false);

/// Returns whether a USB host has a connection.
pub(crate) fn has_host() -> bool {
    HAS_HOST.load(Ordering::Relaxed)
}

/// The parts of the interrupt whose times a test build notes: the scan of the panel, the USB
/// device, and the recovery core.
#[cfg(feature = "recovery-test")]
pub(crate) const PARTS: usize = 3;

/// The times of one part since the start. Only the interrupt writes them.
#[cfg(feature = "recovery-test")]
struct PartTimes {
    ticks: AtomicU32,
    count: AtomicU32,
    largest: AtomicU32,
}

#[cfg(feature = "recovery-test")]
static TIMES: [PartTimes; PARTS] = [const {
    PartTimes {
        ticks: AtomicU32::new(0),
        count: AtomicU32::new(0),
        largest: AtomicU32::new(0),
    }
}; PARTS];

#[cfg(feature = "recovery-test")]
impl PartTimes {
    /// Notes the time since `start` and returns the present one.
    fn add(&self, start: u32) -> u32 {
        let now = cycles();
        let ticks = now.wrapping_sub(start);
        // After some minutes the sum is full, and the mean time stays as it is.
        if let Some(sum) = self.ticks.load(Ordering::Relaxed).checked_add(ticks) {
            self.ticks.store(sum, Ordering::Relaxed);
            let count = self.count.load(Ordering::Relaxed);
            self.count.store(count + 1, Ordering::Relaxed);
        }
        let largest = self.largest.load(Ordering::Relaxed).max(ticks);
        self.largest.store(largest, Ordering::Relaxed);
        now
    }
}

#[cfg(feature = "recovery-test")]
fn note(part: usize, start: u32) -> u32 {
    TIMES.get(part).map_or(start, |times| times.add(start))
}

/// Returns the mean time of a part in sixteenths of a tick, and its largest one in ticks.
#[cfg(feature = "recovery-test")]
pub(crate) fn times(part: usize) -> [u32; 2] {
    let Some(times) = TIMES.get(part) else {
        return [0; 2];
    };
    let (ticks, count) = (
        times.ticks.load(Ordering::Relaxed),
        times.count.load(Ordering::Relaxed).max(1),
    );
    let mean = ticks / count * 16 + ticks % count * 16 / count;
    [mean, times.largest.load(Ordering::Relaxed)]
}

struct Service {
    alarm: Alarm,
    scanner: Scanner,
    scans: u32,
    usb: Option<MidiDevice>,
    connection: Connection,
    core: Core,
}

static SERVICE: HandlerCell<Service> = HandlerCell::new();

/// Attaches the USB device and starts the service interrupt, which owns the panel.
///
/// # Safety
///
/// It is called once, after the board has cleared the interrupt configuration.
/// USB writes only into the memory of its driver, and nothing else uses the
/// memory-copy unit of the chip.
#[expect(
    unsafe_code,
    reason = "the driver cannot check what the USB unit writes, and the handler is reached through a static"
)]
pub(crate) unsafe fn start(timer: Timer2, usb: Option<UsbPort>, panel: Play, core: Core) {
    // SAFETY: The caller promises what the driver asks for.
    let usb = usb.map(|port| unsafe { port.into_midi_with_dma_copy(IDENTITY) });
    let mut alarm = timer.into_alarm();
    let scanner = Scanner::new(panel, &mut alarm);
    let service = Service {
        alarm,
        scanner,
        scans: 0,
        usb,
        connection: Connection::new(),
        core,
    };
    // SAFETY: The caller promises that the interrupt is still off.
    unsafe { SERVICE.fill(service) };
    vector::enable_service();
}

impl Service {
    fn run(&mut self) {
        #[cfg(feature = "recovery-test")]
        let start = cycles();
        let has_scanned = self.scanner.run(&mut self.alarm);
        #[cfg(feature = "recovery-test")]
        note(0, start);
        if !has_scanned {
            return;
        }
        // The poll comes last, so its length changes neither the time of a look at the rows
        // nor that of a light.
        self.scans += 1;
        if self.scans == SCANS_PER_POLL {
            self.scans = 0;
            self.poll();
        }
    }

    fn poll(&mut self) {
        #[cfg(feature = "recovery-test")]
        let start = cycles();
        if let Some(usb) = &mut self.usb {
            usb.poll();
            let mut buffer = PacketBuffer::default();
            for packet in usb.receive(&mut buffer) {
                RECEIVED.push(*packet);
                for &byte in sysex_bytes(packet) {
                    self.core.receive(byte);
                }
            }
            // A failure inside the driver panics, so this line is not reached
            // after one. Register accesses that time out are normal with no host.
            recovery::report(Path::Usb);
        }
        #[cfg(feature = "recovery-test")]
        let start = note(1, start);
        self.core.tick();
        #[cfg(feature = "recovery-test")]
        note(2, start);
        let Some(usb) = &mut self.usb else {
            return;
        };
        let session = usb.session();
        HAS_HOST.store(session.is_some(), Ordering::Relaxed);
        if !self.connection.continues(session) {
            status::ANSWER.clear();
        }
        if let Some(answer) = self.core.answer() {
            if send::<{ ANSWER_BYTES.div_ceil(3) }>(usb, &answer) {
                self.core.answer_sent();
            }
        } else if let Some(answer) = status::ANSWER.peek()
            && send::<{ STATUS_BYTES.div_ceil(3) }>(usb, &answer)
        {
            status::ANSWER.clear();
        }
    }
}

/// Hands over a message of at most `PACKETS` packets, which fit into one transfer, and
/// returns whether the driver has accepted all of them. It accepts none while
/// the last transfer is under way.
fn send<const PACKETS: usize>(usb: &mut MidiDevice, message: &[u8]) -> bool {
    let mut buffer = [EventPacket::default(); PACKETS];
    SysExPackets::new(message).is_some_and(|mut packets| {
        packets.send_with(&mut buffer, |packets| usb.send(packets)) == message.len().div_ceil(3)
    })
}

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
pub(crate) extern "C" fn handle() {
    // SAFETY: This is the handler, and `run` does not use the cell.
    unsafe { SERVICE.with(Service::run) };
}
