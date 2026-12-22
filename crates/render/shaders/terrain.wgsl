//!use lighting
// Heightfield terrain. The ground material is worked out per pixel: dry grass
// and bare earth on the flat, bedded rock where it is steep.

struct VertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

struct Push {
    cascade: vec4<u32>,
}

var<immediate> push: Push;

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> VertexOut {
    return VertexOut(frame.view_proj * vec4<f32>(position, 1.0), position, normal);
}

@vertex
fn vs_shadow(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return frame.cascades[push.cascade.x] * vec4<f32>(position, 1.0);
}

// Small bumps in the ground, metres.
fn ground_height(p: vec2<f32>, footprint: f32) -> f32 {
    return fbm(p * 0.9, footprint * 0.9) * 0.55 + fbm(p * 5.0, footprint * 5.0) * 0.07;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let p = in.world.xz;
    let footprint = max(length(dpdx(in.world)), length(dpdy(in.world)));

    // Broad patches decide what grows where; fine noise breaks up their edges.
    let broad = fbm(p / 38.0, footprint / 38.0);
    let fine = fbm(p * 0.7, footprint * 0.7);
    let grain = fbm(p * 6.0, footprint * 6.0);

    let dry_grass = mix(vec3<f32>(0.088, 0.078, 0.040), vec3<f32>(0.145, 0.122, 0.066), fine);
    let green_grass = mix(vec3<f32>(0.046, 0.053, 0.026), vec3<f32>(0.078, 0.083, 0.040), fine);
    let earth = mix(vec3<f32>(0.062, 0.046, 0.034), vec3<f32>(0.122, 0.093, 0.067), grain);
    let grass = mix(green_grass, dry_grass, smoothstep(0.42, 0.62, broad + (fine - 0.5) * 0.35));
    let bare = smoothstep(0.47, 0.66, fbm(p / 13.0 + 40.0, footprint / 13.0) + (grain - 0.5) * 0.4) * 0.9;
    var albedo = mix(grass * (0.7 + 0.6 * grain), earth, bare);
    var roughness = 0.95;

    // Rock in beds a metre or so thick, bent a little so they don't look ruled.
    let bend = (fbm(p / 9.0, footprint / 9.0) - 0.5) * 3.0;
    let along = in.world.x * 0.8 + in.world.z * 0.6;
    let bed = fbm(vec2<f32>((in.world.y + bend) * 1.6, along * 0.12), footprint * 1.6);
    let crack = fbm(vec2<f32>(along * 0.9, in.world.y * 1.4), footprint * 1.4);
    let rock = mix(vec3<f32>(0.060, 0.054, 0.048), vec3<f32>(0.185, 0.162, 0.135), clamp(bed * 0.75 + crack * 0.3, 0.0, 1.0));
    let steep = smoothstep(0.90, 0.78, n.y + (fine - 0.5) * 0.14);
    albedo = mix(albedo, rock, steep);
    roughness = mix(roughness, 0.8, steep);

    // What the war has done to it: soot, and earth churned up by tracks.
    let marks = textureSampleLevel(ground_marks, linear_sampler, p * frame.map.x, 0.0).rg;
    let churned = clamp(marks.g * (0.6 + 0.8 * grain), 0.0, 1.0) * (1.0 - steep);
    albedo = mix(albedo, earth * 0.55, churned * 0.85);
    let burnt = smoothstep(0.08, 0.75, marks.r * (0.55 + 0.9 * grain));
    albedo = mix(albedo, vec3<f32>(0.012, 0.0105, 0.0095), burnt * 0.92);

    // Tilt the normal by the slope of the bumps, measured a pixel or so apart.
    let e = max(footprint, 0.04);
    let here = ground_height(p, footprint);
    let slope = vec2<f32>(
        ground_height(p + vec2<f32>(e, 0.0), footprint) - here,
        ground_height(p + vec2<f32>(0.0, e), footprint) - here,
    ) / e;
    // Tracks press ruts into the ground.
    let rut = vec2<f32>(
        textureSampleLevel(ground_marks, linear_sampler, (p + vec2<f32>(0.14, 0.0)) * frame.map.x, 0.0).g - marks.g,
        textureSampleLevel(ground_marks, linear_sampler, (p + vec2<f32>(0.0, 0.14)) * frame.map.x, 0.0).g - marks.g,
    ) * -0.55;
    let rock_slope = vec3<f32>(crack - 0.5, (bed - 0.5) * 1.6, 0.5 - crack) * 0.7;
    let bumped = normalize(n - vec3<f32>(slope.x + rut.x, 0.0, slope.y + rut.y) * (1.0 - steep) + rock_slope * steep);

    let surface = Surface(albedo, bumped, roughness, 0.0, vec3<f32>(0.0), 1.0);
    return vec4<f32>(light(surface, in.world, n, in.clip), 1.0);
}
