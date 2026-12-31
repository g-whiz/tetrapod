use vave_dsp::{decoder::Speed, exp2};
use vave_mod::{Norm, Sum};

use crate::{Recording, recording::to_f32, tables::CHOP};

const QUARTER_NOTES_PER_BAR: f32 = 4.0;

/// What decides how fast a chop plays.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChopSpeed {
    /// The chop keeps the speed, and with it the pitch, of its recording.
    Fixed,
    /// The bars of the recording last as long as those of the song, which changes the pitch,
    /// too.
    Tempo,
    /// As `Tempo`, but the pitch stays that of the recording, as in early samplers. The chop
    /// plays in cycles, short pieces that repeat or skip parts of the recording.
    Stretch,
    /// The same, but the chop lasts a part or a multiple of its own time, whatever the tempo.
    Free,
}

impl ChopSpeed {
    const ALL: [Self; 4] = [Self::Fixed, Self::Tempo, Self::Stretch, Self::Free];

    /// Returns whether a chop plays in cycles, so that its pitch and its length are independent.
    #[must_use]
    pub const fn is_stretched(self) -> bool {
        matches!(self, Self::Stretch | Self::Free)
    }
}

/// What ends a chop, beside its last sample and the next chop.
#[expect(
    clippy::exhaustive_enums,
    reason = "a chop either ends with its note or it does not"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChopMode {
    /// Nothing. The chop plays to its last sample, however long its note is, and can fade out
    /// on the way.
    Shot,
    /// The end of its note, after which the release begins. An attack comes first.
    Envelope,
}

/// The groups of chops that end each other, from 1 on, and before them the place without one.
const CHOKE_CHOICES: u8 = 5;

/// The value of each choice. The processor would divide by 5 with a product of 64 bits, which
/// can fail there, so the compiler divides.
const CHOKE_VALUES: [Norm; CHOKE_CHOICES as usize] = {
    let mut values = [Norm::ZERO; CHOKE_CHOICES as usize];
    let mut choice = 0;
    while choice < CHOKE_CHOICES {
        values[choice as usize] = Norm::for_choice(choice, CHOKE_CHOICES);
        choice += 1;
    }
    values
};

/// A value from 0 to 1 in a byte. The number of steps makes half a decibel, the centre of
/// the pan, and the default of the attack whole numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Share(u8);

impl Share {
    const STEPS: u8 = 240;

    fn new(value: Norm) -> Self {
        Self::nearest(value.to_f32() * f32::from(Self::STEPS))
    }

    fn norm(self) -> Norm {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the product lies between 0 and the largest value"
        )]
        Norm::saturating((self.to_f32() * f32::from(Norm::ONE.steps()) + 0.5) as u16)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the number lies between 0 and the number of steps"
    )]
    fn nearest(steps: f32) -> Self {
        Self(((steps + 0.5) as u8).min(Self::STEPS))
    }

    fn to_f32(self) -> f32 {
        const STEP: f32 = 1.0 / Share::STEPS as f32;
        f32::from(self.0) * STEP
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        if byte <= Self::STEPS {
            Some(Self(byte))
        } else {
            None
        }
    }
}

/// How a chop sounds, with the values that [`CHOP`] describes.
///
/// Each value has a number, which is that of its description. A level, a position, a time, and
/// the fade-out are stored in 240 steps, so a value that is read back can differ a little
/// from the one that was set.
///
/// # Examples
///
/// ```
/// use vave_engine::chops::{ChopMode, ChopSettings};
/// use vave_mod::Norm;
///
/// let settings = ChopSettings::DEFAULT.with(ChopSettings::FADE_OUT, Norm::HALF);
/// assert_eq!(settings.mode(), ChopMode::Shot);
/// assert_eq!(settings.gain_before_end(0.5), 1.0);
/// assert_eq!(settings.gain_before_end(0.25), 0.25);
/// assert_eq!(settings.gain_before_end(0.0), 0.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChopSettings {
    speed: ChopSpeed,
    mode: ChopMode,
    pitch: Norm,
    level: Share,
    pan: Share,
    fade_out: Share,
    attack: Share,
    release: Share,
    cycle: Share,
    length: Share,
    /// The choke group, or 0 for none.
    choke: u8,
}

impl ChopSettings {
    /// The number of the speed, whose choices are those of [`ChopSpeed`].
    pub const SPEED: u8 = 0;
    /// The number of the pitch.
    pub const PITCH: u8 = 1;
    /// The number of the level.
    pub const LEVEL: u8 = 2;
    /// The number of the position between left and right.
    pub const PAN: u8 = 3;
    /// The number of the mode, whose choices are those of [`ChopMode`].
    pub const MODE: u8 = 4;
    /// The number of the fade-out, which is the part of the chop that it takes.
    pub const FADE_OUT: u8 = 5;
    /// The number of the attack.
    pub const ATTACK: u8 = 6;
    /// The number of the release.
    pub const RELEASE: u8 = 7;
    /// The number of the length of a cycle, which a time-stretch uses.
    pub const CYCLE: u8 = 8;
    /// The number of the length of the chop with [`ChopSpeed::Free`], compared with its own.
    pub const LENGTH: u8 = 9;
    /// The number of the choke group, whose first choice is none.
    pub const CHOKE: u8 = 10;

