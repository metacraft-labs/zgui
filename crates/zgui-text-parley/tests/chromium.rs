//! Grayscale glyphs match Chromium's, pixel for pixel.
//!
//! # The reference
//!
//! `chromium/noto-1x.png` and `chromium/noto-2x.png` are three lines of `chromium/page.html` —
//! Noto Sans at 16px light on dark, at 13px dark on light, and at 16px green on dark, at three
//! different subpixel offsets of the line — drawn by Electron 41.3.0 (Chromium 146.0.7680.188) on
//! Linux with software rasterisation, at one and two device pixels per CSS pixel, cropped to the
//! text. `capture.mjs` beside them is the program that drew them: it serves the page, opens it in
//! an Electron window under Xvfb at 96 dpi with `--disable-gpu --force-device-scale-factor=<scale>`,
//! and writes the screenshot and the position of every character (its `Range` rectangle) to JSON.
//! The text files here hold those positions, the line's colours and size, and the baseline row,
//! which is layout's and not the rasteriser's to decide.
//!
//! # The reproduction
//!
//! Each glyph is rasterised by [`Rasteriser`] at the phase its position quantises to, corrected
//! through Skia's mask-gamma table for the text colour ([`zgui_wgsl::text_gamma`]), and blended into
//! the line's background glyph by glyph the way Skia's opaque A8 blitter does
//! (`blit_mask_d32_a8_opaque`: `s·(a+1)/256 + d·(256−a)/256`, each half rounded down). The test
//! checks every channel of every pixel of the crop. The blend is the one part that is restated
//! here rather than taken from zgui: a GPU blends in floating point, and the renderer's tests carry
//! that half.

mod support;

use std::sync::Arc;

use skrifa::MetadataProvider;
use zgui_text::{FaceId, GlyphKey, GlyphRaster, ParagraphShaper, RasterStyle};
use zgui_text_parley::{FontSystem, Rasteriser};

/// One line of the reference, as `chromium/noto-*.txt` records it.
struct Line {
    color: [u8; 3],
    background: [u8; 3],
    size: f32,
    top: f32,
    baseline: i32,
    glyphs: Vec<(char, f32)>,
}

/// One drawing of the page.
struct Reference {
    scale: f32,
    crop_left: i32,
    lines: Vec<Line>,
    width: i32,
    pixels: Vec<[u8; 3]>,
}

