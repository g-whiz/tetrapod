use vave_mod::{
    Curve, Descriptor, DescriptorError, ModulatorKind, ModuleDescriptor, ModuleKind, Norm,
    NoteValue, Unit,
};

const SHARE: Curve = Curve::Linear { min: 0.0, max: 1.0 };

fn check(parameters: Vec<Descriptor>) -> Result<ModuleDescriptor, DescriptorError> {
    ModuleDescriptor::new(ModuleKind::new(0), parameters.leak())
}

fn named(number: u8, name: &'static str) -> Descriptor {
    Descriptor::new(number, name, Unit::None, SHARE, Norm::ZERO)
}

#[test]
fn names_have_1_to_12_ascii_characters() {
    assert!(check(vec![named(0, "Twelve chars")]).is_ok());
    for name in ["", "Thirteen char", "\u{e9}t\u{e9}", "Line\n"] {
        assert_eq!(check(vec![named(0, name)]), Err(DescriptorError::Name));
    }
}

#[test]
fn numbers_and_note_values_are_unique() {
    let table = vec![named(1, "A"), named(2, "B"), named(1, "C")];
    assert_eq!(check(table), Err(DescriptorError::DuplicateNumber));
    let pan = |number| named(number, "Pan").with_note_value(NoteValue::Pan);
    assert_eq!(
        check(vec![pan(1), pan(2)]),
        Err(DescriptorError::DuplicateNoteValue)
    );
    let level = named(2, "Level").with_note_value(NoteValue::Level);
    assert!(check(vec![pan(1), level]).is_ok());
}

#[test]
fn a_table_has_at_most_128_parameters() {
    let table = |count: u8| (0..count).map(|number| named(number, "P")).collect();
    assert!(check(table(128)).is_ok());
    assert_eq!(check(table(129)), Err(DescriptorError::TooManyParameters));
}

#[test]
fn curves_with_limits_that_give_no_finite_values_are_refused() {
    for curve in [
        Curve::Linear {
            min: 0.0,
            max: f32::NAN,
        },
        Curve::Linear {
            min: f32::MIN,
            max: f32::MAX,
        },
        Curve::Exponential {
            min: 0.0,
            octaves: 1.0,
        },
        Curve::Exponential {
            min: 1.0,
            octaves: 200.0,
        },
        Curve::Exponential {
            min: 200_000.0,
            octaves: 1.0,
        },
        Curve::Exponential {
            min: 1.0,
            octaves: 0.0,
        },
        Curve::Exponential {
            min: 1.0,
            octaves: -1.0,
        },
        Curve::Decibels { min: 0.0, max: 0.0 },
        Curve::Decibels {
            min: -201.0,
            max: 0.0,
        },
        Curve::Decibels {
            min: 0.0,
            max: 41.0,
        },
        Curve::Square { max: 0.0 },
        Curve::Square { max: -1.0 },
        Curve::Decibels {
            min: f32::NAN,
            max: 0.0,
        },
        Curve::Square { max: f32::INFINITY },
        Curve::Choices(&[]),
        Curve::Choices(&["A"; 129]),
    ] {
        let parameter = Descriptor::new(0, "P", Unit::None, curve, Norm::ZERO);
        assert_eq!(check(vec![parameter]), Err(DescriptorError::Curve));
    }
}

#[test]
fn projects_can_rely_on_the_numbers_of_the_modulators() {
    let tables = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Random,
    ]
    .map(|kind| {
        let module = kind.descriptor();
        let parameters: Vec<_> = module
            .parameters()
            .iter()
            .map(|parameter| (parameter.number(), parameter.name()))
            .collect();
        (module.kind().number(), parameters)
    });
    assert_eq!(
        tables,
        [
            (
                0,
                vec![
                    (0, "Shape"),
                    (1, "Rate"),
                    (2, "Division"),
                    (3, "Phase"),
                    (4, "Skew"),
                    (5, "Fade-in"),
                    (6, "Restart"),
                ]
            ),
            (
                1,
                vec![
                    (0, "Attack"),
                    (1, "Hold"),
                    (2, "Decay"),
                    (3, "Sustain"),
                    (4, "Release"),
                    (5, "Bend"),
                ]
            ),
            (
                2,
                vec![
                    (0, "Length"),
                    (1, "Rate"),
                    (2, "Division"),
                    (3, "Slew"),
                    (4, "Restart"),
                ]
            ),
            (
                3,
                vec![
                    (0, "Rate"),
                    (1, "Division"),
                    (2, "Slew"),
                    (3, "Repeat"),
                    (4, "Restart"),
                ]
            ),
        ]
    );
}
