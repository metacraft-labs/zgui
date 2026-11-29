//! A glyph's coverage is corrected through the browser's mask-gamma table before it is blended.
//!
//! The tile holds every coverage byte once. Drawn as a glyph ([`MonoSprite::TEXT`]) in a light
//! colour over a dark field, each pixel must be the field blended with the colour by the table's
//! entry for that byte — not by the byte itself, and not by the correction a shape gets. The
//! blend is a GPU's, in floating point, so a pixel may round one step either way from the exact
//! product; the table's corrections are far larger than that (thirty steps at mid coverage).
//!
//! Drawn through the dual-source pipeline, as paint emits a glyph over an opaque target on a device
//! that has it, the blend is the browser's own: Skia's `s·(a+1)/256 + d·(256−a)/256`, each half
//! rounded down. Then every pixel must be that byte exactly, for a light colour; for a dark one,
//! whose half of the sum rounds to nothing, the field's half rounds to nearest instead and may be
//! one step above it.

mod support;

use zgui_atlas::{Atlas, AtlasKey, AtlasLimits, AtlasTile, TextureKind};
use zgui_bits::DamageSet;
use zgui_geom::Size;
use zgui_render::Renderer;
use zgui_scene::{MonoSprite, Quad, Scene, SubpixelSprite};

use support::{SIDE, opaque, plain_renderer, present, rect};

/// The tile's side: sixteen by sixteen holds each of the 256 coverage bytes once.
const TILE: i32 = 16;

/// The text colour and the field, as CodeTracer's call trace draws them.
const TEXT: [u8; 3] = [243, 243, 243];
const FIELD: [u8; 3] = [40, 40, 40];

fn upload(renderer: &mut zgui_render_wgpu::WgpuRenderer) -> AtlasTile {
    let mut atlas = Atlas::new(AtlasLimits::default());
    let tile = atlas
        .get_or_insert(
            AtlasKey::new(0x7E47_0000_0000_0001, TextureKind::Mono),
            Size::new(TILE, TILE),
            || (0..=255u8).collect::<Vec<u8>>(),
        )
        .expect("one small tile fits in a fresh atlas");
    atlas
        .flush_uploads(renderer.atlas())
        .expect("the device accepts the upload");
    tile
}

/// How a test draws the tile.
#[derive(Clone, Copy, PartialEq)]
enum Drawn {
    /// A shape's mask.
    Shape,
    /// A glyph, blended by the blend unit.
    Glyph,
    /// A glyph through the dual-source pipeline.
    Exact,
}

/// Draws the tile over the field and reads back its 256 pixels' red, or nothing when there is no
/// device or, for [`Drawn::Exact`], the device cannot blend with a second output.
fn draw(drawn: Drawn) -> Option<Vec<u8>> {
    draw_in(drawn, TEXT, FIELD)
}

fn draw_in(drawn: Drawn, text: [u8; 3], field: [u8; 3]) -> Option<Vec<u8>> {
    let mut renderer = plain_renderer()?;
    if drawn == Drawn::Exact && !renderer.capabilities().dual_source_blending {
        eprintln!("skipped: the device has no dual-source blending");
        return None;
    }
    let tile = upload(&mut renderer);
    let mut scene = Scene::new();
    scene.begin_frame(Size::new(SIDE, SIDE));
    let field = scene.paints.add(zgui_scene::Paint::Solid(opaque(
        field[0], field[1], field[2],
    )));
    scene.push_quad(Quad::filled(
        rect(0.0, 0.0, SIDE as f32, SIDE as f32),
        field,
    ));
    let bounds = rect(0.0, 0.0, TILE as f32, TILE as f32);
    let color = opaque(text[0], text[1], text[2]);
    match drawn {
        Drawn::Shape => scene.push_mono_sprite(MonoSprite::new(bounds, tile, color)),
        Drawn::Glyph => scene.push_mono_sprite(MonoSprite::new(bounds, tile, color).text()),
        Drawn::Exact => scene.push_subpixel_sprite(SubpixelSprite::new(bounds, tile, color).text()),
    };
    scene.finish(&DamageSet::full());
    let pixels = present(&mut renderer, &scene);
    Some(
        (0..256)
            .map(|value| pixels.rgba(value % TILE, value / TILE)[0])
            .collect(),
    )
}

