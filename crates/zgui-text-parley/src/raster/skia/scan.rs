// DERIVED-FROM: Skia (chrome/m146), src/core/SkScan_AAAPath.cpp and its helpers (BSD-3-Clause)
// The helpers are SkAnalyticEdge.{h,cpp}, SkEdgeBuilder.cpp, SkGeometry.cpp, SkPathPriv.cpp,
// SkAlphaRuns.{h,cpp}, SkBlitter.cpp, SkBlitter_A8.cpp, SkScan_AntiPath.cpp and SkScalerContext.cpp.
// Copyright 2006-2016 The Android Open Source Project; Copyright 2011-2016 Google Inc.
// Distributed under the BSD 3-Clause License, reproduced in NOTICE.
// Translated to Rust statement for statement and modified: the edge lists are indices into one
// vector rather than pointers, and only the paths a glyph produces are handled (no inverse fills,
// no clip that cuts the path, no conics).
//! Skia's analytic anti-aliasing, as it fills a glyph's path into an A8 mask.
//!
//! Chromium draws a web font's glyph by asking its font backend for the glyph's outline and filling
//! that outline itself. The coverage that results is not the exact area under the outline: every
//! edge's end points are snapped to a quarter of a pixel vertically, curves are walked as chains of
//! lines in fixed point, and the per-pixel areas are computed in 16.16 with Skia's own roundings.
//! The differences from an exact-area rasteriser are up to a quarter of a pixel's coverage on a
//! horizontal stroke, which is a visible change in a stem's weight, so they are reproduced here
//! rather than approximated.
//!
//! Each function names the Skia function it is. The integer arithmetic is Skia's: arithmetic
//! shifts, truncating casts, and the wrapping a C++ `int` would do in the few places Skia relies on
//! it. Nothing here is tuned; a difference from Skia is a defect.

#![allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_lossless,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::needless_range_loop,
    clippy::manual_range_contains,
    clippy::nonminimal_bool,
    clippy::manual_contains,
    clippy::implicit_saturating_sub,
    clippy::collapsible_if,
    clippy::field_reassign_with_default,
    reason = "a statement-for-statement translation of Skia keeps Skia's shapes and names, so that \
              each function can be read against the one it reproduces"
)]

use super::inverse::INVERSE_TABLE;

