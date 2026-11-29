// DERIVED-FROM: the GPUI project, crates/gpui_wgpu/src/shaders_subpixel.wgsl (Apache-2.0)
// The dual-source blend formulation — colour on one output and per-channel coverage on the other,
// so the blend factor is the coverage itself — and the display-order swap are adapted from that
// work, which is licensed under the Apache License, Version 2.0, and have been modified: the
// coverage correction is shared with the single-channel pipeline and the clip is a chain evaluated
// by the shared coverage function.

@group(1) @binding(0) var sprites: texture_2d<u32>;

/// One `Sprite`, which the arena pads to 5 texels.
fn load_sprite(slot: u32) -> Sprite {
    let base = slot * 5u;
    let t0 = textureLoad(sprites, table_texel(base + 0u), 0);
    let t1 = textureLoad(sprites, table_texel(base + 1u), 0);
    let t2 = textureLoad(sprites, table_texel(base + 2u), 0);
    let t3 = textureLoad(sprites, table_texel(base + 3u), 0);
    let t4 = textureLoad(sprites, table_texel(base + 4u), 0);
    return Sprite(
        t0.x,
        t0.y,
        Bounds(bitcast<f32>(t0.z), bitcast<f32>(t0.w), bitcast<f32>(t1.x), bitcast<f32>(t1.y)),
        Rgba(bitcast<f32>(t1.z), bitcast<f32>(t1.w), bitcast<f32>(t2.x), bitcast<f32>(t2.y)),
        Tile(t2.z, t2.w, TileRect(bitcast<i32>(t3.x), bitcast<i32>(t3.y), bitcast<i32>(t3.z), bitcast<i32>(t3.w))),
        t4.x,
        t4.y,
    );
}

struct SubpixelOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) coverage: vec4<f32>,
}

@vertex
fn vs_subpixel_sprite(
    @builtin(vertex_index) vertex: u32,
    @location(0) slot: u32,
    @location(1) shift: vec2<f32>,
) -> SpriteVarying {
    let sprite = load_sprite(slot);
    let corner = unit_corner(vertex);
    let local = bounds_origin(sprite.bounds) + corner * bounds_size(sprite.bounds) + shift;
    var out: SpriteVarying;
    out.position = to_clip_position(local, sprite.transform);
    out.v_tile = tile_bounds(sprite.tile);
    out.texel = tile_texel(corner, out.v_tile);
    out.v_color = rgba_of(sprite.color);
    out.v_clip = sprite.clip;
    out.v_flags = sprite.flags;
    return out;
}

@fragment
fn fs_subpixel_sprite(in: SpriteVarying) -> SubpixelOutput {
    let clip = clip_coverage(device_position(in.position.xy), in.v_clip);
    let color = in.v_color;
    let straight = straight_rgb(color);

    var out: SubpixelOutput;
    // The blend is `color + destination * coverage`: the first output is added as it is and the
    // second scales what is there. That is why this pipeline writes no alpha at all and why it is
    // meaningless against a destination that is not opaque. A run landing in a target that is not
    // opaque is emitted as a single-channel sprite instead, before it ever reaches here.
    if (in.v_flags & SPRITE_TEXT) != 0u {
        let a = text_gamma_byte(sample_atlas(in.texel, in.v_tile, 0.0).r, straight);
        if clip >= 1.0 {
            // Skia's opaque A8 blit: s*(a+1)/256 + d*(256-a)/256, each half rounded down
            // (`blit_mask_d32_a8_opaque`). The colour's half is computed here exactly, in bytes;
            // the destination's half is the blend unit's, by the factor that comes closest to it
            // (`zgui_wgsl::text_gamma::blend_factor`).
            let half = (text_channels(straight) * (a + 1u)) >> vec3<u32>(8u);
            let factors = TEXT_BLEND_FACTORS[a];
            // A channel whose half is zero takes the factor whose step is not negative.
            let packed = select(vec3<u32>(factors >> 16u), vec3<u32>(factors & 0xFFFFu), half > vec3<u32>(0u));
            let step = vec3<i32>((packed >> vec3<u32>(8u)) & vec3<u32>(3u)) - vec3<i32>(1);
            out.color = vec4<f32>(vec3<f32>(vec3<i32>(half) + step) / 255.0, 1.0);
            out.coverage = vec4<f32>(vec3<f32>(packed & vec3<u32>(0xFFu)) / 255.0, 1.0);
        } else {
            let coverage = f32(a) / 255.0 * clip;
            out.color = vec4<f32>(straight * coverage, 1.0);
            out.coverage = vec4<f32>(vec3<f32>(1.0 - coverage), 1.0);
        }
        return out;
    }
    var sample = sample_atlas(in.texel, in.v_tile, 0.0).rgb;
    if globals.text.z != 0.0 {
        // The display's subpixels run the other way round, so the coverage does too.
        sample = sample.bgr;
    }
    let coverage = correct_coverage3(sample, straight, globals.text.y) * clip * color.a;
    out.color = vec4<f32>(straight * coverage, 1.0);
    out.coverage = vec4<f32>(vec3<f32>(1.0) - coverage, 1.0);
    return out;
}
