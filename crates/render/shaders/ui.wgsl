//!use frame
// The game's UI: shapes, pictures and letters, back to front. Vertices are `Vertex` in im-ui.

@group(0) @binding(1) var pictures: texture_2d<f32>;
@group(0) @binding(2) var letters: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;

// How far from a letter's edge the sheet's field reaches, texels. `SPREAD` in font.rs.
const SPREAD = 6.0;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Linear, multiplied by its opacity.
    @location(1) color: vec4<f32>,
    // 0 for a plain colour, 1 for a picture, 2 for a letter.
    @location(2) @interpolate(flat) kind: f32,
}

@vertex
fn vs_main(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) kind: f32,
) -> Varyings {
    let at = position / frame.screen.xy;
    return Varyings(vec4<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), uv, color, kind);
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    // Sampled whatever the kind: how far apart neighbouring pixels look is only known outside a branch.
    let picture = textureSample(pictures, smooth_sampler, in.uv);
    let field = textureSample(letters, smooth_sampler, in.uv).r;
    let texels = fwidth(in.uv) * vec2<f32>(textureDimensions(letters));
    if in.kind < 0.5 {
        return in.color;
    }
    if in.kind < 1.5 {
        return picture * in.color;
    }
    // Pixels inside the letter's edge, for an edge one pixel soft.
    let inside = (field * 255.0 - 128.0) / 127.0 * SPREAD / max((texels.x + texels.y) * 0.5, 1e-4);
    return in.color * clamp(inside + 0.5, 0.0, 1.0);
}