type Fixed = i32;
type FDot6 = i32;
const FIXED1: i32 = 1 << 16;
const MAX_S32: i32 = i32::MAX;
const MIN_S32: i32 = -i32::MAX;
const DEFAULT_ACCURACY: i32 = 2;
const EVEN_ROUNDING: bool = false;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Verb {
    Move,
    Line,
    Quad,
    Cubic,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Pt {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Path {
    pub(crate) verbs: Vec<Verb>,
    pub(crate) points: Vec<Pt>,
}

#[inline]
fn left_shift(v: i32, s: i32) -> i32 {
    ((v as u32) << s) as i32
}
#[inline]
fn fixed_mul(a: Fixed, b: Fixed) -> Fixed {
    ((a as i64 * b as i64) >> 16) as i32
}
#[inline]
fn fixed_div(n: i32, d: i32) -> i32 {
    (((n as i64) << 16) / d as i64).clamp(MIN_S32 as i64 - 1, MAX_S32 as i64) as i32
}
#[inline]
fn fdot6_to_fixed(x: FDot6) -> Fixed {
    left_shift(x, 10)
}
#[inline]
fn fixed_to_fdot6(x: Fixed) -> FDot6 {
    x >> 10
}
#[inline]
fn fdot6_round(x: FDot6) -> i32 {
    (x + 32) >> 6
}
#[inline]
fn fdot6_div(a: FDot6, b: FDot6) -> Fixed {
    if a as i16 as i32 == a {
        left_shift(a, 16) / b
    } else {
        fixed_div(a, b)
    }
}
#[inline]
fn fixed_round_to_int(x: Fixed) -> i32 {
    x.wrapping_add(1 << 15) >> 16
}
#[inline]
fn fixed_ceil_to_int(x: Fixed) -> i32 {
    x.wrapping_add(FIXED1 - 1) >> 16
}
#[inline]
fn fixed_floor_to_int(x: Fixed) -> i32 {
    x >> 16
}
#[inline]
fn fixed_round_to_fixed(x: Fixed) -> Fixed {
    (x.wrapping_add(1 << 15) as u32 & 0xFFFF0000) as i32
}
#[inline]
fn fixed_ceil_to_fixed(x: Fixed) -> Fixed {
    (x.wrapping_add(FIXED1 - 1) as u32 & 0xFFFF0000) as i32
}
#[inline]
fn fixed_floor_to_fixed(x: Fixed) -> Fixed {
    (x as u32 & 0xFFFF0000) as i32
}
#[inline]
fn int_to_fixed(n: i32) -> Fixed {
    ((n as u32) << 16) as i32
}
#[inline]
fn sat_add(a: i32, b: i32) -> i32 {
    a.saturating_add(b)
}
#[inline]
fn sat_sub(a: i32, b: i32) -> i32 {
    a.saturating_sub(b)
}
#[inline]
fn snap_y(y: Fixed) -> Fixed {
    let acc = DEFAULT_ACCURACY;
    ((((y as u32).wrapping_add((FIXED1 >> (acc + 1)) as u32)) >> (16 - acc)) << (16 - acc)) as i32
}
/// SkScalarRoundToFDot6: the magic-number banker's rounding.
fn scalar_round_to_fdot6(x: f32, shift: i32) -> FDot6 {
    let frac = 6 + shift;
    let magic = (1i64 << (52 - frac)) as f64 * 1.5;
    let d = x as f64 + magic;
    (d.to_bits() & 0xFFFF_FFFF) as u32 as i32
}

fn quick_inverse(x: FDot6) -> Fixed {
    let last = INVERSE_TABLE.len() as i32 - 1;
    if x > 0 {
        -INVERSE_TABLE[(last - x) as usize]
    } else {
        INVERSE_TABLE[(last + x) as usize]
    }
}
fn quick_div(a: FDot6, b: FDot6) -> Fixed {
    const MIN_BITS: i32 = 3;
    const MAX_ABS_A: i32 = 1 << (31 - (22 - MIN_BITS));
    let (aa, ab) = (a.wrapping_abs(), b.wrapping_abs());
    if ab >= (1 << MIN_BITS) && ab < 1024 && aa < MAX_ABS_A {
        return (a.wrapping_mul(quick_inverse(b))) >> 6;
    }
    fdot6_div(a, b)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum EdgeType {
    Line,
    Quad,
    Cubic,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    next: usize,
    prev: usize,
    x: Fixed,
    dx: Fixed,
    upper_x: Fixed,
    y: Fixed,
    upper_y: Fixed,
    lower_y: Fixed,
    dy: Fixed,
    edge_type: EdgeType,
    curve_count: i8,
    curve_shift: u8,
    winding: i8,
    // quad
    qx: Fixed,
    qy: Fixed,
    qdx: Fixed,
    qdy: Fixed,
    qddx: Fixed,
    qddy: Fixed,
    qlast_x: Fixed,
    qlast_y: Fixed,
    snapped_x: Fixed,
    snapped_y: Fixed,
    // cubic
    cx: Fixed,
    cy: Fixed,
    cdx: Fixed,
    cdy: Fixed,
    cddx: Fixed,
    cddy: Fixed,
    cdddx: Fixed,
    cdddy: Fixed,
    clast_x: Fixed,
    clast_y: Fixed,
    cubic_dshift: u8,
}
const NONE: usize = usize::MAX;
impl Default for Edge {
    fn default() -> Self {
        Edge {
            next: NONE,
            prev: NONE,
            x: 0,
            dx: 0,
            upper_x: 0,
            y: 0,
            upper_y: 0,
            lower_y: 0,
            dy: 0,
            edge_type: EdgeType::Line,
            curve_count: 0,
            curve_shift: 0,
            winding: 1,
            qx: 0,
            qy: 0,
            qdx: 0,
            qdy: 0,
            qddx: 0,
            qddy: 0,
            qlast_x: 0,
            qlast_y: 0,
            snapped_x: 0,
            snapped_y: 0,
            cx: 0,
            cy: 0,
            cdx: 0,
            cdy: 0,
            cddx: 0,
            cddy: 0,
            cdddx: 0,
            cdddy: 0,
            clast_x: 0,
            clast_y: 0,
            cubic_dshift: 0,
        }
    }
}

impl Edge {
    fn go_y(&mut self, y: Fixed) {
        if y == self.y.wrapping_add(FIXED1) {
            self.x = self.x.wrapping_add(self.dx);
            self.y = y;
        } else if y != self.y {
            self.x = self
                .upper_x
                .wrapping_add(fixed_mul(self.dx, y.wrapping_sub(self.upper_y)));
            self.y = y;
        }
    }
    fn go_y_shift(&mut self, y: Fixed, y_shift: i32) {
        self.y = y;
        self.x = self.x.wrapping_add(self.dx >> y_shift);
    }
    fn set_line(&mut self, p0: Pt, p1: Pt) -> bool {
        let acc = DEFAULT_ACCURACY;
        let (mut x0, mut y0, mut x1, mut y1);
        if EVEN_ROUNDING {
            x0 = fdot6_to_fixed(scalar_round_to_fdot6(p0.x, acc)) >> acc;
            y0 = snap_y(fdot6_to_fixed(scalar_round_to_fdot6(p0.y, acc)) >> acc);
            x1 = fdot6_to_fixed(scalar_round_to_fdot6(p1.x, acc)) >> acc;
            y1 = snap_y(fdot6_to_fixed(scalar_round_to_fdot6(p1.y, acc)) >> acc);
        } else {
            let m = (1 << acc) as f32;
            x0 = fdot6_to_fixed(((p0.x * m) * 64.0) as i32) >> acc;
            y0 = snap_y(fdot6_to_fixed(((p0.y * m) * 64.0) as i32) >> acc);
            x1 = fdot6_to_fixed(((p1.x * m) * 64.0) as i32) >> acc;
            y1 = snap_y(fdot6_to_fixed(((p1.y * m) * 64.0) as i32) >> acc);
        }
        let mut winding = 1i8;
        if y0 > y1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
            winding = -1;
        }
        let dy = fixed_to_fdot6(y1 - y0);
        if dy == 0 {
            return false;
        }
        let dx = fixed_to_fdot6(x1 - x0);
        let slope = quick_div(dx, dy);
        let abs_slope = slope.wrapping_abs();
        self.x = x0;
        self.dx = slope;
        self.upper_x = x0;
        self.y = y0;
        self.upper_y = y0;
        self.lower_y = y1;
        self.dy = if dx == 0 || slope == 0 {
            MAX_S32
        } else if abs_slope < 1024 {
            quick_inverse(abs_slope)
        } else {
            quick_div(dy, dx).wrapping_abs()
        };
        self.edge_type = EdgeType::Line;
        self.curve_count = 0;
        self.winding = winding;
        self.curve_shift = 0;
        true
    }
    fn update_line(
        &mut self,
        mut x0: Fixed,
        mut y0: Fixed,
        mut x1: Fixed,
        mut y1: Fixed,
        slope: Fixed,
    ) -> bool {
        if y0 > y1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
            self.winding = -self.winding;
        }
        let dx = fixed_to_fdot6(x1.wrapping_sub(x0));
        let dy = fixed_to_fdot6(y1.wrapping_sub(y0));
        if dy == 0 {
            return false;
        }
        let abs_slope = fixed_to_fdot6(slope).wrapping_abs();
        self.x = x0;
        self.dx = slope;
        self.upper_x = x0;
        self.y = y0;
        self.upper_y = y0;
        self.lower_y = y1;
        self.dy = if dx == 0 || slope == 0 {
            MAX_S32
        } else if abs_slope < 1024 {
            quick_inverse(abs_slope)
        } else {
            quick_div(dy, dx).wrapping_abs()
        };
        true
    }
    fn update(&mut self) -> bool {
        if self.curve_count < 0 {
            self.update_cubic()
        } else if self.curve_count > 0 {
            self.update_quadratic()
        } else {
            false
        }
    }
    fn set_quadratic_without_update(&mut self, pts: &[Pt; 3], mut shift: i32) -> bool {
        let (mut x0, mut y0, x1, y1, mut x2, mut y2);
        if EVEN_ROUNDING {
            x0 = scalar_round_to_fdot6(pts[0].x, shift);
            y0 = scalar_round_to_fdot6(pts[0].y, shift);
            x1 = scalar_round_to_fdot6(pts[1].x, shift);
            y1 = scalar_round_to_fdot6(pts[1].y, shift);
            x2 = scalar_round_to_fdot6(pts[2].x, shift);
            y2 = scalar_round_to_fdot6(pts[2].y, shift);
        } else {
            let scale = (1 << (shift + 6)) as f32;
            x0 = (pts[0].x * scale) as i32;
            y0 = (pts[0].y * scale) as i32;
            x1 = (pts[1].x * scale) as i32;
            y1 = (pts[1].y * scale) as i32;
            x2 = (pts[2].x * scale) as i32;
            y2 = (pts[2].y * scale) as i32;
        }
        let mut winding = 1i8;
        if y0 > y2 {
            std::mem::swap(&mut x0, &mut x2);
            std::mem::swap(&mut y0, &mut y2);
            winding = -1;
        }
        let top = fdot6_round(y0);
        let bot = fdot6_round(y2);
        if top == bot {
            return false;
        }
        {
            let dx = (left_shift(x1, 1) - x0 - x2) >> 2;
            let dy = (left_shift(y1, 1) - y0 - y2) >> 2;
            shift = diff_to_shift(dx, dy, shift);
        }
        if shift == 0 {
            shift = 1;
        } else if shift > 6 {
            shift = 6;
        }
        self.winding = winding;
        self.edge_type = EdgeType::Quad;
        self.curve_count = (1 << shift) as i8;
        self.curve_shift = (shift - 1) as u8;
        let a = fdot6_to_fixed_div2(x0 - x1 - x1 + x2);
        let b = fdot6_to_fixed(x1 - x0);
        self.qx = fdot6_to_fixed(x0);
        self.qdx = b + (a >> shift);
        self.qddx = a >> (shift - 1);
        let a = fdot6_to_fixed_div2(y0 - y1 - y1 + y2);
        let b = fdot6_to_fixed(y1 - y0);
        self.qy = fdot6_to_fixed(y0);
        self.qdy = b + (a >> shift);
        self.qddy = a >> (shift - 1);
        self.qlast_x = fdot6_to_fixed(x2);
        self.qlast_y = fdot6_to_fixed(y2);
        true
    }
    fn set_quadratic(&mut self, pts: &[Pt; 3]) -> bool {
        if !self.set_quadratic_without_update(pts, DEFAULT_ACCURACY) {
            return false;
        }
        let a = DEFAULT_ACCURACY;
        self.qx >>= a;
        self.qy >>= a;
        self.qdx >>= a;
        self.qdy >>= a;
        self.qddx >>= a;
        self.qddy >>= a;
        self.qlast_x >>= a;
        self.qlast_y >>= a;
        self.qy = snap_y(self.qy);
        self.qlast_y = snap_y(self.qlast_y);
        self.edge_type = EdgeType::Quad;
        self.snapped_x = self.qx;
        self.snapped_y = self.qy;
        self.update_quadratic()
    }
    fn update_quadratic(&mut self) -> bool {
        let mut success = false;
        let mut count = self.curve_count as i32;
        let mut oldx = self.qx;
        let mut oldy = self.qy;
        let mut dx = self.qdx;
        let mut dy = self.qdy;
        let (mut newx, mut newy, mut new_snapped_x, mut new_snapped_y);
        let shift = self.curve_shift as i32;
        loop {
            let slope;
            count -= 1;
            if count > 0 {
                newx = oldx.wrapping_add(dx >> shift);
                newy = oldy.wrapping_add(dy >> shift);
                if (dy >> shift).wrapping_abs() >= FIXED1 * 2
                    && ((dy.wrapping_abs() as i64) << 6) > dx.wrapping_abs() as i64
                {
                    let diff_y = fixed_to_fdot6(newy.wrapping_sub(self.snapped_y));
                    slope = if diff_y != 0 {
                        quick_div(fixed_to_fdot6(newx.wrapping_sub(self.snapped_x)), diff_y)
                    } else {
                        MAX_S32
                    };
                    new_snapped_y = self.qlast_y.min(fixed_round_to_fixed(newy));
                    new_snapped_x =
                        newx.wrapping_sub(fixed_mul(slope, newy.wrapping_sub(new_snapped_y)));
                } else {
                    new_snapped_y = self.qlast_y.min(snap_y(newy));
                    new_snapped_x = newx;
                    let diff_y = fixed_to_fdot6(new_snapped_y.wrapping_sub(self.snapped_y));
                    slope = if diff_y != 0 {
                        quick_div(fixed_to_fdot6(newx.wrapping_sub(self.snapped_x)), diff_y)
                    } else {
                        MAX_S32
                    };
                }
                dx = dx.wrapping_add(self.qddx);
                dy = dy.wrapping_add(self.qddy);
            } else {
                newx = self.qlast_x;
                newy = self.qlast_y;
                new_snapped_y = newy;
                new_snapped_x = newx;
                let diff_y = fixed_to_fdot6(newy.wrapping_sub(self.snapped_y));
                slope = if diff_y != 0 {
                    quick_div(fixed_to_fdot6(newx.wrapping_sub(self.snapped_x)), diff_y)
                } else {
                    MAX_S32
                };
            }
            if slope < MAX_S32 {
                success = self.update_line(
                    self.snapped_x,
                    self.snapped_y,
                    new_snapped_x,
                    new_snapped_y,
                    slope,
                );
            }
            oldx = newx;
            oldy = newy;
            if !(count > 0 && !success) {
                break;
            }
        }
        self.qx = newx;
        self.qy = newy;
        self.qdx = dx;
        self.qdy = dy;
        self.snapped_x = new_snapped_x;
        self.snapped_y = new_snapped_y;
        self.curve_count = count as i8;
        success
    }
    fn quad_keep_continuous(&mut self) {
        self.snapped_x = self.x;
        self.snapped_y = self.y;
    }
    fn set_cubic(&mut self, pts: &[Pt; 4]) -> bool {
        if !self.set_cubic_without_update(pts, DEFAULT_ACCURACY) {
            return false;
        }
        let a = DEFAULT_ACCURACY;
        self.cx >>= a;
        self.cy >>= a;
        self.cdx >>= a;
        self.cdy >>= a;
        self.cddx >>= a;
        self.cddy >>= a;
        self.cdddx >>= a;
        self.cdddy >>= a;
        self.clast_x >>= a;
        self.clast_y >>= a;
        self.cy = snap_y(self.cy);
        self.snapped_y = self.cy;
        self.clast_y = snap_y(self.clast_y);
        self.edge_type = EdgeType::Cubic;
        self.update_cubic()
    }
    fn set_cubic_without_update(&mut self, pts: &[Pt; 4], mut shift: i32) -> bool {
        let (mut x0, mut y0, mut x1, mut y1, mut x2, mut y2, mut x3, mut y3);
        if EVEN_ROUNDING {
            x0 = scalar_round_to_fdot6(pts[0].x, shift);
            y0 = scalar_round_to_fdot6(pts[0].y, shift);
            x1 = scalar_round_to_fdot6(pts[1].x, shift);
            y1 = scalar_round_to_fdot6(pts[1].y, shift);
            x2 = scalar_round_to_fdot6(pts[2].x, shift);
            y2 = scalar_round_to_fdot6(pts[2].y, shift);
            x3 = scalar_round_to_fdot6(pts[3].x, shift);
            y3 = scalar_round_to_fdot6(pts[3].y, shift);
        } else {
            let scale = (1 << (shift + 6)) as f32;
            x0 = (pts[0].x * scale) as i32;
            y0 = (pts[0].y * scale) as i32;
            x1 = (pts[1].x * scale) as i32;
            y1 = (pts[1].y * scale) as i32;
            x2 = (pts[2].x * scale) as i32;
            y2 = (pts[2].y * scale) as i32;
            x3 = (pts[3].x * scale) as i32;
            y3 = (pts[3].y * scale) as i32;
        }
        let mut winding = 1i8;
        if y0 > y3 {
            std::mem::swap(&mut x0, &mut x3);
            std::mem::swap(&mut x1, &mut x2);
            std::mem::swap(&mut y0, &mut y3);
            std::mem::swap(&mut y1, &mut y2);
            winding = -1;
        }
        let top = fdot6_round(y0);
        let bot = fdot6_round(y3);
        if top == bot {
            return false;
        }
        {
            let dx = cubic_delta_from_line(x0, x1, x2, x3);
            let dy = cubic_delta_from_line(y0, y1, y2, y3);
            shift = diff_to_shift(dx, dy, 2) + 1;
        }
        if shift > 6 {
            shift = 6;
        }
        let mut up_shift = 6;
        let mut down_shift = shift + up_shift - 10;
        if down_shift < 0 {
            down_shift = 0;
            up_shift = 10 - shift;
        }
        self.winding = winding;
        self.edge_type = EdgeType::Cubic;
        self.curve_count = left_shift(-1, shift) as i8;
        self.curve_shift = shift as u8;
        self.cubic_dshift = down_shift as u8;
        let b = left_shift(3 * (x1 - x0), up_shift);
        let c = left_shift(3 * (x0 - x1 - x1 + x2), up_shift);
        let d = left_shift(x3 + 3 * (x1 - x2) - x0, up_shift);
        self.cx = fdot6_to_fixed(x0);
        self.cdx = b + (c >> shift) + (d >> (2 * shift));
        self.cddx = 2 * c + ((3 * d) >> (shift - 1));
        self.cdddx = (3 * d) >> (shift - 1);
        let b = left_shift(3 * (y1 - y0), up_shift);
        let c = left_shift(3 * (y0 - y1 - y1 + y2), up_shift);
        let d = left_shift(y3 + 3 * (y1 - y2) - y0, up_shift);
        self.cy = fdot6_to_fixed(y0);
        self.cdy = b + (c >> shift) + (d >> (2 * shift));
        self.cddy = 2 * c + ((3 * d) >> (shift - 1));
        self.cdddy = (3 * d) >> (shift - 1);
        self.clast_x = fdot6_to_fixed(x3);
        self.clast_y = fdot6_to_fixed(y3);
        true
    }
    fn update_cubic(&mut self) -> bool {
        let mut success;
        let mut count = self.curve_count as i32;
        let mut oldx = self.cx;
        let mut oldy = self.cy;
        let (mut newx, mut newy);
        let ddshift = self.curve_shift as i32;
        let dshift = self.cubic_dshift as i32;
        loop {
            count += 1;
            if count < 0 {
                newx = oldx.wrapping_add(self.cdx >> dshift);
                self.cdx = self.cdx.wrapping_add(self.cddx >> ddshift);
                self.cddx = self.cddx.wrapping_add(self.cdddx);
                newy = oldy.wrapping_add(self.cdy >> dshift);
                self.cdy = self.cdy.wrapping_add(self.cddy >> ddshift);
                self.cddy = self.cddy.wrapping_add(self.cdddy);
            } else {
                newx = self.clast_x;
                newy = self.clast_y;
            }
            if newy < oldy {
                newy = oldy;
            }
            let mut new_snapped_y = snap_y(newy);
            if self.clast_y < new_snapped_y {
                new_snapped_y = self.clast_y;
                count = 0;
            }
            let slope = if fixed_to_fdot6(new_snapped_y.wrapping_sub(self.snapped_y)) == 0 {
                MAX_S32
            } else {
                fdot6_div(
                    fixed_to_fdot6(newx.wrapping_sub(oldx)),
                    fixed_to_fdot6(new_snapped_y.wrapping_sub(self.snapped_y)),
                )
            };
            success = self.update_line(oldx, self.snapped_y, newx, new_snapped_y, slope);
            oldx = newx;
            oldy = newy;
            self.snapped_y = new_snapped_y;
            if !(count < 0 && !success) {
                break;
            }
        }
        self.cx = newx;
        self.cy = newy;
        self.curve_count = count as i8;
        success
    }
    fn cubic_keep_continuous(&mut self) {
        self.cx = self.x;
        self.snapped_y = self.y;
    }
}

fn cheap_distance(dx: FDot6, dy: FDot6) -> FDot6 {
    let (mut dx, dy) = (dx.wrapping_abs(), dy.wrapping_abs());
    if dx > dy {
        dx += dy >> 1;
    } else {
        dx = dy + (dx >> 1);
    }
    dx
}
fn diff_to_shift(dx: FDot6, dy: FDot6, shift_aa: i32) -> i32 {
    let mut dist = cheap_distance(dx, dy);
    dist = (dist + (1 << (2 + shift_aa))) >> (3 + shift_aa);
    (32 - (dist as u32).leading_zeros() as i32) >> 1
}
fn fdot6_to_fixed_div2(v: FDot6) -> Fixed {
    left_shift(v, 16 - 6 - 1)
}
fn cubic_delta_from_line(a: FDot6, b: FDot6, c: FDot6, d: FDot6) -> FDot6 {
    let one_third = ((a * 8 - b * 15 + 6 * c + d) * 19) >> 9;
    let two_third = ((a + 6 * b - c * 15 + d * 8) * 19) >> 9;
    one_third.wrapping_abs().max(two_third.wrapping_abs())
}

// ----------------------------------------------------------------------------------------------
// Geometry: chopping curves at y extrema (SkGeometry.cpp).

fn valid_unit_divide(mut numer: f32, mut denom: f32) -> Option<f32> {
    if numer < 0.0 {
        numer = -numer;
        denom = -denom;
    }
    if denom == 0.0 || numer == 0.0 || numer >= denom {
        return None;
    }
    let r = numer / denom;
    if r.is_nan() || r == 0.0 {
        return None;
    }
    Some(r)
}
fn is_not_monotonic(a: f32, b: f32, c: f32) -> bool {
    let ab = a - b;
    let mut bc = b - c;
    if ab < 0.0 {
        bc = -bc;
    }
    ab == 0.0 || bc < 0.0
}
fn interp(a: Pt, b: Pt, t: f32) -> Pt {
    Pt {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}
fn chop_quad_at(src: &[Pt; 3], t: f32) -> [Pt; 5] {
    let p01 = interp(src[0], src[1], t);
    let p12 = interp(src[1], src[2], t);
    [src[0], p01, interp(p01, p12, t), p12, src[2]]
}
/// Returns 1 or 2 monotonic quads.
fn chop_quad_at_y_extrema(src: &[Pt; 3]) -> Vec<[Pt; 3]> {
    let a = src[0].y;
    let mut b = src[1].y;
    let c = src[2].y;
    if is_not_monotonic(a, b, c) {
        if let Some(t) = valid_unit_divide(a - b, a - b - b + c) {
            let mut d = chop_quad_at(src, t);
            d[1].y = d[2].y;
            d[3].y = d[2].y;
            return vec![[d[0], d[1], d[2]], [d[2], d[3], d[4]]];
        }
        b = if (a - b).abs() < (b - c).abs() { a } else { c };
    }
    vec![[
        Pt { x: src[0].x, y: a },
        Pt { x: src[1].x, y: b },
        Pt { x: src[2].x, y: c },
    ]]
}
fn find_unit_quad_roots(a: f32, b: f32, c: f32) -> Vec<f32> {
    if a == 0.0 {
        return valid_unit_divide(-c, b).into_iter().collect();
    }
    let dr = b as f64 * b as f64 - 4.0 * a as f64 * c as f64;
    if dr < 0.0 {
        return vec![];
    }
    let r = dr.sqrt() as f32;
    if !r.is_finite() {
        return vec![];
    }
    let q = if b < 0.0 {
        -(b - r) / 2.0
    } else {
        -(b + r) / 2.0
    };
    let mut roots = vec![];
    if let Some(v) = valid_unit_divide(q, a) {
        roots.push(v);
    }
    if let Some(v) = valid_unit_divide(c, q) {
        roots.push(v);
    }
    if roots.len() == 2 {
        if roots[0] > roots[1] {
            roots.swap(0, 1);
        } else if roots[0] == roots[1] {
            roots.pop();
        }
    }
    roots
}
fn mix(a: Pt, b: Pt, t: f32) -> Pt {
    Pt {
        x: (b.x - a.x) * t + a.x,
        y: (b.y - a.y) * t + a.y,
    }
}
fn chop_cubic_at(src: &[Pt; 4], t: f32) -> [Pt; 7] {
    if t == 1.0 {
        return [src[0], src[1], src[2], src[3], src[3], src[3], src[3]];
    }
    let ab = mix(src[0], src[1], t);
    let bc = mix(src[1], src[2], t);
    let cd = mix(src[2], src[3], t);
    let abc = mix(ab, bc, t);
    let bcd = mix(bc, cd, t);
    let abcd = mix(abc, bcd, t);
    [src[0], ab, abc, abcd, bcd, cd, src[3]]
}
fn chop_cubic_at2(src: &[Pt; 4], t0: f32, t1: f32) -> [Pt; 10] {
    if t1 == 1.0 {
        let c = chop_cubic_at(src, t0);
        return [
            c[0], c[1], c[2], c[3], c[4], c[5], c[6], src[3], src[3], src[3],
        ];
    }
    let m = |a: Pt, b: Pt, t: f32| mix(a, b, t);
    let ab0 = m(src[0], src[1], t0);
    let bc0 = m(src[1], src[2], t0);
    let cd0 = m(src[2], src[3], t0);
    let ab1 = m(src[0], src[1], t1);
    let bc1 = m(src[1], src[2], t1);
    let cd1 = m(src[2], src[3], t1);
    let abc0 = m(ab0, bc0, t0);
    let bcd0 = m(bc0, cd0, t0);
    let abc1 = m(ab1, bc1, t1);
    let bcd1 = m(bc1, cd1, t1);
    let abcd0 = m(abc0, bcd0, t0);
    let abcd1 = m(abc1, bcd1, t1);
    // middle = mix(abc, bcd, shuffle(T)): lanes lo use t1, hi use t0
    let mid_lo = m(abc0, bcd0, t1);
    let mid_hi = m(abc1, bcd1, t0);
    [
        src[0], ab0, abc0, abcd0, mid_lo, mid_hi, abcd1, bcd1, cd1, src[3],
    ]
}
fn chop_cubic_at_y_extrema(src: &[Pt; 4]) -> Vec<[Pt; 4]> {
    let (a, b, c, d) = (src[0].y, src[1].y, src[2].y, src[3].y);
    let aa = d - a + 3.0 * (b - c);
    let bb = 2.0 * (a - b - b + c);
    let cc = b - a;
    let roots = find_unit_quad_roots(aa, bb, cc);
    match roots.len() {
        0 => vec![*src],
        1 => {
            let mut dst = chop_cubic_at(src, roots[0]);
            dst[2].y = dst[3].y;
            dst[4].y = dst[3].y;
            vec![
                [dst[0], dst[1], dst[2], dst[3]],
                [dst[3], dst[4], dst[5], dst[6]],
            ]
        }
        _ => {
            let mut dst = chop_cubic_at2(src, roots[0], roots[1]);
            dst[2].y = dst[3].y;
            dst[4].y = dst[3].y;
            dst[5].y = dst[6].y;
            dst[7].y = dst[6].y;
            vec![
                [dst[0], dst[1], dst[2], dst[3]],
                [dst[3], dst[4], dst[5], dst[6]],
                [dst[6], dst[7], dst[8], dst[9]],
            ]
        }
    }
}

// ----------------------------------------------------------------------------------------------
// Path analysis: bounds, convexity, rectangles.

fn bounds(points: &[Pt]) -> (f32, f32, f32, f32) {
    let (mut l, mut t, mut r, mut b) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for p in points {
        l = l.min(p.x);
        t = t.min(p.y);
        r = r.max(p.x);
        b = b.max(p.y);
    }
    (l, t, r, b)
}

fn pts_in_verb(v: Verb) -> usize {
    match v {
        Verb::Move | Verb::Line => 1,
        Verb::Quad => 2,
        Verb::Cubic => 3,
        Verb::Close => 0,
    }
}

/// Iterates (verb, points-including-previous) like SkPathIter.
fn iter_records(path: &Path) -> Vec<(Verb, Vec<Pt>)> {
    let mut out = vec![];
    let mut i = 0usize;
    let mut move_pt = Pt::default();
    for &v in &path.verbs {
        match v {
            Verb::Move => {
                move_pt = path.points[i];
                out.push((v, vec![path.points[i]]));
                i += 1;
            }
            Verb::Close => {
                out.push((
                    v,
                    vec![if i > 0 { path.points[i - 1] } else { move_pt }, move_pt],
                ));
            }
            _ => {
                let n = pts_in_verb(v);
                let mut p = vec![path.points[i - 1]];
                p.extend_from_slice(&path.points[i..i + n]);
                out.push((v, p));
                i += n;
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Unknown,
    Left,
    Right,
    Straight,
    Backwards,
    Invalid,
}

struct Convexicator {
    first_pt: Pt,
    first_vec: Pt,
    last_pt: Pt,
    last_vec: Pt,
    expected: Dir,
    first_dir_known: bool,
    reversals: i32,
    finite: bool,
}
impl Convexicator {
    fn new() -> Self {
        Self {
            first_pt: Pt::default(),
            first_vec: Pt::default(),
            last_pt: Pt::default(),
            last_vec: Pt::default(),
            expected: Dir::Invalid,
            first_dir_known: false,
            reversals: 0,
            finite: true,
        }
    }
    fn set_move_pt(&mut self, p: Pt) {
        self.first_pt = p;
        self.last_pt = p;
        self.expected = Dir::Invalid;
    }
    fn add_pt(&mut self, p: Pt) -> bool {
        if self.last_pt == p {
            return true;
        }
        if self.first_pt == self.last_pt
            && self.expected == Dir::Invalid
            && self.last_vec.x == 0.0
            && self.last_vec.y == 0.0
        {
            self.last_vec = Pt {
                x: p.x - self.last_pt.x,
                y: p.y - self.last_pt.y,
            };
            self.first_vec = self.last_vec;
        } else if !self.add_vec(Pt {
            x: p.x - self.last_pt.x,
            y: p.y - self.last_pt.y,
        }) {
            return false;
        }
        self.last_pt = p;
        true
    }
    fn direction_change(&self, v: Pt) -> Dir {
        let cross = self.last_vec.x * v.y - self.last_vec.y * v.x;
        if !cross.is_finite() {
            return Dir::Unknown;
        }
        if cross == 0.0 {
            return if self.last_vec.x * v.x + self.last_vec.y * v.y < 0.0 {
                Dir::Backwards
            } else {
                Dir::Straight
            };
        }
        if cross > 0.0 { Dir::Right } else { Dir::Left }
    }
    fn add_vec(&mut self, v: Pt) -> bool {
        let dir = self.direction_change(v);
        match dir {
            Dir::Left | Dir::Right => {
                if self.expected == Dir::Invalid {
                    self.expected = dir;
                    self.first_dir_known = true;
                } else if dir != self.expected {
                    self.first_dir_known = false;
                    return false;
                }
                self.last_vec = v;
            }
            Dir::Straight => {}
            Dir::Backwards => {
                self.last_vec = v;
                self.reversals += 1;
                return self.reversals < 3;
            }
            Dir::Unknown => {
                self.finite = false;
                return false;
            }
            Dir::Invalid => unreachable!(),
        }
        true
    }
    fn close(&mut self) -> bool {
        let fp = self.first_pt;
        let fv = self.first_vec;
        self.add_pt(fp) && self.add_vec(fv)
    }
}

fn is_concave_by_sign(points: &[Pt]) -> bool {
    if points.len() <= 3 {
        return false;
    }
    let mut idx = 1usize;
    let mut curr = points[0];
    let first = points[0];
    let (mut dxes, mut dyes) = (0, 0);
    let (mut last_sx, mut last_sy) = (2, 2);
    for outer in 0..2 {
        loop {
            let next = if outer == 0 {
                if idx >= points.len() {
                    break;
                }
                let p = points[idx];
                idx += 1;
                p
            } else {
                first
            };
            let v = Pt {
                x: next.x - curr.x,
                y: next.y - curr.y,
            };
            if !(v.x == 0.0 && v.y == 0.0) {
                if !(v.x.is_finite() && v.y.is_finite()) {
                    return true;
                }
                let sx = (v.x < 0.0) as i32;
                let sy = (v.y < 0.0) as i32;
                dxes += (sx != last_sx) as i32;
                dyes += (sy != last_sy) as i32;
                if dxes > 3 || dyes > 3 {
                    return true;
                }
                last_sx = sx;
                last_sy = sy;
            }
            curr = next;
            if outer == 1 {
                break;
            }
        }
    }
    false
}

fn is_convex(path: &Path) -> bool {
    let mut verbs = path.verbs.clone();
    let mut npts = path.points.len();
    while let Some(Verb::Move) = verbs.last() {
        verbs.pop();
        npts -= 1;
    }
    if verbs.is_empty() {
        return true;
    }
    if is_concave_by_sign(&path.points[..npts]) {
        return false;
    }
    let trimmed = Path {
        verbs,
        points: path.points[..npts].to_vec(),
    };
    let mut contour = 0;
    let mut needs_close = false;
    let mut st = Convexicator::new();
    for (v, pts) in iter_records(&trimmed) {
        if contour == 0 {
            if v == Verb::Move {
                st.set_move_pt(pts[0]);
            } else {
                contour += 1;
                needs_close = true;
            }
        }
        if contour == 1 {
            if v == Verb::Close || v == Verb::Move {
                if !st.close() {
                    return false;
                }
                needs_close = false;
                contour += 1;
            } else {
                for i in 1..=pts_in_verb(v) {
                    if !st.add_pt(pts[i]) {
                        return false;
                    }
                }
            }
        } else if contour > 1 && v != Verb::Move {
            return false;
        }
    }
    if needs_close && !st.close() {
        return false;
    }
    if !st.first_dir_known && st.reversals >= 3 {
        return false;
    }
    true
}

fn segment_lines_only(path: &Path) -> bool {
    path.verbs
        .iter()
        .all(|v| matches!(v, Verb::Move | Verb::Line | Verb::Close))
        && path.verbs.iter().any(|v| *v == Verb::Line)
}

fn rect_make_dir(dx: f32, dy: f32) -> i32 {
    ((dx != 0.0) as i32) | (((dx > 0.0 || dy > 0.0) as i32) << 1)
}

/// SkPathRaw::isRect (IsRectContour with allowPartial = false).
fn is_rect(path: &Path) -> Option<(f32, f32, f32, f32)> {
    if !segment_lines_only(path) || path.points.len() < 4 || path.verbs.len() < 4 {
        return None;
    }
    let pts = &path.points;
    if pts.len() == 4 && path.verbs == [Verb::Move, Verb::Line, Verb::Line, Verb::Line, Verb::Close]
    {
        let v0 = Pt {
            x: pts[1].x - pts[0].x,
            y: pts[1].y - pts[0].y,
        };
        let v1 = Pt {
            x: pts[2].x - pts[1].x,
            y: pts[2].y - pts[1].y,
        };
        let v2 = Pt {
            x: pts[3].x - pts[2].x,
            y: pts[3].y - pts[2].y,
        };
        let v3 = Pt {
            x: pts[0].x - pts[3].x,
            y: pts[0].y - pts[3].y,
        };
        let ao = |a: Pt, b: Pt| ((a.x == 0.0) ^ (b.x == 0.0)) & ((a.y == 0.0) ^ (b.y == 0.0));
        if !(((v0.x == 0.0) ^ (v0.y == 0.0)) & ao(v0, v1) & ao(v1, v2) & ao(v2, v3)) {
            return None;
        }
        let (l, r) = (pts[0].x.min(pts[2].x), pts[0].x.max(pts[2].x));
        let (t, b) = (pts[0].y.min(pts[2].y), pts[0].y.max(pts[2].y));
        return Some((l, t, r, b));
    }
    let mut corners = 0;
    let mut line_start = Pt::default();
    let mut first_pt: Option<usize> = None;
    let mut last_pt: Option<usize> = None;
    let mut first_corner = Pt::default();
    let mut third_corner = Pt::default();
    let mut directions = [-1i32; 5];
    let mut closed_or_moved = false;
    let mut auto_close = false;
    let mut pi = 0usize;
    for &verb in &path.verbs {
        match verb {
            Verb::Close | Verb::Line => {
                if verb == Verb::Close {
                    auto_close = true;
                }
                if verb != Verb::Close {
                    last_pt = Some(pi);
                }
                let line_end = if verb == Verb::Close {
                    pts[first_pt?]
                } else {
                    let p = pts[pi];
                    pi += 1;
                    p
                };
                let d = Pt {
                    x: line_end.x - line_start.x,
                    y: line_end.y - line_start.y,
                };
                if d.x != 0.0 && d.y != 0.0 {
                    return None;
                }
                if !(d.x.is_finite() && d.y.is_finite()) {
                    return None;
                }
                if line_start == line_end {
                    continue;
                }
                let nd = rect_make_dir(d.x, d.y);
                if corners == 0 {
                    directions[0] = nd;
                    corners = 1;
                    closed_or_moved = false;
                    line_start = line_end;
                    continue;
                }
                if closed_or_moved {
                    return None;
                }
                if auto_close && nd == directions[0] {
                    continue;
                }
                closed_or_moved = auto_close;
                if directions[corners - 1] == nd {
                    if corners == 3 && verb == Verb::Line {
                        third_corner = line_end;
                    }
                    line_start = line_end;
                    continue;
                }
                directions[corners] = nd;
                corners += 1;
                match corners {
                    2 => first_corner = line_start,
                    3 => {
                        if (directions[0] ^ directions[2]) != 2 {
                            return None;
                        }
                        third_corner = line_end;
                    }
                    4 => {
                        if (directions[1] ^ directions[3]) != 2 {
                            return None;
                        }
                    }
                    _ => return None,
                }
                line_start = line_end;
            }
            Verb::Move => {
                if corners == 0 {
                    first_pt = Some(pi);
                } else {
                    let (f, l) = (pts[first_pt?], pts[last_pt?]);
                    if f.x - l.x != 0.0 && f.y - l.y != 0.0 {
                        return None;
                    }
                }
                line_start = pts[pi];
                pi += 1;
                closed_or_moved = true;
            }
            _ => return None,
        }
    }
    if corners < 3 || corners > 4 {
        return None;
    }
    let (f, l) = (pts[first_pt?], pts[last_pt?]);
    if f.x - l.x != 0.0 && f.y - l.y != 0.0 {
        return None;
    }
    Some((
        first_corner.x.min(third_corner.x),
        first_corner.y.min(third_corner.y),
        first_corner.x.max(third_corner.x),
        first_corner.y.max(third_corner.y),
    ))
}

// ----------------------------------------------------------------------------------------------
// Destination: the A8 glyph image, drawn with SrcOver by an opaque paint (SkA8_Blitter).

fn div255(prod: u32) -> u8 {
    (((prod + 128) * 257) >> 16) as u8
}
struct A8 {
    w: i32,
    px: Vec<u8>,
}
impl A8 {
    fn at(&mut self, x: i32, y: i32) -> &mut u8 {
        let i = (y * self.w + x) as usize;
        &mut self.px[i]
    }
    fn aa(&mut self, x: i32, y: i32, aa: u8) {
        let d = *self.at(x, y);
        *self.at(x, y) = aa.wrapping_add(div255((255 - aa as u32) * d as u32));
    }
    fn blit_h(&mut self, x: i32, y: i32, w: i32) {
        for i in 0..w {
            *self.at(x + i, y) = 255;
        }
    }
    fn blit_v(&mut self, x: i32, y: i32, h: i32, a: u8) {
        if a == 0xFF {
            for j in 0..h {
                *self.at(x, y + j) = 255;
            }
        } else if a != 0 {
            for j in 0..h {
                self.aa(x, y + j, a);
            }
        }
    }
    fn blit_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for j in 0..h {
            self.blit_h(x, y + j, w);
        }
    }
    fn blit_anti_h_runs(&mut self, x: i32, y: i32, alphas: &[u8], runs: &[i16]) {
        let mut i = 0usize;
        loop {
            let n = runs[i] as usize;
            if n == 0 {
                return;
            }
            let a = alphas[i];
            for k in 0..n {
                if a == 0xFF {
                    *self.at(x + (i + k) as i32, y) = 255;
                } else if a != 0 {
                    self.aa(x + (i + k) as i32, y, a);
                }
            }
            i += n;
        }
    }
    fn blit_anti_rect(&mut self, mut x: i32, y: i32, w: i32, h: i32, la: u8, ra: u8) {
        if la > 0 {
            self.blit_v(x, y, h, la);
        }
        x += 1;
        if w > 0 {
            self.blit_rect(x, y, w, h);
            x += w;
        }
        if ra > 0 {
            self.blit_v(x, y, h, ra);
        }
    }
    fn blit_anti_h2(&mut self, x: i32, y: i32, a0: u8, a1: u8) {
        self.blit_anti_h_runs(x, y, &[a0, a1, 0], &[1, 1, 0]);
    }
    fn blit_mask(
        &mut self,
        m: &[u8],
        mrb: i32,
        mleft: i32,
        mtop: i32,
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    ) {
        for y in t..b {
            for x in l..r {
                let s = m[((y - mtop) * mrb + (x - mleft) + 1) as usize] as u32;
                let d = *self.at(x, y) as u32;
                *self.at(x, y) = div255((255 - s) * d + s * 255);
            }
        }
    }
}

// ----------------------------------------------------------------------------------------------
// Additive blitters.

fn catch_overflow(a: i32) -> u8 {
    (a - (a >> 8)) as u8
}
fn add_alpha(a: &mut u8, d: u8) {
    *a = catch_overflow(*a as i32 + d as i32);
}
fn safely_add_alpha(a: &mut u8, d: u8) {
    *a = (*a as i32 + d as i32).min(255) as u8;
}

struct MaskBlitter {
    left: i32,
    top: i32,
    w: i32,
    h: i32,
    storage: Vec<u8>,
}
impl MaskBlitter {
    fn idx(&self, x: i32, y: i32) -> usize {
        (1 + (y - self.top) * self.w + (x - self.left)) as usize
    }
    fn row_add(&mut self, x: i32, y: i32, a: u8) {
        let i = self.idx(x, y);
        add_alpha(&mut self.storage[i], a);
    }
}

struct AlphaRuns {
    runs: Vec<i16>,
    alpha: Vec<u8>,
}
impl AlphaRuns {
    fn reset(&mut self, w: i32) {
        self.runs[0] = w as i16;
        self.runs[w as usize] = 0;
        self.alpha[0] = 0;
    }
    fn empty(&self) -> bool {
        self.alpha[0] == 0 && self.runs[self.runs[0] as usize] == 0
    }
    fn brk(runs: &mut [i16], alpha: &mut [u8], base: usize, mut x: usize, count: usize) {
        let next = base + x;
        let mut r = base;
        while x > 0 {
            let n = runs[r] as usize;
            if x < n {
                alpha[r + x] = alpha[r];
                runs[r] = x as i16;
                runs[r + x] = (n - x) as i16;
                break;
            }
            r += n;
            x -= n;
        }
        r = next;
        let mut x = count as i32;
        loop {
            let n = runs[r] as i32;
            if x < n {
                alpha[r + x as usize] = alpha[r];
                runs[r] = x as i16;
                runs[r + x as usize] = (n - x) as i16;
                break;
            }
            x -= n;
            if x <= 0 {
                break;
            }
            r += n as usize;
        }
    }
    fn add(
        &mut self,
        x: i32,
        start_alpha: u8,
        mut middle: i32,
        stop_alpha: u8,
        max_value: u8,
        offset_x: i32,
    ) -> i32 {
        let mut base = offset_x as usize;
        let mut last = base;
        let mut x = (x - offset_x) as usize;
        if start_alpha != 0 {
            Self::brk(&mut self.runs, &mut self.alpha, base, x, 1);
            let tmp = self.alpha[base + x] as u32 + start_alpha as u32;
            self.alpha[base + x] = (tmp - (tmp >> 8)) as u8;
            base += x + 1;
            x = 0;
        }
        if middle != 0 {
            Self::brk(&mut self.runs, &mut self.alpha, base, x, middle as usize);
            base += x;
            x = 0;
            loop {
                self.alpha[base] = catch_overflow(self.alpha[base] as i32 + max_value as i32);
                let n = self.runs[base] as i32;
                base += n as usize;
                middle -= n;
                if middle <= 0 {
                    break;
                }
            }
            last = base;
        }
        if stop_alpha != 0 {
            Self::brk(&mut self.runs, &mut self.alpha, base, x, 1);
            base += x;
            self.alpha[base] = self.alpha[base].wrapping_add(stop_alpha);
            last = base;
        }
        last as i32
    }
}

struct RleBlitter {
    safe: bool,
    curr_y: i32,
    width: i32,
    left: i32,
    top: i32,
    runs: AlphaRuns,
    offset_x: i32,
}
impl RleBlitter {
    fn snap(a: u8) -> u8 {
        if a > 247 {
            0xFF
        } else if a < 8 {
            0
        } else {
            a
        }
    }
    fn flush(&mut self, dst: &mut A8) {
        if self.curr_y >= self.top {
            let mut x = 0usize;
            while self.runs.runs[x] != 0 {
                self.runs.alpha[x] = Self::snap(self.runs.alpha[x]);
                x += self.runs.runs[x] as usize;
            }
            if !self.runs.empty() {
                dst.blit_anti_h_runs(self.left, self.curr_y, &self.runs.alpha, &self.runs.runs);
                self.runs.reset(self.width);
                self.offset_x = 0;
            }
            self.curr_y = self.top - 1;
        }
    }
    fn check_y(&mut self, y: i32, dst: &mut A8) {
        if y != self.curr_y {
            self.flush(dst);
            self.curr_y = y;
        }
    }
    fn check(&self, x: i32, w: i32) -> bool {
        x >= 0 && x + w <= self.width
    }
    fn anti_h_arr(&mut self, mut x: i32, y: i32, aa: &[u8], dst: &mut A8) {
        self.check_y(y, dst);
        x -= self.left;
        let mut off = 0usize;
        let mut len = aa.len() as i32;
        if x < 0 {
            len += x;
            off = (-x) as usize;
            x = 0;
        }
        len = len.min(self.width - x);
        if x < self.offset_x {
            self.offset_x = 0;
        }
        self.offset_x = self.runs.add(x, 0, len, 0, 0, self.offset_x);
        let mut i = 0;
        while i < len {
            let n = self.runs.runs[(x + i) as usize] as i32;
            for j in 1..n {
                self.runs.runs[(x + i + j) as usize] = 1;
                self.runs.alpha[(x + i + j) as usize] = self.runs.alpha[(x + i) as usize];
            }
            self.runs.runs[(x + i) as usize] = 1;
            i += n;
        }
        for i in 0..len {
            let a = &mut self.runs.alpha[(x + i) as usize];
            if self.safe {
                safely_add_alpha(a, aa[off + i as usize]);
            } else {
                add_alpha(a, aa[off + i as usize]);
            }
        }
    }
    fn anti_h1(&mut self, x: i32, y: i32, alpha: u8, dst: &mut A8) {
        self.anti_hw(x, y, 1, alpha, dst)
    }
    fn anti_hw(&mut self, mut x: i32, y: i32, w: i32, alpha: u8, dst: &mut A8) {
        self.check_y(y, dst);
        x -= self.left;
        if x < self.offset_x {
            self.offset_x = 0;
        }
        if self.check(x, w) {
            if self.safe {
                self.offset_x = self.runs.add(x, 0, w, 0, 0, self.offset_x);
                let mut i = x;
                while i < x + w {
                    safely_add_alpha(&mut self.runs.alpha[i as usize], alpha);
                    i += self.runs.runs[i as usize] as i32;
                }
            } else {
                self.offset_x = self.runs.add(x, 0, w, 0, alpha, self.offset_x);
            }
        }
    }
    fn flush_if_y_changed(&mut self, y: Fixed, ny: Fixed, dst: &mut A8) {
        if fixed_floor_to_int(y) != fixed_floor_to_int(ny) {
            self.flush(dst);
        }
    }
}

enum Add {
    Mask(MaskBlitter),
    Rle(RleBlitter),
}

struct Ctx {
    add: Add,
    dst: A8,
}
impl Ctx {
    fn is_mask(&self) -> bool {
        matches!(self.add, Add::Mask(_))
    }
    fn anti_h1(&mut self, x: i32, y: i32, a: u8) {
        match &mut self.add {
            Add::Mask(m) => m.row_add(x, y, a),
            Add::Rle(r) => r.anti_h1(x, y, a, &mut self.dst),
        }
    }
    fn anti_hw(&mut self, x: i32, y: i32, w: i32, a: u8) {
        match &mut self.add {
            Add::Mask(m) => {
                for i in 0..w {
                    m.row_add(x + i, y, a);
                }
            }
            Add::Rle(r) => r.anti_hw(x, y, w, a, &mut self.dst),
        }
    }
    fn anti_h_arr(&mut self, x: i32, y: i32, aa: &[u8]) {
        match &mut self.add {
            Add::Mask(_) => panic!("mask blitAntiH(arr)"),
            Add::Rle(r) => r.anti_h_arr(x, y, aa, &mut self.dst),
        }
    }
    fn flush_if_y_changed(&mut self, y: Fixed, ny: Fixed) {
        if let Add::Rle(r) = &mut self.add {
            r.flush_if_y_changed(y, ny, &mut self.dst);
        }
    }
    // getRealBlitter()
    fn real_blit_v(&mut self, x: i32, y: i32, h: i32, a: u8) {
        match &mut self.add {
            Add::Mask(m) => {
                if a == 0 {
                    return;
                }
                for i in 0..h {
                    let k = m.idx(x, y + i);
                    m.storage[k] = a;
                }
            }
            Add::Rle(_) => self.dst.blit_v(x, y, h, a),
        }
    }
    fn real_blit_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        match &mut self.add {
            Add::Mask(m) => {
                for j in 0..h {
                    for i in 0..w {
                        let k = m.idx(x + i, y + j);
                        m.storage[k] = 0xFF;
                    }
                }
            }
            Add::Rle(_) => self.dst.blit_rect(x, y, w, h),
        }
    }
    fn real_blit_anti_rect(&mut self, x: i32, y: i32, w: i32, h: i32, la: u8, ra: u8) {
        if self.is_mask() {
            self.real_blit_v(x, y, h, la);
            self.real_blit_v(x + 1 + w, y, h, ra);
            self.real_blit_rect(x + 1, y, w, h);
        } else {
            self.dst.blit_anti_rect(x, y, w, h, la, ra);
        }
    }
}

// ----------------------------------------------------------------------------------------------
// Coverage of trapezoids (SkScan_AAAPath.cpp).

fn trapezoid_to_alpha(l1: Fixed, l2: Fixed) -> u8 {
    (((l1 + l2) / 2) >> 8) as u8
}
fn partial_triangle_to_alpha(a: Fixed, b: Fixed) -> u8 {
    let area = (a >> 11).wrapping_mul(a >> 11).wrapping_mul(b >> 11);
    ((area >> 8) & 0xFF) as u8
}
fn partial_alpha_h(alpha: i32, partial_height: Fixed) -> u8 {
    fixed_round_to_int(alpha.wrapping_mul(partial_height)) as u8
}
fn partial_alpha_a(alpha: u8, full: u8) -> u8 {
    ((alpha as i32 * full as i32) >> 8) as u8
}
fn fixed_to_alpha(f: Fixed) -> u8 {
    partial_alpha_h(0xFF, f)
}
fn approximate_intersection(mut l1: Fixed, mut r1: Fixed, mut l2: Fixed, mut r2: Fixed) -> Fixed {
    if l1 > r1 {
        std::mem::swap(&mut l1, &mut r1);
    }
    if l2 > r2 {
        std::mem::swap(&mut l2, &mut r2);
    }
    (l1.max(l2) + r1.min(r2)) / 2
}
fn compute_alpha_above_line(alphas: &mut [u8], l: Fixed, r: Fixed, dy: Fixed, full: u8) {
    let rr = fixed_ceil_to_int(r);
    if rr == 0 {
        return;
    }
    if rr == 1 {
        alphas[0] = partial_alpha_a((((rr << 17) - l - r) >> 9) as u8, full);
    } else {
        let first = FIXED1 - l;
        let last = r - ((rr - 1) << 16);
        let first_h = fixed_mul(first, dy);
        alphas[0] = (fixed_mul(first, first_h) >> 9) as u8;
        let mut a16 = sat_add(first_h, dy >> 1);
        for i in 1..(rr - 1) as usize {
            alphas[i] = (a16 >> 8) as u8;
            a16 = sat_add(a16, dy);
        }
        alphas[(rr - 1) as usize] = full.wrapping_sub(partial_triangle_to_alpha(last, dy));
    }
}
fn compute_alpha_below_line(alphas: &mut [u8], l: Fixed, r: Fixed, dy: Fixed, full: u8) {
    let rr = fixed_ceil_to_int(r);
    if rr == 0 {
        return;
    }
    if rr == 1 {
        alphas[0] = partial_alpha_a(trapezoid_to_alpha(l, r), full);
    } else {
        let first = FIXED1 - l;
        let last = r - ((rr - 1) << 16);
        let last_h = fixed_mul(last, dy);
        alphas[(rr - 1) as usize] = (fixed_mul(last, last_h) >> 9) as u8;
        let mut a16 = sat_add(last_h, dy >> 1);
        let mut i = rr - 2;
        while i > 0 {
            alphas[i as usize] = ((a16 >> 8) & 0xFF) as u8;
            a16 = sat_add(a16, dy);
            i -= 1;
        }
        alphas[0] = full.wrapping_sub(partial_triangle_to_alpha(first, dy));
    }
}

fn blit_single_alpha(
    c: &mut Ctx,
    y: i32,
    x: i32,
    alpha: u8,
    full: u8,
    mask_row: Option<i32>,
    no_real: bool,
) {
    if let Some(row) = mask_row {
        let Add::Mask(m) = &mut c.add else {
            unreachable!()
        };
        let k = m.idx(x, row);
        if full == 0xFF && !no_real {
            m.storage[k] = alpha;
        } else {
            safely_add_alpha(&mut m.storage[k], partial_alpha_a(alpha, full));
        }
    } else if full == 0xFF && !no_real {
        c.real_blit_v(x, y, 1, alpha);
    } else {
        c.anti_h1(x, y, partial_alpha_a(alpha, full));
    }
}
fn blit_two_alphas(
    c: &mut Ctx,
    y: i32,
    x: i32,
    a1: u8,
    a2: u8,
    full: u8,
    mask_row: Option<i32>,
    no_real: bool,
) {
    if let Some(row) = mask_row {
        let Add::Mask(m) = &mut c.add else {
            unreachable!()
        };
        let k = m.idx(x, row);
        safely_add_alpha(&mut m.storage[k], a1);
        safely_add_alpha(&mut m.storage[k + 1], a2);
    } else if full == 0xFF && !no_real {
        c.dst.blit_anti_h2(x, y, a1, a2);
    } else {
        c.anti_h1(x, y, a1);
        c.anti_h1(x + 1, y, a2);
    }
}
fn blit_full_alpha(
    c: &mut Ctx,
    y: i32,
    x: i32,
    len: i32,
    full: u8,
    mask_row: Option<i32>,
    no_real: bool,
) {
    if let Some(row) = mask_row {
        let Add::Mask(m) = &mut c.add else {
            unreachable!()
        };
        for i in 0..len {
            let k = m.idx(x + i, row);
            safely_add_alpha(&mut m.storage[k], full);
        }
    } else if full == 0xFF && !no_real {
        c.dst.blit_h(x, y, len);
    } else {
        c.anti_hw(x, y, len, full);
    }
}

fn blit_aaa_trapezoid_row(
    c: &mut Ctx,
    y: i32,
    ul: Fixed,
    ur: Fixed,
    ll: Fixed,
    lr: Fixed,
    l_dy: Fixed,
    r_dy: Fixed,
    full: u8,
    mask_row: Option<i32>,
    no_real: bool,
) {
    let l = fixed_floor_to_int(ul);
    let r = fixed_ceil_to_int(lr);
    let len = r - l;
    if len == 1 {
        let alpha = trapezoid_to_alpha(ur - ul, lr - ll);
        blit_single_alpha(c, y, l, alpha, full, mask_row, no_real);
        return;
    }
    let n = (len + 1) as usize;
    let mut alphas = vec![full; n];
    let mut temp = vec![0u8; n + 64];
    let mut runs = vec![1i16; n];
    alphas[len as usize] = 0;
    runs[len as usize] = 0;
    let u_l = fixed_floor_to_int(ul);
    let l_l = fixed_ceil_to_int(ll);
    if u_l + 2 == l_l {
        let first = int_to_fixed(u_l) + FIXED1 - ul;
        let second = ll - ul - first;
        let a1 = full.wrapping_sub(partial_triangle_to_alpha(first, l_dy));
        let a2 = partial_triangle_to_alpha(second, l_dy);
        alphas[0] = if alphas[0] > a1 { alphas[0] - a1 } else { 0 };
        alphas[1] = if alphas[1] > a2 { alphas[1] - a2 } else { 0 };
    } else {
        let off = (u_l - l) as usize;
        compute_alpha_below_line(
            &mut temp[off..],
            ul - int_to_fixed(u_l),
            ll - int_to_fixed(u_l),
            l_dy,
            full,
        );
        for i in u_l..l_l {
            let k = (i - l) as usize;
            alphas[k] = if alphas[k] > temp[k] {
                alphas[k] - temp[k]
            } else {
                0
            };
        }
    }
    let u_r = fixed_floor_to_int(ur);
    let l_r = fixed_ceil_to_int(lr);
    if u_r + 2 == l_r {
        let first = int_to_fixed(u_r) + FIXED1 - ur;
        let second = lr - ur - first;
        let a1 = partial_triangle_to_alpha(first, r_dy);
        let a2 = full.wrapping_sub(partial_triangle_to_alpha(second, r_dy));
        let (k1, k2) = ((len - 2) as usize, (len - 1) as usize);
        alphas[k1] = if alphas[k1] > a1 { alphas[k1] - a1 } else { 0 };
        alphas[k2] = if alphas[k2] > a2 { alphas[k2] - a2 } else { 0 };
    } else {
        let off = (u_r - l) as usize;
        compute_alpha_above_line(
            &mut temp[off..],
            ur - int_to_fixed(u_r),
            lr - int_to_fixed(u_r),
            r_dy,
            full,
        );
        for i in u_r..l_r {
            let k = (i - l) as usize;
            alphas[k] = if alphas[k] > temp[k] {
                alphas[k] - temp[k]
            } else {
                0
            };
        }
    }
    if let Some(row) = mask_row {
        let Add::Mask(m) = &mut c.add else {
            unreachable!()
        };
        for i in 0..len {
            let k = m.idx(l + i, row);
            safely_add_alpha(&mut m.storage[k], alphas[i as usize]);
        }
    } else if full == 0xFF && !no_real {
        c.dst.blit_anti_h_runs(l, y, &alphas, &runs);
    } else {
        c.anti_h_arr(l, y, &alphas[..len as usize]);
    }
}

fn blit_trapezoid_row(
    c: &mut Ctx,
    y: i32,
    mut ul: Fixed,
    mut ur: Fixed,
    mut ll: Fixed,
    mut lr: Fixed,
    l_dy: Fixed,
    r_dy: Fixed,
    full: u8,
    mask_row: Option<i32>,
    no_real: bool,
) {
    if ul > ur {
        return;
    }
    if ll > lr {
        let v = approximate_intersection(ul, ll, ur, lr);
        ll = v;
        lr = v;
    }
    if ul == ur && ll == lr {
        return;
    }
    if ul > ll {
        std::mem::swap(&mut ul, &mut ll);
    }
    if ur > lr {
        std::mem::swap(&mut ur, &mut lr);
    }
    let join_left = fixed_ceil_to_fixed(ll);
    let join_rite = fixed_floor_to_fixed(ur);
    if join_left <= join_rite {
        if ul < join_left {
            let len = fixed_ceil_to_int(join_left - ul);
            if len == 1 {
                let alpha = trapezoid_to_alpha(join_left - ul, join_left - ll);
                blit_single_alpha(c, y, ul >> 16, alpha, full, mask_row, no_real);
            } else if len == 2 {
                let first = join_left - FIXED1 - ul;
                let second = ll - ul - first;
                let a1 = partial_triangle_to_alpha(first, l_dy);
                let a2 = full.wrapping_sub(partial_triangle_to_alpha(second, l_dy));
                blit_two_alphas(c, y, ul >> 16, a1, a2, full, mask_row, no_real);
            } else {
                blit_aaa_trapezoid_row(
                    c, y, ul, join_left, ll, join_left, l_dy, MAX_S32, full, mask_row, no_real,
                );
            }
        }
        if join_left < join_rite {
            blit_full_alpha(
                c,
                y,
                fixed_floor_to_int(join_left),
                fixed_floor_to_int(join_rite - join_left),
                full,
                mask_row,
                no_real,
            );
        }
        if lr > join_rite {
            let len = fixed_ceil_to_int(lr - join_rite);
            if len == 1 {
                let alpha = trapezoid_to_alpha(ur - join_rite, lr - join_rite);
                blit_single_alpha(c, y, join_rite >> 16, alpha, full, mask_row, no_real);
            } else if len == 2 {
                let first = join_rite + FIXED1 - ur;
                let second = lr - ur - first;
                let a1 = full.wrapping_sub(partial_triangle_to_alpha(first, r_dy));
                let a2 = partial_triangle_to_alpha(second, r_dy);
                blit_two_alphas(c, y, join_rite >> 16, a1, a2, full, mask_row, no_real);
            } else {
                blit_aaa_trapezoid_row(
                    c, y, join_rite, ur, join_rite, lr, MAX_S32, r_dy, full, mask_row, no_real,
                );
            }
        }
    } else {
        blit_aaa_trapezoid_row(c, y, ul, ur, ll, lr, l_dy, r_dy, full, mask_row, no_real);
    }
}

// ----------------------------------------------------------------------------------------------
// Edge list and walkers.

struct Edges {
    e: Vec<Edge>,
}
const HEAD: usize = 0;
const TAIL: usize = 1;
impl Edges {
    fn remove(&mut self, i: usize) {
        let (p, n) = (self.e[i].prev, self.e[i].next);
        self.e[p].next = n;
        self.e[n].prev = p;
    }
    fn insert_after(&mut self, i: usize, after: usize) {
        let an = self.e[after].next;
        self.e[i].prev = after;
        self.e[i].next = an;
        self.e[an].prev = i;
        self.e[after].next = i;
    }
    fn backward_insert_based_on_x(&mut self, i: usize) {
        let x = self.e[i].x;
        let mut prev = self.e[i].prev;
        while self.e[prev].prev != NONE && self.e[prev].x > x {
            prev = self.e[prev].prev;
        }
        if self.e[prev].next != i {
            self.remove(i);
            self.insert_after(i, prev);
        }
    }
    fn backward_insert_start(&self, mut prev: usize, x: Fixed) -> usize {
        while self.e[prev].prev != NONE && self.e[prev].x > x {
            prev = self.e[prev].prev;
        }
        prev
    }
}

fn update_next_next_y(y: Fixed, next_y: Fixed, nny: &mut Fixed) {
    if y > next_y && y < *nny {
        *nny = y;
    }
}
fn check_intersection(es: &Edges, i: usize, next_y: Fixed, nny: &mut Fixed) {
    let p = es.e[i].prev;
    if es.e[p].prev != NONE
        && es.e[p].x.wrapping_add(es.e[p].dx) > es.e[i].x.wrapping_add(es.e[i].dx)
    {
        *nny = next_y + (FIXED1 >> DEFAULT_ACCURACY);
    }
}
fn check_intersection_fwd(es: &Edges, i: usize, next_y: Fixed, nny: &mut Fixed) {
    let n = es.e[i].next;
    if es.e[n].next != NONE
        && es.e[i].x.wrapping_add(es.e[i].dx) > es.e[n].x.wrapping_add(es.e[n].dx)
    {
        *nny = next_y + (FIXED1 >> DEFAULT_ACCURACY);
    }
}
fn insert_new_edges(es: &mut Edges, mut ne: usize, y: Fixed, nny: &mut Fixed) {
    if es.e[ne].upper_y > y {
        update_next_next_y(es.e[ne].upper_y, y, nny);
        return;
    }
    let prev = es.e[ne].prev;
    if es.e[prev].x <= es.e[ne].x {
        while es.e[ne].upper_y <= y {
            check_intersection(es, ne, y, nny);
            update_next_next_y(es.e[ne].lower_y, y, nny);
            ne = es.e[ne].next;
        }
        update_next_next_y(es.e[ne].upper_y, y, nny);
        return;
    }
    let mut start = es.backward_insert_start(prev, es.e[ne].x);
    loop {
        let next = es.e[ne].next;
        let mut skip = false;
        loop {
            if es.e[start].next == ne {
                skip = true;
                break;
            }
            let after = es.e[start].next;
            if es.e[after].x >= es.e[ne].x {
                break;
            }
            start = after;
        }
        if !skip {
            es.remove(ne);
            es.insert_after(ne, start);
        }
        check_intersection(es, ne, y, nny);
        check_intersection_fwd(es, ne, y, nny);
        update_next_next_y(es.e[ne].lower_y, y, nny);
        start = ne;
        ne = next;
        if !(es.e[ne].upper_y <= y) {
            break;
        }
    }
    update_next_next_y(es.e[ne].upper_y, y, nny);
}
fn edges_too_close(es: &Edges, prev: usize, next: usize, lower_y: Fixed) -> bool {
    next != NONE
        && prev != NONE
        && es.e[next].upper_y < lower_y
        && es.e[prev].x.wrapping_add(FIXED1)
            >= es.e[next].x.wrapping_sub(es.e[next].dx.wrapping_abs())
}
fn edges_too_close_rite(prev_rite: i32, ul: Fixed, ll: Fixed) -> bool {
    prev_rite > fixed_floor_to_int(ul) || prev_rite > fixed_floor_to_int(ll)
}

fn aaa_walk_edges(
    es: &mut Edges,
    c: &mut Ctx,
    even_odd: bool,
    start_y: i32,
    stop_y: i32,
    left_clip: Fixed,
    right_clip: Fixed,
    is_mask: bool,
    skip_intersect: bool,
) {
    es.e[HEAD].x = left_clip;
    es.e[HEAD].upper_x = left_clip;
    es.e[TAIL].x = right_clip;
    es.e[TAIL].upper_x = right_clip;
    let first = es.e[HEAD].next;
    let mut y = es.e[first].upper_y.max(int_to_fixed(start_y));
    let mut nny = MAX_S32;
    {
        let mut e = es.e[HEAD].next;
        while es.e[e].upper_y <= y {
            es.e[e].go_y(y);
            update_next_next_y(es.e[e].lower_y, y, &mut nny);
            e = es.e[e].next;
        }
        update_next_next_y(es.e[e].upper_y, y, &mut nny);
    }
    let winding_mask = if even_odd { 1 } else { -1 };
    loop {
        let mut w: i32 = 0;
        let mut in_interval = false;
        let mut prev_x = es.e[HEAD].x;
        let mut next_y = nny.min(fixed_ceil_to_fixed(y.wrapping_add(1)));
        let mut curr = es.e[HEAD].next;
        let mut left_e = HEAD;
        let mut left = left_clip;
        let mut left_dy = 0;
        let mut prev_rite = fixed_floor_to_int(left_clip);
        nny = MAX_S32;
        let mut y_shift = 0;
        if (next_y - y) & (FIXED1 >> 2) != 0 {
            y_shift = 2;
            next_y = y + (FIXED1 >> 2);
        } else if (next_y - y) & (FIXED1 >> 1) != 0 {
            y_shift = 1;
        }
        let full = fixed_to_alpha(next_y - y);
        let mask_row = if is_mask {
            Some(fixed_floor_to_int(y))
        } else {
            None
        };
        let no_real = false;
        while es.e[curr].upper_y <= y {
            w += es.e[curr].winding as i32;
            let prev_in = in_interval;
            in_interval = (w & winding_mask) != 0;
            let is_left = in_interval && !prev_in;
            let is_rite = !in_interval && prev_in;
            if is_rite {
                let mut rite = es.e[curr].x;
                es.e[curr].go_y_shift(next_y, y_shift);
                let next_left = left_clip.max(es.e[left_e].x);
                rite = right_clip.min(rite);
                let next_rite = right_clip.min(es.e[curr].x);
                let nr = no_real
                    || (full == 0xFF
                        && (edges_too_close_rite(prev_rite, left, es.e[left_e].x)
                            || edges_too_close(es, curr, es.e[curr].next, next_y)));
                let cdy = es.e[curr].dy;
                blit_trapezoid_row(
                    c,
                    y >> 16,
                    left,
                    rite,
                    next_left,
                    next_rite,
                    left_dy,
                    cdy,
                    full,
                    mask_row,
                    nr,
                );
                prev_rite = fixed_ceil_to_int(rite.max(es.e[curr].x));
            } else {
                if is_left {
                    left = es.e[curr].x.max(left_clip);
                    left_dy = es.e[curr].dy;
                    left_e = curr;
                }
                es.e[curr].go_y_shift(next_y, y_shift);
            }
            let next = es.e[curr].next;
            while es.e[curr].lower_y <= next_y {
                if es.e[curr].curve_count < 0 {
                    es.e[curr].cubic_keep_continuous();
                    if !es.e[curr].update_cubic() {
                        break;
                    }
                } else if es.e[curr].curve_count > 0 {
                    es.e[curr].quad_keep_continuous();
                    if !es.e[curr].update_quadratic() {
                        break;
                    }
                } else {
                    break;
                }
            }
            if es.e[curr].lower_y <= next_y {
                es.remove(curr);
            } else {
                update_next_next_y(es.e[curr].lower_y, next_y, &mut nny);
                let new_x = es.e[curr].x;
                if new_x < prev_x {
                    es.backward_insert_based_on_x(curr);
                } else {
                    prev_x = new_x;
                }
                if !skip_intersect {
                    check_intersection(es, curr, next_y, &mut nny);
                }
            }
            curr = next;
        }
        if in_interval {
            let nr =
                no_real || (full == 0xFF && edges_too_close(es, es.e[left_e].prev, left_e, next_y));
            let lx = left_clip.max(es.e[left_e].x);
            blit_trapezoid_row(
                c,
                y >> 16,
                left,
                right_clip,
                lx,
                right_clip,
                left_dy,
                0,
                full,
                mask_row,
                nr,
            );
        }
        y = next_y;
        if y >= int_to_fixed(stop_y) {
            break;
        }
        insert_new_edges(es, curr, y, &mut nny);
    }
}

fn is_smooth_enough1(es: &Edges, this: usize, next: usize) -> bool {
    let t = &es.e[this];
    if t.curve_count < 0 {
        let dd = t.curve_shift as i32;
        return (t.cdx.wrapping_abs() >> 1) >= (t.cddx.wrapping_abs() >> dd)
            && (t.cdy.wrapping_abs() >> 1) >= (t.cddy.wrapping_abs() >> dd)
            && ((t.cdy.wrapping_sub(t.cddy >> dd)) >> t.cubic_dshift) >= FIXED1;
    } else if t.curve_count > 0 {
        return (t.qdx.wrapping_abs() >> 1) >= t.qddx.wrapping_abs()
            && (t.qdy.wrapping_abs() >> 1) >= t.qddy.wrapping_abs()
            && ((t.qdy.wrapping_sub(t.qddy)) >> t.curve_shift) >= FIXED1;
    }
    let n = &es.e[next];
    sat_sub(n.dx, t.dx).wrapping_abs() <= FIXED1 && n.lower_y - n.upper_y >= FIXED1
}
fn is_smooth_enough(es: &Edges, left: usize, rite: usize, mut curr: usize, stop_y: i32) -> bool {
    if es.e[curr].upper_y >= left_shift(stop_y, 16) {
        return false;
    }
    if es.e[left].lower_y + FIXED1 < es.e[rite].lower_y {
        return is_smooth_enough1(es, left, curr);
    } else if es.e[left].lower_y > es.e[rite].lower_y + FIXED1 {
        return is_smooth_enough1(es, rite, curr);
    }
    let mut next_curr = es.e[curr].next;
    if es.e[next_curr].upper_y >= stop_y << 16 {
        return false;
    }
    if es.e[next_curr].upper_x < es.e[curr].upper_x {
        std::mem::swap(&mut curr, &mut next_curr);
    }
    is_smooth_enough1(es, left, curr) && is_smooth_enough1(es, rite, next_curr)
}

fn aaa_walk_convex_edges(
    es: &mut Edges,
    c: &mut Ctx,
    _start_y: i32,
    stop_y: i32,
    left_bound: Fixed,
    rite_bound: Fixed,
    is_mask: bool,
) {
    let mut left_e = es.e[HEAD].next;
    let mut rite_e = es.e[left_e].next;
    let mut curr_e = es.e[rite_e].next;
    let mut y = es.e[left_e].upper_y.max(es.e[rite_e].upper_y);
    'walk: loop {
        while es.e[left_e].lower_y <= y {
            if !es.e[left_e].update() {
                if fixed_floor_to_int(es.e[curr_e].upper_y) >= stop_y {
                    break 'walk;
                }
                left_e = curr_e;
                curr_e = es.e[curr_e].next;
            }
        }
        while es.e[rite_e].lower_y <= y {
            if !es.e[rite_e].update() {
                if fixed_floor_to_int(es.e[curr_e].upper_y) >= stop_y {
                    break 'walk;
                }
                rite_e = curr_e;
                curr_e = es.e[curr_e].next;
            }
        }
        if fixed_floor_to_int(y) >= stop_y {
            break;
        }
        es.e[left_e].go_y(y);
        es.e[rite_e].go_y(y);
        if es.e[left_e].x > es.e[rite_e].x
            || (es.e[left_e].x == es.e[rite_e].x && es.e[left_e].dx > es.e[rite_e].dx)
        {
            std::mem::swap(&mut left_e, &mut rite_e);
        }
        let mut local_bot = es.e[left_e].lower_y.min(es.e[rite_e].lower_y);
        if is_smooth_enough(es, left_e, rite_e, curr_e, stop_y) {
            local_bot = fixed_ceil_to_fixed(local_bot);
        }
        local_bot = local_bot.min(int_to_fixed(stop_y));
        let mut left = left_bound.max(es.e[left_e].x);
        let d_left = es.e[left_e].dx;
        let mut rite = rite_bound.min(es.e[rite_e].x);
        let d_rite = es.e[rite_e].dx;
        if 0 == (d_left | d_rite) {
            let full_left = fixed_ceil_to_int(left);
            let full_rite = fixed_floor_to_int(rite);
            let partial_left = int_to_fixed(full_left) - left;
            let partial_rite = rite - int_to_fixed(full_rite);
            let full_top = fixed_ceil_to_int(y);
            let full_bot = fixed_floor_to_int(local_bot);
            let mut partial_top = int_to_fixed(full_top) - y;
            let mut partial_bot = local_bot - int_to_fixed(full_bot);
            if full_top > full_bot {
                partial_top -= FIXED1 - partial_bot;
                partial_bot = 0;
            }
            if full_rite >= full_left {
                if partial_top > 0 {
                    if partial_left > 0 {
                        c.anti_h1(
                            full_left - 1,
                            full_top - 1,
                            fixed_to_alpha(fixed_mul(partial_top, partial_left)),
                        );
                    }
                    c.anti_hw(
                        full_left,
                        full_top - 1,
                        full_rite - full_left,
                        fixed_to_alpha(partial_top),
                    );
                    if partial_rite > 0 {
                        c.anti_h1(
                            full_rite,
                            full_top - 1,
                            fixed_to_alpha(fixed_mul(partial_top, partial_rite)),
                        );
                    }
                    c.flush_if_y_changed(y, y + partial_top);
                }
                if full_bot > full_top
                    && (full_rite > full_left
                        || fixed_to_alpha(partial_left) > 0
                        || fixed_to_alpha(partial_rite) > 0)
                {
                    c.real_blit_anti_rect(
                        full_left - 1,
                        full_top,
                        full_rite - full_left,
                        full_bot - full_top,
                        fixed_to_alpha(partial_left),
                        fixed_to_alpha(partial_rite),
                    );
                }
                if partial_bot > 0 {
                    if partial_left > 0 {
                        c.anti_h1(
                            full_left - 1,
                            full_bot,
                            fixed_to_alpha(fixed_mul(partial_bot, partial_left)),
                        );
                    }
                    c.anti_hw(
                        full_left,
                        full_bot,
                        full_rite - full_left,
                        fixed_to_alpha(partial_bot),
                    );
                    if partial_rite > 0 {
                        c.anti_h1(
                            full_rite,
                            full_bot,
                            fixed_to_alpha(fixed_mul(partial_bot, partial_rite)),
                        );
                    }
                }
            } else {
                let width = rite - left;
                if width > 0 {
                    if partial_top > 0 {
                        c.anti_hw(
                            full_left - 1,
                            full_top - 1,
                            1,
                            fixed_to_alpha(fixed_mul(partial_top, width)),
                        );
                        c.flush_if_y_changed(y, y + partial_top);
                    }
                    if full_bot > full_top {
                        c.real_blit_v(
                            full_left - 1,
                            full_top,
                            full_bot - full_top,
                            fixed_to_alpha(width),
                        );
                    }
                    if partial_bot > 0 {
                        c.anti_hw(
                            full_left - 1,
                            full_bot,
                            1,
                            fixed_to_alpha(fixed_mul(partial_bot, width)),
                        );
                    }
                }
            }
            y = local_bot;
        } else {
            const SNAP_DIGIT: Fixed = FIXED1 >> 4;
            const SNAP_HALF: Fixed = SNAP_DIGIT >> 1;
            const SNAP_MASK: Fixed = -1 ^ (SNAP_DIGIT - 1);
            left += SNAP_HALF;
            rite += SNAP_HALF;
            let mut count = fixed_ceil_to_int(local_bot) - fixed_floor_to_int(y);
            let mut mask_row = if is_mask { Some(y >> 16) } else { None };
            let (ldy, rdy) = (es.e[left_e].dy, es.e[rite_e].dy);
            if count > 1 {
                if (y as u32 & 0xFFFF0000) as i32 != y {
                    count -= 1;
                    let next_y = fixed_ceil_to_fixed(y + 1);
                    let dy = next_y - y;
                    let next_left = left.wrapping_add(fixed_mul(d_left, dy));
                    let next_rite = rite.wrapping_add(fixed_mul(d_rite, dy));
                    blit_trapezoid_row(
                        c,
                        y >> 16,
                        left & SNAP_MASK,
                        rite & SNAP_MASK,
                        next_left & SNAP_MASK,
                        next_rite & SNAP_MASK,
                        ldy,
                        rdy,
                        partial_alpha_h(0xFF, dy),
                        mask_row,
                        false,
                    );
                    c.flush_if_y_changed(y, next_y);
                    left = next_left;
                    rite = next_rite;
                    y = next_y;
                }
                while count > 1 {
                    count -= 1;
                    if is_mask {
                        mask_row = Some(y >> 16);
                    }
                    let next_y = y + FIXED1;
                    let next_left = left.wrapping_add(d_left);
                    let next_rite = rite.wrapping_add(d_rite);
                    blit_trapezoid_row(
                        c,
                        y >> 16,
                        left & SNAP_MASK,
                        rite & SNAP_MASK,
                        next_left & SNAP_MASK,
                        next_rite & SNAP_MASK,
                        ldy,
                        rdy,
                        0xFF,
                        mask_row,
                        false,
                    );
                    c.flush_if_y_changed(y, next_y);
                    left = next_left;
                    rite = next_rite;
                    y = next_y;
                }
            }
            if is_mask {
                mask_row = Some(y >> 16);
            }
            let dy = local_bot - y;
            let next_left = (left.wrapping_add(fixed_mul(d_left, dy))).max(left_bound + SNAP_HALF);
            let next_rite = (rite.wrapping_add(fixed_mul(d_rite, dy))).min(rite_bound + SNAP_HALF);
            blit_trapezoid_row(
                c,
                y >> 16,
                left & SNAP_MASK,
                rite & SNAP_MASK,
                next_left & SNAP_MASK,
                next_rite & SNAP_MASK,
                ldy,
                rdy,
                partial_alpha_h(0xFF, dy),
                mask_row,
                false,
            );
            c.flush_if_y_changed(y, local_bot);
            left = next_left;
            rite = next_rite;
            y = local_bot;
            left -= SNAP_HALF;
            rite -= SNAP_HALF;
        }
        es.e[left_e].x = left;
        es.e[rite_e].x = rite;
        es.e[left_e].y = y;
        es.e[rite_e].y = y;
    }
}

// ----------------------------------------------------------------------------------------------
// Edge building and the fill.

fn combine_vertical(edge: &Edge, last: &mut Edge) -> u8 {
    // 0 no, 1 partial, 2 total
    let approx = |a: Fixed, b: Fixed| (a - b).wrapping_abs() < 0x100;
    if last.edge_type != EdgeType::Line || last.dx != 0 || edge.x != last.x {
        return 0;
    }
    if edge.winding == last.winding {
        if edge.lower_y == last.upper_y {
            last.upper_y = edge.upper_y;
            last.y = last.upper_y;
            return 1;
        }
        if approx(edge.upper_y, last.lower_y) {
            last.lower_y = edge.lower_y;
            return 1;
        }
        return 0;
    }
    if approx(edge.upper_y, last.upper_y) {
        if approx(edge.lower_y, last.lower_y) {
            return 2;
        }
        if edge.lower_y < last.lower_y {
            last.upper_y = edge.lower_y;
            last.y = last.upper_y;
            return 1;
        }
        last.upper_y = last.lower_y;
        last.y = last.upper_y;
        last.lower_y = edge.lower_y;
        last.winding = edge.winding;
        return 1;
    }
    if approx(edge.lower_y, last.lower_y) {
        if edge.upper_y > last.upper_y {
            last.lower_y = edge.upper_y;
            return 1;
        }
        last.lower_y = last.upper_y;
        last.upper_y = edge.upper_y;
        last.y = last.upper_y;
        last.winding = edge.winding;
        return 1;
    }
    0
}

fn build_edges(path: &Path) -> Vec<Edge> {
    let mut list: Vec<Edge> = vec![];
    let add_line = |list: &mut Vec<Edge>, p: [Pt; 2]| {
        let mut e = Edge::default();
        if e.set_line(p[0], p[1]) {
            let comb = if e.dx == 0 && e.edge_type == EdgeType::Line && !list.is_empty() {
                let last = list.last_mut().unwrap();
                combine_vertical(&e, last)
            } else {
                0
            };
            match comb {
                2 => {
                    list.pop();
                }
                1 => {}
                _ => list.push(e),
            }
        }
    };
    // SkPathEdgeIter
    let mut pi = 0usize;
    let mut move_pt = Pt::default();
    let mut needs_close = false;
    let mut last = Pt::default();
    for &v in &path.verbs {
        match v {
            Verb::Move => {
                if needs_close {
                    add_line(&mut list, [last, move_pt]);
                    needs_close = false;
                }
                move_pt = path.points[pi];
                last = move_pt;
                pi += 1;
            }
            Verb::Close => {
                if needs_close {
                    add_line(&mut list, [last, move_pt]);
                    needs_close = false;
                }
            }
            Verb::Line => {
                let p = [last, path.points[pi]];
                pi += 1;
                last = p[1];
                needs_close = true;
                add_line(&mut list, p);
            }
            Verb::Quad => {
                let q = [last, path.points[pi], path.points[pi + 1]];
                pi += 2;
                last = q[2];
                needs_close = true;
                for m in chop_quad_at_y_extrema(&q) {
                    let mut e = Edge::default();
                    if e.set_quadratic(&m) {
                        list.push(e);
                    }
                }
            }
            Verb::Cubic => {
                let cb = [
                    last,
                    path.points[pi],
                    path.points[pi + 1],
                    path.points[pi + 2],
                ];
                pi += 3;
                last = cb[3];
                needs_close = true;
                for m in chop_cubic_at_y_extrema(&cb) {
                    let mut e = Edge::default();
                    if e.set_cubic(&m) {
                        list.push(e);
                    }
                }
            }
        }
    }
    if needs_close {
        add_line(&mut list, [last, move_pt]);
    }
    list
}

fn round_out(b: (f32, f32, f32, f32)) -> (i32, i32, i32, i32) {
    (
        b.0.floor() as i32,
        b.1.floor() as i32,
        b.2.ceil() as i32,
        b.3.ceil() as i32,
    )
}

/// SkScan::AntiFillPath into a zeroed `w`×`h` A8 image, for a path already in its coordinates.
fn anti_fill_path(path: &Path, w: i32, h: i32) -> Vec<u8> {
    let mut dst = A8 {
        w,
        px: vec![0; (w * h) as usize],
    };
    let b = bounds(&path.points);
    let ir = round_out(b);
    if ir.2 <= ir.0 || ir.3 <= ir.1 {
        return dst.px;
    }
    let clip = (0, 0, w, h);
    let contained = clip.0 <= ir.0 && clip.1 <= ir.1 && clip.2 >= ir.2 && clip.3 >= ir.3;
    let (irw, irh) = (ir.2 - ir.0, ir.3 - ir.1);
    let can_mask = irw <= 32 && (((irw + 3) & !3) as i64 * irh as i64) <= 1024;
    let convex = is_convex(path);
    if can_mask {
        if let Some(r) = is_rect(path) {
            // try_blit_fat_anti_rect
            let r = (
                r.0.max(0.0),
                r.1.max(0.0),
                r.2.min(w as f32),
                r.3.min(h as f32),
            );
            if !(r.0 < r.2 && r.1 < r.3) {
                return dst.px;
            }
            let bnd = round_out(r);
            if bnd.2 - bnd.0 >= 3 {
                blit_fat_anti_rect(&mut dst, r);
                return dst.px;
            }
        }
    }
    let add = if can_mask {
        Add::Mask(MaskBlitter {
            left: ir.0,
            top: ir.1,
            w: irw,
            h: irh,
            storage: vec![0; (irw * irh + 2) as usize],
        })
    } else {
        let left = ir.0.max(clip.0);
        let right = ir.2.min(clip.2);
        let top = ir.1.max(clip.1);
        let width = right - left;
        let mut runs = AlphaRuns {
            runs: vec![0; (width + 2) as usize],
            alpha: vec![0; (width + 2) as usize],
        };
        runs.reset(width);
        Add::Rle(RleBlitter {
            safe: !convex,
            curr_y: top - 1,
            width,
            left,
            top,
            runs,
            offset_x: 0,
        })
    };
    let mut c = Ctx { add, dst };
    // aaa_fill_path
    let list = build_edges(path);
    if !list.is_empty() {
        let mut list = list;
        list.sort_by(|a, b| {
            a.upper_y
                .cmp(&b.upper_y)
                .then(a.x.cmp(&b.x))
                .then(a.dx.cmp(&b.dx))
        });
        let count = list.len();
        let mut es = Edges {
            e: Vec::with_capacity(count + 2),
        };
        let mut head = Edge::default();
        head.prev = NONE;
        head.next = 2;
        head.upper_y = i32::MIN;
        head.lower_y = i32::MIN;
        head.x = i32::MIN;
        head.dx = 0;
        head.dy = MAX_S32;
        head.upper_x = i32::MIN;
        let mut tail = Edge::default();
        tail.prev = count + 1;
        tail.next = NONE;
        tail.upper_y = MAX_S32;
        tail.lower_y = MAX_S32;
        tail.x = MAX_S32;
        tail.dx = 0;
        tail.dy = MAX_S32;
        tail.upper_x = MAX_S32;
        es.e.push(head);
        es.e.push(tail);
        for (i, mut e) in list.into_iter().enumerate() {
            e.prev = if i == 0 { HEAD } else { i + 1 };
            e.next = if i + 1 == count { TAIL } else { i + 3 };
            es.e.push(e);
        }
        let (mut start_y, mut stop_y) = (ir.1, ir.3);
        if !contained && start_y < clip.1 {
            start_y = clip.1;
        }
        if !contained && stop_y > clip.3 {
            stop_y = clip.3;
        }
        let mut left_bound = int_to_fixed(clip.0);
        let mut right_bound = int_to_fixed(clip.2);
        if can_mask {
            left_bound = left_bound.max(int_to_fixed(ir.0));
            right_bound = right_bound.min(int_to_fixed(ir.2));
        }
        if convex && count >= 2 {
            aaa_walk_convex_edges(
                &mut es,
                &mut c,
                start_y,
                stop_y,
                left_bound,
                right_bound,
                can_mask,
            );
        } else {
            let skip_intersect = path.points.len() > ((stop_y - start_y) * 2) as usize;
            aaa_walk_edges(
                &mut es,
                &mut c,
                false,
                start_y,
                stop_y,
                left_bound,
                right_bound,
                can_mask,
                skip_intersect,
            );
        }
    }
    let Ctx { add, mut dst } = c;
    match add {
        Add::Mask(m) => {
            let (l, t, r, bb) = (
                m.left.max(0),
                m.top.max(0),
                (m.left + m.w).min(w),
                (m.top + m.h).min(h),
            );
            dst.blit_mask(&m.storage, m.w, m.left, m.top, l, t, r, bb);
        }
        Add::Rle(mut r) => {
            r.flush(&mut dst);
        }
    }
    dst.px
}

fn scalar_to_alpha(a: f32) -> u8 {
    let al = (a * 255.0) as u8;
    if al > 247 {
        0xFF
    } else if al < 8 {
        0
    } else {
        al
    }
}
fn blit_fat_anti_rect(dst: &mut A8, r: (f32, f32, f32, f32)) {
    let b = round_out(r);
    let (bw, bh) = (b.2 - b.0, b.3 - b.1);
    if bh == 0 {
        return;
    }
    let mut runs = vec![0i16; (bw + 1) as usize];
    let mut alphas = vec![0u8; (bw + 1) as usize];
    runs[0] = 1;
    runs[1] = (bw - 2) as i16;
    runs[(bw - 1) as usize] = 1;
    runs[bw as usize] = 0;
    let pl = (b.0 + 1) as f32 - r.0;
    let pr = r.2 - (b.2 - 1) as f32;
    let mut pt = (b.1 + 1) as f32 - r.1;
    let pb = r.3 - (b.3 - 1) as f32;
    if bh == 1 {
        pt = r.3 - r.1;
    }
    alphas[0] = scalar_to_alpha(pl * pt);
    alphas[1] = scalar_to_alpha(pt);
    alphas[(bw - 1) as usize] = scalar_to_alpha(pr * pt);
    dst.blit_anti_h_runs(b.0, b.1, &alphas, &runs);
    if bh > 2 {
        dst.blit_anti_rect(
            b.0,
            b.1 + 1,
            bw - 2,
            bh - 2,
            scalar_to_alpha(pl),
            scalar_to_alpha(pr),
        );
    }
    if bh > 1 {
        alphas[0] = scalar_to_alpha(pl * pb);
        alphas[1] = scalar_to_alpha(pb);
        alphas[(bw - 1) as usize] = scalar_to_alpha(pr * pb);
        dst.blit_anti_h_runs(b.0, b.3 - 1, &alphas, &runs);
    }
}

/// SkScalerContext::GenerateImageFromPath for an A8 glyph whose device path (subpixel offset
/// already applied) is `path`: the glyph's bounds and its coverage, before the gamma pre-blend.
pub(crate) fn glyph_mask(path: &Path) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
    if path.points.is_empty() {
        return None;
    }
    let b = bounds(&path.points);
    let (l, t, r, bb) = round_out(b);
    let (w, h) = (r - l, bb - t);
    if w <= 0 || h <= 0 {
        return None;
    }
    let (tx, ty) = (-(l as f32), -(t as f32));
    let moved = Path {
        verbs: path.verbs.clone(),
        points: path
            .points
            .iter()
            .map(|p| Pt {
                x: p.x + tx,
                y: p.y + ty,
            })
            .collect(),
    };
    Some((l, t, w as u32, h as u32, anti_fill_path(&moved, w, h)))
}
