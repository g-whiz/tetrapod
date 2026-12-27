use core::time::Duration;
use std::{
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    process, thread,
    time::{Instant, SystemTime},
};

use crate::{Computer, DownloadDevice, MidiDevice};

/// `O_NONBLOCK` of Linux on x86 and ARM. Some other processors use another
/// value.
const NONBLOCK: i32 = 0o4000;

const DOWNLOAD_VENDOR: &str = "4c4a";
const DOWNLOAD_PRODUCT: &str = "8057";

/// The Linux computer that the program runs on. It finds devices in sysfs and
/// uses the raw MIDI devices of the kernel.
#[derive(Debug)]
pub struct LinuxComputer {
    sound_class: PathBuf,
    sound_devices: PathBuf,
    usb_devices: PathBuf,
    state_directory: Option<PathBuf>,
    start: Instant,
}

impl LinuxComputer {
    /// Uses the directories of the running system. The status is stored in
    /// `vave-breaker/status` below `XDG_STATE_HOME`, or below `~/.local/state`
    /// when that variable holds no absolute path.
    #[must_use]
    pub fn new() -> Self {
        Self::below(Path::new("/"))
            .with_state_directory(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))
    }

    /// Stores the status below the directory that these values of
    /// `XDG_STATE_HOME` and `HOME` name.
    #[must_use]
    pub fn with_state_directory(self, state: Option<OsString>, home: Option<OsString>) -> Self {
        let absolute =
            |value: Option<OsString>| value.map(PathBuf::from).filter(|path| path.is_absolute());
        let state_directory =
            absolute(state).or_else(|| absolute(home).map(|home| home.join(".local/state")));
        Self {
            state_directory,
            ..self
        }
    }

    /// Uses the same directories below `root`, and `root/state` for the status.
    #[must_use]
    pub fn below(root: &Path) -> Self {
        Self {
            sound_class: root.join("sys/class/sound"),
            sound_devices: root.join("dev/snd"),
            usb_devices: root.join("sys/bus/usb/devices"),
            state_directory: Some(root.join("state")),
            start: Instant::now(),
        }
    }
}

impl Default for LinuxComputer {
    fn default() -> Self {
        Self::new()
    }
}

impl Computer for LinuxComputer {
    type Port = File;

    fn midi_devices(&self) -> io::Result<Vec<MidiDevice>> {
        let mut devices = Vec::new();
        for (name, path) in entries(&self.sound_class)? {
            if !name.starts_with("midiC") {
                continue;
            }
            let Ok(place) = path.canonicalize() else {
                continue;
            };
            let product = place
                .ancestors()
                .find_map(|directory| attribute(directory, "product"));
            if let Some(product) = product {
                devices.push(MidiDevice::new(product, self.sound_devices.join(name)));
            }
        }
        Ok(devices)
    }

    fn download_devices(&self) -> io::Result<Vec<DownloadDevice>> {
        Ok(entries(&self.usb_devices)?
            .into_iter()
            .filter(|(_, path)| {
                attribute(path, "idVendor").as_deref() == Some(DOWNLOAD_VENDOR)
                    && attribute(path, "idProduct").as_deref() == Some(DOWNLOAD_PRODUCT)
            })
            .filter_map(|(name, path)| {
                let number = attribute(&path, "devnum")?;
                Some(DownloadDevice::new(format!("{name} {number}")))
            })
            .collect())
    }

    fn open(&self, device: &MidiDevice) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(NONBLOCK)
            .open(device.path())
    }

    fn unix_time(&self) -> io::Result<u64> {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|time| time.as_secs())
            .map_err(io::Error::other)
    }

    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    fn sleep(&self, time: Duration) {
        thread::sleep(time);
    }

    fn store_status(&self, text: &str) -> io::Result<()> {
        let Some(state) = &self.state_directory else {
            return Err(io::Error::new(
                ErrorKind::NotFound,
                "neither XDG_STATE_HOME nor HOME holds an absolute path",
            ));
        };
        let directory = state.join("vave-breaker");
        fs::create_dir_all(&directory)?;
        let part = directory.join(format!("status.{}.part", process::id()));
        fs::write(&part, text)
            .and_then(|()| fs::rename(&part, directory.join("status")))
            .inspect_err(|_| drop(fs::remove_file(&part)))
    }
}

/// Returns the names and paths in a directory of sysfs, which does not exist
/// before the kernel has seen a first device of its kind.
fn entries(directory: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let listing = match fs::read_dir(directory) {
        Ok(listing) => listing,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    listing
        .map(|entry| {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            Ok((name, entry.path()))
        })
        .collect()
}

/// Reads an attribute of a device, which can leave at any time.
fn attribute(directory: &Path, name: &str) -> Option<String> {
    let bytes = fs::read(directory.join(name)).ok()?;
    Some(String::from_utf8_lossy(&bytes).trim().to_owned())
}
