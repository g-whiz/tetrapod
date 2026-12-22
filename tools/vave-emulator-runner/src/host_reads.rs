//! A host that does not read its MIDI input for a while, which the emulated one
//! never does.

use fm1_core::Bus as _;
use fm1_soc::Soc;

/// The register with which the USB driver reaches the registers of the
/// endpoints: a register number, a value, and a bit that asks for a read.
pub(crate) const ENDPOINT_ACCESS: u32 = 0x1_1804;
const READ: u32 = 1 << 14;
const DONE: u32 = 1 << 15;

const INDEX: u32 = 14;
const SEND_CONTROL: u32 = 17;
const PACKET_READY: u32 = 1;
const FLUSH: u32 = 1 << 3;

/// Holds back the packet that the image has handed over for the host.
#[derive(Debug, Default)]
pub(crate) struct HostReads {
    /// The host reads nothing. When this ends, the packet goes out at the next
    /// look that the driver takes at the endpoint.
    pub(crate) paused: bool,
    index: u32,
    holds_packet: bool,
    shows_packet: bool,
}

impl HostReads {
    /// Forgets the packet, as a host does that disconnects.
    pub(crate) fn disconnect(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn read(&self, soc: &mut Soc) -> u32 {
        let value = soc.read32(ENDPOINT_ACCESS);
        if self.shows_packet && value & DONE != 0 {
            value | PACKET_READY
        } else {
            value
        }
    }

    pub(crate) fn write(&mut self, soc: &mut Soc, value: u32) {
        let register = value >> 8 & 0x3f;
        let mut passed_on = value;
        self.shows_packet = false;
        if register == INDEX && value & READ == 0 {
            self.index = value & 0xff;
        } else if register == SEND_CONTROL && self.index == 1 {
            if value & READ != 0 {
                if self.holds_packet && !self.paused {
                    self.holds_packet = false;
                    soc.write32(ENDPOINT_ACCESS, SEND_CONTROL << 8 | PACKET_READY);
                }
                self.shows_packet = self.holds_packet;
            } else if value & FLUSH != 0 {
                self.holds_packet = false;
            } else if value & PACKET_READY != 0 && self.paused {
                self.holds_packet = true;
                passed_on = value & !PACKET_READY;
            }
        }
        soc.write32(ENDPOINT_ACCESS, passed_on);
    }
}
