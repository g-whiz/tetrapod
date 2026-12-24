use vave_mod::{Norm, hash};

use crate::{
    Chance, ClipId, ClipIndex, ClipSettings, ClipStep, Condition, Note, SongTime, Swing, TickTime,
    span::{PlaceInClip, step_number},
    status::ClipPosition,
};

const CHANCE: u32 = 1;
const COUNT: u32 = 2;

/// A clip that plays, and its next step.
///
/// The steps play one after the other, each once. A change of the swing moves the
/// time of the next one and neither repeats nor loses a step.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Playing {
    pub(crate) clip: ClipIndex,
    pub(crate) origin: SongTime,
    settings: ClipSettings,
    swing: Swing,
    next: Step,
}

/// A step of a clip in one of its passes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    pub(crate) number: ClipStep,
    pass: u32,
    /// The time without swing.
    start: SongTime,
    /// The time at which the step plays.
    time: SongTime,
}

impl Playing {
    /// Starts a clip at `origin` in a project with the swing `swing`.
    pub(crate) const fn new(
        clip: ClipIndex,
        origin: SongTime,
        settings: ClipSettings,
        swing: Swing,
    ) -> Self {
        let swing = settings.swing_in(swing);
        Self {
            clip,
            origin,
            settings,
            swing,
            next: Step {
                number: ClipStep::FIRST,
                pass: 0,
                start: origin,
                time: swing.apply(origin),
            },
        }
    }

    /// Takes over the settings of the clip and the swing of the project, and
    /// returns whether one of them has changed.
    ///
    /// `now` is the next pulse to play. When the steps get another length, the
    /// next step is the first one that does not lie before it.
    pub(crate) fn update(&mut self, settings: ClipSettings, swing: Swing, now: SongTime) -> bool {
        let swing = settings.swing_in(swing);
        if settings == self.settings && swing == self.swing {
            return false;
        }
        let old_length = u32::from(self.settings.step_length().pulses());
        let step_length = u32::from(settings.step_length().pulses());
        if step_length != old_length {
            let has_played = self.next.start != self.origin;
            let earliest = if has_played {
                self.next.start.minus(old_length).plus(1)
            } else {
                self.origin
            };
            let time = swing.remove(now);
            let time = if time.pulses_since(earliest) < 0 {
                earliest
            } else {
                time
            };
            self.next.start = match time.offset_in(self.origin, step_length) {
                0 => time,
                passed => time.plus(step_length - passed),
            };
        }
        let length = u32::from(settings.pulses());
        let offset = self.next.start.offset_in(self.origin, length);
        self.next.number = step_number(offset, step_length);
        self.next.pass = self.next.start.passes_since(self.origin, length);
        self.next.time = swing.apply(self.next.start);
        self.settings = settings;
        self.swing = swing;
        true
    }

    /// Returns the step whose values apply, which is the last one of the clip
    /// before the first step has played.
    pub(crate) fn current_step(&self) -> ClipStep {
        let next = self.next.number.number();
        let previous = next.checked_sub(1);
        let last = self.settings.steps().number() - 1;
        ClipStep::new(previous.unwrap_or(last)).unwrap_or(ClipStep::FIRST)
    }

    /// Returns the next step if its time has come, and goes on to the one after
    /// it.
    pub(crate) fn take_step(&mut self, time: SongTime) -> Option<Step> {
        if time.pulses_since(self.next.time) < 0 {
            return None;
        }
        let step = self.next;
        let number = ClipStep::new(step.number.number() + 1).ok();
        let is_last = step.number.number() + 1 >= self.settings.steps().number();
        let next = number.filter(|_| !is_last);
        let start = step.start.plus(self.settings.step_length().pulses().into());
        self.next = Step {
            number: next.unwrap_or(ClipStep::FIRST),
            pass: step.pass.wrapping_add(next.is_none().into()),
            start,
            time: self.swing.apply(start),
        };
        Some(step)
    }

    /// Returns the number of pulses for which a note of a step sounds.
    pub(crate) fn duration(&self, step: Step, note: Note) -> u32 {
        let length = note.length().number().min(self.settings.pulses());
        let end = self.swing.apply(step.start.plus(length.into()));
        end.pulses_since(step.time).max(1).cast_unsigned()
    }

    /// Returns the place of `now` in the clip, which is its start until the first
    /// step has played.
    pub(crate) fn position(&self, now: SongTime) -> ClipPosition {
        let length = u32::from(self.settings.pulses());
        let time = self.swing.latest_until(now);
        let offset = if time.pulses_since(self.origin) < 0 {
            0
        } else {
            time.offset_in(self.origin, length)
        };
        let progress = (offset * u32::from(Norm::ONE.steps())).checked_div(length);
        let progress = progress.and_then(|steps| u16::try_from(steps).ok());
        ClipPosition {
            step: step_number(offset, self.settings.step_length().pulses().into()),
            progress: Norm::saturating(progress.unwrap_or_default()),
        }
    }

    /// Returns the place of a tick in the clip.
    pub(crate) fn place(&self, tick: TickTime) -> PlaceInClip {
        PlaceInClip::new(self.settings, self.origin, self.swing, tick)
    }
}

impl Step {
    /// Returns whether a note of this step plays in this pass.
    pub(crate) fn plays(self, note: Note, clip: ClipId, seed: u32, fill: Fill) -> bool {
        let is_met = match note.condition() {
            Condition::Always => true,
            Condition::FirstPass => self.pass == 0,
            Condition::NotFirstPass => self.pass != 0,
            Condition::Cycle(cycle) => {
                self.pass.checked_rem(cycle.passes().into()) == Some(u32::from(cycle.pass()) - 1)
            }
            Condition::Fill => fill == Fill::Held,
            Condition::NotFill => fill == Fill::Released,
        };
        is_met
            && (note.chance() == Chance::ALWAYS || {
                let track = clip.track().number().into();
                let hash = hash(seed, &[CHANCE, track, self.seed(note, clip), self.pass]);
                (hash >> 16) * 100 < u32::from(note.chance().number()) << 16
            })
    }

    /// Returns the number on which the random values of a note depend. The seed of
    /// the modulation already differs between the tracks.
    pub(crate) fn note_count(self, note: Note, clip: ClipId) -> u32 {
        hash(COUNT, &[self.seed(note, clip), self.pass])
    }

    fn seed(self, note: Note, clip: ClipId) -> u32 {
        u32::from_le_bytes([
            clip.clip().number(),
            self.number.number(),
            note.pitch().to_byte(),
            0,
        ])
    }
}

/// Whether the user holds the fill switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fill {
    Held,
    Released,
}
