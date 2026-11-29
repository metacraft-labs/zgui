//! Turning one glyph into pixels.

use std::sync::{Arc, Mutex};

use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform, Vector};
use zgui_text::{
    FaceId, GlyphImage, GlyphKey, GlyphOutline, GlyphRaster, OutlineKey, RasterStyle,
    VariationInstance,
};

use crate::raster::faces::FaceBytes;
use crate::raster::image::convert;
use crate::raster::outline::Outlines;
use crate::raster::skia::Hinting;
use crate::system::FontSystem;

/// The sources a monochrome or subpixel request draws from, in order of preference.
///
/// An outline first, then an alpha bitmap strike for the faces that ship one instead — a bitmap-only
/// face would otherwise rasterise to nothing at all.
const MASK_SOURCES: [Source; 2] = [Source::Outline, Source::Bitmap(StrikeWith::BestFit)];

/// The sources a colour request draws from, in order of preference.
///
/// Layered colour outlines first, then a colour bitmap strike, then the plain outline. The last is
/// what makes a colour request against an ordinary text face produce the glyph in a single colour
/// rather than produce nothing.
const COLOR_SOURCES: [Source; 3] = [
    Source::ColorOutline(0),
    Source::ColorBitmap(StrikeWith::BestFit),
    Source::Outline,
];

/// How far the outline moves along x for the red, the green and the blue coverage, in pixels.
///
/// The red stripe is a third of a pixel to the left of the centre of its pixel. The outline moves
/// to the right by that distance, so the centre of the pixel reads the coverage at the red stripe.
/// The blue stripe is the mirror of that.
const STRIPE_OFFSETS: [f32; 3] = [1.0 / 3.0, 0.0, -1.0 / 3.0];

/// Rasterises glyphs from the faces one font system holds.
///
/// Hinted, and capable of subpixel coverage and of the face's own colour glyphs. Which of those a
/// glyph gets is entirely in the key it is asked for, never in state held here — a hinting setting
/// kept on the side would silently change what an already cached key meant.
///
/// ```
/// use std::sync::Arc;
/// use zgui_text::{GlyphKey, GlyphRaster, FaceId, RasterStyle, SubpixelOffset};
/// use zgui_text_parley::{FontSystem, FontSystemOptions, Rasteriser};
///
/// let fonts = Arc::new(FontSystem::new(FontSystemOptions::registered_only()));
/// let raster = Rasteriser::new(fonts);
///
/// // A handle no system issued has no glyph, which is not the same as a blank one.
/// let key = GlyphKey::new(FaceId(7), 1, 16.0, SubpixelOffset(0), RasterStyle::Grayscale);
/// assert!(raster.raster(&key).is_none());
/// ```
pub struct Rasteriser {
    /// The system the faces come from.
    fonts: Arc<FontSystem>,
    /// Face bytes already looked up.
    faces: FaceBytes,
    /// The rasteriser's own caches and scratch buffers.
    scale: Mutex<ScaleContext>,
    /// The curves already extracted, for the runs the atlas cannot serve.
    outlines: Outlines,
    /// The hinting state of each face at each size, built once.
    hinting: HintingCache,
}

impl Rasteriser {
    /// A rasteriser over one font system's faces.
    pub fn new(fonts: Arc<FontSystem>) -> Self {
        Self {
            fonts,
            faces: FaceBytes::default(),
            scale: Mutex::new(ScaleContext::new()),
            outlines: Outlines::default(),
            hinting: HintingCache::default(),
        }
    }
}

impl Rasteriser {
    /// Rasterises one glyph through `context`.
    fn raster_with(&self, context: &mut ScaleContext, key: &GlyphKey) -> Option<GlyphImage> {
        if let Some(image) = self.raster_as_chromium(key) {
            return Some(image);
        }
        let (blob, index) = self.faces.get(&self.fonts, key.face)?;
        let font = FontRef::from_index(blob.data(), index as usize)?;
        let coords = self.fonts.variation_coords(key.instance);
        let mut scaler = context
            .builder_with_id(font, identity(key.face, index, key.instance))
            .size(key.size())
            .hint(true)
            .normalized_coords(coords.as_deref().unwrap_or_default())
            .build();
        let image = renderer(key).render(&mut scaler, key.glyph)?;
        Some(convert(&image))
    }
}

impl Rasteriser {
    /// One grayscale glyph drawn the way Chromium draws a web font's glyph on Linux, or nothing
    /// when the request is one this path does not serve.
    ///
    /// It serves a single-channel mask of a face with outlines, which is every glyph of body text.
    /// Per-channel coverage, a face's colour glyphs and a bitmap-only face keep the general
    /// rasteriser, and so does a synthesised bold: a browser draws that as a stroke around the
    /// outline, which is not reproduced here.
    ///
    /// A synthesised italic leans the outline and is not hinted, as in Skia, where any transform
    /// that is not a scale turns hinting off (`SkTypeface_fontations.cpp`, `onFilterRec`).
    fn raster_as_chromium(&self, key: &GlyphKey) -> Option<GlyphImage> {
        if key.style != RasterStyle::Grayscale || key.synthetic_bold_bits != 0.0f32.to_bits() {
            return None;
        }
        let (blob, index) = self.faces.get(&self.fonts, key.face)?;
        let font = skrifa::FontRef::from_index(blob.data(), index).ok()?;
        let coords = self.fonts.variation_coords(key.instance);
        let location: Vec<skrifa::raw::types::F2Dot14> = coords
            .as_deref()
            .unwrap_or_default()
            .iter()
            .copied()
            .map(skrifa::raw::types::F2Dot14::from_bits)
            .collect();
        let slant = f32::from_bits(key.synthetic_slant_bits);
        let hinting = if key.hinted && slant == 0.0 {
            Hinting::Slight
        } else {
            Hinting::None
        };
        let instance = match hinting {
            Hinting::Slight => self.hinting.instance(&font, key, index, &location),
            Hinting::None => None,
        };
        if hinting == Hinting::Slight && instance.is_none() {
            return None;
        }
        crate::raster::skia::rasterise(
            &font,
            key.glyph,
            key.size(),
            &location,
            instance.as_deref(),
            key.offset.to_pixels(),
            slant.to_radians().tan(),
        )
    }
}

