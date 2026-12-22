//!use lighting
// Units, buildings and props: instanced models in painted, weathered metal.

struct VertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Position and normal on the model itself, so weathering stays put as it moves.
    @location(2) local: vec3<f32>,
    @location(3) local_normal: vec3<f32>,
    @location(4) color: vec3<f32>,
    // x: roughness; y: metallic; z: glow; w: edge wear, below 0 for things
    // that never get dirty.
    @location(5) surface: vec4<f32>,
    // Distance along a track, negative where there is none.
    @location(6) tread: f32,
    @location(7) @interpolate(flat) tint: vec4<f32>,
    // Tells copies apart, so no two wear alike.
    @location(8) @interpolate(flat) seed: f32,
}

struct Push {
    cascade: vec4<u32>,
}

var<immediate> push: Push;

fn place(p: vec4<f32>, r0: vec4<f32>, r1: vec4<f32>, r2: vec4<f32>) -> vec3<f32> {
    return vec3<f32>(dot(r0, p), dot(r1, p), dot(r2, p));
}

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // rgb: paint; a: how much of the owner's colour replaces it.
    @location(2) color: vec4<f32>,
    @location(3) surface: vec4<f32>,
    @location(4) tread: f32,
    // The instance: three rows of its transform, its owner's colour and how far
    // its tracks have run, a tint, and a seed.
    @location(5) r0: vec4<f32>,
    @location(6) r1: vec4<f32>,
    @location(7) r2: vec4<f32>,
    @location(8) team: vec4<f32>,
    @location(9) tint: vec4<f32>,
    @location(10) seed: f32,
) -> VertexOut {
    let world = place(vec4<f32>(position, 1.0), r0, r1, r2);
    var out: VertexOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = place(vec4<f32>(normal, 0.0), r0, r1, r2);
    out.local = position;
    out.local_normal = normal;
    out.color = mix(color.rgb, team.rgb, color.a);
    out.surface = surface;
    // Offset so a running track never reads as "no track".
    out.tread = select(-1.0, tread + 1.0 + fract(team.w / 0.18) * 0.18, tread >= 0.0);
    out.tint = tint;
    out.seed = seed;
    return out;
}

@vertex
fn vs_shadow(
    @location(0) position: vec3<f32>,
    @location(5) r0: vec4<f32>,
    @location(6) r1: vec4<f32>,
    @location(7) r2: vec4<f32>,
) -> @builtin(position) vec4<f32> {
    return frame.cascades[push.cascade.x] * vec4<f32>(place(vec4<f32>(position, 1.0), r0, r1, r2), 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let footprint = max(length(dpdx(in.local)), length(dpdy(in.local)));

    // Lay the noise flat on whichever way the surface mostly faces.
    let facing = abs(in.local_normal);
    var uv = in.local.xy;
    if facing.x > max(facing.y, facing.z) {
        uv = in.local.zy;
    } else if facing.y > facing.z {
        uv = in.local.xz;
    }
    uv += in.seed * 37.0;
    let grime = fbm(uv * 1.3, footprint * 1.3);
    let grain = fbm(uv * 9.0, footprint * 9.0);

    var albedo = in.color;
    var roughness = in.surface.x;
    var metallic = in.surface.y;

    if in.surface.w >= 0.0 {
        // Dirt settles in patches, thickest near the ground; walls streak downwards.
        let low = 1.0 - smoothstep(0.1, 1.1, in.local.y);
        let streak = fbm(vec2<f32>(uv.x * 3.0, uv.y * 0.35), footprint * 3.0);
        let vertical = 1.0 - facing.y;
        albedo *= mix(0.72, 1.18, grain) * (1.0 - 0.35 * vertical * smoothstep(0.5, 0.75, streak));
        let dirt = clamp(smoothstep(0.45, 0.75, grime) * 0.45 + low * (0.25 + 0.5 * grain), 0.0, 0.8);
        albedo = mix(albedo, vec3<f32>(0.085, 0.066, 0.048), dirt);
        metallic *= 1.0 - dirt;
        roughness = clamp(mix(roughness, 0.92, dirt) + (grain - 0.5) * 0.25, 0.08, 1.0);

        // Paint chips to steel along edges and a little everywhere.
        let fine = fbm(uv * 31.0, footprint * 31.0);
        let chip = smoothstep(0.55, 0.66, in.surface.w * 0.13 + fine * 0.5 + grain * 0.35);
        let bare = chip * step(0.001, in.surface.w);
        albedo = mix(albedo, vec3<f32>(0.27, 0.255, 0.235), bare);
        metallic = mix(metallic, 1.0, bare);
        roughness = mix(roughness, 0.5, bare);
    }
    if in.tread >= 0.0 {
        // Track links: a dark gap, then a raised bar.
        let link = fract(in.tread / 0.18);
        let shown = 1.0 - smoothstep(0.05, 0.12, footprint);
        let gap = 1.0 - smoothstep(0.10, 0.2, link) * smoothstep(0.98, 0.88, link);
        albedo *= mix(1.0, mix(1.35, 0.25, gap), shown);
    }

    albedo = mix(albedo, in.tint.rgb, in.tint.a);
    let v = normalize(frame.camera_pos.xyz - in.world);
    let rim = pow(clamp(1.0 - dot(n, v), 0.0, 1.0), 3.0);
    // Soot puts lamps and windows out.
    let emissive = in.color * in.surface.z * max(1.0 - 1.25 * in.tint.a, 0.0) + in.tint.rgb * in.tint.a * (0.25 + rim);
    let surface = Surface(albedo, n, roughness, metallic, emissive, 1.0);
    return vec4<f32>(light(surface, in.world, n, in.clip), 1.0);
}
