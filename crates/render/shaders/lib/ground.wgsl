//!use lighting
// What lies where on the ground, for the ground itself and the grass on it.

@group(1) @binding(0) var turf_color: texture_2d<f32>;
@group(1) @binding(1) var turf_surface: texture_2d<f32>;
@group(1) @binding(2) var mud_color: texture_2d<f32>;
@group(1) @binding(3) var mud_surface: texture_2d<f32>;
@group(1) @binding(4) var gravel_color: texture_2d<f32>;
@group(1) @binding(5) var gravel_surface: texture_2d<f32>;
@group(1) @binding(6) var rock_color: texture_2d<f32>;
@group(1) @binding(7) var rock_surface: texture_2d<f32>;
@group(1) @binding(8) var ground_sampler: sampler;

// How much there is of each material over the turf (0 to 1), and how the turf looks.
struct Cover {
    stony: f32,
    muddy: f32,
    steep: f32,
    // How far the mud's hollows have dried out.
    dry: f32,
    turf_tint: vec3<f32>,
}

// `up` is the ground normal's y, `tracks` how churned up the ground is, and
// `footprint` how many metres a pixel covers.
fn cover(p: vec2<f32>, up: f32, tracks: f32, footprint: f32) -> Cover {
    let broad = fbm(p / 38.0, footprint / 38.0);
    let fine = fbm(p * 0.7, footprint * 0.7) - 0.5;
    var c: Cover;
    // Loose stones gather below cliffs and here and there on the flat.
    let stones = fbm(p / 13.0 + 40.0, footprint / 13.0);
    c.stony = max(smoothstep(0.58, 0.70, stones + fine * 0.3), smoothstep(0.05, 0.12, 1.0 - up + fine * 0.06));
    // Bare earth lies in patches, and wherever tracks have churned it up.
    let level = smoothstep(0.90, 0.97, up);
    let bare = smoothstep(0.50, 0.66, fbm(p / 17.0 - 25.0, footprint / 17.0) + fine * 0.35) * level;
    c.muddy = clamp(max(bare, tracks * (1.2 + 0.8 * fine)), 0.0, 1.0);
    // Water stands only here and there, and never on a slope.
    c.dry = 1.0 - smoothstep(0.52, 0.62, fbm(p / 23.0 + 70.0, footprint / 23.0)) * level;
    // Rock shows from about 45 degrees, which is also where nothing can climb.
    c.steep = smoothstep(0.80, 0.68, up + fine * 0.12);
    // Lusher in some places than others.
    let lush = smoothstep(0.60, 0.40, broad + fine * 0.35);
    c.turf_tint = mix(vec3<f32>(0.78, 0.68, 0.58), vec3<f32>(0.40, 0.44, 0.33), lush) * mix(0.75, 1.15, stones);
    return c;
}
