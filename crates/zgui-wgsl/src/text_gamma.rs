// DERIVED-FROM: Skia (chrome/m146), src/core/SkMaskGamma.{h,cpp}, SkScalerContext.cpp (BSD-3-Clause)
// Copyright 2012 Google Inc.
// Distributed under the BSD 3-Clause License, reproduced in NOTICE.
// Modified: the tables are formatted as a WGSL constant rather than kept in memory.
//! The correction a browser applies to a glyph's coverage before blending it, as a shader table.
//!
//! Chromium draws a grayscale glyph by blending its colour into the destination by the glyph's
//! coverage, with the coverage first looked up in one of eight tables chosen by the luminance of the
//! text colour (`SkScalerContext::GetMaskPreBlend`, `SkMaskGamma::preBlend`). The tables thin a
//! light glyph on a dark background and thicken a dark one on a light background, by assuming the
//! destination is the perceptual inverse of the text colour. On Linux the tables are built with
//! Skia's default contrast and gamma, `SK_GAMMA_CONTRAST` 0.2 and `SK_GAMMA_EXPONENT` 1.2, both
//! quantised the way `SkScalerContextRec` stores them: 51/255 and 76/64.
//!
//! The arithmetic is single precision and in Skia's order, so each entry is the byte Skia computes.

/// The contrast the tables are built with: `SK_GAMMA_CONTRAST` as an 8-bit fraction of 255.
pub const CONTRAST: f32 = 51.0 / 255.0;

/// The gamma the tables are built with: `SK_GAMMA_EXPONENT` in 6 fractional bits.
pub const GAMMA: f32 = 76.0 / 64.0;

/// How many tables there are: one per 3-bit luminance.
pub const TABLES: usize = 8;

/// `apply_contrast`.
fn apply_contrast(srca: f32, contrast: f32) -> f32 {
    srca + ((1.0 - srca) * contrast * srca)
}

/// `sk_float_round2int`.
fn round(value: f32) -> u8 {
    (value + 0.5).floor() as u8
}

/// `sk_t_scale255<3>`: a 3-bit value spread over eight bits.
pub fn scale255(value: u8) -> u8 {
    (value << 5) | (value << 2) | (value >> 1)
}

/// `SkTMaskGamma_build_correcting_lut` for a text colour of luminance `src_i`.
fn correcting_table(src_i: u8, contrast: f32, gamma: f32) -> [u8; 256] {
    let mut table = [0u8; 256];
    let src = f32::from(src_i) / 255.0;
    let lin_src = src.powf(gamma);
    let dst = 1.0 - src;
    let lin_dst = dst.powf(gamma);
    let adjusted = contrast * lin_dst;
    let mut ii = 0.0f32;
    if (src - dst).abs() < 1.0 / 256.0 {
        for entry in &mut table {
            let srca = apply_contrast(ii / 255.0, adjusted);
            *entry = round(255.0 * srca);
            ii += 1.0;
        }
    } else {
        for entry in &mut table {
            let srca = apply_contrast(ii / 255.0, adjusted);
            let dsta = 1.0 - srca;
            let lin_out = lin_src * srca + dsta * lin_dst;
            let out = lin_out.powf(1.0 / gamma);
            let result = (out - dst) / (src - dst);
            *entry = round(255.0 * result);
            ii += 1.0;
        }
    }
    table
}

/// The eight tables, indexed by [`luminance_index`].
///
/// ```
/// let tables = zgui_wgsl::text_gamma::tables();
/// // Full coverage stays full and no coverage stays none, whatever the colour.
/// assert!(tables.iter().all(|table| table[0] == 0 && table[255] == 255));
/// ```
pub fn tables() -> [[u8; 256]; TABLES] {
    let mut tables = [[0u8; 256]; TABLES];
    for (index, table) in tables.iter_mut().enumerate() {
        *table = correcting_table(scale255(index as u8), CONTRAST, GAMMA);
    }
    tables
}

/// The table a text colour's coverage is corrected through, from its 8-bit sRGB channels.
///
/// Each channel is first reduced to three bits (`SkMaskGamma::CanonicalColor`), the luminance is
/// taken of that (`SkComputeLuminance`), and the luminance is reduced to three bits again.
///
/// ```
/// use zgui_wgsl::text_gamma::luminance_index;
///
/// assert_eq!(luminance_index([0, 0, 0]), 0);
/// assert_eq!(luminance_index([255, 255, 255]), 7);
/// assert_eq!(luminance_index([243, 243, 243]), 7);
/// ```
pub fn luminance_index(rgb: [u8; 3]) -> usize {
    let [r, g, b] = rgb.map(|channel| u32::from(scale255(channel >> 5)));
    let luminance = (r * 54 + g * 183 + b * 19) >> 8;
    let canonical = scale255((luminance >> 5) as u8);
    usize::from(canonical >> 5)
}

