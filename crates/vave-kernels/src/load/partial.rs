use super::{
    SetUp, TRACKS,
    busy::{self, FASTEST},
    kit::HITS,
    render_all, render_first, slowest,
    track::Instrument,
};
use crate::{BLOCK_FRAMES, Digest, EngineMemory, Event, bits};

/// A load that a caller renders a few blocks at a time.
///
/// Its state stays in the [`EngineMemory`] between two calls, as long as nothing else uses
/// that memory. Use it where one call may not last long, and a
/// [`Kernel`](crate::Kernel) of the same name otherwise. The blocks are those of that
/// kernel, bit for bit.
///
/// ```
/// use vave_kernels::{Event, Memory, load::PartialLoad};
///
/// let mut memory = Memory::new();
/// let mut memory = memory.engine();
/// let mut results = 0;
/// PartialLoad::Synthesizer.start(&mut memory);
/// for _ in 0..2 {
///     PartialLoad::Synthesizer.render(&mut memory, 1, &mut |event| {
///         results += u32::from(matches!(event, Event::Result(_)));
///     });
/// }
/// assert_eq!(results, 2);
/// ```
#[expect(
    clippy::exhaustive_enums,
    reason = "a program that times the loads has to name each of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartialLoad {
    /// The kernel `load`.
    Slowest,
    /// The kernel `load`, but a replaced drum hit ends at once instead of fading out.
    /// No kernel renders this.
    WithoutFade,
    /// The kernel `load-busy`.
    Busy,
    /// The kernel `load-track-breaks`.
    Breaks,
    /// The kernel `load-track-drums`.
    Drums,
    /// The kernel `load-track-synthesizer`.
    Synthesizer,
}

impl PartialLoad {
    /// Every load.
    pub const ALL: [Self; 6] = [
        Self::Slowest,
        Self::WithoutFade,
        Self::Busy,
        Self::Breaks,
        Self::Drums,
        Self::Synthesizer,
    ];

    /// Returns the name of the load, which is that of the kernel with the same blocks.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slowest => "load",
            Self::WithoutFade => "load-without-fade",
            Self::Busy => "load-busy",
            Self::Breaks => "load-track-breaks",
            Self::Drums => "load-track-drums",
            Self::Synthesizer => "load-track-synthesizer",
        }
    }

    /// Sets the load up in `memory`, whatever that held before.
    ///
    /// This takes longer than a block of the load, so it is not for the audio path.
    pub fn start(self, memory: &mut EngineMemory<'_>) {
        let (load, _) = memory.full_load();
        match self {
            Self::Slowest => load.start(),
            Self::WithoutFade => load.start_with(slowest(0)),
            Self::Busy => busy::start(load),
            Self::Breaks => load.start_with([Instrument::Breaks(FASTEST); TRACKS]),
            Self::Drums => load.start_with([Instrument::Drums(HITS); TRACKS]),
            Self::Synthesizer => load.start_with([Instrument::Synthesizer; TRACKS]),
        }
    }

    /// Renders the next `blocks` blocks of the load that [`start`](Self::start) set up
    /// in `memory`, and reports each of them with its stages and a digest of its
    /// output.
    pub fn render(self, memory: &mut EngineMemory<'_>, blocks: u8, emit: &mut dyn FnMut(Event)) {
        let (load, lines) = memory.full_load_as_it_is();
        let render: SetUp = match self {
            Self::Slowest | Self::WithoutFade | Self::Busy => render_all,
            Self::Breaks | Self::Drums | Self::Synthesizer => {
                |load, _, drive| render_first(1, load, drive)
            }
        };
        render(load, lines, &mut |process| {
            for _ in 0..blocks {
                let (mut left, mut right) = ([0.0; BLOCK_FRAMES], [0.0; BLOCK_FRAMES]);
                emit(Event::BlockStart);
                process(&mut left, &mut right, &mut |stage| {
                    emit(Event::StageEnd(stage));
                });
                let mut digest = Digest::new();
                for sample in left.into_iter().chain(right) {
                    digest.add(bits(sample));
                }
                emit(Event::Result(digest.value()));
            }
        });
    }
}
