//! The mixer, which adds the tracks, runs the shared delay and reverb, and limits the output.
//!
//! Its four parts [`ReverbSend`], [`Sum`], [`DelaySend`], and [`Master`] run in this order.
//! The reverb needs only what the tracks sent in the last block, so it can also run beside the
//! tracks, or beside the sum and the delay. [`Mixer::mix`] runs all parts. Two cores do the same
//! with [`Mixer::reverb_work`] and [`Mixer::finish`], or with [`Mixer::works`] and
//! [`Mixer::end`]. [`Mixer::split`] lends the parts to a caller that times each one.

mod level;
mod master;
mod metronome;
mod sends;
mod sum;
mod values;

use vave_dsp::reverb::Reverb;
use vave_mod::Norm;
use vave_seq::{BlockOutput, TRACKS, TrackIndex};

use crate::{StereoBlock, TrackAudio};

pub use master::Master;
pub use sends::{DelaySend, ReverbSend};
pub use sum::Sum;

/// The number of samples in the line of the delay: one for each frame of the longest time,
/// and eight more.
pub const DELAY_SAMPLES: usize = 44_108;

/// The most memory that the mixer may take.
const MIXER_BYTES: usize = 7168;

const _: () = assert!(
    size_of::<Mixer>() <= MIXER_BYTES,
    "the mixer needs more memory than planned"
);

/// The reason why a change of the mixer was refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerError {
    /// No parameter of [`MIXER`](crate::MIXER) has the number.
    UnknownParameter,
}

impl core::fmt::Display for MixerError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::UnknownParameter => "unknown parameter of the mixer",
        })
    }
}

impl core::error::Error for MixerError {}

/// A new value for a parameter of the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixerChange {
    number: u8,
    value: Norm,
}

impl MixerChange {
    /// Creates a change of the parameter that has `number` in [`MIXER`](crate::MIXER).
    #[must_use]
    pub const fn new(number: u8, value: Norm) -> Self {
        Self { number, value }
    }
}

/// What a performer does with the tracks for the moment, which no project stores.
///
/// # Examples
///
/// ```
/// use vave_engine::mixer::Performance;
/// use vave_seq::TrackIndex;
///
/// let drums = TrackIndex::new(1)?;
/// let performance = Performance::NONE.with_solo(drums, true).with_reverb_throw(drums, true);
/// assert_ne!(performance, Performance::NONE);
/// assert_eq!(performance.with_solo(drums, false).with_reverb_throw(drums, false), Performance::NONE);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Performance {
    solo: [bool; TRACKS],
    /// The throws of each track to the delay and to the reverb.
    throws: [[bool; 2]; TRACKS],
}

impl Performance {
    /// No solo and no throw.
    pub const NONE: Self = Self {
        solo: [false; TRACKS],
        throws: [[false; 2]; TRACKS],
    };

    /// Sets whether a track is solo. While any track is, those that are not are silent.
    #[must_use]
    pub fn with_solo(mut self, track: TrackIndex, is_solo: bool) -> Self {
        if let Some(solo) = self.solo.get_mut(usize::from(track.number())) {
            *solo = is_solo;
        }
        self
    }

    /// Sets whether a track goes to the delay at full level, whatever its send is.
    #[must_use]
    pub fn with_delay_throw(mut self, track: TrackIndex, is_thrown: bool) -> Self {
        if let Some([delay, _]) = self.throws.get_mut(usize::from(track.number())) {
            *delay = is_thrown;
        }
        self
    }

    /// Sets whether a track goes to the reverb at full level, whatever its send is.
    #[must_use]
    pub fn with_reverb_throw(mut self, track: TrackIndex, is_thrown: bool) -> Self {
        if let Some([_, reverb]) = self.throws.get_mut(usize::from(track.number())) {
            *reverb = is_thrown;
        }
        self
    }

    fn is_heard(&self, track: usize) -> bool {
        self.solo.get(track) == Some(&true) || !self.solo.contains(&true)
    }
}

/// The memory of the shared delay and of the shared reverb.
///
/// The caller fills it with zeros before the first block and then lends the same memory each
/// time.
#[derive(Debug)]
pub struct Lines<'a> {
    delay: &'a mut [i16; DELAY_SAMPLES],
    reverb: &'a mut [i16; Reverb::LINE_SAMPLES],
}

impl<'a> Lines<'a> {
    /// Creates the pair from the memory of each effect.
    pub const fn new(
        delay: &'a mut [i16; DELAY_SAMPLES],
        reverb: &'a mut [i16; Reverb::LINE_SAMPLES],
    ) -> Self {
        Self { delay, reverb }
    }
}

