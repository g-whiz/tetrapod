use vave_mod::{Curve, Descriptor, Norm, Unit};

use super::Label;
use crate::sound;

/// Returns the text and the unit of a value.
pub(super) fn text(parameter: &Descriptor, value: Norm) -> (Label, &'static str) {
    let number = sound::applied(parameter.curve(), value);
    match (parameter.unit(), parameter.curve()) {
        (_, Curve::Choices(names)) => {
            let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
            let name = names.get(usize::from(value.choice(count)));
            (
                Label::new(format_args!("{}", short(name.unwrap_or(&"")))),
                "",
            )
        }
        (Unit::Hertz, _) if number >= 999.5 => (tenths(number / 1_000.0), "kHz"),
        (Unit::Hertz, _) => (whole(number), "Hz"),
        (Unit::Decibels, _) if value == Norm::ZERO => (Label::new(format_args!("Off")), ""),
        (Unit::Decibels, Curve::Decibels { min, max }) => {
            (tenths(min + (max - min) * value.to_f32()), "dB")
        }
        (Unit::Seconds, _) if number >= 0.9995 => (tenths(number), "s"),
        (Unit::Seconds, _) => (whole(number * 1_000.0), "ms"),
        (Unit::Semitones, Curve::Square { .. }) => (tenths(number * 100.0), "ct"),
        (Unit::Semitones, curve) => (signed(number, curve), "st"),
        (Unit::Percent, curve) => (signed(number * 100.0, curve), "%"),
        (Unit::None, Curve::Linear { min, .. }) if min < 0.0 => (side(number), ""),
        _ => (tenths(number), ""),
    }
}

/// Returns the part of a name that fits below an icon. A drum model is named by its machine.
fn short(name: &'static str) -> &'static str {
    match name {
        "Connected" => "Legato",
        _ if name.starts_with(|first: char| first.is_ascii_digit()) => {
            name.split(' ').next().unwrap_or(name)
        }
        _ => name,
    }
}

/// Returns the nearest whole number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "every value that a screen shows is below 100,000"
)]
fn nearest(number: f32) -> i32 {
    (number + if number < 0.0 { -0.5 } else { 0.5 }) as i32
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
