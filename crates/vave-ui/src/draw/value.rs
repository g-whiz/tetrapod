use vave_mod::{Curve, Descriptor, Norm, Unit};

use super::Label;
use crate::sound;

/// Returns the text and the unit of a value.
pub(super) fn text(parameter: &Descriptor, value: Norm) -> (Label, &'static str) {
    let number = sound::applied(parameter.curve(), value);
    match (parameter.unit(), parameter.curve()) {
        (_, Curve::Choices(names)) => {
            let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
            let name = names.get(usize::from(value.choice(count))).unwrap_or(&"");
            let (name, unit) = match name.split_once(' ') {
                Some(parts) if name.ends_with(" dB") => parts,
                _ => (short(name), ""),
            };
            (Label::new(format_args!("{name}")), unit)
        }
        _ if sound::is_decibels(parameter) => {
            let label = match parameter.curve() {
                Curve::Linear { min, max } if min < 0.0 && max > 0.0 && number > 0.04 => {
                    Label::new(format_args!("+{}", tenths(number).as_str()))
                }
                _ => tenths(number),
            };
            (label, "dB")
        }
        (Unit::Hertz, _) if number >= 999.5 => (tenths(number / 1_000.0), "kHz"),
        (Unit::Hertz, _) if number < 0.995 => (hundredths(number), "Hz"),
        (Unit::Hertz, _) if number < 9.95 => (tenths(number), "Hz"),
        (Unit::Hertz, _) => (whole(number), "Hz"),
        (Unit::Decibels, _) if value == Norm::ZERO => (Label::new(format_args!("Off")), ""),
        (Unit::Decibels, Curve::Decibels { min, max }) => {
            (tenths(min + (max - min) * value.to_f32()), "dB")
        }
        (Unit::Seconds, _) if number >= 0.9995 => (tenths(number), "s"),
        (Unit::Seconds, _) if number < 0.00995 => (tenths(number * 1_000.0), "ms"),
        (Unit::Seconds, _) => (whole(number * 1_000.0), "ms"),
        (Unit::Semitones, Curve::Square { .. }) => (tenths(number * 100.0), "ct"),
        (Unit::Semitones, curve) => (signed(number, curve), "st"),
        (Unit::Percent, curve) => (signed(number * 100.0, curve), "%"),
        (Unit::None, Curve::Linear { min, .. }) if min < 0.0 => (side(number), ""),
        _ => (tenths(number), ""),
    }
}

/// Returns the part of a name that fits below an icon. The sound of a hit is named by its engine.
fn short(name: &'static str) -> &'static str {
    match name {
        _ if name.starts_with(|first: char| first.is_ascii_digit()) => {
            name.split(' ').next().unwrap_or(name)
        }
        _ if name.starts_with("FM ") => "FM",
        _ if name.starts_with("Nse ") => "Noise",
        _ => name,
    }
}

/// Returns the nearest whole number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "every value that a screen shows is far below the end of the range"
)]
fn nearest(number: f32) -> i16 {
    (number + if number < 0.0 { -0.5 } else { 0.5 }) as i16
}

fn whole(number: f32) -> Label {
    Label::new(format_args!("{}", nearest(number)))
}

/// Writes a decimal, unless it is 0 or the number has two digits before it.
fn tenths(number: f32) -> Label {
    let tenths = nearest(number * 10.0);
    if tenths % 10 == 0 || tenths.abs() >= 100 {
        return whole(number);
    }
    let sign = if tenths < 0 { "-" } else { "" };
    let tenths = tenths.unsigned_abs();
    Label::new(format_args!("{sign}{}.{}", tenths / 10, tenths % 10))
}

/// Writes a positive number below 1 with two decimals.
fn hundredths(number: f32) -> Label {
    Label::new(format_args!("0.{:02}", nearest(number * 100.0)))
}

/// Writes a plus sign before a positive number whose range also has negative ones.
fn signed(number: f32, curve: Curve) -> Label {
    match (curve, nearest(number)) {
        (Curve::Linear { min, .. }, number @ 1..) if min < 0.0 => {
            Label::new(format_args!("+{number}"))
        }
        (_, number) => Label::new(format_args!("{number}")),
    }
}

