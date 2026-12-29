use vave_dsp::{
    SAMPLE_RATE, TICK_FRAMES, exp2,
    noise::{Brightness, Noise},
    sine,
};
use vave_engine::TickBuffer;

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
    levels: [f32; 2],
    gain: f32,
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
            levels: [0.0; 2],
            gain: 0.0,
        }
    }

    /// Starts the hit with a level from 0 to 1.
    pub(crate) fn strike(&mut self, level: f32) {
        self.phase = 0;
        self.fall = self.recipe.fall;
        self.levels = [self.recipe.tone, self.recipe.noise];
        self.gain = level;
    }

    /// Adds the next tick.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the frequency is positive and far below the sample rate"
    )]
    pub(crate) fn add(&mut self, output: &mut TickBuffer) {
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
        let hertz = self.recipe.pitch * exp2(self.fall);
        let step = (hertz * (4_294_967_296.0 / SAMPLE_RATE)) as u32;
        let [mut tone, mut noise] = self.levels;
        for (sample, output) in samples.into_iter().zip(output) {
            let sample = sample * noise + sine(self.phase) * tone;
            *output += sample * self.gain;
            self.phase = self.phase.wrapping_add(step);
            tone += steps[0];
            noise += steps[1];
        }
        self.levels = ends;
        self.fall *= decay(self.recipe.fall_time * 6.9);
    }
}
