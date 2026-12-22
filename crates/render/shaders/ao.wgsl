//!use post
// Ambient occlusion: how much of the sky nearby geometry hides from each pixel.
// Scalable Ambient Obscurance (McGuire et al. 2012) on the resolved depth.

@group(0) @binding(1) var depth: texture_depth_2d;

const SAMPLES = 14;
const RADIUS = 2.6;
const STRENGTH = 1.5;

// Metres from the camera, from a pixel's depth.
fn position(pixel: vec2<i32>) -> vec3<f32> {
    let size = vec2<i32>(frame.screen.xy);
    let p = clamp(pixel, vec2<i32>(0), size - 1);
    // Depth 0 is infinitely far; stop just short so the result stays finite.
    let d = max(textureLoad(depth, p, 0), 1e-6);
    let uv = (vec2<f32>(p) + 0.5) / frame.screen.xy;
    let h = frame.inv_view_proj_relative * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    return h.xyz / h.w;
}

// The step to whichever neighbour lies on the same surface.
fn edge(a: vec3<f32>, here: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    let back = here - a;
    let ahead = b - here;
    return select(ahead, back, dot(back, back) < dot(ahead, ahead));
}

@fragment
fn fs_main(in: ScreenVertex) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.clip.xy);
    let here = position(pixel);
    let dist = length(here);
    if dist > 2000.0 {
        return vec4<f32>(1.0);
    }
    let dx = edge(position(pixel - vec2<i32>(1, 0)), here, position(pixel + vec2<i32>(1, 0)));
    let dy = edge(position(pixel - vec2<i32>(0, 1)), here, position(pixel + vec2<i32>(0, 1)));
    let n = normalize(cross(dy, dx));

    let radius_pixels = min(RADIUS * frame.screen.z / dist, 160.0);
    // Sixteen spiral turns in a 4 × 4 pattern, which the blur pass averages out.
    let turn = f32((pixel.x & 3) * 4 + (pixel.y & 3)) * (6.2831853 / 16.0) + f32((pixel.x + pixel.y) & 1) * 0.4;
    let bias = 0.02 + dist * 0.0006;
    var sum = 0.0;
    for (var i = 0; i < SAMPLES; i++) {
        let r = (f32(i) + 0.5) / f32(SAMPLES);
        let angle = f32(i) * 2.3999632 + turn;
        let offset = vec2<f32>(cos(angle), sin(angle)) * r * radius_pixels;
        let v = position(pixel + vec2<i32>(round(offset))) - here;
        let near = max(RADIUS * RADIUS - dot(v, v), 0.0);
        sum += near * near * near * max((dot(v, n) - bias) / (dot(v, v) + 0.01), 0.0);
    }
    let visible = 1.0 - sum * STRENGTH * 5.0 / (pow(RADIUS, 6.0) * f32(SAMPLES));
    return vec4<f32>(clamp(visible, 0.0, 1.0));
}
