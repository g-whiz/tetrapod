use crate::{TICK_SECONDS, modulator::EnvelopeSettings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
    Finished,
}

const TIMED_STAGES_IN_A_ROW: usize = 3;

/// An envelope whose stages follow a note.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Envelope {
    progress: f32,
    from: f32,
    level: f32,
    stage: Stage,
}

impl Envelope {
    pub(crate) const FINISHED: Self = Self {
        progress: 0.0,
        from: 0.0,
        level: 0.0,
        stage: Stage::Finished,
    };

    /// Starts the attack from the current level.
    pub(crate) const fn start(&mut self) {
        self.enter(Stage::Attack);
    }

    /// Starts the release from the current level, unless it has started.
    pub(crate) const fn release(&mut self) {
        match self.stage {
            Stage::Attack | Stage::Hold | Stage::Decay | Stage::Sustain => {
                self.enter(Stage::Release);
            }
            Stage::Release | Stage::Finished => {}
        }
    }

    const fn enter(&mut self, stage: Stage) {
        self.progress = 0.0;
        self.from = self.level;
        self.stage = stage;
    }

    /// Moves one tick ahead and returns the level from 0 to 1.
    #[inline]
    pub(crate) fn advance(&mut self, settings: &EnvelopeSettings) -> f32 {
        let EnvelopeSettings {
            attack,
            hold,
            decay,
            release,
            ..
        } = *settings;
        let mut left = TICK_SECONDS;
        for _ in 0..TIMED_STAGES_IN_A_ROW {
            let (length, next) = match self.stage {
                Stage::Attack => (attack, Stage::Hold),
                Stage::Hold => (hold, Stage::Decay),
                Stage::Decay => (decay, Stage::Sustain),
                Stage::Release => (release, Stage::Finished),
                Stage::Sustain | Stage::Finished => break,
            };
            let needed = (1.0 - self.progress) * length;
            if left < needed {
                self.progress += left / length;
                break;
            }
            left -= needed;
            self.progress = 0.0;
            self.stage = next;
        }
        self.level = self.present_level(settings);
        self.level
    }

    #[inline]
    fn present_level(&self, settings: &EnvelopeSettings) -> f32 {
        let EnvelopeSettings { sustain, bend, .. } = *settings;
        let part = self.progress / (self.progress + bend * (1.0 - self.progress));
        match self.stage {
            Stage::Attack => self.from + (1.0 - self.from) * part,
            Stage::Hold => 1.0,
            Stage::Decay => 1.0 + (sustain - 1.0) * part,
            Stage::Sustain => sustain,
            Stage::Release => self.from * (1.0 - part),
            Stage::Finished => 0.0,
        }
    }

    /// Returns the output of the last tick, or the level from which a start goes on.
    pub(crate) const fn level(&self) -> f32 {
        self.level
    }

    /// Returns the number of the stage and the part of it that has passed.
    pub(crate) const fn position(&self) -> (u32, f32) {
        (self.stage as u32, self.progress)
    }

    /// Returns the level at a place of a stage, for an attack from 0 and a release from the
    /// sustain.
    pub(crate) fn level_at(stage: u32, progress: f32, settings: &EnvelopeSettings) -> f32 {
        let (stage, from) = match stage {
            0 => (Stage::Attack, 0.0),
            1 => (Stage::Hold, 1.0),
            2 => (Stage::Decay, 1.0),
            3 => (Stage::Sustain, settings.sustain),
            4 => (Stage::Release, settings.sustain),
            _ => (Stage::Finished, 0.0),
        };
        let envelope = Self {
            progress,
            from,
            level: from,
            stage,
        };
        envelope.present_level(settings)
    }
}
