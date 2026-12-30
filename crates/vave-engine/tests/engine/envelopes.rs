//! What the tests of the instruments ask of an envelope modulator whose note is replaced.

/// The number of the attack time among the parameters of an envelope modulator.
pub(crate) const ENVELOPE_ATTACK: u8 = 0;

/// Returns a place in the attack and one in the decay of an envelope that starts once.
pub(crate) fn places_of_replacement(alone: &[f32]) -> [usize; 2] {
    let highest = alone.iter().copied().fold(f32::MIN, f32::max);
    let middle = f32::midpoint(alone[0], highest);
    let in_attack = alone.iter().position(|value| *value > middle).unwrap();
    let peak = alone.iter().position(|value| *value >= highest).unwrap();
    let after_peak = alone[peak..].iter().position(|value| *value < highest);
    let start_of_decay = peak + after_peak.unwrap();
    assert!(in_attack > 10 && peak > in_attack + 10);
    [in_attack, start_of_decay + 20]
}

/// Asserts that the values rise without a jump from the one before a second start.
pub(crate) fn assert_goes_on(values: &[f32], alone: &[f32], start: usize) {
    assert_eq!(values[..start], alone[..start]);
    let largest_step = alone.windows(2).map(|pair| pair[1] - pair[0]);
    let largest_step = largest_step.fold(0.0, f32::max);
    let steps = values[start - 1..start + 10].windows(2);
    for step in steps.map(|pair| pair[1] - pair[0]) {
        assert!(
            step > 0.0 && step <= largest_step,
            "{start}: {step} {largest_step}"
        );
    }
}
