use core::{error::Error, fmt};

use vave_kernels::{Kernel, Memory, RESULTS_END, RESULTS_START};

/// The reason why the results of an image were rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultsError {
    /// The log does not hold results between the two markers.
    Missing,
    /// The number of results is wrong.
    Count {
        /// The number of words that the host computed.
        expected: usize,
        /// The number of words in the log.
        found: usize,
    },
    /// At least one result differs from the one that the host computed.
    Mismatch {
        /// The name of the kernel of the first result that differs.
        kernel: &'static str,
        /// The position of that result among the results of the kernel.
        index: usize,
        /// The word that the host computed.
        expected: u32,
        /// The word in the log.
        found: u32,
        /// The number of results that differ in all kernels.
        total: usize,
    },
}

impl fmt::Display for ResultsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "the log holds no complete set of results"),
            Self::Count { expected, found } => {
                write!(f, "expected {expected} results, found {found}")
            }
            Self::Mismatch {
                kernel,
                index,
                expected,
                found,
                total,
            } => write!(
                f,
                "{total} results differ, first {kernel} {index}: host {expected:#010x}, image {found:#010x}"
            ),
        }
    }
}

impl Error for ResultsError {}

/// Compares the results in `log` with those that the host computes, bit for bit,
/// and returns the name and the number of results of each kernel.
///
/// # Errors
///
/// Returns a [`ResultsError`] when results are missing, surplus, or different.
pub fn check_results(
    log: &[u8],
) -> Result<[(&'static str, usize); Kernel::ALL.len()], ResultsError> {
    let (words, _) = log.as_chunks::<4>();
    let words: Vec<u32> = words.iter().map(|word| u32::from_le_bytes(*word)).collect();
    let start = words
        .windows(RESULTS_START.len())
        .position(|window| window == RESULTS_START)
        .ok_or(ResultsError::Missing)?;
    let found = words[start + RESULTS_START.len()..]
        .strip_suffix(&RESULTS_END)
        .ok_or(ResultsError::Missing)?;

    let mut expected = Vec::new();
    let mut memory = Memory::new();
    let counts = Kernel::ALL.map(|kernel| {
        let before = expected.len();
        kernel.run(&mut memory, &mut |word| {
            expected.push((kernel.name(), expected.len() - before, word));
        });
        (kernel.name(), expected.len() - before)
    });
    if expected.len() != found.len() {
        return Err(ResultsError::Count {
            expected: expected.len(),
            found: found.len(),
        });
    }

    let mut differing = expected
        .into_iter()
        .zip(found)
        .filter(|((_, _, expected), found)| expected != *found);
    match differing.next() {
        None => Ok(counts),
        Some(((kernel, index, expected), &found)) => Err(ResultsError::Mismatch {
            kernel,
            index,
            expected,
            found,
            total: 1 + differing.count(),
        }),
    }
}
