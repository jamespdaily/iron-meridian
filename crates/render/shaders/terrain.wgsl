//!use ground
// Heightfield terrain. Turf, mud, gravel and rock are photographs of real shapes
// that repeat; which of them shows, and its shade, is worked out per pixel.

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

// Metres one square of a material covers.
const SQUARE = 4.0;
const ROCK_SQUARE = 7.0;
// How much of a material's own height decides which of two shows where they meet.
const INTERLOCK = 0.35;

// What a material looks like at a point.
struct Sample {
    // w: height.
    color: vec4<f32>,
    // How the surface leans along x and z, or along and down a cliff.
    lean: vec2<f32>,
    roughness: f32,
    openness: f32,
}

// Where to look in a square, and how fast that changes across the screen.
struct Spot {
    uv: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
}

fn look(color: texture_2d<f32>, surface: texture_2d<f32>, at: Spot) -> Sample {
    let c = textureSampleGrad(color, ground_sampler, at.uv, at.dx, at.dy);
    let s = textureSampleGrad(surface, ground_sampler, at.uv, at.dx, at.dy);
    return Sample(c, s.xy * 2.0 - 1.0, s.z, s.w);
}

fn blend(a: Sample, b: Sample, t: f32) -> Sample {
    return Sample(
        mix(a.color, b.color, t),
        mix(a.lean, b.lean, t),
        mix(a.roughness, b.roughness, t),
        mix(a.openness, b.openness, t),
    );
}

const TURN = mat2x2<f32>(0.788, 0.616, -0.616, 0.788);

// A material on the flat: the square laid two ways in patches, so the eye
// never finds the same tuft again in a row.
fn lay(color: texture_2d<f32>, surface: texture_2d<f32>, at: Spot, patches: f32) -> Sample {
    let turned = Spot(TURN * at.uv * 0.83 + 0.37, TURN * at.dx * 0.83, TURN * at.dy * 0.83);
    let a = look(color, surface, at);
    var b = look(color, surface, turned);
    b.lean = b.lean * TURN;
    return blend(a, b, smoothstep(-0.1, 0.1, patches + (b.color.a - a.color.a) * INTERLOCK));
}

// How much of `b` shows over `a` where there is `amount` (0 to 1) of it: its highest parts come first.
fn share(a: Sample, b: Sample, amount: f32) -> f32 {
    let depth = amount * (1.0 + 2.0 * INTERLOCK) - INTERLOCK + (b.color.a - a.color.a) * INTERLOCK;
    return smoothstep(0.38, 0.62, depth);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let p = in.world.xz;
    let footprint = max(length(dpdx(in.world)), length(dpdy(in.world)));
    let flat_spot = Spot(p / SQUARE, dpdx(p) / SQUARE, dpdy(p) / SQUARE);
    let along_x = in.world.xy * vec2<f32>(1.0, -1.0) / ROCK_SQUARE;
    let along_z = in.world.zy * vec2<f32>(1.0, -1.0) / ROCK_SQUARE;
    let facing_z = Spot(along_x, dpdx(along_x), dpdy(along_x));
    let facing_x = Spot(along_z + 0.31, dpdx(along_z), dpdy(along_z));

    let patches = fbm(p / 3.1 + 9.0, footprint / 3.1) - 0.5;
    // Past the edge of the map nothing leaves a mark, and the ground is dimmer, to show where it ends.
    let past = length(p - clamp(p, vec2<f32>(0.0), vec2<f32>(1.0 / frame.map.x)));
    let on_map = select(0.0, 1.0, past == 0.0);
    let marks = textureSampleLevel(ground_marks, linear_sampler, p * frame.map.x, 0.0).rg * on_map;

    var ground = lay(turf_color, turf_surface, flat_spot, patches);
    let c = cover(p, n.y, marks.g, footprint);
    ground.color = vec4<f32>(ground.color.rgb * c.turf_tint, ground.color.a);
    if c.stony > 0.0 {
        var gravel = lay(gravel_color, gravel_surface, flat_spot, patches);
        gravel.color = vec4<f32>(gravel.color.rgb * 0.78, gravel.color.a);
        ground = blend(ground, gravel, share(ground, gravel, c.stony));
    }
    if c.muddy > 0.0 {
        var mud = lay(mud_color, mud_surface, flat_spot, patches);
        mud.roughness = max(mud.roughness, c.dry * 0.75);
        ground = blend(ground, mud, share(ground, mud, c.muddy));
    }

    // Tracks press ruts into the ground.
    let rut = vec2<f32>(
        textureSampleLevel(ground_marks, linear_sampler, (p + vec2<f32>(0.14, 0.0)) * frame.map.x, 0.0).g - marks.g,
        textureSampleLevel(ground_marks, linear_sampler, (p + vec2<f32>(0.0, 0.14)) * frame.map.x, 0.0).g - marks.g,
    ) * 0.55 * on_map;
    var lean = vec3<f32>(ground.lean.x + rut.x, 0.0, ground.lean.y + rut.y);

    if c.steep > 0.0 {
        let a = look(rock_color, rock_surface, facing_z);
        let b = look(rock_color, rock_surface, facing_x);
        let side = smoothstep(-0.15, 0.15, abs(n.x) - abs(n.z) + (b.color.a - a.color.a) * INTERLOCK);
        var cliff = blend(a, b, side);
        let leaning = mix(vec3<f32>(a.lean.x, -a.lean.y, 0.0), vec3<f32>(0.0, -b.lean.y, b.lean.x), side);
        let shown = share(ground, cliff, c.steep);
        cliff.color = vec4<f32>(cliff.color.rgb * 0.62, cliff.color.a);
        ground = blend(ground, cliff, shown);
        lean = mix(lean, leaning, shown);
    }
    let bumped = normalize(n + lean);

    let burnt = smoothstep(0.08, 0.75, marks.r * (0.55 + 0.9 * ground.color.a));
    // Light that finds its way into cracks and between blades comes out again darker.
    let shade = mix(0.55, 1.0, ground.openness);
    let albedo = mix(ground.color.rgb * shade * mix(1.0, 0.7, smoothstep(0.0, 6.0, past)), vec3<f32>(0.012, 0.0105, 0.0095), burnt * 0.92);
    let surface = Surface(albedo, bumped, max(ground.roughness, burnt * 0.95), 0.0, vec3<f32>(0.0), ground.openness);
    return vec4<f32>(light(surface, in.world, n, in.clip), 1.0);
}