/// The reverb of a block, which another core may render beside the tracks.
///
/// It borrows the whole mixer, so nothing else can use the mixer before the work is over:
///
/// ```compile_fail,E0499
/// use vave_dsp::reverb::Reverb;
/// use vave_engine::mixer::{Mixer, MixerChange};
/// use vave_mod::Norm;
///
/// let mut line = [0; Reverb::LINE_SAMPLES];
/// let mut mixer = Mixer::new();
/// let mut work = mixer.reverb_work(&mut line);
/// let _ = mixer.apply(MixerChange::new(5, Norm::ZERO));
/// work.run();
/// ```
#[derive(Debug)]
pub struct ReverbWork<'a> {
    last: &'a StereoBlock,
    send: &'a mut ReverbSend,
    line: &'a mut [i16; Reverb::LINE_SAMPLES],
}

impl ReverbWork<'_> {
    /// Renders the echoes, once for each block. The function is safe to call in the audio path.
    pub fn run(&mut self) {
        self.send.run(self.last, self.line);
    }
}

/// The sum of the tracks and the delay of a block, which can run at the same time as the
/// [`ReverbWork`] of that block.
#[derive(Debug)]
pub struct SumWork<'a> {
    sum: sum::NextSum<'a>,
    delay: &'a mut DelaySend,
    line: &'a mut [i16; DELAY_SAMPLES],
}

impl SumWork<'_> {
    /// Adds the tracks and renders the repeats, once for each block.
    ///
    /// `events` belongs to the same block and gives the tempo. The function is safe to call in
    /// the audio path.
    pub fn run(
        &mut self,
        tracks: [&TrackAudio; TRACKS],
        performance: &Performance,
        events: &BlockOutput,
    ) {
        self.sum.run(tracks, performance);
        self.delay.run(self.sum.buses.delay(), events, self.line);
    }
}

/// What became of the [`ReverbWork`] of a block.
#[expect(
    clippy::exhaustive_enums,
    reason = "the work of a block is either done or lost"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Echoes {
    /// The echoes are those of this block.
    Rendered,
    /// The core with the work was lost, so its echoes may be half written. The mix leaves them
    /// out.
    Lost,
}

/// What all tracks share: their sum, the delay, the reverb, and the end of the output.
///
/// # Examples
///
/// ```
/// use vave_dsp::reverb::Reverb;
/// use vave_engine::{
///     StereoBlock, TrackAudio,
///     mixer::{DELAY_SAMPLES, Lines, Mixer, MixerChange, Performance},
/// };
/// use vave_mod::Norm;
/// use vave_seq::BlockOutput;
///
/// let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
/// let mut lines = Lines::new(
///     delay.as_mut_slice().try_into()?,
///     reverb.as_mut_slice().try_into()?,
/// );
/// let mut mixer = Mixer::new();
/// mixer.apply(MixerChange::new(6, Norm::HALF))?;
///
/// let tracks = [&TrackAudio::SILENT; 4];
/// let (events, mut output) = (BlockOutput::new(), StereoBlock::SILENT);
/// mixer.mix(tracks, &Performance::NONE, &events, &mut lines, &mut output);
/// assert!(output.left().iter().all(|sample| *sample == 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Mixer {
    sum: Sum,
    delay: DelaySend,
    reverb: ReverbSend,
    master: Master,
}

