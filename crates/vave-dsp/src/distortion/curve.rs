/// A curve that distorts a signal, with its area, which antialiasing needs.
///
/// Both functions take a driven level. A small one passes with a gain of 1, except in
/// [`Rectified`].
pub(super) trait Curve {
    /// Returns the output for the level `x`.
    fn at(x: f32) -> f32;

    /// Returns the integral of the curve from 0 to `x`, up to a constant.
    fn area(x: f32) -> f32;
}

/// The driven level from which the soft curve stays at full scale.
const KNEE: f32 = 1.5;

/// x - 4x^3/27 up to a level of 1.5, and full scale beyond.
#[derive(Clone, Copy, Debug)]
pub(super) struct Soft;

impl Curve for Soft {
    #[inline]
    fn at(x: f32) -> f32 {
        if x > KNEE {
            1.0
        } else if x < -KNEE {
            -1.0
        } else {
            x * (1.0 - x * x * (4.0 / 27.0))
        }
    }

    #[inline]
    fn area(x: f32) -> f32 {
        let size = x.abs();
        let mut area = size - 0.5625;
        if size <= KNEE {
            let square = x * x;
            area = square * (0.5 - square * (1.0 / 27.0));
        }
        area
    }
}

/// A parabola on each side, which ends at full scale above 0 and at
/// [`LOWER_END`](Self::LOWER_END) below it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tube;

impl Tube {
    const LOWER_END: f32 = 0.6;

    /// Returns the end on the side of `x`, and a quarter of its reciprocal.
    #[inline]
    const fn side(x: f32) -> (f32, f32) {
        if x < 0.0 {
            (Self::LOWER_END, 0.25 / Self::LOWER_END)
        } else {
            (1.0, 0.25)
        }
    }
}

impl Curve for Tube {
    #[inline]
    fn at(x: f32) -> f32 {
        let (end, bend) = Self::side(x);
        let size = x.abs();
        let mut level = end;
        if size < 2.0 * end {
            level = size * (1.0 - size * bend);
        }
        level.copysign(x)
    }

    #[inline]
    fn area(x: f32) -> f32 {
        let (end, bend) = Self::side(x);
        let size = x.abs();
        let mut area = end * (size - (2.0 / 3.0) * end);
        if size < 2.0 * end {
            area = size * size * (0.5 - size * bend * (1.0 / 3.0));
        }
        area
    }
}

/// A straight line that is cut off at full scale.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hard;

impl Curve for Hard {
    #[inline]
    fn at(x: f32) -> f32 {
        x.clamp(-1.0, 1.0)
    }

    #[inline]
    fn area(x: f32) -> f32 {
        let size = x.abs();
        let mut area = size - 0.5;
        if size <= 1.0 {
            area = 0.5 * x * x;
        }
        area
    }
}

/// A line that turns back at full scale, up and down again and again.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fold;

impl Curve for Fold {
    #[inline]
    fn at(x: f32) -> f32 {
        let place = place_in_wave(x);
        distance_to_zero(place.abs()).copysign(place)
    }

    #[inline]
    fn area(x: f32) -> f32 {
        let size = place_in_wave(x).abs();
        let level = distance_to_zero(size);
        let area = 0.5 * level * level;
        if size > 1.0 { 1.0 - area } else { area }
    }
}

/// The same with round turns, close to a sine.
#[derive(Clone, Copy, Debug)]
pub(super) struct SineFold;

impl SineFold {
    /// The slope of the cubic at 0, which the input makes up for.
    const SLOPE: f32 = 1.5;
}

impl Curve for SineFold {
    #[inline]
    fn at(x: f32) -> f32 {
        let place = place_in_wave(x * (1.0 / Self::SLOPE));
        let level = distance_to_zero(place.abs());
        (level * (Self::SLOPE - 0.5 * level * level)).copysign(place)
    }

    #[inline]
    fn area(x: f32) -> f32 {
        let size = place_in_wave(x * (1.0 / Self::SLOPE)).abs();
        let level = distance_to_zero(size);
        let square = level * level;
        let area = square * (0.75 * Self::SLOPE - 0.125 * Self::SLOPE * square);
        if size > 1.0 {
            1.25 * Self::SLOPE - area
        } else {
            area
        }
    }
}

/// The size of the level, which is cut off at full scale.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rectified;

impl Curve for Rectified {
    #[inline]
    fn at(x: f32) -> f32 {
        x.abs().min(1.0)
    }

    #[inline]
    fn area(x: f32) -> f32 {
        Hard::area(x).copysign(x)
    }
}

/// Returns the place of `x` between -2 and 2 in a wave that repeats every 4.
#[inline]
fn place_in_wave(x: f32) -> f32 {
    x - 4.0 * nearest(0.25 * x)
}

/// Returns the level of the first half of such a wave, which rises to 1 and falls to 0.
#[inline]
fn distance_to_zero(size: f32) -> f32 {
    if size > 1.0 { 2.0 - size } else { size }
}

/// Rounds to a whole number, for a size of up to 4 million.
///
/// Near this sum, an `f32` has no digits after the point.
#[inline]
pub(super) fn nearest(x: f32) -> f32 {
    const SUM: f32 = 12_582_912.0;
    (x + SUM) - SUM
}