    /// The settings of a new chop. It plays once at its own speed, does not fade out, and is in
    /// the choke group 1, so all new chops end each other.
    pub const DEFAULT: Self = Self {
        speed: ChopSpeed::Fixed,
        mode: ChopMode::Shot,
        pitch: Norm::HALF,
        level: Share(Share::STEPS),
        pan: Share(Share::STEPS / 2),
        fade_out: Share(0),
        attack: Share(24),
        release: Share(42),
        cycle: Share(170),
        length: Share(96),
        choke: 1,
    };

    /// The bytes of [`to_bytes`](Self::to_bytes).
    pub const BYTES: usize = 12;

    const MODES: [ChopMode; 2] = [ChopMode::Shot, ChopMode::Envelope];

    /// Returns the value with this number, or 0 if there is none.
    #[must_use]
    pub fn value(self, number: u8) -> Norm {
        match number {
            Self::SPEED => Norm::for_choice(self.speed as u8, count(&ChopSpeed::ALL)),
            Self::PITCH => self.pitch,
            Self::LEVEL => self.level.norm(),
            Self::PAN => self.pan.norm(),
            Self::MODE => Norm::for_choice(self.mode as u8, count(&Self::MODES)),
            Self::FADE_OUT => self.fade_out.norm(),
            Self::ATTACK => self.attack.norm(),
            Self::RELEASE => self.release.norm(),
            Self::CYCLE => self.cycle.norm(),
            Self::LENGTH => self.length.norm(),
            Self::CHOKE => CHOKE_VALUES
                .get(usize::from(self.choke))
                .copied()
                .unwrap_or(Norm::ZERO),
            _ => Norm::ZERO,
        }
    }

    /// Returns the same settings with another value. An unknown number changes nothing.
    #[must_use]
    pub fn with(mut self, number: u8, value: Norm) -> Self {
        match number {
            Self::SPEED => self.speed = chosen(&ChopSpeed::ALL, value).unwrap_or(self.speed),
            Self::PITCH => self.pitch = value,
            Self::LEVEL => self.level = Share::new(value),
            Self::PAN => self.pan = Share::new(value),
            Self::MODE => self.mode = chosen(&Self::MODES, value).unwrap_or(self.mode),
            Self::FADE_OUT => self.fade_out = Share::new(value),
            Self::ATTACK => self.attack = Share::new(value),
            Self::RELEASE => self.release = Share::new(value),
            Self::CYCLE => self.cycle = Share::new(value),
            Self::LENGTH => self.length = Share::new(value),
            Self::CHOKE => self.choke = value.choice(CHOKE_CHOICES),
            _ => {}
        }
        self
    }

    /// Returns the same settings with another speed.
    #[must_use]
    pub const fn with_speed(mut self, speed: ChopSpeed) -> Self {
        self.speed = speed;
        self
    }

    /// Returns what decides how fast the chop plays.
    #[must_use]
    pub const fn speed(self) -> ChopSpeed {
        self.speed
    }

    /// Returns what ends the chop.
    #[must_use]
    pub const fn mode(self) -> ChopMode {
        self.mode
    }

    /// Returns the choke group, or `None` for a chop in none.
    ///
    /// A chop that starts ends the sounding chops of its group.
    #[must_use]
    pub const fn choke_group(self) -> Option<u8> {
        if self.choke == 0 {
            None
        } else {
            Some(self.choke)
        }
    }

    /// Returns a value in its unit, which is a gain for the level.
    #[must_use]
    pub fn applied(self, number: u8) -> f32 {
        let value = match number {
            Self::PITCH => self.pitch.to_f32(),
            Self::LEVEL => self.level.to_f32(),
            Self::PAN => self.pan.to_f32(),
            Self::ATTACK => self.attack.to_f32(),
            Self::RELEASE => self.release.to_f32(),
            Self::CYCLE => self.cycle.to_f32(),
            Self::LENGTH => self.length.to_f32(),
            _ => self.value(number).to_f32(),
        };
        let parameter = CHOP.get(usize::from(number));
        parameter.map_or(0.0, |parameter| parameter.curve().apply(Sum::new(value)))
    }

