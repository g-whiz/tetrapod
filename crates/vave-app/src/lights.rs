/// The lights of the panel, with bit `n % 32` of word `n / 32` for the key or button with
/// the number `n`.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware shows every field, and another kind of light needs new code there"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelLights {
    /// The lights that are on.
    pub on: [u32; 2],
    /// The lights that pulse, whether or not they are on.
    pub pulsing: [u32; 2],
}

/// Makes a light dimmer than full by leaving it dark in some sweeps of the panel.
///
/// It spreads the sweeps with light as evenly as whole sweeps allow. The pattern repeats
/// after `n` sweeps if the brightness is a multiple of [`Dimmer::FULL`]` / n`.
///
/// # Examples
///
/// ```
/// use vave_app::Dimmer;
///
/// let mut dimmer = Dimmer::default();
/// let sweeps = [(); 8].map(|()| dimmer.is_lit(Dimmer::FULL / 4));
/// assert_eq!(sweeps, [false, false, false, true, false, false, false, true]);
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Dimmer {
    /// The brightness that no sweep has shown yet, always below [`Dimmer::FULL`].
    rest: u16,
}

impl Dimmer {
    /// The brightness of a light that is on in every sweep. Every number up to 7 divides it.
    pub const FULL: u16 = 420;

    /// Returns whether the light is on in the next sweep. A `brightness` above
    /// [`Dimmer::FULL`] counts as full.
    #[must_use]
    pub const fn is_lit(&mut self, brightness: u16) -> bool {
        if brightness >= Self::FULL {
            return true;
        }
        self.rest += brightness;
        if self.rest < Self::FULL {
            return false;
        }
        self.rest -= Self::FULL;
        true
    }
}

/// Returns the brightness of a pulsing light, for a [`Dimmer`].
///
/// A pulse lasts 2,048 ms, rises and falls evenly to the eye between a quarter and full
/// brightness, and changes at most every 32 ms. Every brightness is a fraction with a
/// denominator of at most 7, because a longer pattern of sweeps would flicker.
///
/// # Examples
///
/// ```
/// use vave_app::{Dimmer, pulse_brightness};
///
/// assert_eq!(pulse_brightness(0), Dimmer::FULL / 4);
/// assert_eq!(pulse_brightness(1_024), Dimmer::FULL);
/// ```
#[must_use]
pub fn pulse_brightness(millis: u32) -> u16 {
    const RISE: [u16; 32] = [
        105, 105, 105, 105, 120, 120, 120, 140, 140, 140, 168, 168, 180, 180, 210, 210, 240, 252,
        280, 280, 300, 315, 336, 350, 360, 360, 360, 420, 420, 420, 420, 420,
    ];
    let step = millis / 32 % 64;
    let [place, ..] = if step < 32 { step } else { 63 - step }.to_le_bytes();
    RISE[usize::from(place % 32)]
}