/// Hinting instances, one per face, size and location, and the script analysis each face's
/// automatic hinting starts from.
///
/// Both are expensive to build — the analysis shapes the face's whole character map, and an
/// instance measures the face's blue zones at its size — and neither changes for a face once built,
/// for the same reason a face's bytes never do (see [`FaceBytes`]).
#[derive(Default)]
struct HintingCache {
    /// The script analysis of each face.
    styles: Mutex<rustc_hash::FxHashMap<(FaceId, u32), skrifa::outline::GlyphStyles>>,
    /// The instance for each face, location and size; `None` for one that could not be built.
    instances:
        Mutex<rustc_hash::FxHashMap<InstanceKey, Option<Arc<skrifa::outline::HintingInstance>>>>,
}

/// What a hinting instance is built for: a face, a location in its design space, and a size.
type InstanceKey = (FaceId, VariationInstance, u32);

impl HintingCache {
    /// The instance `key`'s glyph is hinted with.
    fn instance(
        &self,
        font: &skrifa::FontRef<'_>,
        key: &GlyphKey,
        index: u32,
        location: &[skrifa::raw::types::F2Dot14],
    ) -> Option<Arc<skrifa::outline::HintingInstance>> {
        use skrifa::MetadataProvider;
        let id = (key.face, key.instance, key.size_bits);
        if let Some(found) = self
            .instances
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&id)
        {
            return found.clone();
        }
        let outlines = font.outline_glyphs();
        let styles = self
            .styles
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry((key.face, index))
            .or_insert_with(|| skrifa::outline::GlyphStyles::new(&outlines))
            .clone();
        let built = crate::raster::skia::hinting_instance(&outlines, styles, key.size(), location)
            .map(Arc::new);
        self.instances
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, built.clone());
        built
    }
}

impl GlyphRaster for Rasteriser {
    fn raster(&self, key: &GlyphKey) -> Option<GlyphImage> {
        let mut context = self
            .scale
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.raster_with(&mut context, key)
    }

    /// Rasterises the batch through a context of its own, so batches on other threads do not wait
    /// for the shared one.
    ///
    /// The context lives for the batch only. A batch sorted by face and size prepares each face's
    /// hinting state once.
    fn raster_many(&self, keys: &[GlyphKey]) -> Vec<Option<GlyphImage>> {
        let mut context = ScaleContext::new();
        keys.iter()
            .map(|key| self.raster_with(&mut context, key))
            .collect()
    }

    fn outline(&self, key: &OutlineKey) -> Option<GlyphOutline> {
        let (blob, index) = self.faces.get(&self.fonts, key.face)?;
        // Read through a second reader rather than the one the bitmap path uses: the curves are
        // wanted unhinted and unshifted, and the scaler that produces tiles is configured for
        // neither.
        let font = skrifa::FontRef::from_index(blob.data(), index).ok()?;
        let coords = self.fonts.variation_coords(key.instance);
        self.outlines
            .get(&font, key, coords.as_deref().unwrap_or_default())
    }
}

/// What the scaler caches one face's prepared state under.
///
/// It has to be *stable* across calls and *distinct* between faces, and it is neither by default:
/// a font reference built from bytes mints a fresh identity every time it is constructed, so a
/// scaler built per glyph shares nothing with the one before it and runs the face's `fpgm` and
/// `prep` control programs again for every single glyph. A face handle and the index within its
/// collection are exactly the pair that names a face, so they are what the identity is made of.
/// The variation instance joins them, so the state prepared for one instance is never reused for
/// another.
fn identity(face: FaceId, index: u32, instance: VariationInstance) -> [u64; 2] {
    [
        u64::from(face.0),
        u64::from(index) | (u64::from(instance.0) << 32),
    ]
}

/// The render configured for one key.
fn renderer(key: &GlyphKey) -> Render<'static> {
    let sources: &'static [Source] = match key.style {
        RasterStyle::Color => &COLOR_SOURCES,
        RasterStyle::Grayscale | RasterStyle::Subpixel => &MASK_SOURCES,
    };
    let mut render = Render::new(sources);
    render.format(match key.style {
        RasterStyle::Subpixel => Format::CustomSubpixel(STRIPE_OFFSETS),
        RasterStyle::Grayscale | RasterStyle::Color => Format::Alpha,
    });
    // Positioning is in fractions of a pixel and the key carries the phase, so the same glyph at
    // four phases is four cache entries rather than an unbounded set.
    render.offset(Vector::new(key.offset.to_pixels(), 0.0));
    let bold = f32::from_bits(key.synthetic_bold_bits);
    if bold != 0.0 {
        render.embolden(bold);
    }
    let slant = f32::from_bits(key.synthetic_slant_bits);
    if slant != 0.0 {
        // A synthesised italic leans the glyph forward, which is a shear along x by the angle the
        // face would have been drawn at.
        render.transform(Some(Transform::skew(
            Angle::from_degrees(slant),
            Angle::ZERO,
        )));
    }
    render
}
