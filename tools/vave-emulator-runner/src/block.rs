//! The recovery core, its parameters, and the word that the check of the clock
//! compares with, as the images hold them.

use core::{error::Error, fmt, ops::Range};

use crate::machine::place_in_image;

/// The place of the recovery core in the flash window.
pub(crate) const CORE_ADDRESSES: Range<u32> = 0x0200_0400..0x0200_1400;
const PARAMETER_ADDRESSES: Range<u32> = 0x0200_0300..0x0200_030c;
/// The marker and the names of the features that were on, separated by commas.
const FEATURE_ADDRESSES: Range<u32> = 0x0200_0320..0x0200_0380;
const CLOCK_TICKS_ADDRESSES: Range<u32> = 0x0200_0310..0x0200_0314;

/// The ticks of the 24 MHz crystal in which a processor at 320 MHz makes 32,768
/// additions, one in each cycle.
pub(crate) const CLOCK_TICKS: u32 = 2458;
const CLOCK_TICKS_AT_1_MHZ: u32 = 32_768 * 24;

const MARKER: u32 = u32::from_le_bytes(*b"VBRC");
const INTERFACE_VERSION: u32 = 2;
const STATE_BYTES: u32 = 128;
const ENTRY_POINTS: usize = 10;
const TABLE_WORDS: usize = 3 + ENTRY_POINTS;

/// The parameters of the recovery core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Parameters {
    /// The seconds without a keep-alive message, or 0 for no limit.
    pub(crate) keep_alive_s: u32,
    /// The seconds until the failed-boot counter is cleared.
    pub(crate) clear_after_s: u32,
    /// Whether clearing the counter needs an exchange with the host.
    pub(crate) clear_needs_exchange: bool,
}

impl Parameters {
    /// Returns the words in the order of the image.
    pub(crate) fn words(self) -> [u32; 3] {
        [
            self.keep_alive_s,
            self.clear_after_s,
            self.clear_needs_exchange.into(),
        ]
    }
}

pub(crate) const RELEASE_PARAMETERS: Parameters = Parameters {
    keep_alive_s: 0,
    clear_after_s: 30,
    clear_needs_exchange: false,
};
pub(crate) const TEST_PARAMETERS: Parameters = Parameters {
    keep_alive_s: 300,
    clear_after_s: 30,
    clear_needs_exchange: true,
};

/// The reason why the recovery core in an image was rejected.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockError {
    /// An image ends before the end of the place of the core.
    Truncated,
    /// The core in an image is not the one that was linked, followed by zeros.
    Core {
        /// The build with the wrong core.
        build: &'static str,
        /// The address of the first byte that differs.
        address: u32,
    },
    /// The table at the start of the core is wrong.
    Table {
        /// What is wrong with it.
        reason: String,
    },
    /// The parameters of an image are wrong.
    Parameters {
        /// The build with the wrong parameters.
        build: &'static str,
        /// The words that the build should hold.
        expected: [u32; 3],
        /// The words that it holds.
        found: [u32; 3],
    },
    /// The word that the check of the clock compares with is wrong, so the image
    /// would accept another clock.
    ClockTicks {
        /// The build with the wrong word.
        build: &'static str,
        /// The word that it holds.
        found: u32,
    },
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "an image ends inside the recovery core"),
            Self::Core { build, address } => write!(
                f,
                "the recovery core in the {build} build differs from the linked one at {address:#010x}"
            ),
            Self::Table { reason } => {
                write!(f, "the table of the recovery core is wrong: {reason}")
            }
            Self::Parameters {
                build,
                expected,
                found,
            } => write!(
                f,
                "the {build} build has the parameters {found:?}, expected {expected:?}"
            ),
            Self::ClockTicks { build, found } => write!(
                f,
                "the {build} build expects {found} ticks for its clock, and 320 MHz gives {CLOCK_TICKS}"
            ),
        }
    }
}

impl Error for BlockError {}

fn words<const N: usize>(bytes: &[u8]) -> Option<[u32; N]> {
    let (words, _) = bytes.as_chunks::<4>();
    let words = words.first_chunk::<N>()?;
    Some(words.map(u32::from_le_bytes))
}

pub(crate) fn parameter_words(image: &[u8]) -> Option<[u32; 3]> {
    words(image.get(place_in_image(PARAMETER_ADDRESSES))?)
}

