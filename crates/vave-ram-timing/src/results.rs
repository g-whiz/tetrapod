use crate::{CASES, Case, MAX_SAMPLES, RESULT_WORDS, STAGE_WORDS, StageTimes, Work};

/// The number of words before the first measurement.
pub const HEADER_WORDS: usize = 8;

/// The number of words of a [`Measurement`].
pub const CASE_WORDS: usize = 12;

const MARKER: u32 = u32::from_le_bytes(*b"VBRT");
const VERSION: u32 = 2;

#[expect(
    clippy::cast_possible_truncation,
    reason = "the assertion below shows that the number has 32 bits"
)]
const CASE_COUNT: u32 = CASES.len() as u32;
const _: () = assert!(CASE_COUNT as usize == CASES.len());

/// The number of cases that are a load.
pub const LOADS: usize = Case::number_among_loads(CASES.len());

/// What the program finds before it changes a register.
#[expect(
    clippy::exhaustive_structs,
    reason = "the program fills in every field, and the layout has a version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// The control register of TIMER4.
    pub timer_control: u32,
    /// The register that enables the cycle counter.
    pub counter_control: u32,
}

impl Header {
    /// Returns the words of the header.
    #[must_use]
    pub fn words(self) -> [u32; HEADER_WORDS] {
        [
            MARKER,
            VERSION,
            CASE_COUNT,
            self.timer_control,
            self.counter_control,
            0,
            0,
            0,
        ]
    }
}

/// The smallest, the median, and the largest of the samples, and their sum.
#[expect(
    clippy::exhaustive_structs,
    reason = "a report shows every field, and the layout has a version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spread {
    /// The smallest sample.
    pub smallest: u32,
    /// The smallest sample that half of the samples do not exceed.
    pub median: u32,
    /// The largest sample.
    pub largest: u32,
    /// The sum of the samples, which wraps.
    pub sum: u32,
}

impl Spread {
    /// Sorts the samples and describes them. The result is zero without a sample.
    #[must_use]
    pub fn of(samples: &mut [u32]) -> Self {
        sort(samples);
        let (Some(smallest), Some(largest)) = (samples.first(), samples.last()) else {
            return Self::default();
        };
        Self {
            smallest: *smallest,
            median: samples[(samples.len() - 1) / 2],
            largest: *largest,
            sum: samples
                .iter()
                .fold(0, |sum, sample| sum.wrapping_add(*sample)),
        }
    }
}

/// Sorts at most [`MAX_SAMPLES`] samples. The sort of the standard library would add
/// code for long slices, which never runs.
fn sort(samples: &mut [u32]) {
    for end in 2..=samples.len() {
        for place in (1..end).rev() {
            if let Some([before, after]) = samples.get_mut(place - 1..=place)
                && *before > *after
            {
                core::mem::swap(before, after);
            }
        }
    }
}

/// What the program measured for one case.
#[expect(
    clippy::exhaustive_structs,
    reason = "the program fills in every field, and the layout has a version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measurement {
    /// The number of samples, which is 0 for a case that has not run.
    pub samples: u32,
    /// The samples of the cycle counter.
    pub cycles: Spread,
    /// The samples of TIMER4 in ticks. All are 0 if the program did not use it.
    pub ticks: Spread,
    /// A check word over the output of the case.
    pub digest: u32,
    /// Whether TIMER4 stood still before the case, so that the program could use it.
    pub is_timer_free: bool,
}

impl Measurement {
    /// Returns the words of the measurement.
    #[must_use]
    pub fn words(&self) -> [u32; CASE_WORDS] {
        let (cycles, ticks) = (self.cycles, self.ticks);
        [
            self.samples,
            cycles.smallest,
            cycles.median,
            cycles.largest,
            cycles.sum,
            ticks.smallest,
            ticks.median,
            ticks.largest,
            ticks.sum,
            self.digest,
            self.is_timer_free.into(),
            0,
        ]
    }

    fn from_words(words: &[u32; CASE_WORDS]) -> Option<Self> {
        let [
            samples,
            c0,
            c1,
            c2,
            c3,
            t0,
            t1,
            t2,
            t3,
            digest,
            free @ (0 | 1),
            0,
        ] = *words
        else {
            return None;
        };
        let spread = |smallest, median, largest, sum| Spread {
            smallest,
            median,
            largest,
            sum,
        };
        usize::try_from(samples)
            .is_ok_and(|samples| samples <= MAX_SAMPLES)
            .then_some(Self {
                samples,
                cycles: spread(c0, c1, c2, c3),
                ticks: spread(t0, t1, t2, t3),
                digest,
                is_timer_free: free == 1,
            })
    }
}

/// The results of a run, as the computer reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Results {
    header: Header,
    measurements: [Measurement; CASES.len()],
    loads: [StageTimes; LOADS],
}

impl Results {
    /// Reads the bytes of the results, little-endian as in the RAM.
    ///
    /// Returns `None` for bytes that this version of the program does not write.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (chunks, []) = bytes.as_chunks::<4>() else {
            return None;
        };
        if chunks.len() != RESULT_WORDS {
            return None;
        }
        let mut words = [0; RESULT_WORDS];
        for (word, chunk) in words.iter_mut().zip(chunks) {
            *word = u32::from_le_bytes(*chunk);
        }
        let (start, cases) = words.split_first_chunk::<HEADER_WORDS>()?;
        let header = Header {
            timer_control: start[3],
            counter_control: start[4],
        };
        if *start != header.words() {
            return None;
        }
        let mut measurements = [Measurement::default(); CASES.len()];
        let (cases, stages) = cases.split_at(CASES.len() * CASE_WORDS);
        let (cases, _) = cases.as_chunks::<CASE_WORDS>();
        for (measurement, words) in measurements.iter_mut().zip(cases) {
            *measurement = Measurement::from_words(words)?;
        }
        let mut loads = [StageTimes::default(); LOADS];
        let (stages, _) = stages.as_chunks::<STAGE_WORDS>();
        for (load, words) in loads.iter_mut().zip(stages) {
            *load = StageTimes::from_words(words);
        }
        Some(Self {
            header,
            measurements,
            loads,
        })
    }

    /// Returns the bytes from which [`parse`](Self::parse) reads these results.
    #[must_use]
    pub fn to_bytes(self) -> [u8; 4 * RESULT_WORDS] {
        let mut bytes = [0; 4 * RESULT_WORDS];
        let header = self.header.words();
        let measurements = self.measurements.iter().flat_map(Measurement::words);
        let stages = self.loads.iter().flat_map(StageTimes::words);
        let (places, _) = bytes.as_chunks_mut::<4>();
        for (place, word) in places
            .iter_mut()
            .zip(header.into_iter().chain(measurements).chain(stages))
        {
            *place = word.to_le_bytes();
        }
        bytes
    }

    /// Returns what the program found at its start.
    #[must_use]
    pub const fn header(&self) -> Header {
        self.header
    }

    /// Returns the measurements in the order of [`CASES`].
    #[must_use]
    pub const fn measurements(&self) -> &[Measurement; CASES.len()] {
        &self.measurements
    }

    /// Returns the stages of the case at `index` in [`CASES`], or `None` for a case that
    /// is not a load.
    #[must_use]
    pub fn stages(&self, index: usize) -> Option<&StageTimes> {
        let case = CASES.get(index)?;
        matches!(case.work, Work::Load(_))
            .then(|| self.loads.get(Case::number_among_loads(index)))
            .flatten()
    }
}
