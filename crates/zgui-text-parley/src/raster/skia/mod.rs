//! Single-channel glyph masks exactly as Chromium draws a web font's glyphs on Linux.
//!
//! # What Chromium does
//!
//! Chromium on Linux loads every web font through Skia's Fontations backend
//! (`third_party/blink/renderer/platform/fonts/web_font_typeface_factory.cc`, `MakeTypefaceDefault
//! FontMgr`, which is `SkTypeface_Make_Fontations` off Windows and Apple). For a grayscale glyph that
//! backend asks skrifa for the glyph's outline and fills it itself (`SkTypeface_fontations.cpp`,
//! `generateImage` → `generateImageFromPath`):
//!
//! 1. **Hinting.** With fontconfig's `hintslight` — the default, and what this host's fontconfig
//!    reports — Skia asks for `SkFontHinting::kSlight`, which Fontations turns into skrifa's
//!    automatic hinter, forced for TrueType faces whether or not they carry instructions, in
//!    `SmoothMode::Light` with symmetric rendering and without linear metrics
//!    (`src/ports/fontations/src/hinting.rs`, `make_hinting_instance`). Light hinting moves points
//!    vertically only. On a display with more than one device pixel per CSS pixel Chromium turns
//!    hinting off (`gfx::FontRenderParams`: subpixel positioning at a high scale factor, which
//!    disables hinting), so [`Hinting::None`] draws the outline as designed.
//! 2. **Placement.** The outline is moved right by the glyph's subpixel phase, a multiple of a
//!    quarter pixel (`SkScalerContext::internalGetPath`), and the mask covers the outline's bounds
//!    rounded out (`GenerateMetricsFromPath`).
//! 3. **Coverage.** The outline is filled by Skia's analytic anti-aliasing (`SkScan::AAAFillPath`),
//!    which is [`scan`].
//!
//! The mask is the coverage *before* Skia's gamma pre-blend. That correction depends on the colour
//! the glyph is drawn in, so it is applied where the colour is known: in the sprite shader.

mod inverse;
mod pen;
mod scan;

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{
    DrawSettings, Engine, GlyphStyles, HintingInstance, HintingOptions, OutlineGlyphCollection,
    SmoothMode, Target,
};
use skrifa::raw::types::F2Dot14;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use zgui_geom::{DevicePx, Point, Size as GeomSize};
use zgui_text::{GlyphFormat, GlyphImage};

pub(crate) use crate::raster::skia::pen::SkiaPen;
use crate::raster::skia::scan::{Path, Pt, glyph_mask};

/// Whether a glyph's outline is hinted before it is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Hinting {
    /// Chromium's `hintslight`: the automatic hinter, vertical only.
    Slight,
    /// The outline as the face draws it.
    None,
}

/// The options Fontations builds its hinting instance with for `SkFontHinting::kSlight`.
pub(crate) fn slight_options(styles: GlyphStyles) -> HintingOptions {
    HintingOptions {
        engine: Engine::Auto(Some(styles)),
        target: Target::Smooth {
            mode: SmoothMode::Light,
            symmetric_rendering: true,
            preserve_linear_metrics: false,
        },
    }
}

/// A hinting instance for one face at one size and location, as Fontations makes it.
pub(crate) fn hinting_instance(
    outlines: &OutlineGlyphCollection<'_>,
    styles: GlyphStyles,
    size: f32,
    location: &[F2Dot14],
) -> Option<HintingInstance> {
    HintingInstance::new(
        outlines,
        Size::new(size),
        LocationRef::new(location),
        slight_options(styles),
    )
    .ok()
}

/// One glyph's grayscale mask, drawn as Chromium draws it.
///
/// `instance` is the hinting instance for the glyph's face, size and location, or `None` to draw
/// the outline unhinted at `size`. `phase` is the subpixel offset in pixels, `slant` the tangent of
/// a synthetic italic's lean. Returns `None` for a glyph with no outline (a bitmap-only face); a
/// glyph with an outline and no ink is an empty image.
pub(crate) fn rasterise(
    font: &FontRef<'_>,
    glyph: u16,
    size: f32,
    location: &[F2Dot14],
    instance: Option<&HintingInstance>,
    phase: f32,
    slant: f32,
) -> Option<GlyphImage> {
    let outlines = font.outline_glyphs();
    let outline = outlines.get(GlyphId::new(u32::from(glyph)))?;
    let mut pen = SkiaPen::new(slant);
    let settings = match instance {
        Some(instance) => DrawSettings::hinted(instance, false),
        None => DrawSettings::unhinted(Size::new(size), LocationRef::new(location)),
    };
    outline.draw(settings, &mut pen).ok()?;
    let path = pen.finish();
    // `SkPath::makeOffset` by the phase, in the path's own float arithmetic.
    let moved = Path {
        verbs: path.verbs,
        points: path
            .points
            .iter()
            .map(|point| Pt {
                x: point.x + phase,
                y: point.y,
            })
            .collect(),
    };
    let Some((left, top, width, height, bytes)) = glyph_mask(&moved) else {
        return Some(GlyphImage {
            size: GeomSize::new(0, 0),
            placement: Point::new(DevicePx(0.0), DevicePx(0.0)),
            format: GlyphFormat::Mono,
            bytes: Vec::new(),
        });
    };
    Some(GlyphImage {
        size: GeomSize::new(width, height),
        // The mask's top-left corner from the origin, measured rightwards and *upwards*.
        placement: Point::new(DevicePx(left as f32), DevicePx(-top as f32)),
        format: GlyphFormat::Mono,
        bytes,
    })
}

#[cfg(test)]
mod tests;
