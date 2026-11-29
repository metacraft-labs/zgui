//! The true coverage of a list of filled shapes, computed on the CPU.
//!
//! Each shape is flattened to lines a ten-thousandth of a pixel from its curves and its area inside
//! every pixel is accumulated exactly: for each line, the signed area it sweeps across each pixel
//! of each row it crosses, summed along the row (the accumulation rasteriser of font-rs, and of
//! FreeType's gray rasteriser). For a straight-edged shape whose contours do not overlap that sum
//! is the shape's exact area in the pixel, so this is an oracle rather than another rasteriser.
//! The shapes of the tests that use it are of that kind; a winding above one is clamped.
//!
//! Colours are composited premultiplied and gamma-encoded, source over, exactly as the renderer
//! blends, and rounded to bytes once at the end.

#![allow(
    dead_code,
    reason = "one support module serves several test binaries, not all of which use this"
)]

use zgui_color::Color;
use zgui_geom::Affine2;
use zgui_scene::kurbo::{self, PathEl, Point};
use zgui_svg::{Ink, Paint, Shape};

use super::SIDE;

/// The exact coverage of one filled path, row by row, `SIDE` by `SIDE`.
pub(crate) fn coverage(path: &kurbo::BezPath, placement: Affine2) -> Vec<f64> {
    let side = SIDE as usize;
    let width = side + 2;
    let mut cells = vec![0.0f64; width * side];
    let affine = kurbo::Affine::new([
        f64::from(placement.a),
        f64::from(placement.b),
        f64::from(placement.c),
        f64::from(placement.d),
        f64::from(placement.tx),
        f64::from(placement.ty),
    ]);
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    kurbo::flatten(path.iter(), 1.0e-4, |element| match element {
        PathEl::MoveTo(p) => {
            if last != start {
                line(&mut cells, width, side, affine * last, affine * start);
            }
            start = p;
            last = p;
        }
        PathEl::LineTo(p) => {
            line(&mut cells, width, side, affine * last, affine * p);
            last = p;
        }
        PathEl::ClosePath => {
            line(&mut cells, width, side, affine * last, affine * start);
            last = start;
        }
        _ => {}
    });
    if last != start {
        line(&mut cells, width, side, affine * last, affine * start);
    }
    let mut out = vec![0.0; side * side];
    for y in 0..side {
        let mut sum = 0.0;
        for x in 0..side {
            sum += cells[y * width + x];
            out[y * side + x] = sum.abs().min(1.0);
        }
    }
    out
}

/// Accumulates the signed area one line sweeps into each pixel it crosses.
fn line(cells: &mut [f64], width: usize, rows: usize, p0: Point, p1: Point) {
    if (p0.y - p1.y).abs() < 1.0e-12 {
        return;
    }
    let (direction, p0, p1) = if p0.y < p1.y {
        (1.0, p0, p1)
    } else {
        (-1.0, p1, p0)
    };
    let dxdy = (p1.x - p0.x) / (p1.y - p0.y);
    let mut x = p0.x;
    if p0.y < 0.0 {
        x -= p0.y * dxdy;
    }
    let first = p0.y.max(0.0).floor() as usize;
    let end = (p1.y.ceil().max(0.0) as usize).min(rows);
    let mut add = |index: isize, value: f64| {
        if index >= 0 && (index as usize) < cells.len() {
            cells[index as usize] += value;
        }
    };
    for y in first..end {
        let row = (y * width) as isize;
        let dy = ((y + 1) as f64).min(p1.y) - (y as f64).max(p0.y);
        let next = x + dxdy * dy;
        let d = dy * direction;
        let (x0, x1) = if x < next { (x, next) } else { (next, x) };
        let x0_floor = x0.floor();
        let x0i = x0_floor as isize;
        let x1_ceil = x1.ceil();
        let x1i = x1_ceil as isize;
        if x1i <= x0i + 1 {
            let middle = 0.5 * (x + next) - x0_floor;
            add(row + x0i, d - d * middle);
            add(row + x0i + 1, d * middle);
        } else {
            let s = 1.0 / (x1 - x0);
            let x0f = x0 - x0_floor;
            let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
            let x1f = x1 - x1_ceil + 1.0;
            let am = 0.5 * s * x1f * x1f;
            add(row + x0i, d * a0);
            if x1i == x0i + 2 {
                add(row + x0i + 1, d * (1.0 - a0 - am));
            } else {
                let a1 = s * (1.5 - x0f);
                add(row + x0i + 1, d * (a1 - a0));
                for xi in x0i + 2..x1i - 1 {
                    add(row + xi, d * s);
                }
                let a2 = a1 + (x1i - x0i - 3) as f64 * s;
                add(row + x1i - 1, d * (1.0 - a2 - am));
            }
            add(row + x1i, d * am);
        }
        x = next;
    }
}

/// A shape's solid colour, premultiplied and gamma-encoded.
fn premultiplied(color: Color) -> [f64; 4] {
    let [r, g, b, a] = color.to_premultiplied_srgb();
    [f64::from(r), f64::from(g), f64::from(b), f64::from(a)]
}

/// The picture of `shapes`, filled only, over an opaque black field: one `[r, g, b]` per pixel,
/// row by row.
///
/// # Panics
///
/// Panics on a shape that is stroked, clipped or painted with anything but one colour: the oracle
/// is exact only for what it was written for.
pub(crate) fn picture(shapes: &[Shape], placement: Affine2) -> Vec<[u8; 3]> {
    let side = SIDE as usize;
    let mut pixels = vec![[0.0f64; 3]; side * side];
    for shape in shapes {
        assert!(
            shape.stroke.is_none() && shape.clips.is_empty(),
            "the area oracle draws unclipped fills only"
        );
        let fill = shape.fill.as_ref().expect("a filled shape");
        let Paint::Solid(Ink::Solid(color)) = fill.paint else {
            panic!("the area oracle draws one colour per shape");
        };
        let color = premultiplied(color);
        let covered = coverage(&shape.path, placement);
        for (pixel, &c) in pixels.iter_mut().zip(&covered) {
            for channel in 0..3 {
                pixel[channel] = color[channel] * c + pixel[channel] * (1.0 - color[3] * c);
            }
        }
    }
    pixels
        .iter()
        .map(|pixel| pixel.map(|value| (value * 255.0).round().clamp(0.0, 255.0) as u8))
        .collect()
}
