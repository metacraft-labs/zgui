// DERIVED-FROM: Skia (chrome/m146), src/ports/fontations/src/verbs_points_pen.rs (BSD-3-Clause)
// Copyright 2023 Google LLC.
// Distributed under the BSD 3-Clause License, reproduced in NOTICE.
// Modified: it builds the rasteriser's own path type and leans the outline for a synthetic italic.
//! An outline pen that records a glyph exactly as Fontations hands it to Skia.

use skrifa::outline::OutlinePen;

use crate::raster::skia::scan::{Path, Pt, Verb};

/// Records the verbs and points of one glyph, y downward.
///
/// It is not an ordinary path builder. Fontations drops a segment that does not move the pen,
/// opens a contour only when its first real segment arrives, and closes it explicitly. Each of
/// those decides which edges Skia's scan converter sees, so each is kept.
pub(crate) struct SkiaPen {
    /// What has been recorded.
    path: Path,
    /// Whether the current contour has emitted its move.
    started: bool,
    /// The pen's position.
    current: Pt,
    /// How far right a point moves per pixel above the baseline, for a synthetic italic.
    shear: f32,
}

impl SkiaPen {
    /// An empty pen leaning each point by `shear` pixels per pixel of height.
    pub(crate) fn new(shear: f32) -> Self {
        Self {
            path: Path::default(),
            started: false,
            current: Pt::default(),
            shear,
        }
    }

    /// The finished path.
    pub(crate) fn finish(self) -> Path {
        self.path
    }

    /// A face's point in the path's space: y downward, leaned by the shear.
    fn point(&self, x: f32, y: f32) -> Pt {
        Pt {
            x: if self.shear == 0.0 {
                x
            } else {
                x + self.shear * y
            },
            y: -y,
        }
    }

    /// Opens the contour at the pen if it has not been opened, then moves the pen to `to`.
    fn going_to(&mut self, to: Pt) {
        if !self.started {
            self.started = true;
            self.path.verbs.push(Verb::Move);
            self.path.points.push(self.current);
        }
        self.current = to;
    }
}

impl OutlinePen for SkiaPen {
    fn move_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        if self.started {
            self.close();
            self.started = false;
        }
        self.current = to;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        if self.current != to {
            self.going_to(to);
            self.path.verbs.push(Verb::Line);
            self.path.points.push(to);
        }
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let control = self.point(cx0, cy0);
        let to = self.point(x, y);
        if self.current != control || self.current != to {
            self.going_to(to);
            self.path.verbs.push(Verb::Quad);
            self.path.points.push(control);
            self.path.points.push(to);
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let first = self.point(cx0, cy0);
        let second = self.point(cx1, cy1);
        let to = self.point(x, y);
        if self.current != first || self.current != second || self.current != to {
            self.going_to(to);
            self.path.verbs.push(Verb::Cubic);
            self.path.points.extend([first, second, to]);
        }
    }

    fn close(&mut self) {
        if let Some(&last) = self.path.verbs.last()
            && last != Verb::Close
        {
            self.path.verbs.push(Verb::Close);
        }
    }
}