/// How a blend unit comes closest to Skia's blit of a glyph with corrected coverage `a`.
///
/// Skia blends one channel as `s·(a+1)/256 + d·(256−a)/256` with each half rounded down
/// (`blit_mask_d32_a8_opaque`). A blend unit computes `source + d·factor` and rounds once, and a
/// software one (lavapipe) first rounds both its inputs to bytes. No single pair of byte inputs
/// reproduces the destination's half for every destination byte — the floor of `d·(256−a)/256`
/// steps where `d·m/255` does not, whatever `m` is — so the pair chosen is the one that matches it
/// for the most destination bytes. The source's half is an integer and is reproduced exactly.
///
/// Returns `(m, c)`: the destination factor in 255ths, and the step added to the source's half.
/// With `lowered` false the step is never negative, for a channel whose half is zero: an output is
/// clamped at zero, so it cannot carry a step down.
pub fn blend_factor(a: u8, lowered: bool) -> (u8, i8) {
    let target = |d: u32| (d * (256 - u32::from(a))) >> 8;
    let steps: &[i32] = if lowered { &[-1, 0, 1] } else { &[0, 1] };
    let mut best = (u32::MAX, 0u8, 0i8);
    for m in 0..=255u32 {
        for &c in steps {
            let misses = (0..=255u32)
                .filter(|&d| {
                    let ours = ((d * m) as f64 / 255.0 + 0.5).floor() as i32 + c;
                    ours != target(d) as i32
                })
                .count() as u32;
            if misses < best.0 {
                best = (misses, m as u8, c as i8);
            }
        }
    }
    (best.1, best.2)
}

/// The tables as a WGSL constant: four entries to a word, the lowest byte first.
pub fn wgsl() -> String {
    let tables = tables();
    let mut out = String::from(
        "// Skia's mask-gamma tables (see zgui_wgsl::text_gamma), generated when the module is built.\n",
    );
    out.push_str("const TEXT_GAMMA_TABLES: array<u32, 512> = array<u32, 512>(\n");
    for table in &tables {
        out.push_str("   ");
        for word in table.chunks_exact(4) {
            let packed = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
            out.push_str(&format!(" 0x{packed:08x}u,"));
        }
        out.push('\n');
    }
    out.push_str(");\n");
    // The blend factors, one word per corrected coverage: `m | (c + 1) << 8` for any channel in
    // the low half, and for a channel whose source half is zero in the high half.
    out.push_str("const TEXT_BLEND_FACTORS: array<u32, 256> = array<u32, 256>(\n");
    for row in 0..16u8 {
        out.push_str("   ");
        for column in 0..16u8 {
            let pack = |(m, c): (u8, i8)| u32::from(m) | (((i32::from(c) + 1) as u32) << 8);
            let a = row * 16 + column;
            let packed = pack(blend_factor(a, true)) | (pack(blend_factor(a, false)) << 16);
            out.push_str(&format!(" 0x{packed:08x}u,"));
        }
        out.push('\n');
    }
    out.push_str(");\n");
    out.push_str(LOOKUP);
    out
}

/// The shader side of the tables: the flag a glyph's sprite carries, and the lookup.
const LOOKUP: &str = r"
// The flag that marks a sprite's coverage as a glyph's (`MonoSprite::TEXT`).
const SPRITE_TEXT: u32 = 1u;

// The 8-bit channels of a colour, as the browser holds it.
fn text_channels(color: vec3<f32>) -> vec3<u32> {
    return vec3<u32>(round(saturate(color) * 255.0));
}

// A glyph's coverage byte corrected for its colour, the way a browser corrects it: the colour's
// 8-bit channels pick one of Skia's eight mask-gamma tables by luminance (zgui_wgsl::text_gamma),
// and the coverage byte is looked up in it.
fn text_gamma_byte(sample: f32, color: vec3<f32>) -> u32 {
    let top = text_channels(color) >> vec3<u32>(5u);
    let canonical = (top << vec3<u32>(5u)) | (top << vec3<u32>(2u)) | (top >> vec3<u32>(1u));
    let luminance = (canonical.r * 54u + canonical.g * 183u + canonical.b * 19u) >> 8u;
    let table = luminance >> 5u;
    let coverage = u32(round(saturate(sample) * 255.0));
    let word = TEXT_GAMMA_TABLES[table * 64u + coverage / 4u];
    return (word >> ((coverage % 4u) * 8u)) & 0xFFu;
}

// The same, as a fraction.
fn text_gamma(sample: f32, color: vec3<f32>) -> f32 {
    return f32(text_gamma_byte(sample, color)) / 255.0;
}
";

#[cfg(test)]
mod tests {
    use super::{luminance_index, tables, wgsl};

    /// Entries of the table for CodeTracer's light text, as Skia builds it. The tables as a whole
    /// are checked against Chromium's own pixels by `zgui-text-parley`'s `chromium` test.
    #[test]
    fn a_light_colour_thins_its_partial_coverage() {
        let table = tables()[luminance_index([243, 243, 243])];
        // Gamma alone, contrast tapers to nothing for white text.
        assert_eq!(
            [table[16], table[32], table[64], table[128], table[192]],
            [25, 44, 80, 143, 201]
        );
    }

    #[test]
    fn the_shader_table_holds_every_entry() {
        let text = wgsl();
        // 512 table words and 256 blend-factor words.
        assert_eq!(text.matches("u,").count(), 512 + 256);
    }
}
