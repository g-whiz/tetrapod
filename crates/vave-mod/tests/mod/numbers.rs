use vave_mod::{Amount, Curve, Norm, PARAMETERS, ParameterIndex, SLOTS, SlotIndex, Sum, hash};

#[test]
fn numbers_accept_exactly_their_range() {
    assert_eq!(Norm::new(32_768), Ok(Norm::ONE));
    assert!(Norm::new(32_769).is_err());
    assert_eq!(Norm::saturating(u16::MAX), Norm::ONE);
    assert_eq!(Amount::new(16_384), Ok(Amount::ONE));
    assert!(Amount::new(16_385).is_err());
    assert!(Amount::new(-16_385).is_err());
    assert_eq!(Amount::new(-16_384).map(Amount::to_f32), Ok(-1.0));
}

#[test]
fn indices_accept_exactly_the_items_of_a_track() {
    assert!(SlotIndex::new(u8::try_from(SLOTS).unwrap()).is_err());
    assert_eq!(SlotIndex::all().count(), SLOTS);
    assert_eq!(ParameterIndex::all().count(), PARAMETERS);
}

#[test]
fn the_value_for_a_choice_selects_that_choice() {
    const NAMES: [&str; 128] = ["A"; 128];
    for count in 1..=128_u8 {
        let curve = Curve::Choices(&NAMES[..usize::from(count)]);
        for index in 0..count {
            let value = curve.apply(Sum::from(Norm::for_choice(index, count)));
            assert_eq!(value.to_bits(), f32::from(index).to_bits(), "of {count}");
        }
    }
    assert_eq!(Norm::for_choice(3, 3), Norm::ONE);
    assert_eq!(Norm::for_choice(0, 0), Norm::ONE);
}

#[test]
fn the_hash_of_stored_projects_never_changes() {
    assert_eq!(hash(1234, &[]), 1234);
    assert_eq!(hash(1234, &[255, 0, 0]), 0x5b6c_c1c1);
    assert_eq!(hash(1234, &[0, 5, 60, 1]), 0x2dca_af5b);
    assert_eq!(hash(u32::MAX, &[u32::MAX]), 0x36bf_99aa);
}

#[test]
fn a_value_selects_the_same_choice_as_its_curve() {
    static NAMES: [&str; 128] = ["A"; 128];
    for count in [1, 2, 3, 10, 13, 19, 127, 128] {
        let curve = Curve::Choices(&NAMES[..usize::from(count)]);
        for steps in 0..=32_768 {
            let value = Norm::new(steps).unwrap();
            let entry = f32::from(value.choice(count));
            assert_eq!(entry, curve.apply(Sum::from(value)), "{steps} of {count}");
        }
    }
    assert_eq!(Norm::ONE.choice(255), 254);
    assert_eq!(Norm::ONE.choice(0), 0);
}
