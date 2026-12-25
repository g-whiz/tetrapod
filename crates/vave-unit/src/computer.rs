use core::time::Duration;
use std::{
    io::{self, Read, Write},
    path::PathBuf,
};

/// What the commands need from the computer that the unit is connected to.
///
/// [`LinuxComputer`](crate::LinuxComputer) is the real one. A test supplies its
/// own, with devices and a clock that it controls.
pub trait Computer {
    /// An open MIDI device. A read or a write returns
    /// [`WouldBlock`](io::ErrorKind::WouldBlock) instead of waiting, and any other
    /// error, or the end of the input, means that the device has gone.
    type Port: Read + Write;

    /// Lists the USB devices that offer MIDI.
    ///
    /// # Errors
    ///
    /// Returns an error when the computer cannot list them.
    fn midi_devices(&self) -> io::Result<Vec<MidiDevice>>;

    /// Lists the chips in download mode, the state in which the ROM accepts
    /// firmware over USB.
    ///
    /// # Errors
    ///
    /// Returns an error when the computer cannot list them.
    fn download_devices(&self) -> io::Result<Vec<DownloadDevice>>;

    /// Opens a MIDI device for reading and writing. Closing it waits until the
    /// written bytes are sent.
    ///
    /// # Errors
    ///
    /// Returns [`WouldBlock`](io::ErrorKind::WouldBlock) or
    /// [`ResourceBusy`](io::ErrorKind::ResourceBusy) while another program uses
    /// the device, and other errors when it cannot be opened at all.
    fn open(&self, device: &MidiDevice) -> io::Result<Self::Port>;

    /// Returns the seconds since the start of 1970 in UTC.
    ///
    /// # Errors
    ///
    /// Returns an error when the clock of the computer shows a time before 1970.
    fn unix_time(&self) -> io::Result<u64>;

    /// Returns the time since a fixed moment, which never goes back.
    fn elapsed(&self) -> Duration;

    /// Waits for `time`.
    fn sleep(&self, time: Duration);

    /// Replaces the stored answer to the last status request.
    ///
    /// # Errors
    ///
    /// Returns an error when the text cannot be stored. The one before then
    /// stays.
    fn store_status(&self, text: &str) -> io::Result<()>;
}

/// A USB device that offers MIDI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiDevice {
    name: String,
    path: PathBuf,
}

impl MidiDevice {
    /// Creates a device from its USB product name and the path that opens it.
    #[must_use]
    pub const fn new(name: String, path: PathBuf) -> Self {
        Self { name, path }
    }

    /// Returns the USB product name, which the device chooses itself.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the path that opens the device.
    #[must_use]
    pub const fn path(&self) -> &PathBuf {
        &self.path
    }
}

/// A chip in download mode, as one connection to USB. The same chip is another
/// one after it has left USB and come back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadDevice {
    connection: String,
}

impl DownloadDevice {
    /// Creates a device from a text that names its connection.
    #[must_use]
    pub const fn new(connection: String) -> Self {
        Self { connection }
    }
}
