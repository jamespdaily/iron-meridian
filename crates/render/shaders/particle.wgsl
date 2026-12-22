//!use lighting
// Smoke, fire, sparks and tracers: soft shapes that face the camera. Colours
// come out multiplied by how opaque they are, so one blend does for smoke
// (which hides) and fire (which adds).

@group(0) @binding(6) var depth: texture_depth_2d;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    // -1 to 1 across the shape.
    @location(1) uv: vec2<f32>,
    // Which way the shape's right and up point.
    @location(2) @interpolate(flat) right: vec3<f32>,
    @location(3) @interpolate(flat) up: vec3<f32>,
    @location(4) @interpolate(flat) color: vec4<f32>,
    // x: heat; y: age; z: seed; w: 1 for a glow.
    @location(5) @interpolate(flat) look: vec4<f32>,
    // Sunlight reaching its middle, and light from everywhere else.
    @location(6) @interpolate(flat) sun: vec3<f32>,
    @location(7) @interpolate(flat) around: vec3<f32>,
    // Metres over which it fades where it meets something solid.
    @location(8) @interpolate(flat) softness: f32,
}

@vertex
fn vs_main(
    @builtin(vertex_index) index: u32,
    @location(0) place: vec4<f32>,
    @location(1) reach: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) look: vec4<f32>,
) -> VertexOut {
    let corner = vec2<f32>(
        select(-1.0, 1.0, index == 1u || index == 2u || index == 4u),
        select(-1.0, 1.0, index == 2u || index == 4u || index == 5u),
    );
    let radius = place.w;
    let to_eye = normalize(frame.camera_pos.xyz - place.xyz);
    let stretch = length(reach.xyz);
    var right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_eye));
    var up = cross(to_eye, right);
    var half = vec2<f32>(radius);
    if stretch > 0.0 {
        right = reach.xyz / stretch;
        up = normalize(cross(to_eye, right) + vec3<f32>(0.0, 1e-5, 0.0));
        half.x += stretch;
    } else {
        let c = cos(reach.w);
        let s = sin(reach.w);
        let turned = right * c + up * s;
        up = up * c - right * s;
        right = turned;
    }

    var out: VertexOut;
    out.world = place.xyz + right * corner.x * half.x + up * corner.y * half.y;
    out.clip = frame.view_proj * vec4<f32>(out.world, 1.0);
    out.uv = corner;
    out.right = right;
    out.up = up;
    out.color = color;
    out.look = look;
    out.softness = clamp(radius * 0.6, 0.05, 1.5);
    if look.w < 0.5 {
        // One answer for the whole puff keeps thousands of them cheap.
        let reaching = sun_visibility(place.xyz, vec3<f32>(0.0, 1.0, 0.0)) * cloud_light(place.xyz);
        out.sun = SUN_COLOR * (SUN_STRENGTH * reaching);
        out.around = vec3<f32>(0.24, 0.25, 0.28) + light_around(place.xyz) * 0.3;
    }
    return out;
}

// What burning soot gives off, from cold (0) to white hot (1).
fn fire(heat: f32) -> vec3<f32> {
    let h = clamp(heat, 0.0, 1.0);
    return vec3<f32>(18.0 * h * h, 7.5 * h * h * h, 2.6 * h * h * h * h * h);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Fade out against solid things, and vanish behind them.
    let pixel = in.clip.xy;
    let d = max(textureLoad(depth, vec2<i32>(pixel), 0), 1e-6);
    let ndc = vec2<f32>(pixel.x / frame.screen.x * 2.0 - 1.0, 1.0 - pixel.y / frame.screen.y * 2.0);
    let h = frame.inv_view_proj_relative * vec4<f32>(ndc, d, 1.0);
    let gap = length(h.xyz / h.w) - length(in.world - frame.camera_pos.xyz);
    let clear = clamp(gap / in.softness, 0.0, 1.0);

    let r = length(in.uv);
    if in.look.w > 0.5 {
        let core = max(1.0 - r * r, 0.0);
        let a = core * core * clear;
        return vec4<f32>(in.color.rgb * in.look.x * a, in.color.a * a);
    }

    // A ball with a ragged edge that frays with age.
    let footprint = length(fwidth(in.uv));
    let drift = vec2<f32>(in.look.z * 91.7, in.look.z * 53.1 - in.look.y * 0.6);
    let n = fbm(in.uv * 1.7 + drift, footprint * 1.7);
    let body = 1.0 - r + (n - 0.5) * 1.5 - in.look.y * 0.18;
    let a = smoothstep(0.0, 0.45, body) * smoothstep(1.0, 0.8, r) * clear;
    let opacity = in.color.a * a;

    let bulge = sqrt(max(1.0 - r * r, 0.0));
    let to_eye = cross(in.right, in.up);
    let normal = normalize(in.right * (in.uv.x + (n - 0.5)) + in.up * (in.uv.y + (n - 0.5)) + to_eye * bulge);
    // Light gets into smoke and comes out all round, so it wraps past the edge of day.
    let wrapped = clamp(dot(normal, frame.sun_dir.xyz) * 0.6 + 0.4, 0.0, 1.0);
    let lit = in.color.rgb * (in.sun * wrapped / PI + in.around * (0.7 + 0.3 * normal.y));
    let burning = fire(in.look.x * (0.35 + 1.1 * clamp(body, 0.0, 1.0)));
    return vec4<f32>(apply_haze(lit, in.world) * opacity + burning * a * min(in.color.a * 1.5, 1.0), opacity);
}
