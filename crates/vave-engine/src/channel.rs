//! The channel of a track, which sets its level, its place, and its sends.

use vave_dsp::StereoGain;
use vave_mod::{Patch, Place, TrackModulation};

use crate::{
    CHANNEL,
    audio::TickAudio,
    context::{ParameterTable, table_size},
};

/// The numbers of the parameters.
mod number {
    pub(super) const LEVEL: u8 = 4;
    pub(super) const PAN: u8 = 5;
    pub(super) const SENDS: [u8; 2] = [6, 7];
}

/// The last step of a track, after its instrument and its inserts.
///
/// The pan is a balance: it lowers the channel on the other side and leaves the nearer one as
/// it is, so a stereo sound keeps its level on that side.
///
/// # Examples
///
/// ```
/// use vave_engine::{CHANNEL, TrackAudio, channel::Channel};
/// use vave_mod::{Norm, PatchChange, Place, SongPosition, TrackModulation};
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))?;
/// for (number, value) in [(4, Norm::ONE), (5, Norm::ONE)] {
///     let parameter = modulation.patch().parameter(Place::Channel, number);
///     modulation.apply(&PatchChange::Base(parameter.ok_or("none")?, value))?;
/// }
/// modulation.tick(SongPosition::START);
///
/// let mut channel = Channel::new(modulation.patch());
/// let mut audio = TrackAudio::SILENT;
/// for (_, mut tick) in audio.ticks_mut() {
///     for samples in tick.channels() {
///         samples.fill(0.5);
///     }
///     channel.process(&modulation, &mut tick);
/// }
/// let [left, right] = audio.channels();
/// assert!(left.iter().all(|sample| *sample == 0.0));
/// assert!(right.iter().all(|sample| (sample - 0.5).abs() < 1e-6));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Channel {
    table: ParameterTable<{ table_size(&CHANNEL) }>,
    /// What moves the sound, or `None` before the first tick.
    motion: Option<Motion>,
}

/// The gains of both sides, and the glides whose products they are.
#[derive(Clone, Debug)]
struct Motion {
    level: Glide,
    /// The factors with which the pan lowers the left and the right side.
    balance: [Glide; 2],
    gain: StereoGain,
    sends: [Glide; 2],
}

impl Motion {
    const fn new(level: f32, [left, right]: [f32; 2], [delay, reverb]: [f32; 2]) -> Self {
        Self {
            level: Glide::new(level),
            balance: [Glide::new(left), Glide::new(right)],
            gain: StereoGain::new(level * left, level * right),
            sends: [Glide::new(delay), Glide::new(reverb)],
        }
    }
}

/// A value that takes some ticks to reach each new end.
#[derive(Clone, Copy, Debug)]
struct Glide {
    end: f32,
    /// The change in each tick.
    step: f32,
    /// The number of ticks until the value reaches its end.
    ticks: u8,
}

impl Glide {
    /// The number of ticks in which a change that nothing but the user makes is over.
    const TICKS: u8 = 4;

    const fn new(value: f32) -> Self {
        Self {
            end: value,
            step: 0.0,
            ticks: 0,
        }
    }

    /// Moves one tick ahead and returns the new value.
    ///
    /// `is_moved` tells whether something else than the user has given the parameter its
    /// value. The value is then at its end after this tick, also if it was on its way there.
    #[expect(
        clippy::float_cmp,
        reason = "an end that differs at all needs a new glide"
    )]
    fn tick(&mut self, end: f32, is_moved: impl FnOnce() -> bool) -> f32 {
        let is_new = end != self.end;
        if (is_new || self.ticks > 1) && is_moved() {
            self.move_to(end, 1);
        } else if is_new {
            self.move_to(end, Self::TICKS);
        }
        self.ticks = self.ticks.saturating_sub(1);
        self.value()
    }

    fn move_to(&mut self, end: f32, ticks: u8) {
        self.step = (end - self.value()) / f32::from(ticks);
        self.end = end;
        self.ticks = ticks;
    }

    fn value(&self) -> f32 {
        self.end - self.step * f32::from(self.ticks)
    }
}

impl Channel {
    /// The channel of a track without a patch, which is silent.
    pub(crate) const EMPTY: Self = Self {
        table: ParameterTable::EMPTY,
        motion: None,
    };

    /// Finds the parameters again after the module of the channel has changed. The gains move
    /// on from where they are.
    pub(crate) fn follow(&mut self, patch: &Patch) {
        self.table = ParameterTable::new(patch, Place::Channel);
    }

    /// Creates the channel of a track whose patch holds [`CHANNEL`] in [`Place::Channel`].
    ///
    /// Without that module, the track is silent.
    #[must_use]
    pub fn new(patch: &Patch) -> Self {
        Self {
            table: ParameterTable::new(patch, Place::Channel),
            motion: None,
        }
    }

    /// Changes the level and the place of a tick, and sets its sends.
    ///
    /// `modulation` has computed the values for the end of the tick. The gains reach a level,
    /// a pan, or a send that a lane, a modulator, or a new note has given its value at that
    /// end, as [`TrackModulation::is_moved`] says. Any other change of them takes 128 frames,
    /// because a turned knob or macro would click in a single tick. The level, the pan, and
    /// each send move in a straight line. While the level and the pan both move, the gains
    /// move in a straight line over each tick. In the first tick, they are there at once. The
    /// function is safe to call in the audio path.
    pub fn process(&mut self, modulation: &TrackModulation, tick: &mut TickAudio<'_>) {
        let value = |number| self.table.track_value(modulation, number);
        let (level, pan) = (value(number::LEVEL), value(number::PAN));
        let balance = [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)];
        let sends = number::SENDS.map(value);
        let is_moved = |number| {
            let parameter = self.table.get(number);
            parameter.is_some_and(|parameter| modulation.is_moved(parameter))
        };
        let motion = self
            .motion
            .get_or_insert(Motion::new(level, balance, sends));
        let level = motion.level.tick(level, || is_moved(number::LEVEL));
        let [left, right] = &mut motion.balance;
        let left = level * left.tick(balance[0], || is_moved(number::PAN));
        let right = level * right.tick(balance[1], || is_moved(number::PAN));
        motion.gain.set(left, right);
        motion.gain.process(tick.left, tick.right);
        let [delay, reverb] = &mut motion.sends;
        *tick.sends = [
            delay.tick(sends[0], || is_moved(number::SENDS[0])),
            reverb.tick(sends[1], || is_moved(number::SENDS[1])),
        ];
    }
}
