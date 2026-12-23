use core::{error::Error, fmt};

use vave_kernels::{Event, Kernel, Memory, RESULTS_START, load::Stage};

use crate::{
    RecordError,
    cost::{Cost, Meter},
    machine::power_on,
};

const WORD: usize = 4;

/// The reason why the cost of an image is unknown.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CostError {
    /// The image faulted, or did not end in time.
    Run(RecordError),
    /// The image wrote other words than the kernels of this computer.
    Mismatch {
        /// The name of the kernel of the first word that differs.
        kernel: &'static str,
    },
}

impl fmt::Display for CostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(error) => error.fmt(f),
            Self::Mismatch { kernel } => {
                write!(f, "the image does not give the results of {kernel}")
            }
        }
    }
}

impl Error for CostError {}

/// The cost of one block of a kernel, by stage.
#[derive(Clone, Debug, Default)]
pub struct BlockCost {
    stages: Vec<(Stage, Cost)>,
    code_lines: usize,
}

impl BlockCost {
    /// Returns each stage of the block once, in the order of its first end.
    #[must_use]
    pub fn stages(&self) -> &[(Stage, Cost)] {
        &self.stages
    }

    /// Returns the number of cache lines of 64 bytes from which the block ran, which
    /// are the misses of a block that starts without any of its code in the cache.
    #[must_use]
    pub const fn code_lines(&self) -> usize {
        self.code_lines
    }

    /// Returns the cost of all stages.
    #[must_use]
    pub fn total(&self) -> Cost {
        let mut total = Cost::default();
        for (_, cost) in &self.stages {
            total.add(cost);
        }
        total
    }

    fn add(&mut self, stage: Stage, cost: &Cost) {
        match self.stages.iter_mut().find(|(known, _)| *known == stage) {
            Some((_, sum)) => sum.add(cost),
            None => self.stages.push((stage, *cost)),
        }
    }
}

/// Runs `image`, which emits the results of all kernels, one instruction at a time,
/// and returns the blocks of each kernel that reports its stages.
///
/// The cost of a stage includes writing the word that ends it.
///
/// # Errors
///
/// Returns a [`CostError`] when the image faults, does not emit all results, or
/// emits others than this computer.
pub fn measure_load(
    image: &[u8],
    limit_ms: u64,
) -> Result<Vec<(&'static str, Vec<BlockCost>)>, CostError> {
    let mut events = Vec::new();
    let mut memory = Memory::new();
    for kernel in Kernel::ALL {
        kernel.trace(&mut memory, &mut |event| {
            events.push((kernel.name(), event));
        });
    }

    let mut board = power_on(image);
    let mut meter = Meter::default();
    let mut words_seen = 0;
    let mut start = None;
    let mut kernels: Vec<(&'static str, Vec<BlockCost>)> = Vec::new();
    loop {
        let fault = |reason, log: &[u8]| {
            CostError::Run(RecordError::Fault {
                reason,
                log: log.to_vec(),
            })
        };
        if let Err(reason) = board.step(&mut meter) {
            return Err(fault(reason, &board.soc().console));
        }
        let soc = board.soc();
        if soc.periph.ms() >= limit_ms {
            return Err(CostError::Run(RecordError::Timeout {
                limit_ms,
                log: soc.console.clone(),
            }));
        }
        let (words, _) = soc.console.as_chunks::<WORD>();
        if words.len() == words_seen {
            continue;
        }
        words_seen = words.len();
        let cost = meter.take();
        let Some(first) = start else {
            if words.ends_with(&RESULTS_START.map(u32::to_le_bytes)) {
                start = Some(words_seen);
            }
            continue;
        };
        let Some((kernel, event)) = events.get(words_seen - first - 1).copied() else {
            return Ok(kernels);
        };
        if words.last() != Some(&event.word().to_le_bytes()) {
            return Err(CostError::Mismatch { kernel });
        }
        match event {
            Event::BlockStart => {
                meter.forget_code_lines();
                match kernels.last_mut() {
                    Some((name, blocks)) if *name == kernel => blocks.push(BlockCost::default()),
                    _ => kernels.push((kernel, vec![BlockCost::default()])),
                }
            }
            Event::StageEnd(stage) => {
                if let Some(block) = kernels.last_mut().and_then(|(_, blocks)| blocks.last_mut()) {
                    block.add(stage, &cost);
                    block.code_lines = meter.code_lines();
                }
            }
            Event::Result(_) => {}
        }
    }
}