fn hex(text: &str) -> [u8; 3] {
    let value = u32::from_str_radix(text, 16).expect("an rrggbb colour");
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

/// Reads `chromium/<name>.txt` and `.png`.
///
/// The text is `scale <n>`, `crop_left <device px>`, then for each line `line <colour> <background>
/// <size px> <top css px> <baseline device row>` followed by one `<character> <css x>` per glyph.
fn reference(name: &str) -> Reference {
    let dir = format!("{}/tests/chromium", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(format!("{dir}/{name}.txt")).expect("the positions");
    let (mut scale, mut crop_left, mut lines) = (1.0, 0, Vec::<Line>::new());
    for row in text.lines() {
        let words: Vec<&str> = row.split(' ').collect();
        match words[0] {
            "scale" => scale = words[1].parse().expect("a scale"),
            "crop_left" => crop_left = words[1].parse().expect("a column"),
            "line" => lines.push(Line {
                color: hex(words[1]),
                background: hex(words[2]),
                size: words[3].parse().expect("a size"),
                top: words[4].parse().expect("a top"),
                baseline: words[5].parse().expect("a baseline"),
                glyphs: Vec::new(),
            }),
            glyph => lines
                .last_mut()
                .expect("a glyph follows its line")
                .glyphs
                .push((
                    glyph.chars().next().expect("a character"),
                    words[1].parse().expect("an x"),
                )),
        }
    }
    let image = image::open(format!("{dir}/{name}.png"))
        .expect("the capture")
        .to_rgb8();
    Reference {
        scale,
        crop_left,
        lines,
        width: image.width() as i32,
        pixels: image.pixels().map(|pixel| pixel.0).collect(),
    }
}

/// The shipped Latin face, the handle a shaped Latin run draws it under, and its bytes.
fn noto() -> (Arc<FontSystem>, FaceId, Vec<u8>) {
    let (fonts, mut shaper) = support::shaper(zgui_text_parley::Controls::Verbatim);
    let fixture = support::Fixture::new("H", zgui_text_style::Direction::LeftToRight);
    let shaped = shaper.shape(&fixture.content());
    let layout = shaped.engine.layout().expect("a live form");
    let line = layout.get(0).expect("one line");
    let run = line.runs().next().expect("one run");
    let face = fonts.face_for(run.font());
    let bytes = std::fs::read(format!(
        "{}/tests/fonts/NotoSans-Regular.ttf",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the face");
    (fonts, face, bytes)
}

/// Skia's opaque A8 blit of one channel.
fn blit(src: u8, dst: u8, coverage: u8) -> u8 {
    let (s, d, a) = (u32::from(src), u32::from(dst), u32::from(coverage));
    ((s * (a + 1)) >> 8) as u8 + ((d * (256 - a)) >> 8) as u8
}

/// Draws one reference line and counts the channel values that differ from Chromium's.
fn differences(
    reference: &Reference,
    line: &Line,
    raster: &Rasteriser,
    face: FaceId,
    cmap: &skrifa::charmap::Charmap<'_>,
) -> Vec<String> {
    let scale = reference.scale;
    let height = (24.0 * scale) as i32;
    let top = (line.top * scale) as i32;
    let width = reference.width;
    let mut canvas = vec![line.background; (width * height) as usize];
    let table = zgui_wgsl::text_gamma::tables()[zgui_wgsl::text_gamma::luminance_index(line.color)];
    for &(ch, x) in &line.glyphs {
        let glyph = cmap.map(ch).expect("the face covers the line").to_u32() as u16;
        let position = zgui_text::PenPosition::of(x * scale);
        let key = GlyphKey::new(
            face,
            glyph,
            line.size * scale,
            position.offset(),
            RasterStyle::Grayscale,
        )
        .for_scale(scale);
        let image = raster.raster(&key).expect("an outline glyph");
        let left = position.pen() as i32 + image.placement.x.0 as i32 - reference.crop_left;
        let row = line.baseline - image.placement.y.0 as i32;
        for y in 0..image.size.height as i32 {
            for x in 0..image.size.width as i32 {
                let (cx, cy) = (left + x, row + y);
                if cx < 0 || cx >= width || cy < 0 || cy >= height {
                    continue;
                }
                let coverage =
                    table[usize::from(image.bytes[(y * image.size.width as i32 + x) as usize])];
                let pixel = &mut canvas[(cy * width + cx) as usize];
                for (value, &color) in pixel.iter_mut().zip(&line.color) {
                    *value = blit(color, *value, coverage);
                }
            }
        }
    }
    let mut wrong = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let ours = canvas[(y * width + x) as usize];
            let theirs = reference.pixels[((top + y) * width + x) as usize];
            if ours != theirs {
                wrong.push(format!("({x}, {y}): {ours:?} against {theirs:?}"));
            }
        }
    }
    wrong
}

fn check(name: &str) {
    let reference = reference(name);
    let (fonts, face, bytes) = noto();
    let font = skrifa::FontRef::new(&bytes).expect("a face");
    let cmap = font.charmap();
    let raster = Rasteriser::new(fonts);
    for (index, line) in reference.lines.iter().enumerate() {
        let wrong = differences(&reference, line, &raster, face, &cmap);
        assert!(
            wrong.is_empty(),
            "{name}, line {index}: {} pixels differ from Chromium's, first {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(8)]
        );
    }
}

/// At one device pixel per CSS pixel the outlines are hinted, lightly, as Chromium hints them.
#[test]
fn hinted_glyphs_match_chromium() {
    check("noto-1x");
}

/// At two device pixels per CSS pixel the outlines are drawn as designed, as Chromium draws them.
#[test]
fn unhinted_glyphs_match_chromium() {
    check("noto-2x");
}
