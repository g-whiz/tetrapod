use core::cell::Cell;

use vave_ui::canvas::{
    Area, Canvas, Colour, Curves, LARGE, Layer, POINTS, Pixels, ROWS, SMALL, WIDTH,
};

const BACK: Colour = Colour::new(0, 0, 0);
const FRONT: Colour = Colour::new(255, 255, 255);

/// Draws in strips that begin at `first`, and returns the rows 0 to 63.
fn drawn(first: i16, draw: impl Fn(&mut Canvas<'_>)) -> Vec<[u16; WIDTH]> {
    let mut rows = Vec::new();
    for top in (first..64).step_by(ROWS) {
        let mut pixels: Pixels = [[0; WIDTH]; ROWS];
        let mut canvas = Canvas::new(&mut pixels, top);
        canvas.clear(BACK);
        draw(&mut canvas);
        rows.extend(pixels);
    }
    rows.drain(..usize::try_from(-first).unwrap());
    rows.truncate(64);
    rows
}

fn all_shapes(canvas: &mut Canvas<'_>) {
    let layers = [
        Layer::Below(BACK),
        Layer::BothSides(FRONT),
        Layer::Line(20, BACK),
    ];
    canvas.curve(Area::new(120, 3, 60, 30), &layers, 0, |rows| {
        for (row, height) in rows.iter_mut().zip((0..240).rev().step_by(4)) {
            *row = 48 + height * 2;
        }
    });
    let near = (0..60).map(|x| (x * 9, 700 + x * 23));
    canvas.lines(Area::new(120, 0, 60, 129), near, FRONT);
    let short = (0..9).map(|x| (300 - x, 300 + x));
    canvas.lines(Area::new(-3, 18, 9, 2), short, FRONT);
    canvas.lines(Area::new(236, 5, 9, 1), (0..9).map(|_| (90, 80)), FRONT);
    canvas.rounded(Area::new(3, 5, 41, 37), 9, FRONT);
    canvas.rounded(Area::new(50, 11, 7, 30), 20, FRONT);
    canvas.rounded(Area::new(-6, -4, 20, 20), 8, FRONT);
    canvas.frame(Area::new(60, 2, 50, 47), 10, 3, FRONT);
    canvas.frame_part(Area::new(120, 6, 53, 44), (7, 3), FRONT, 116);
    canvas.fine(Area::new(16 * 180 + 5, 16 * 20 + 9, 16 * 9 + 3, 44), FRONT);
    canvas.text(&SMALL, "Ag#1", (200, 17), FRONT);
    canvas.text(&LARGE, "48", (200, 45), FRONT);
}

#[test]
fn a_shape_does_not_depend_on_where_the_strips_begin() {
    let whole = drawn(0, all_shapes);
    for first in -7..0 {
        assert!(drawn(first, all_shapes) == whole, "strips from row {first}");
    }
}

#[test]
fn stripes_look_like_a_fill_for_each_of_them() {
    let grey = Colour::new(90, 90, 90);
    for x in [-7, 20, 215] {
        let stripes = [
            (x + 5, FRONT),
            (x + 6, grey),
            (x + 21, FRONT),
            (x + 30, grey),
        ];
        let together = drawn(-3, |canvas| {
            canvas.stripes(Area::new(x, 4, 40, 15), &stripes);
        });
        let one_by_one = drawn(-3, |canvas| {
            let mut left = x;
            for (end, colour) in stripes {
                canvas.fill(Area::new(left, 4, end - left, 15), colour);
                left = end;
            }
        });
        assert!(together == one_by_one, "stripes from column {x}");
    }
    let outside = drawn(0, |canvas| {
        let stripes = [(3, FRONT), (12, grey), (9, FRONT), (40, FRONT)];
        canvas.stripes(Area::new(10, 0, 20, 8), &stripes);
    });
    let inside = drawn(0, |canvas| {
        canvas.fill(Area::new(10, 0, 2, 8), grey);
        canvas.fill(Area::new(12, 0, 18, 8), FRONT);
    });
    assert!(outside == inside, "the stripes stay in their area");
    let nothing = drawn(0, |canvas| canvas.stripes(Area::new(9, 9, 9, 9), &[]));
    assert!(nothing.iter().flatten().all(|pixel| *pixel == 0));
}

#[test]
fn a_rounded_shape_is_symmetric_and_fills_its_area() {
    let rows = drawn(0, |canvas| {
        canvas.rounded(Area::new(10, 4, 40, 30), 9, FRONT);
    });
    for y in 0..30 {
        for x in 0..40 {
            let pixel = rows[4 + y][10 + x];
            assert_eq!(pixel, rows[4 + y][49 - x]);
            assert_eq!(pixel, rows[33 - y][10 + x]);
            let is_in_cross = (9..31).contains(&x) || (9..21).contains(&y);
            assert!(!is_in_cross || pixel == 0xffff);
        }
    }
    assert_eq!(rows[4][10], 0);
    let edges = rows[5][10..20]
        .iter()
        .filter(|pixel| ![0, 0xffff].contains(*pixel));
    assert!(
        edges.count() > 0,
        "the edge has pixels that are partly covered"
    );
    assert!(rows[3].iter().chain(&rows[34]).all(|pixel| *pixel == 0));
}

#[test]
fn a_part_of_a_frame_grows_clockwise_from_the_top_middle() {
    let area = Area::new(10, 10, 40, 40);
    let part = |part: i16| {
        drawn(0, |canvas| {
            canvas.frame_part(area, (6, 3), FRONT, 2 * part);
        })
    };
    let is_set = |rows: &[[u16; WIDTH]], x: usize, y: usize| rows[y][x] != 0;
    let quarter = part(20);
    assert!(is_set(&quarter, 31, 11) && is_set(&quarter, 48, 20));
    assert!(!is_set(&quarter, 48, 40) && !is_set(&quarter, 29, 11) && !is_set(&quarter, 11, 30));
    let most = part(75);
    assert!(is_set(&most, 48, 40) && is_set(&most, 30, 48) && is_set(&most, 11, 30));
    assert!(!is_set(&most, 28, 11));
    let whole = drawn(0, |canvas| canvas.frame(area, 6, 3, FRONT));
    assert_eq!(part(80), whole);
    assert!(part(0).iter().flatten().all(|pixel| *pixel == 0));
}

#[test]
fn a_part_of_a_frame_colours_only_the_corners_that_it_has_reached() {
    let area = Area::new(10, 10, 40, 40);
    for (part, reached) in [
        (4, [false; 4]),
        (20, [true, false, false, false]),
        (40, [true, true, false, false]),
        (60, [true, true, true, false]),
        (80, [true; 4]),
    ] {
        let rows = drawn(0, |canvas| {
            canvas.frame_part(area, (8, 2), FRONT, 2 * part);
        });
        let corners = [(40, 10), (40, 40), (10, 40), (10, 10)];
        let is_reached = corners.map(|(x, y)| {
            let rows = rows[y..y + 10].iter();
            rows.flat_map(|row| &row[x..x + 10])
                .any(|pixel| *pixel != 0)
        });
        assert_eq!(is_reached, reached, "{part} of 80");
    }
}

#[test]
fn a_curve_is_computed_once_until_it_is_forgotten() {
    let (area, computed) = (Area::new(10, 0, 50, 64), Cell::new(0));
    let mut curves = Curves::new();
    let draw = |curves: &mut Curves, top: i16| {
        let mut pixels: Pixels = [[0; WIDTH]; ROWS];
        let mut canvas = Canvas::new(&mut pixels, top).with_curves(curves);
        for (row, colour) in [(12, FRONT), (36, BACK)] {
            canvas.curve(area, &[Layer::Below(colour)], 100, |rows| {
                computed.set(computed.get() + 1);
                *rows = [row * 16; POINTS];
            });
        }
        pixels.map(|row| row[59])
    };
    let mut computed_after = |top| {
        let column = draw(&mut curves, top);
        (column, computed.get())
    };
    assert_eq!(computed_after(0), ([0; ROWS], 2));
    let white = u16::MAX;
    assert_eq!(computed_after(16), ([white; ROWS], 2));
    assert_eq!(
        computed_after(32),
        ([white, white, white, white, 0, 0, 0, 0], 2)
    );
    assert_eq!(computed_after(64), ([0; ROWS], 2), "it lies above");
    curves.forget();
    draw(&mut curves, 16);
    assert_eq!(computed.get(), 4);
}
