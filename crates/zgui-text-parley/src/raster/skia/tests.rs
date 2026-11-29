//! The scan converter against coverage values worked out by hand from Skia's arithmetic.

use crate::raster::skia::scan::{Path, Pt, Verb, glyph_mask};

/// A closed polygon through `points`.
fn polygon(points: &[(f32, f32)]) -> Path {
    let mut path = Path::default();
    for (index, &(x, y)) in points.iter().enumerate() {
        path.verbs
            .push(if index == 0 { Verb::Move } else { Verb::Line });
        path.points.push(Pt { x, y });
    }
    path.verbs.push(Verb::Close);
    path
}

/// A horizontal edge a tenth of a pixel into a row snaps back to the row's top, one an eighth in
/// snaps down to a quarter, and one three eighths in to a half: Skia snaps every edge's ends to a
/// quarter pixel, a tie going down the page, which is what moves a light-hinted bar's coverage by up
/// to a quarter of a pixel.
#[test]
fn horizontal_edges_snap_to_quarter_pixels() {
    // Six pixels wide so the fill is not a rectangle the blitter takes a shortcut for: a notch.
    let shape = |bottom: f32| {
        polygon(&[
            (0.0, 0.0),
            (6.0, 0.0),
            (6.0, bottom),
            (3.0, bottom),
            (3.0, 1.0),
            (0.0, 1.0),
        ])
    };
    let (_, _, width, _, tenth) = glyph_mask(&shape(2.1)).expect("ink");
    let (_, _, _, _, eighth) = glyph_mask(&shape(2.125)).expect("ink");
    let (_, _, _, _, three) = glyph_mask(&shape(2.375)).expect("ink");
    // Column 4, row 2: the part of the bar below the first row.
    let at = |mask: &[u8], x: u32, y: u32| mask[(y * width + x) as usize];
    assert_eq!(at(&eighth, 4, 1), 255, "a full row stays full");
    assert_eq!(at(&tenth, 4, 2), 0, "a tenth snaps away");
    assert_eq!(at(&eighth, 4, 2), 64, "an eighth snaps down to a quarter");
    assert_eq!(at(&three, 4, 2), 128, "three eighths snaps to a half");
}

/// A glyph's mask is placed at its outline's bounds rounded out.
#[test]
fn the_mask_covers_the_bounds_rounded_out() {
    let (left, top, width, height, _) = glyph_mask(&polygon(&[
        (1.5, -7.25),
        (4.0, -7.25),
        (4.0, 0.0),
        (1.5, 0.0),
    ]))
    .expect("ink");
    assert_eq!((left, top, width, height), (1, -8, 3, 8));
}
