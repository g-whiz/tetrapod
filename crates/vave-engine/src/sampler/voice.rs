use vave_dsp::{
    FadeOut, SAMPLE_RATE, StereoGain, TICK_FRAMES,
    decoder::Speed,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    exp2,
    three_bit::Decoder,
};
use vave_mod::{Amount, Norm, TrackModulation, VoiceIndex};
use vave_seq::NoteStart;

use super::{
    Table,
    stretch::{Cycles, Span, Stretch},
};
use crate::{
    Recording, SAMPLER_CYCLE, SAMPLER_LENGTH, SAMPLER_LEVEL, SAMPLER_PAN, SAMPLER_PITCH,
    TickBuffer,
    chops::{Chop, ChopMode, ChopSettings, ChopSpeed, pitch_factor},
    note::pan_gains,
    recording::to_f32,
    voices::{NoteFrames, Reader, Tail},
};

const TICK: usize = TICK_FRAMES as usize;

/// The parameters that all chops share, in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Values {
    /// The pitch in semitones.
    pitch: f32,
    level: f32,
    pan: f32,
}

/// The shifts of the cycles and of the free length in octaves, which only stretched chops use.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shifts {
    cycle: f32,
    length: f32,
}

impl Shifts {
    pub(super) fn read(table: Table, modulation: &TrackModulation, voice: VoiceIndex) -> Self {
        let of_voice = |number| table.voice_value(modulation, number, voice);
        Self {
            cycle: of_voice(SAMPLER_CYCLE),
            length: of_voice(SAMPLER_LENGTH),
        }
    }
}

impl Values {
    pub(super) fn read(table: Table, modulation: &TrackModulation, voice: VoiceIndex) -> Self {
        let of_voice = |number| table.voice_value(modulation, number, voice);
        Self {
            pitch: of_voice(SAMPLER_PITCH),
            level: of_voice(SAMPLER_LEVEL),
            pan: of_voice(SAMPLER_PAN),
        }
    }
}

/// The settings of a chop in their units.
#[derive(Clone, Copy, Debug)]
struct Sound {
    /// The pitch in semitones.
    pitch: f32,
    level: f32,
    pan: f32,
    attack: Attack,
    release: Release,
    /// The length of a cycle in frames, or 0 without a time-stretch.
    cycle: f32,
    /// The length of the chop, compared with the own one, or 1 if it is not free.
    length: f32,
}

impl Sound {
    fn new(settings: ChopSettings) -> Self {
        let attack = match settings.mode() {
            ChopMode::Shot => 0.0,
            ChopMode::Envelope => settings.applied(ChopSettings::ATTACK),
        };
        let release = settings.applied(ChopSettings::RELEASE);
        let speed = settings.speed();
        let cycle = if speed.is_stretched() {
            settings.applied(ChopSettings::CYCLE) * SAMPLE_RATE
        } else {
            0.0
        };
        let length = if speed == ChopSpeed::Free {
            settings.applied(ChopSettings::LENGTH)
        } else {
            1.0
        };
        Self {
            pitch: settings.applied(ChopSettings::PITCH),
            level: settings.applied(ChopSettings::LEVEL),
            pan: settings.applied(ChopSettings::PAN),
            attack: Attack::new(attack.clamp(Attack::MIN.seconds(), Attack::MAX.seconds()))
                .unwrap_or(Attack::MIN),
            release: Release::new(release.clamp(Release::MIN.seconds(), Release::MAX.seconds()))
                .unwrap_or(Release::MIN),
            cycle,
            length,
        }
    }

    fn level(&self, values: &Values, note_gain: f32) -> f32 {
        note_gain * self.level * values.level
    }

    fn gains(&self, values: &Values, note_gain: f32, note_pan: Amount) -> [f32; 2] {
        let level = self.level(values, note_gain);
        pan_gains(self.pan + values.pan, note_pan).map(|gain| gain * level)
    }
}

/// How fast a chop goes on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Speeds {
    /// How many samples of the recording pass in each frame.
    place: Speed,
    /// The cycles, if the chop is stretched.
    cycles: Option<Cycles>,
}