/// The field blended with the colour by `coverage` bytes, exactly.
fn over(coverage: u8) -> f32 {
    let alpha = f32::from(coverage) / 255.0;
    f32::from(TEXT[0]) * alpha + f32::from(FIELD[0]) * (1.0 - alpha)
}

#[test]
fn a_glyph_is_blended_by_its_corrected_coverage() {
    let Some(drawn) = draw(Drawn::Glyph) else {
        return;
    };
    let table = zgui_wgsl::text_gamma::tables()[zgui_wgsl::text_gamma::luminance_index(TEXT)];
    for (value, &pixel) in drawn.iter().enumerate() {
        let expected = over(table[value]);
        assert!(
            (f32::from(pixel) - expected).abs() <= 1.0,
            "coverage {value}: drew {pixel}, the table's entry {} blends to {expected}",
            table[value]
        );
    }
}

#[test]
fn a_shape_mask_is_not_corrected_as_a_glyph() {
    let (Some(glyph), Some(shape)) = (draw(Drawn::Glyph), draw(Drawn::Shape)) else {
        return;
    };
    assert!(
        glyph
            .iter()
            .zip(&shape)
            .filter(|(a, b)| a.abs_diff(**b) > 8)
            .count()
            > 64,
        "the glyph and the shape drew the same coverage: {glyph:?}"
    );
}

/// Skia's opaque A8 blit of one channel.
fn skia(src: u8, dst: u8, coverage: u8) -> u8 {
    let (s, d, a) = (u32::from(src), u32::from(dst), u32::from(coverage));
    ((s * (a + 1)) >> 8) as u8 + ((d * (256 - a)) >> 8) as u8
}

/// What the dual-source pipeline draws for one channel: the colour's half exactly as Skia rounds
/// it, stepped by the factor table, plus the destination's half rounded once by the blend unit.
fn dual_source(src: u8, dst: u8, coverage: u8) -> u8 {
    let half = (i32::from(src) * (i32::from(coverage) + 1)) >> 8;
    let (m, c) = zgui_wgsl::text_gamma::blend_factor(coverage, half > 0);
    let kept = (f64::from(dst) * f64::from(m) / 255.0 + 0.5).floor() as i32;
    (half + i32::from(c) + kept) as u8
}

/// Draws `text` over `field` through the dual-source pipeline and checks every coverage byte:
/// the pixel is what [`dual_source`] says, and at most one step from the browser's.
fn check_exact(text: [u8; 3], field: [u8; 3]) {
    let Some(drawn) = draw_in(Drawn::Exact, text, field) else {
        return;
    };
    let table = zgui_wgsl::text_gamma::tables()[zgui_wgsl::text_gamma::luminance_index(text)];
    let mut off = 0;
    for (value, &pixel) in drawn.iter().enumerate() {
        let corrected = table[value];
        assert_eq!(
            pixel,
            dual_source(text[0], field[0], corrected),
            "coverage {value}, corrected to {corrected}"
        );
        let browser = skia(text[0], field[0], corrected);
        assert!(
            pixel.abs_diff(browser) <= 1,
            "coverage {value}: {pixel} against {browser}"
        );
        off += usize::from(pixel != browser);
    }
    eprintln!("{text:?} over {field:?}: {off} of 256 coverage bytes one step from the browser's");
}

#[test]
fn a_light_glyph_blends_within_one_step_of_the_browser() {
    check_exact(TEXT, FIELD);
}

#[test]
fn a_dark_glyph_blends_within_one_step_of_the_browser() {
    check_exact([30, 30, 30], [232, 232, 232]);
}