    /// Returns the speed at which the chop passes through `recording` at a tempo.
    ///
    /// `semitones` is its pitch, which changes nothing with a time-stretch, and `length` its
    /// length, which only [`ChopSpeed::Free`] uses. A speed outside the range of [`Speed`] becomes
    /// the nearest one in it. The function is safe to call in the audio path.
    #[must_use]
    pub fn playback(
        self,
        recording: &Recording<'_>,
        quarter_notes_per_frame: f32,
        semitones: f32,
        length: f32,
    ) -> Speed {
        let of_song = || {
            to_f32(recording.samples()) * quarter_notes_per_frame
                / (QUARTER_NOTES_PER_BAR * f32::from(recording.bars()))
        };
        let speed = match self.speed {
            ChopSpeed::Fixed => recording.speed_with(pitch_factor(semitones)),
            ChopSpeed::Tempo => of_song() * pitch_factor(semitones),
            ChopSpeed::Stretch => of_song(),
            ChopSpeed::Free => recording.speed_with(1.0) / length,
        };
        Speed::new(speed.clamp(Speed::MIN.value(), Speed::MAX.value())).unwrap_or(Speed::MIN)
    }

    /// Returns the gain of the fade-out where `rest` of the length of the chop is still to
    /// come, which goes from 1 at its start to 0 at its end.
    ///
    /// The gain is 1 before the fade, and in the fade the square of the part of it that is
    /// left. With an envelope or without a fade-out, it is always 1.
    #[must_use]
    pub fn gain_before_end(self, rest: f32) -> f32 {
        let fade_out = self.fade_out.to_f32();
        if self.mode == ChopMode::Envelope || self.fade_out.0 == 0 || rest >= fade_out {
            return 1.0;
        }
        let left = rest.max(0.0) / fade_out;
        left * left
    }

    /// Returns the settings in the form that a project stores.
    ///
    /// The first byte holds the speed in its bits 0 to 2 and the shot mode in bit 6. The pitch
    /// follows in two bytes, the low one first, and then a byte each for the level, the
    /// position, the fade-out, the attack, the release, the cycle, and the length. The next byte
    /// is 0 and waits for a later feature. The last one holds the choke group in its bits 0 to 2,
    /// as the number of groups from 1 on, with 4 for none. A chop in the group 1 therefore has
    /// the bytes of a crate that knows no groups.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; Self::BYTES] {
        let shot = match self.mode {
            ChopMode::Shot => Self::SHOT_BIT,
            ChopMode::Envelope => 0,
        };
        let [low, high] = self.pitch.steps().to_le_bytes();
        [
            self.speed as u8 | shot,
            low,
            high,
            self.level.0,
            self.pan.0,
            self.fade_out.0,
            self.attack.0,
            self.release.0,
            self.cycle.0,
            self.length.0,
            0,
            (self.choke + CHOKE_CHOICES - 1) % CHOKE_CHOICES,
        ]
    }

    /// Returns the settings that [`to_bytes`](Self::to_bytes) turned into bytes, or `None` for
    /// bytes that it never gives.
    #[must_use]
    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Option<Self> {
        let [
            first,
            low,
            high,
            level,
            pan,
            fade_out,
            attack,
            release,
            cycle,
            length,
            0,
            choke,
        ] = bytes
        else {
            return None;
        };
        if choke >= CHOKE_CHOICES {
            return None;
        }
        let speed = usize::from(first & !Self::SHOT_BIT);
        Some(Self {
            speed: *ChopSpeed::ALL.get(speed)?,
            mode: if first & Self::SHOT_BIT == 0 {
                ChopMode::Envelope
            } else {
                ChopMode::Shot
            },
            pitch: Norm::new(u16::from_le_bytes([low, high])).ok()?,
            level: Share::from_byte(level)?,
            pan: Share::from_byte(pan)?,
            fade_out: Share::from_byte(fade_out)?,
            attack: Share::from_byte(attack)?,
            release: Share::from_byte(release)?,
            cycle: Share::from_byte(cycle)?,
            length: Share::from_byte(length)?,
            choke: (choke + 1) % CHOKE_CHOICES,
        })
    }

    /// Returns whether settings in bytes hold a loop, a direction, or another feature that only a
    /// later version of this crate knows. They have the bits 3 to 5 of the first byte, the
    /// byte before the last one, and the bits 3 to 7 of the last one.
    #[must_use]
    pub const fn have_later_feature(bytes: [u8; Self::BYTES]) -> bool {
        let [first, .., before_last, last] = bytes;
        first & 0b0011_1000 != 0 || before_last != 0 || last & !0b111 != 0
    }

    const SHOT_BIT: u8 = 1 << 6;
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "each list has only a few choices"
)]
const fn count<T, const COUNT: usize>(_: &[T; COUNT]) -> u8 {
    COUNT as u8
}

fn chosen<T: Copy, const COUNT: usize>(choices: &[T; COUNT], value: Norm) -> Option<T> {
    choices
        .get(usize::from(value.choice(count(choices))))
        .copied()
}

/// Returns the factor by which a pitch in semitones changes the speed.
pub(crate) fn pitch_factor(semitones: f32) -> f32 {
    exp2(semitones * (1.0 / 12.0))
}