/// Writes a place between left and right in percent.
fn side(place: f32) -> Label {
    match nearest(place * 100.0) {
        0 => Label::new(format_args!("C")),
        right @ 1.. => Label::new(format_args!("R{right}")),
        left => Label::new(format_args!("L{}", left.unsigned_abs())),
    }
}

#[cfg(test)]
mod tests {
    use vave_engine::{EQ, FILTER, KIT, SYNTHESIZER};
    use vave_mod::{Curve, Descriptor, Norm, Unit};

    use super::text;

    fn assert_text(parameter: &Descriptor, value: Norm, expected: (&str, &str)) {
        let (label, unit) = text(parameter, value);
        let name = parameter.name();
        assert_eq!((label.as_str(), unit), expected, "{name} at {value:?}");
    }

    #[test]
    fn the_text_of_a_value_has_the_unit_and_the_digits_that_fit_it() {
        let cases = [
            (8, 0, ("20", "Hz")),
            (8, 18_553, ("999", "Hz")),
            (8, 18_560, ("1", "kHz")),
            (8, 19_000, ("1.1", "kHz")),
            (8, 32_768, ("20", "kHz")),
            (10, 0, ("0", "ms")),
            (10, 10_357, ("999", "ms")),
            (10, 10_362, ("1", "s")),
            (10, 32_768, ("10", "s")),
            (19, 0, ("Off", "")),
            (19, 32_768, ("0", "dB")),
            (4, 0, ("-24", "st")),
            (4, 16_384, ("0", "st")),
            (4, 32_768, ("+24", "st")),
            (12, 16_384, ("50", "%")),
            (20, 0, ("L100", "")),
            (20, 16_384, ("C", "")),
            (20, 24_576, ("R50", "")),
            (22, 32_768, ("100", "ct")),
            (14, 0, ("Mono", "")),
            (14, 32_768, ("Poly", "")),
            (21, 32_768, ("4", "")),
        ];
        for (number, value, expected) in cases {
            let parameter = SYNTHESIZER.parameters()[number];
            assert_text(&parameter, Norm::saturating(value), expected);
        }
    }

    #[test]
    fn a_short_time_has_a_decimal() {
        let time = Curve::Linear {
            min: 0.0,
            max: 0.032_768,
        };
        let time = Descriptor::new(0, "Time", Unit::Seconds, time, Norm::ZERO);
        for (microseconds, expected) in [
            (1_500, "1.5"),
            (3_000, "3"),
            (3_540, "3.5"),
            (9_940, "9.9"),
            (9_960, "10"),
            (10_400, "10"),
            (20_600, "21"),
        ] {
            assert_text(&time, Norm::saturating(microseconds), (expected, "ms"));
        }
    }

    #[test]
    fn the_index_of_a_modulation_is_no_level() {
        let index = vave_engine::kit::model_descriptor(81, 8).unwrap();
        assert_text(&index, Norm::HALF, ("5", ""));
    }

    #[test]
    fn a_level_has_a_decimal_unless_it_has_two_digits_before_it() {
        let level = Curve::Decibels {
            min: -40.0,
            max: 0.0,
        };
        let level = Descriptor::new(0, "Level", Unit::Decibels, level, Norm::ONE);
        for (value, expected) in [(28_672, "-5"), (30_720, "-2.5"), (22_118, "-13")] {
            assert_text(&level, Norm::saturating(value), (expected, "dB"));
        }
    }

    #[test]
    fn the_slope_of_a_type_stands_in_place_of_the_unit() {
        for (number, entry, expected) in [
            (12, 0, ("Shelf", "")),
            (13, 1, ("Bell", "12 dB")),
            (15, 3, ("Low", "24 dB")),
        ] {
            assert_text(
                &EQ.parameters()[number],
                Norm::for_choice(entry, 4),
                expected,
            );
        }
        assert_text(&FILTER.parameters()[4], Norm::ONE, ("24", "dB"));
    }

    #[test]
    fn a_model_is_named_by_its_machine() {
        let sample = KIT.parameters()[0];
        assert_text(&sample, Norm::for_choice(66, 95), ("808", ""));
        assert_text(&sample, Norm::for_choice(81, 95), ("FM", ""));
        assert_text(&sample, Norm::for_choice(94, 95), ("Noise", ""));
    }
}
