use vave_dsp::{
    SAMPLE_RATE, StereoGain, TICK_FRAMES,
    decoder::Speed,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    exp2,
    three_bit::Decoder,
};
use vave_mod::{Amount, Norm, TrackModulation, VoiceIndex};
use vave_seq::NoteStart;

use super::Table;
use crate::{
    Recording, TickBuffer,
    note::pan_gains,
    voices::{NoteFrames, Tail},
};

const TICK: usize = TICK_FRAMES as usize;

const QUARTER_NOTES_PER_BAR: f32 = 4.0;

/// The numbers of the parameters.
pub(super) mod number {
    pub(in super::super) const SAMPLE: u8 = 0;
    pub(in super::super) const SLICES: u8 = 1;
    pub(super) const SPEED: u8 = 2;
    pub(super) const PITCH: u8 = 3;
    pub(super) const ATTACK: u8 = 4;
    pub(super) const RELEASE: u8 = 5;
    pub(super) const LEVEL: u8 = 6;
    pub(super) const PAN: u8 = 7;
}

/// The parameters of a slice in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Values {
    follows_tempo: bool,
    /// The factor that `Pitch` gives to the speed.
    pitch_factor: f32,
    attack: Attack,
    release: Release,
    level: f32,
    pan: f32,
}

impl Values {
    pub(super) fn read(table: &Table, modulation: &TrackModulation, voice: VoiceIndex) -> Self {
        let of_track = |number| table.track_value(modulation, number);
        let of_voice = |number| table.voice_value(modulation, number, voice);
        let attack = of_track(number::ATTACK);
        let release = of_track(number::RELEASE);
        Self {
            follows_tempo: of_track(number::SPEED) > 0.5,
            pitch_factor: exp2(of_voice(number::PITCH) * (1.0 / 12.0)),
            attack: Attack::new(attack.clamp(Attack::MIN.seconds(), Attack::MAX.seconds()))
                .unwrap_or(Attack::MIN),
            release: Release::new(release.clamp(Release::MIN.seconds(), Release::MAX.seconds()))
                .unwrap_or(Release::MIN),
            level: of_voice(number::LEVEL),
            pan: of_voice(number::PAN),
        }
    }

    fn envelope(&self) -> (Attack, Decay, Sustain, Release) {
        (self.attack, Decay::MIN, Sustain::MAX, self.release)
    }

    fn gains(&self, note_gain: f32, note_pan: Amount) -> [f32; 2] {
        pan_gains(self.pan, note_pan).map(|gain| gain * note_gain * self.level)
    }

    fn speed(&self, recording: &Recording<'_>, quarter_notes_per_frame: f32) -> Speed {
        let original = if self.follows_tempo {
            to_f32(recording.samples()) * quarter_notes_per_frame
                / (QUARTER_NOTES_PER_BAR * f32::from(recording.bars()))
        } else {
            recording.sample_rate() / SAMPLE_RATE
        };
        let speed = original * self.pitch_factor;
        Speed::new(speed.clamp(Speed::MIN.value(), Speed::MAX.value())).unwrap_or(Speed::MIN)
    }
}

/// The sounding slice of a recording.
#[derive(Clone, Debug)]
pub(super) struct Slice {
    recording: u8,
    decoder: Decoder,
    envelope: Envelope,
    /// The gains of the level, the pan, and the level of the note.
    gain: StereoGain,
    /// The gain that the level of the note gives.
    note_gain: f32,
    note_pan: Amount,
    has_ended: bool,
}

impl Slice {
    /// Creates the slice of a note at the start of its recording.
    pub(super) fn new(note: NoteStart, recording: u8, values: &Values) -> Self {
        let level = Norm::from(note.level()).to_f32();
        let (note_gain, note_pan) = (level * level, note.pan().into());
        let [left, right] = values.gains(note_gain, note_pan);
        let (attack, decay, sustain, release) = values.envelope();
        let mut envelope = Envelope::new(attack, decay, sustain, release);
        envelope.start();
        Self {
            recording,
            decoder: Decoder::new(Speed::MIN),
            envelope,
            gain: StereoGain::new(left, right),
            note_gain,
            note_pan,
            has_ended: false,
        }
    }

    pub(super) const fn recording(&self) -> u8 {
        self.recording
    }

    pub(super) fn start_at(&mut self, sample: u32) {
        self.decoder.start_at(sample);
    }

    /// Moves to the parameters of a tick. The gains of a new slice are already there.
    pub(super) fn set(
        &mut self,
        values: &Values,
        recording: &Recording<'_>,
        quarter_notes_per_frame: f32,
    ) {
        let speed = values.speed(recording, quarter_notes_per_frame);
        self.decoder.set(speed);
        let (attack, decay, sustain, release) = values.envelope();
        self.envelope.set(attack, decay, sustain, release);
        let [left, right] = values.gains(self.note_gain, self.note_pan);
        self.gain.set(left, right);
    }

    /// Adds the next tick to both channels, or the part of it from the start of the note on.
    /// Returns whether the recording could be played.
    pub(super) fn add(
        &mut self,
        recording: &Recording<'_>,
        frames: NoteFrames,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) -> bool {
        let start = frames.start().map_or(0, usize::from).min(TICK);
        let mut samples: TickBuffer = [0.0; TICK];
        let (_, samples) = samples.split_at_mut(start);
        if recording
            .render_three_bit(&mut self.decoder, samples)
            .is_err()
        {
            return false;
        }
        self.has_ended = recording.has_played(&self.decoder);
        if let Some(end) = frames.end() {
            let held = usize::from(end).saturating_sub(start).min(samples.len());
            let (held, released) = samples.split_at_mut(held);
            self.envelope.process(held);
            self.envelope.release();
            self.envelope.process(released);
        } else {
            self.envelope.process(samples);
        }
        let ((_, left), (_, right)) = (left.split_at_mut(start), right.split_at_mut(start));
        self.gain.add(samples, left, right);
        true
    }

    /// Goes on in `tail`, in place of the slice that it held.
    pub(super) fn fade_out(self, tail: &mut Tail) {
        let level = self.envelope.level();
        tail.start(self.recording, self.decoder, level, &self.gain);
    }

    /// Returns whether the slice stays silent.
    pub(super) const fn is_over(&self) -> bool {
        self.has_ended || self.envelope.is_finished()
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a relative error of 2 to the power of -24 changes no pitch that can be heard"
)]
const fn to_f32(samples: u32) -> f32 {
    samples as f32
}