/// The sounding chop.
#[derive(Clone, Debug)]
pub(super) struct Voice {
    /// The part of the recording as it was when the note started, with the present settings.
    chop: Chop,
    sound: Sound,
    reader: Reader,
    /// What moves the reader if the chop is stretched.
    stretch: Option<Stretch>,
    /// How fast the chop went on in the last tick, or `None` before the first one.
    speed: Option<Speed>,
    envelope: Envelope,
    /// The gains of the level, the pan, and the level of the note.
    gain: StereoGain,
    /// What takes the place of `gain` shortly before the end of the chop.
    fade: Option<FadeOut>,
    /// The gain that the level of the note gives.
    note_gain: f32,
    /// The fine offset of the note in semitones.
    note_offset: f32,
    note_pan: Amount,
    /// The level of the note and of the chop with the fade-out, but without the envelope.
    level: f32,
    is_released: bool,
    has_ended: bool,
}

impl Voice {
    pub(super) fn new(note: NoteStart, chop: Chop, values: &Values) -> Self {
        let level = Norm::from(note.level()).to_f32();
        let (note_gain, note_pan) = (level * level, note.pan().into());
        let sound = Sound::new(chop.settings());
        let [left, right] = sound.gains(values, note_gain, note_pan);
        let level = sound.level(values, note_gain);
        let mut envelope = Envelope::new(sound.attack, Decay::MIN, Sustain::MAX, sound.release);
        envelope.start();
        let mut decoder = Decoder::new(Speed::MIN);
        decoder.start_at(chop.start());
        Self {
            chop,
            sound,
            reader: decoder.into(),
            stretch: None,
            speed: None,
            envelope,
            gain: StereoGain::new(left, right),
            fade: None,
            note_gain,
            note_offset: note.pitch().semitones() - f32::from(note.number().number()),
            note_pan,
            level,
            is_released: false,
            has_ended: false,
        }
    }

    pub(super) const fn chop(&self) -> Chop {
        self.chop
    }

    /// Takes over new settings of the chop. If its note has ended, the end of the shot mode
    /// starts the release.
    pub(super) fn follow(&mut self, settings: ChopSettings) {
        if settings == self.chop.settings() {
            return;
        }
        self.chop = self.chop.with_settings(settings);
        self.sound = Sound::new(settings);
        let Sound {
            attack, release, ..
        } = self.sound;
        self.envelope.set(attack, Decay::MIN, Sustain::MAX, release);
        if self.is_released && settings.mode() == ChopMode::Envelope {
            self.envelope.release();
        }
    }

    /// Returns the speeds that the settings and the parameters ask for. A stretched chop has
    /// `shifts`, and no other one.
    pub(super) fn wanted_speeds(
        &self,
        values: &Values,
        shifts: Option<Shifts>,
        recording: &Recording<'_>,
        quarter_notes_per_frame: f32,
    ) -> Speeds {
        let settings = self.chop.settings();
        let semitones = self.sound.pitch + values.pitch + self.note_offset;
        let length = match shifts {
            Some(shifts) if settings.speed() == ChopSpeed::Free => {
                self.sound.length * exp2(shifts.length)
            }
            _ => self.sound.length,
        };
        Speeds {
            place: settings.playback(recording, quarter_notes_per_frame, semitones, length),
            cycles: shifts.map(|shifts| Cycles {
                speed: recording.speed_with(pitch_factor(semitones)),
                length: self.sound.cycle * exp2(shifts.cycle),
            }),
        }
    }

    /// Returns the samples from the present place in the chop to the last one of `recording`.
    fn samples_left(&self, recording: &Recording<'_>) -> f32 {
        match &self.stretch {
            Some(stretch) => stretch.samples_left(self.end(recording)) - 1.0,
            None => recording.samples_left(self.reader.decoder()),
        }
    }

    fn end(&self, recording: &Recording<'_>) -> u32 {
        recording.samples().min(self.chop.end())
    }

    /// Moves to the gains of a tick, after [`set_speeds`](Self::set_speeds). Those of a new chop
    /// are already there, apart from the fade-out.
    pub(super) fn set_gains(&mut self, values: &Values, recording: &Recording<'_>) {
        let [left, right] = self.sound.gains(values, self.note_gain, self.note_pan);
        let samples = self.end(recording).saturating_sub(self.chop.start());
        let passed = self
            .speed
            .map_or(0.0, |speed| speed.value() * f32::from(TICK_FRAMES));
        let rest = (self.samples_left(recording) - passed) / to_f32(samples.max(1));
        let fade = self.chop.settings().gain_before_end(rest);
        self.level = self.sound.level(values, self.note_gain) * fade;
        self.gain.set(left * fade, right * fade);
    }

