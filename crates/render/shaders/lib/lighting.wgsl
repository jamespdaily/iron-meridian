//!use frame
//!use sky
//!use noise
// Physically based lighting shared by every solid surface.

@group(0) @binding(1) var shadow_atlas: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var ambient_occlusion: texture_2d<f32>;

// Scorches (red) and vehicle tracks (green), over the whole map.
@group(0) @binding(4) var ground_marks: texture_2d<f32>;
@group(0) @binding(5) var linear_sampler: sampler;

struct Surface {
    // Linear RGB; for metals, the colour they reflect.
    albedo: vec3<f32>,
    normal: vec3<f32>,
    // 0 mirror to 1 chalk.
    roughness: f32,
    // 0 or 1; between only where the two blend.
    metallic: f32,
    // Light it gives off itself.
    emissive: vec3<f32>,
    // How much of the sky its own folds and corners let in, 0 to 1.
    openness: f32,
}

const PI = 3.14159265;

// How much sun reaches a point: 0 in shadow, 1 in the open.
fn sun_visibility(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    for (var i = 0; i < 4; i++) {
        // Stepping off the surface stops it shadowing itself.
        let texel = frame.cascade_texel[i];
        let p = (frame.cascades[i] * vec4<f32>(world + normal * texel * 1.6, 1.0)).xyz;
        // The margin keeps the filter below inside this cascade's tile.
        if max(abs(p.x), abs(p.y)) > 0.99 || p.z < 0.0 || p.z > 1.0 {
            continue;
        }
        let tile = vec2<f32>(f32(i & 1), f32(i >> 1u));
        let uv = (vec2<f32>(p.x, -p.y) * 0.5 + 0.5 + tile) * 0.5;
        let step = 1.0 / vec2<f32>(textureDimensions(shadow_atlas));
        var lit = 0.0;
        for (var y = -1.5; y < 2.0; y += 1.0) {
            for (var x = -1.5; x < 2.0; x += 1.0) {
                lit += textureSampleCompareLevel(shadow_atlas, shadow_sampler, uv + vec2<f32>(x, y) * step, p.z);
            }
        }
        return lit / 16.0;
    }
    return 1.0;
}

// Broken cloud drifting over the map: 1 in the open, less under a cloud.
fn cloud_light(world: vec3<f32>) -> f32 {
    let on_ground = world.xz - frame.sun_dir.xz * (world.y / frame.sun_dir.y);
    let cover = fbm(on_ground / 130.0 + frame.screen.w * vec2<f32>(0.012, 0.005), 0.0);
    return mix(1.0, 0.35, smoothstep(0.5, 0.68, cover));
}

// How much of a point light is left `d2` metres (squared) away: the inverse
// square, brought smoothly to nothing at its radius.
fn light_falloff(d2: f32, radius: f32) -> f32 {
    let x = d2 / (radius * radius);
    let window = clamp(1.0 - x * x, 0.0, 1.0);
    return window * window / (d2 + 1.0);
}

// Light from every point light at `world`, whichever way it comes.
fn light_around(world: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < i32(frame.sun_dir.w); i++) {
        let to = frame.lights[i].position - world;
        sum += frame.lights[i].color * light_falloff(dot(to, to), frame.lights[i].radius);
    }
    return sum;
}

// Schlick's, but a rough surface shades itself at a glancing angle, or soil
// would shine like water towards a low sun.
fn fresnel(f0: vec3<f32>, roughness: f32, cos_theta: f32) -> vec3<f32> {
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * pow(max(1.0 - cos_theta, 0.0), 5.0);
}

// How much sky light a surface in a corner shows, given what share of the sky
// it sees: more than that share, because its neighbours pass light on
// (Jimenez's fit).
fn passed_on(open: f32, albedo: vec3<f32>) -> vec3<f32> {
    let a = 2.0404 * albedo - 0.3324;
    let b = -4.7951 * albedo + 0.6417;
    let c = 2.7552 * albedo + 0.6903;
    return max(vec3<f32>(open), ((open * a + b) * open + c) * open);
}

// Light leaving `s` towards the camera. `pixel` is the fragment's position on screen.
fn light(s: Surface, world: vec3<f32>, geometric_normal: vec3<f32>, pixel: vec4<f32>) -> vec3<f32> {
    let v = normalize(frame.camera_pos.xyz - world);
    let l = frame.sun_dir.xyz;
    let h = normalize(v + l);
    let n_v = max(dot(s.normal, v), 1e-3);
    let n_l = max(dot(s.normal, l), 0.0);
    let n_h = max(dot(s.normal, h), 0.0);
    let f0 = mix(vec3<f32>(0.04), s.albedo, s.metallic);
    let diffuse = s.albedo * (1.0 - s.metallic);

    var color = s.emissive;

    // The sun: GGX distribution, height-correlated Smith visibility, Schlick Fresnel.
    if n_l > 0.0 {
        let a = s.roughness * s.roughness;
        let a2 = a * a;
        let d = n_h * n_h * (a2 - 1.0) + 1.0;
        let distribution = a2 / (PI * d * d);
        let visibility =
            0.5 / (n_l * sqrt(n_v * n_v * (1.0 - a2) + a2) + n_v * sqrt(n_l * n_l * (1.0 - a2) + a2));
        let f = fresnel(f0, s.roughness, max(dot(v, h), 0.0));
        let reflected = diffuse / PI * (1.0 - f) + distribution * visibility * f;
        let reaching = sun_visibility(world, geometric_normal) * cloud_light(world);
        color += reflected * SUN_COLOR * (SUN_STRENGTH * n_l * reaching);
    }

    // Fires and gun flashes. A rough highlight is near enough for something so brief.
    for (var i = 0; i < i32(frame.sun_dir.w); i++) {
        let to = frame.lights[i].position - world;
        let d2 = dot(to, to);
        let facing = max(dot(s.normal, to) / sqrt(d2 + 1e-4), 0.0);
        let strength = facing * light_falloff(d2, frame.lights[i].radius);
        color += (diffuse / PI + f0 * 0.2) * frame.lights[i].color * strength;
    }

    // The sky: diffuse from the hemisphere the surface faces, and a blurred reflection.
    // Both occlusions find the same folds, so the deeper one counts, not both.
    let occlusion = min(textureLoad(ambient_occlusion, vec2<i32>(pixel.xy), 0).r, s.openness);
    // From below comes sunlight off the ground.
    let hemisphere = mix(vec3<f32>(0.40, 0.32, 0.22), vec3<f32>(0.47, 0.53, 0.64), s.normal.y * 0.5 + 0.5);
    color += diffuse * hemisphere * passed_on(occlusion, diffuse);
    let r = reflect(-v, s.normal);
    let blurred = mix(sky_radiance(r), hemisphere, s.roughness);
    // Karis's fit for how much of the environment a rough surface reflects.
    let c = s.roughness * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let e = min(c.x * c.x, exp2(-9.28 * n_v)) * c.x + c.y;
    let scale = vec2<f32>(-1.04, 1.04) * e + c.zw;
    color += blurred * (f0 * scale.x + scale.y) * occlusion;

    return apply_haze(color, world);
}