impl Mixer {
    /// Creates a mixer whose parameters have their defaults.
    ///
    /// Its output starts silent and rises over 4,096 frames.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sum: Sum::new(),
            delay: DelaySend::new(),
            reverb: ReverbSend::new(),
            master: Master::new(),
        }
    }

    /// Changes a parameter from the next block on.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// Returns [`MixerError::UnknownParameter`] for a number that [`MIXER`](crate::MIXER)
    /// does not declare, and then changes nothing.
    pub fn apply(&mut self, change: MixerChange) -> Result<(), MixerError> {
        let MixerChange { number, value } = change;
        let is_known = self.sum.buses.mutes.set(number, value)
            || self.delay.values.set(number, value)
            || self.reverb.values.set(number, value)
            || self.master.values.set(number, value);
        if is_known {
            Ok(())
        } else {
            Err(MixerError::UnknownParameter)
        }
    }

    /// Lends the parts to a caller that decides which core runs each.
    pub const fn split(&mut self) -> (&mut Sum, &mut DelaySend, &mut ReverbSend, &mut Master) {
        (
            &mut self.sum,
            &mut self.delay,
            &mut self.reverb,
            &mut self.master,
        )
    }

    /// Writes the mix of a block over `output`.
    ///
    /// `events` belongs to the same block and gives the tempo. The function is safe to call
    /// in the audio path.
    pub fn mix(
        &mut self,
        tracks: [&TrackAudio; TRACKS],
        performance: &Performance,
        events: &BlockOutput,
        lines: &mut Lines<'_>,
        output: &mut StereoBlock,
    ) {
        self.reverb_work(lines.reverb).run();
        let echoes = Echoes::Rendered;
        self.finish(tracks, performance, events, lines.delay, echoes, output);
    }

    /// Lends the reverb of the next block, whose echoes [`finish`](Self::finish) then mixes.
    ///
    /// `line` holds zeros before the first block, and the same memory afterwards. The function
    /// is safe to call in the audio path.
    pub const fn reverb_work<'a>(
        &'a mut self,
        line: &'a mut [i16; Reverb::LINE_SAMPLES],
    ) -> ReverbWork<'a> {
        ReverbWork {
            last: self.sum.reverb(),
            send: &mut self.reverb,
            line,
        }
    }

    /// Lends both works of the next block that may run at the same time, after its tracks.
    ///
    /// [`end`](Self::end) follows them. The lines hold zeros before the first block, and the same
    /// memory afterwards. The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::thread;
    ///
    /// use vave_dsp::reverb::Reverb;
    /// use vave_engine::{
    ///     StereoBlock, TrackAudio,
    ///     mixer::{DELAY_SAMPLES, Echoes, Lines, Mixer, Performance},
    /// };
    /// use vave_seq::BlockOutput;
    ///
    /// let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
    /// let mut lines = Lines::new(
    ///     delay.as_mut_slice().try_into()?,
    ///     reverb.as_mut_slice().try_into()?,
    /// );
    /// let mut mixer = Mixer::new();
    /// let (tracks, events) = ([&TrackAudio::SILENT; 4], BlockOutput::new());
    /// let (mut sum, mut reverb) = mixer.works(&mut lines);
    /// thread::scope(|scope| {
    ///     scope.spawn(|| reverb.run());
    ///     sum.run(tracks, &Performance::NONE, &events);
    /// });
    /// let mut output = StereoBlock::SILENT;
    /// mixer.end(&events, Echoes::Rendered, &mut output);
    /// assert!(output.left().iter().all(|sample| *sample == 0.0));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub const fn works<'a>(
        &'a mut self,
        lines: &'a mut Lines<'_>,
    ) -> (SumWork<'a>, ReverbWork<'a>) {
        let (sum, last) = self.sum.split();
        let sum = SumWork {
            sum,
            delay: &mut self.delay,
            line: lines.delay,
        };
        let reverb = ReverbWork {
            last,
            send: &mut self.reverb,
            line: lines.reverb,
        };
        (sum, reverb)
    }

    /// Writes the mix of a block over `output`, after its reverb.
    ///
    /// `line` is the memory of the delay, which holds zeros before the first block. Once echoes
    /// were lost, they are lost in every later block too. The function is safe to call in the
    /// audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::reverb::Reverb;
    /// use vave_engine::{
    ///     StereoBlock, TrackAudio,
    ///     mixer::{DELAY_SAMPLES, Echoes, Mixer, Performance},
    /// };
    /// use vave_seq::BlockOutput;
    ///
    /// let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
    /// let mut mixer = Mixer::new();
    /// let mut work = mixer.reverb_work(reverb.as_mut_slice().try_into()?);
    /// // Another core can do this while the tracks render.
    /// work.run();
    ///
    /// let tracks = [&TrackAudio::SILENT; 4];
    /// let (events, mut output) = (BlockOutput::new(), StereoBlock::SILENT);
    /// let line = delay.as_mut_slice().try_into()?;
    /// mixer.finish(tracks, &Performance::NONE, &events, line, Echoes::Rendered, &mut output);
    /// assert!(output.left().iter().all(|sample| *sample == 0.0));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub fn finish(
        &mut self,
        tracks: [&TrackAudio; TRACKS],
        performance: &Performance,
        events: &BlockOutput,
        line: &mut [i16; DELAY_SAMPLES],
        echoes: Echoes,
        output: &mut StereoBlock,
    ) {
        let mut sum = SumWork {
            sum: self.sum.split().0,
            delay: &mut self.delay,
            line,
        };
        sum.run(tracks, performance, events);
        self.end(events, echoes, output);
    }

    /// Writes the mix of a block over `output`, after both works of the block.
    ///
    /// `events` belongs to the same block and gives the clicks. Once echoes were lost, they are
    /// lost in every later block too. The function is safe to call in the audio path.
    pub fn end(&mut self, events: &BlockOutput, echoes: Echoes, output: &mut StereoBlock) {
        static SILENT: StereoBlock = StereoBlock::SILENT;

        let echoes = match echoes {
            Echoes::Rendered => self.reverb.output(),
            Echoes::Lost => &SILENT,
        };
        self.master.run(
            self.sum.dry(),
            self.delay.output(),
            echoes,
            events.click(),
            output,
        );
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}