    /// Moves to the speeds of a tick, and returns the number of frames up to the last sample
    /// of `recording`, which ends with the chop.
    ///
    /// A rising speed stops before the chop would end within its fade. Without this limit, a
    /// fast rise could cut a loud tone off.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a fade has few frames, and a cast of a negative or a large number stops at the end of the range"
    )]
    pub(super) fn set_speeds(&mut self, wanted: Speeds, recording: &Recording<'_>) -> usize {
        let end = self.end(recording);
        if wanted.cycles.is_none() {
            self.stretch = None;
        } else if self.stretch.is_none() {
            let unread = recording.samples_left(self.reader.decoder());
            self.stretch = Some(Stretch::new(end.saturating_sub(unread as u32 + 1)));
        }
        let left = self.samples_left(recording);
        let fade = self.fade.as_ref();
        let fade_frames = fade.map_or(FadeOut::FRAMES, FadeOut::frames_left);
        let speed = match self.speed {
            Some(last) => {
                let largest = (left / fade_frames as f32).max(last.value());
                Speed::new(wanted.place.value().min(largest)).unwrap_or(last)
            }
            None => wanted.place,
        };
        self.speed = Some(speed);
        let frames_left = left / speed.value() + 1.0;
        if let (Some(stretch), Some(cycles)) = (&mut self.stretch, wanted.cycles) {
            let span = Span {
                start: self.chop.start(),
                end,
            };
            stretch.follow(&mut self.reader, recording, span, cycles, frames_left);
        } else {
            self.reader.decoder_mut().set(speed);
        }
        frames_left as usize
    }

    /// Adds the next tick to both channels, or the part of it from the start of the note on.
    /// Returns whether the recording could be played.
    ///
    /// `recording` ends with the chop, `frames_left` frames after the start of the part. The
    /// samples ahead of the gain go to `samples`.
    pub(super) fn add(
        &mut self,
        recording: &Recording<'_>,
        frames_left: usize,
        frames: NoteFrames,
        samples: &mut TickBuffer,
        [left, right]: [&mut TickBuffer; 2],
    ) -> bool {
        let start = frames.start().map_or(0, usize::from).min(TICK);
        let frames_left = start.saturating_add(frames_left);
        let (before, sounding) = samples.split_at_mut(start);
        before.fill(0.0);
        if self.reader.render(recording, sounding).is_err() {
            return false;
        }
        let end = self.end(recording);
        self.has_ended = match (&mut self.stretch, self.speed) {
            (Some(stretch), Some(speed)) => {
                stretch.advance(speed, sounding.len());
                stretch.has_reached(end)
            }
            _ => recording.has_played(self.reader.decoder()),
        };
        if let Some(end) = frames.end() {
            let held = usize::from(end).saturating_sub(start).min(sounding.len());
            let (held, released) = sounding.split_at_mut(held);
            self.envelope.process(held);
            self.is_released = true;
            if self.chop.settings().mode() == ChopMode::Envelope {
                self.envelope.release();
            }
            self.envelope.process(released);
        } else {
            self.envelope.process(sounding);
        }
        if self.fade.is_none() && frames_left < FadeOut::FRAMES + TICK {
            self.fade = Some(self.gain.fade_out());
        }
        if let Some(fade) = &mut self.fade {
            fade.end_within(frames_left);
            fade.add(samples, left, right);
        } else {
            let ((_, left), (_, right)) = (left.split_at_mut(start), right.split_at_mut(start));
            self.gain.add(sounding, left, right);
        }
        true
    }

    /// Returns how loud the chop is, by which the quietest one is found. A chop in its attack is
    /// as loud as after it, and one in the fade before its end is silent.
    pub(super) fn loudness(&self) -> f32 {
        if self.fade.is_some() {
            0.0
        } else if self.envelope.is_rising() {
            self.level
        } else {
            self.level * self.envelope.level()
        }
    }

    /// Returns the gains between the samples of the chop and the output.
    pub(super) fn gain(&self) -> StereoGain {
        self.fade.as_ref().map_or(self.gain, FadeOut::gain)
    }

    /// Goes on in `tail`, in place of the chop that it held.
    pub(super) fn fade_out(self, tail: &mut Tail) {
        let fade = self.fade.unwrap_or_else(|| self.gain.fade_out());
        tail.start(self.chop, self.reader, self.envelope.level(), fade);
    }

    /// Returns whether the chop stays silent.
    pub(super) fn is_over(&self) -> bool {
        self.has_ended
            || self.envelope.is_finished()
            || self.fade.as_ref().is_some_and(FadeOut::is_over)
    }
}
