//!use lighting
// Figures: textured models moved by bones.

struct VertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // w: which side of the normal and tangent the texture's v axis is on.
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    // Position on the model itself, so grain stays put as it moves.
    @location(4) local: vec3<f32>,
    @location(5) @interpolate(flat) team: vec3<f32>,
    @location(6) @interpolate(flat) tint: vec4<f32>,
    @location(7) @interpolate(flat) seed: f32,
}

struct Push {
    cascade: vec4<u32>,
}

var<immediate> push: Push;

// Three rows for each bone of each figure.
@group(0) @binding(7) var<storage, read> bones: array<vec4<f32>>;

@group(1) @binding(0) var color_map: texture_2d<f32>;
@group(1) @binding(1) var normal_map: texture_2d<f32>;
@group(1) @binding(2) var surface_map: texture_2d<f32>;
@group(1) @binding(3) var detail_sampler: sampler;

// The brightness that stands for the owner's own colour in `color_map`.
const TEAM_PAINT = 0.21;
// How much brighter than white paint a lamp is.
const GLOW = 2.5;

// The rows of the transform a corner moves with: its bones', mixed.
fn moved_by(first: u32, which: vec4<u32>, weights: vec4<f32>) -> mat3x4<f32> {
    var rows = mat3x4<f32>();
    for (var i = 0; i < 4; i++) {
        let at = (first + which[i]) * 3u;
        rows += mat3x4<f32>(bones[at], bones[at + 1u], bones[at + 2u]) * weights[i];
    }
    return rows;
}

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) which: vec4<u32>,
    @location(2) weights: vec4<f32>,
    @location(3) slide: vec4<f32>,
    @location(4) normal: vec4<f32>,
    @location(5) tangent: vec4<f32>,
    @location(6) uv: vec2<f32>,
    @location(7) slide_normal: vec4<f32>,
    // The instance: its owner's colour and how far its tracks are on the way to
    // the next link, its first bone, a tint, and a seed.
    @location(8) team: vec4<f32>,
    @location(9) first_bone: u32,
    @location(10) tint: vec4<f32>,
    @location(11) seed: f32,
) -> VertexOut {
    let m = moved_by(first_bone, which, weights);
    let world = vec4<f32>(position + slide.xyz * team.w, 1.0) * m;
    let facing = mix(normal.xyz, slide_normal.xyz, team.w);
    var out: VertexOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = vec4<f32>(facing, 0.0) * m;
    out.tangent = vec4<f32>(vec4<f32>(tangent.xyz, 0.0) * m, tangent.w);
    out.uv = uv;
    out.local = position;
    out.team = team.rgb;
    out.tint = tint;
    out.seed = seed;
    return out;
}

@vertex
fn vs_shadow(
    @location(0) position: vec3<f32>,
    @location(1) which: vec4<u32>,
    @location(2) weights: vec4<f32>,
    @location(3) slide: vec4<f32>,
    @location(8) team: vec4<f32>,
    @location(9) first_bone: u32,
) -> @builtin(position) vec4<f32> {
    let m = moved_by(first_bone, which, weights);
    let world = vec4<f32>(position + slide.xyz * team.w, 1.0) * m;
    return frame.cascades[push.cascade.x] * vec4<f32>(world, 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let paint = textureSample(color_map, detail_sampler, in.uv);
    let bumps = textureSample(normal_map, detail_sampler, in.uv);
    let stuff = textureSample(surface_map, detail_sampler, in.uv);

    let smooth_normal = normalize(in.normal);
    let t = normalize(in.tangent.xyz - smooth_normal * dot(smooth_normal, in.tangent.xyz));
    let b = cross(smooth_normal, t) * sign(in.tangent.w);
    let xy = bumps.xy * 2.0 - 1.0;
    let z = sqrt(max(1.0 - dot(xy, xy), 0.01));
    let n = normalize(t * xy.x + b * xy.y + smooth_normal * z);

    // Finer than the texture goes, and different on every copy: grain, and
    // some more of the road.
    let footprint = max(length(dpdx(in.local)), length(dpdy(in.local)));
    let at = in.local.xz + in.local.yy * vec2<f32>(0.71, -0.53) + in.seed * 37.0;
    let grain = fbm(at * 45.0, footprint * 45.0);
    let patches = fbm(at * 1.6, footprint * 1.6);
    var albedo = paint.rgb * mix(vec3<f32>(1.0), in.team / TEAM_PAINT, paint.a) * mix(0.9, 1.1, grain);
    let dust = smoothstep(0.5, 0.8, patches) * 0.35 * smoothstep(0.2, 0.8, n.y * 0.5 + 0.5);
    albedo = mix(albedo, vec3<f32>(0.16, 0.125, 0.085), dust);
    let roughness = clamp(stuff.g + (grain - 0.5) * 0.16 + dust * 0.4, 0.08, 1.0);
    let metallic = stuff.b * (1.0 - dust);

    albedo = mix(albedo, in.tint.rgb, in.tint.a);
    let v = normalize(frame.camera_pos.xyz - in.world);
    let rim = pow(clamp(1.0 - dot(n, v), 0.0, 1.0), 3.0);
    // Soot puts lamps out.
    let lit = paint.rgb * bumps.b * GLOW * max(1.0 - 1.25 * in.tint.a, 0.0);
    let emissive = lit + in.tint.rgb * in.tint.a * (0.25 + rim);
    let surface = Surface(albedo, n, roughness, metallic, emissive, stuff.r);
    return vec4<f32>(light(surface, in.world, smooth_normal, in.clip), 1.0);
}
