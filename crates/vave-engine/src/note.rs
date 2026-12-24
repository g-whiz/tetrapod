//! What a note brings to its voice.

use vave_dsp::sine;
use vave_mod::{Amount, NoteValues};
use vave_seq::NoteStart;

/// Returns the values of a note for [`TrackModulation::note_on`].
///
/// The pitch is that after tuning. The function is safe to call in the audio path.
///
/// [`TrackModulation::note_on`]: vave_mod::TrackModulation::note_on
///
/// # Examples
///
/// ```
/// use vave_engine::note::note_values;
/// use vave_mod::{Norm, NoteValues};
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let number = NoteNumber::new(64)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let note = NoteStart::new(Frame::new(0)?, NoteId::new(0), number, pitch, 7);
/// assert_eq!(note_values(note), NoteValues::new(7, 64.0, Norm::ONE));
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[must_use]
pub fn note_values(note: NoteStart) -> NoteValues {
    NoteValues::new(note.count(), note.pitch().semitones(), note.level().into())
        .with_pan(note.pan().into())
        .with_engine_value(note.engine_value().into())
}

/// Returns the gains on the left and on the right for the pan of a voice.
///
/// `pan` is the pan parameter, from -1 on the left to 1 on the right. The pan of `note`
/// is added to it, and the sum is limited to that range. The squares of both gains add up
/// to 1, so a sound keeps its power wherever it is. A `pan` that is not a number counts as
/// the left end. The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::note::pan_gains;
/// use vave_mod::Amount;
///
/// let [left, right] = pan_gains(-0.5, Amount::new(8192)?);
/// assert_eq!(left, right);
/// # Ok::<(), vave_mod::RangeError>(())
/// ```
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the angle lies between 0 and a quarter turn"
)]
#[must_use]
pub fn pan_gains(pan: f32, note: Amount) -> [f32; 2] {
    const QUARTER: u32 = 1 << 30;
    const HALF_QUARTER: f32 = 536_870_912.0;
    let place = (pan + note.to_f32()).clamp(-1.0, 1.0);
    let angle = ((place + 1.0) * HALF_QUARTER) as u32;
    [sine(angle + QUARTER), sine(angle)]
}
