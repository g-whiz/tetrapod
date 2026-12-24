use vave_dsp::{FadeOut, StereoGain, TICK_FRAMES, three_bit::Decoder};

use crate::{Recording, TickBuffer};

/// The end of a slice of a break after another one has taken its voice.
///
/// The slice goes on from where it is and fades out over [`FadeOut::FRAMES`] frames from
/// the start of a control tick. It reads no parameters any more.
///
/// # Examples
///
/// ```
/// use vave_dsp::{FadeOut, StereoGain, TICK_FRAMES, decoder::Speed, three_bit::Decoder};
/// use vave_engine::{Recording, SampleFormat, voices::Tail};
///
/// let data = [0; 192];
/// let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 505, 1)?];
/// let mut tail = Tail::new();
/// tail.start(0, Decoder::new(Speed::new(1.0)?), 1.0, &StereoGain::new(0.5, 0.5));
///
/// let (mut left, mut right) = ([0.0; TICK_FRAMES as usize], [0.0; TICK_FRAMES as usize]);
/// for _ in 0..FadeOut::FRAMES / left.len() {
///     assert!(tail.is_sounding());
///     tail.add(&recordings, &mut left, &mut right);
/// }
/// assert!(!tail.is_sounding());
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct Tail(Option<Slice>);

#[derive(Clone, Debug)]
struct Slice {
    recording: u8,
    decoder: Decoder,
    level: f32,
    fade: FadeOut,
}

impl Tail {
    /// Creates a tail that is silent until [`start`](Self::start).
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    /// Lets a slice fade out from the next call of [`add`](Self::add) on, in place of the
    /// slice that the tail held.
    ///
    /// The caller calls the function before `add` in the tick in which the new note
    /// starts. A tail that begins a tick later can still sound when the next slice needs
    /// it, and is then cut off.
    ///
    /// `recording` is the place of the recording among those that `add` gets. `level` is
    /// the present level of the envelope, which stays as it is, and `gain` holds the
    /// present gains. All of them have to be finite. The function is safe to call in the
    /// audio path.
    pub fn start(&mut self, recording: u8, decoder: Decoder, level: f32, gain: &StereoGain) {
        self.0 = Some(Slice {
            recording,
            decoder,
            level,
            fade: gain.fade_out(),
        });
    }

    /// Adds the next tick of the slice to both channels.
    ///
    /// The tail falls silent if its recording is missing or has another format. The function is
    /// safe to call in the audio path.
    pub fn add(
        &mut self,
        recordings: &[Recording<'_>],
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        let Some(slice) = &mut self.0 else {
            return;
        };
        let Some(recording) = recordings.get(usize::from(slice.recording)) else {
            self.0 = None;
            return;
        };
        let mut samples: TickBuffer = [0.0; TICK_FRAMES as usize];
        let result = recording.render_three_bit(&mut slice.decoder, &mut samples);
        for sample in &mut samples {
            *sample *= slice.level;
        }
        slice.fade.add(&samples, left, right);
        if result.is_err() || slice.fade.is_over() {
            self.0 = None;
        }
    }

    /// Returns whether the slice still sounds.
    #[must_use]
    pub const fn is_sounding(&self) -> bool {
        self.0.is_some()
    }
}
