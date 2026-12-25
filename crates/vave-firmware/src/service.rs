//! The service interrupt, which scans the panel 5,000 times a second, and polls USB and
//! calls the recovery core at every fifth time.

use core::cell::UnsafeCell;

use fm1::{
    panel::Play,
    time::{Alarm, Timer2, Timers},
    usb_midi::{EventPacket, Identity, MidiDevice, PacketBuffer, SysExPackets, UsbPort},
};
use vave_recovery::{ANSWER_BYTES, Connection, PacketQueue, Path, sysex_bytes};

use crate::{
    recovery::{self, Core},
    scanner::Scanner,
    status::{self, LONGEST_ANSWER},
    vector,
};

// Half the rate that the driver of the panel recommends, because each scan takes time
// from the audio.
const PERIOD: u32 = Timers::CRYSTAL_HZ / 5000;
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

struct Service {
    alarm: Alarm,
    scanner: Scanner,
    scans: u32,
    usb: Option<MidiDevice>,
    connection: Connection,
    core: Core,
}

struct Shared(UnsafeCell<Option<Service>>);

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
// SAFETY: `start` fills the cell before it enables the interrupt, and from then
// on only the handler uses it. Both run on CPU0, and the handler does not
// interrupt itself.
unsafe impl Sync for Shared {}

static SERVICE: Shared = Shared(UnsafeCell::new(None));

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
    let scanner = Scanner::new(panel);
    let mut alarm = timer.into_alarm();
    alarm.arm_after(PERIOD);
    let service = Service {
        alarm,
        scanner,
        scans: 0,
        usb,
        connection: Connection::new(),
        core,
    };
    // SAFETY: The interrupt is still off, so nothing else uses the cell.
    unsafe { *SERVICE.0.get() = Some(service) };
    vector::enable_service();
}

impl Service {
    fn run(&mut self) {
        // Arming the alarm again also acknowledges the interrupt.
        self.alarm.arm_after(PERIOD);
        self.scans += 1;
        if self.scans == SCANS_PER_POLL {
            self.scans = 0;
            self.poll();
        }
        self.scanner.scan();
    }

    fn poll(&mut self) {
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
        self.core.tick();
        let Some(usb) = &mut self.usb else {
            return;
        };
        if !self.connection.continues(usb.session()) {
            status::ANSWER.clear();
        }
        if let Some(answer) = self.core.answer() {
            if send::<{ ANSWER_BYTES.div_ceil(3) }>(usb, &answer) {
                self.core.answer_sent();
            }
        } else if let Some((answer, length)) = status::ANSWER.peek()
            && let Some(answer) = answer.get(..length)
            && send::<{ LONGEST_ANSWER.div_ceil(3) }>(usb, answer)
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
    // SAFETY: `start` filled the cell before it enabled the interrupt, only this
    // handler uses it now, and a handler does not interrupt itself.
    if let Some(service) = unsafe { &mut *SERVICE.0.get() } {
        service.run();
    }
}
