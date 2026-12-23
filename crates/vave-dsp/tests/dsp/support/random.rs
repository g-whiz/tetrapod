/// Random numbers that are the same in every run with the same seed.
pub(crate) struct Random(u32);

impl Random {
    pub(crate) fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    pub(crate) fn word(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// Returns a value from -1 to 1.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the shift leaves 24 bits, which an f32 holds exactly"
    )]
    pub(crate) fn sample(&mut self) -> f32 {
        (self.word().cast_signed() >> 8) as f32 / 8_388_608.0
    }

    /// Fills `samples` with full-scale noise.
    pub(crate) fn fill(&mut self, samples: &mut [f32]) {
        samples.fill_with(|| self.sample());
    }

    /// Returns a value from `min` to `max`, and one time in eight each end.
    pub(crate) fn between(&mut self, min: f32, max: f32) -> f32 {
        match self.word() >> 29 {
            0 => min,
            1 => max,
            _ => (min + (max - min) * 0.5 * (self.sample() + 1.0)).clamp(min, max),
        }
    }
}

#[test]
fn noise_repeats_with_its_seed_and_covers_the_full_scale() {
    let noise = |seed| {
        let mut samples = vec![0.0; 10_000];
        Random::new(seed).fill(&mut samples);
        samples
    };
    let samples = noise(1);
    assert_eq!(samples, noise(1));
    assert_ne!(samples, noise(3));
    let mean = samples.iter().sum::<f32>() / 10_000.0;
    let power = samples.iter().map(|sample| sample * sample).sum::<f32>() / 10_000.0;
    assert!(mean.abs() < 0.02, "the mean is {mean}");
    assert!((power - 1.0 / 3.0).abs() < 0.01, "the power is {power}");
    assert!(samples.iter().all(|sample| (-1.0..=1.0).contains(sample)));
    assert!(samples.iter().any(|sample| *sample > 0.99));
}

#[test]
fn random_parameters_reach_both_ends_and_stay_inside() {
    let mut random = Random::new(5);
    let values: Vec<f32> = (0..1000).map(|_| random.between(20.0, 20_000.0)).collect();
    assert!(values.iter().all(|value| (20.0..=20_000.0).contains(value)));
    let count = |end: f32| {
        let end = end.to_bits();
        values.iter().filter(|value| value.to_bits() == end).count()
    };
    assert!(count(20.0) > 80 && count(20_000.0) > 80);
    assert!(count(20.0) + count(20_000.0) < 400);
}
