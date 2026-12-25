use vave_dsp::{
    SAMPLE_RATE, TICK_FRAMES, exp2,
    noise::{Brightness, Noise},
    sine,
};
use vave_engine::{TickBuffer, note::pan_gains};
use vave_seq::NoteStart;
use vave_ui::{HitKind, KitSound, Sounds};

/// How a hit sounds. Each time is that in which a level falls by 60 dB.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Recipe {
    /// The pitch at the end, in hertz.
    pitch: f32,
    /// How far above its end the pitch starts, in octaves.
    fall: f32,
    /// The time constant of the fall in milliseconds.
    fall_time: f32,
    tone: f32,
    tone_time: f32,
    noise: f32,
    noise_time: f32,
    /// The centre of the noise in semitones from 3,000 Hz.
    brightness: f32,
}

const fn recipe(
    [pitch, fall, fall_time]: [f32; 3],
    [tone, tone_time]: [f32; 2],
    [noise, noise_time, brightness]: [f32; 3],
) -> Recipe {
    Recipe {
        pitch,
        fall,
        fall_time,
        tone,
        tone_time,
        noise,
        noise_time,
        brightness,
    }
}

/// The hits of the kit, in the order of its icons.
pub(crate) const KIT: [Recipe; 8] = [
    recipe([46.0, 2.6, 22.0], [1.0, 420.0], [0.25, 18.0, 0.0]),
    recipe([185.0, 0.8, 12.0], [0.5, 150.0], [1.3, 210.0, 3.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [1.5, 190.0, -14.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.9, 55.0, 20.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.9, 420.0, 19.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [0.8, 1_500.0, 14.0]),
    recipe([98.0, 1.1, 45.0], [0.9, 380.0], [0.2, 25.0, -6.0]),
    recipe([805.0, 0.0, 10.0], [0.45, 330.0], [0.1, 8.0, 12.0]),
];

/// The hits of the first computed break: bass drum, snare, hi-hat, and a quiet snare.
pub(crate) const BREAK: [Recipe; 4] = [
    recipe([62.0, 1.8, 18.0], [1.4, 260.0], [0.6, 60.0, -16.0]),
    recipe([228.0, 0.5, 10.0], [0.7, 150.0], [2.4, 260.0, -2.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [1.6, 130.0, 14.0]),
    recipe([228.0, 0.4, 10.0], [0.3, 80.0], [1.2, 90.0, -2.0]),
];
/// The hits of the second one, which are shorter and higher.
pub(crate) const BREAK_DRY: [Recipe; 4] = [
    recipe([54.0, 2.2, 14.0], [1.6, 180.0], [0.5, 30.0, -10.0]),
    recipe([260.0, 0.6, 8.0], [0.9, 110.0], [2.0, 160.0, 2.0]),
    recipe([400.0, 0.0, 10.0], [0.0, 10.0], [1.5, 70.0, 16.0]),
    recipe([260.0, 0.5, 8.0], [0.3, 60.0], [1.0, 70.0, 2.0]),
];

/// A voice that plays one hit after another.
#[derive(Debug)]
pub(crate) struct Hit {
    recipe: Recipe,
    noise: Noise,
    phase: u32,
    /// The octaves that the pitch still has to fall.
    fall: f32,
    transposition: f32,
    levels: [f32; 2],
    gains: [f32; 2],
    /// The gain and the place between left and right that the kit adds to each hit.
    output: (f32, f32),
}

/// Returns the factor of a level after a control tick, if it falls by 60 dB in
/// `milliseconds`.
fn decay(milliseconds: f32) -> f32 {
    exp2(-9.966 * f32::from(TICK_FRAMES) * 1_000.0 / (milliseconds * SAMPLE_RATE))
}

impl Hit {
    pub(crate) fn new(recipe: Recipe, seed: u32) -> Self {
        let brightness = Brightness::new(recipe.brightness).unwrap_or(Brightness::MAX);
        Self {
            recipe,
            noise: Noise::new(seed, brightness),
            phase: 0,
            fall: 0.0,
            transposition: 1.0,
            levels: [0.0; 2],
            gains: [0.0; 2],
            output: (1.0, 0.0),
        }
    }

    /// Changes the sound from the next hit on, as the values of the kit differ from those at
    /// the start.
    pub(crate) fn shape(&mut self, number: u8, sound: &KitSound) {
        let recipe = KIT.get(usize::from(number)).copied();
        let recipe = recipe.unwrap_or(self.recipe);
        let start = Sounds::new();
        let value = |value: u8| (sound.value(number, value), start.kit().value(number, value));
        let factor = |place: u8| match value(place) {
            (value, start) if start > 0.0 => value / start,
            _ => 1.0,
        };
        let moved = |place: u8| {
            let (value, start) = value(place);
            value - start
        };
        let pitch = sound.pitch();
        // The noise of a clap falls with its tail, and that of metal with its only decay.
        let (noise, noise_time) = match sound.kind(number) {
            HitKind::HiHat | HitKind::Cymbal => (factor(3), factor(9)),
            HitKind::Kick | HitKind::Snare | HitKind::Clap | HitKind::Cowbell => {
                (factor(1), factor(12))
            }
        };
        self.recipe = Recipe {
            pitch: recipe.pitch * factor(4) * exp2(pitch / 12.0),
            fall: recipe.fall * factor(5),
            fall_time: recipe.fall_time * factor(6),
            tone: recipe.tone * factor(3),
            tone_time: recipe.tone_time * factor(9),
            noise: recipe.noise * noise,
            noise_time: recipe.noise_time * noise_time,
            brightness: recipe.brightness + moved(2) + pitch,
        };
        let brightness = self.recipe.brightness.clamp(-32.0, 32.0);
        self.noise
            .set(Brightness::new(brightness).unwrap_or(Brightness::MAX));
        self.output = (factor(10), sound.value(number, 11));
    }

    pub(crate) fn start(&mut self, note: NoteStart) {
        let level = f32::from(note.level().number()) / 128.0;
        self.phase = 0;
        self.fall = self.recipe.fall;
        self.transposition = exp2(f32::from(note.engine_value().number()) / 64.0);
        self.levels = [self.recipe.tone, self.recipe.noise];
        let (gain, pan) = self.output;
        let level = gain * level * level;
        self.gains = pan_gains(pan, note.pan().into()).map(|gain| gain * level);
    }

    /// Starts the hit in the middle with a level from 0 to 1.
    pub(crate) fn strike(&mut self, level: f32) {
        self.phase = 0;
        self.fall = self.recipe.fall;
        self.levels = [self.recipe.tone, self.recipe.noise];
        self.gains = [level; 2];
    }

    pub(crate) fn choke(&mut self) {
        self.levels = [0.0; 2];
    }

    /// Adds the next tick to both channels.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the frequency is positive and far below the sample rate"
    )]
    pub(crate) fn add(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        if self.levels.iter().all(|level| *level < 0.000_1) {
            return;
        }
        let mut samples = [0.0; TICK_FRAMES as usize];
        let ends = [
            self.levels[0] * decay(self.recipe.tone_time),
            self.levels[1] * decay(self.recipe.noise_time),
        ];
        let steps = [
            (ends[0] - self.levels[0]) / f32::from(TICK_FRAMES),
            (ends[1] - self.levels[1]) / f32::from(TICK_FRAMES),
        ];
        self.noise.render(&mut samples);
        let hertz = self.recipe.pitch * self.transposition * exp2(self.fall);
        let step = (hertz * (4_294_967_296.0 / SAMPLE_RATE)) as u32;
        let [mut tone, mut noise] = self.levels;
        for ((sample, left), right) in samples.into_iter().zip(left).zip(right) {
            let sample = sample * noise + sine(self.phase) * tone;
            *left += sample * self.gains[0];
            *right += sample * self.gains[1];
            self.phase = self.phase.wrapping_add(step);
            tone += steps[0];
            noise += steps[1];
        }
        self.levels = ends;
        self.fall *= decay(self.recipe.fall_time * 6.9);
    }
}