/// Returns whether an image says that a feature was on.
pub(crate) fn names_feature(image: &[u8], feature: &str) -> bool {
    let place = image.get(place_in_image(FEATURE_ADDRESSES));
    let names = place.and_then(|place| place.strip_prefix(b"VBFL"));
    names.is_some_and(|names| {
        names
            .split(|byte| matches!(byte, b',' | 0))
            .any(|name| name == feature.as_bytes())
    })
}

/// Returns `image` with other parameters.
pub(crate) fn with_parameters(image: &[u8], parameters: Parameters) -> Vec<u8> {
    let mut image = image.to_vec();
    if let Some(place) = image.get_mut(place_in_image(PARAMETER_ADDRESSES)) {
        place.copy_from_slice(parameters.words().map(u32::to_le_bytes).as_flattened());
    }
    image
}

/// Returns the ticks that the check of the clock in `image` expects.
pub(crate) fn clock_ticks(image: &[u8]) -> Option<u32> {
    let [ticks] = words(image.get(place_in_image(CLOCK_TICKS_ADDRESSES))?)?;
    Some(ticks)
}

/// Returns `image` with other expected ticks.
pub(crate) fn with_clock_ticks(image: &[u8], ticks: u32) -> Vec<u8> {
    let mut image = image.to_vec();
    if let Some(place) = image.get_mut(place_in_image(CLOCK_TICKS_ADDRESSES)) {
        place.copy_from_slice(&ticks.to_le_bytes());
    }
    image
}

/// Returns the ticks that match an emulated clock of `mhz`.
pub(crate) const fn clock_ticks_at(mhz: u32) -> u32 {
    (CLOCK_TICKS_AT_1_MHZ + mhz / 2) / mhz
}

/// Checks that a release build and a test build hold the same linked `core`, and
/// that its table, the parameters of both, and the ticks with which both check
/// their clock are at their addresses with the expected values.
///
/// # Errors
///
/// Returns a [`BlockError`] for the first difference.
pub fn check_block(release: &[u8], test: &[u8], core: &[u8]) -> Result<(), BlockError> {
    for (build, image, expected) in [
        ("release", release, RELEASE_PARAMETERS),
        ("test", test, TEST_PARAMETERS),
    ] {
        let place = image
            .get(place_in_image(CORE_ADDRESSES))
            .ok_or(BlockError::Truncated)?;
        let linked = core.iter().chain(core::iter::repeat(&0));
        if core.len() > place.len() {
            return Err(BlockError::Table {
                reason: format!(
                    "the core has {} bytes, and its place {}",
                    core.len(),
                    place.len()
                ),
            });
        }
        if let Some((address, _)) = CORE_ADDRESSES
            .zip(place.iter().zip(linked))
            .find(|(_, (found, expected))| found != expected)
        {
            return Err(BlockError::Core { build, address });
        }
        let expected = expected.words();
        let found = parameter_words(image).ok_or(BlockError::Truncated)?;
        if found != expected {
            return Err(BlockError::Parameters {
                build,
                expected,
                found,
            });
        }
        let found = clock_ticks(image).ok_or(BlockError::Truncated)?;
        if found != CLOCK_TICKS {
            return Err(BlockError::ClockTicks { build, found });
        }
    }
    check_table(core)
}

fn check_table(core: &[u8]) -> Result<(), BlockError> {
    let wrong = |reason: String| Err(BlockError::Table { reason });
    let Some(table) = words::<TABLE_WORDS>(core) else {
        return wrong(format!("the core has only {} bytes", core.len()));
    };
    let [marker, version, state, entries @ ..] = table;
    if marker != MARKER {
        return wrong(format!("marker {marker:#010x}, expected {MARKER:#010x}"));
    }
    if version != INTERFACE_VERSION {
        return wrong(format!("version {version}, expected {INTERFACE_VERSION}"));
    }
    if state != STATE_BYTES {
        return wrong(format!("state of {state} bytes, expected {STATE_BYTES}"));
    }
    let instructions = CORE_ADDRESSES
        .take(core.len())
        .skip(4 * TABLE_WORDS)
        .step_by(2);
    for (index, entry) in entries.into_iter().enumerate() {
        if !instructions.clone().any(|address| address == entry) {
            return wrong(format!("entry point {index} at {entry:#010x}"));
        }
        if entries[..index].contains(&entry) {
            return wrong(format!("entry point {index} is a second {entry:#010x}"));
        }
    }
    Ok(())
}
