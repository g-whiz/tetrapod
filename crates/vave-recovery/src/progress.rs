use core::sync::atomic::{AtomicU8, Ordering};

/// A part of the firmware that must keep running.
#[expect(
    clippy::exhaustive_enums,
    reason = "the recovery core supervises exactly these parts"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// The main loop.
    MainLoop,
    /// The code that hands blocks to the audio output.
    Audio,
    /// The poll of the USB device.
    Usb,
}

impl Path {
    /// Every path, in the order of their numbers.
    pub const ALL: [Self; 3] = [Self::MainLoop, Self::Audio, Self::Usb];

    /// Returns the number that stands for the path in a call to the core.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::MainLoop => 0,
            Self::Audio => 1,
            Self::Usb => 2,
        }
    }

    /// Returns the path that `number` stands for.
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|path| path.number() == number)
    }
}

/// The paths that have run since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reports([bool; 3]);

impl Reports {
    pub(crate) const fn as_array(self) -> [bool; 3] {
        self.0
    }
}

/// One flag for each [`Path`].
///
/// A path only stores its flag, and the reader only loads and stores, so a
/// report may be interrupted by the reader at any point. The reader must not be
/// interrupted by a report.
#[derive(Debug, Default)]
pub struct Progress([AtomicU8; 3]);

impl Progress {
    /// Notes that `path` has run.
    pub fn report(&self, path: Path) {
        let [main_loop, audio, usb] = &self.0;
        let flag = match path {
            Path::MainLoop => main_loop,
            Path::Audio => audio,
            Path::Usb => usb,
        };
        flag.store(1, Ordering::Relaxed);
    }

    /// Returns the paths that have reported, and forgets their reports.
    #[must_use]
    pub fn take(&self) -> Reports {
        Reports(self.0.each_ref().map(|flag| {
            let reported = flag.load(Ordering::Relaxed) != 0;
            flag.store(0, Ordering::Relaxed);
            reported
        }))
    }
}
