//!use ground
// Tufts of grass standing on the turf near the camera. Nothing is stored: where
// each stands and how it grows follow from its number.

struct VertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    // The same all over a blade. They are so thin that a pixel's centre is often
    // outside them, where a value that varies can be far beyond any corner's.
    @location(0) @interpolate(flat) world: vec3<f32>,
    @location(1) @interpolate(flat) normal: vec3<f32>,
    // How far up the blade, or nonsense; see above.
    @location(2) up: f32,
    @location(3) @interpolate(flat) color: vec3<f32>,
}

struct Push {
    // The patch's corner; matches grass.rs, as do the constants below.
    corner: vec2<f32>,
}

var<immediate> push: Push;

// The height of every corner of the ground's grid, row by row.
@group(1) @binding(9) var<storage, read> heights: array<f32>;

const PATCH = 8.0;
const TUFTS = 900.0;
const REACH = 85.0;
// Corners in a blade: a quad with a triangle on top.
const BLADE = 9u;

fn height_at(p: vec2<f32>) -> f32 {
    let cells = i32(frame.map.y);
    let g = clamp(p * frame.map.z, vec2<f32>(0.0), vec2<f32>(frame.map.y - 0.001));
    let i = vec2<i32>(g);
    let f = g - vec2<f32>(i);
    let at = i.y * (cells + 1) + i.x;
    let near = mix(heights[at], heights[at + 1], f.x);
    let far = mix(heights[at + cells + 1], heights[at + cells + 2], f.x);
    return mix(near, far, f.y);
}

// A number from 0 to 1 for the `k`th thing about tuft `id`.
fn chance(id: f32, k: f32) -> f32 {
    return hash2(vec2<f32>(id, k) + push.corner * 131.0);
}

@vertex
fn vs_main(@builtin(vertex_index) corner: u32, @builtin(instance_index) tuft: u32) -> VertexOut {
    let id = f32(tuft);
    let root = push.corner + vec2<f32>(chance(id, 0.0), chance(id, 1.0)) * PATCH;
    let ground = height_at(root);
    let e = 0.5;
    let slope = vec2<f32>(
        height_at(root + vec2<f32>(e, 0.0)) - height_at(root - vec2<f32>(e, 0.0)),
        height_at(root + vec2<f32>(0.0, e)) - height_at(root - vec2<f32>(0.0, e)),
    ) / (2.0 * e);
    let ground_normal = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
    let marks = textureSampleLevel(ground_marks, linear_sampler, root * frame.map.x, 0.0).rg;
    let c = cover(root, ground_normal.y, marks.g, 0.05);
    let away = distance(vec3<f32>(root.x, ground, root.y), frame.camera_pos.xyz);

    // Further off fewer stand, the later ones shrinking first; `patches` in
    // grass.rs leaves out those that would have no height at all.
    let near = 1.0 - away / REACH;
    var size = smoothstep(0.0, 0.15, near * near - id / TUFTS);
    // Tracks flatten it, fire takes it, and it won't grow on anything but turf.
    let turf = (1.0 - c.stony) * (1.0 - c.muddy) * (1.0 - c.steep);
    size *= smoothstep(0.55, 0.95, turf) * (1.0 - smoothstep(0.02, 0.2, marks.r));

    let blade = f32(corner / BLADE);
    let which = corner % BLADE;
    let turn = (chance(id, 2.0) + blade * 0.309) * 2.0 * PI;
    let way = vec2<f32>(cos(turn), sin(turn));
    let side = vec2<f32>(-way.y, way.x);
    let own = chance(id, 10.0 + blade);
    let length = size * mix(0.10, 0.27, own) * mix(0.7, 1.5, noise(root * 0.6));
    if length < 0.02 {
        // No blade at all, rather than a sliver.
        return VertexOut();
    }
    // 0 at the root, 1 at the tip; the quad's corners, then the triangle's.
    var steps = array<f32, 9>(0.0, 0.0, 0.55, 0.55, 0.0, 0.55, 0.55, 0.55, 1.0);
    var sides = array<f32, 9>(-1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 0.0);
    let t = steps[which];

    let gust = noise(root * 0.12 - vec2<f32>(frame.screen.w * 0.9, frame.screen.w * 0.5));
    let sway = (gust - 0.3) * 0.5 + 0.08 * sin(frame.screen.w * 5.0 + id + own * 6.0);
    let lean = way * mix(0.25, 0.9, chance(id, 20.0 + blade)) + vec2<f32>(0.8, 0.45) * sway;
    // Never thinner than most of a pixel, or it would crawl.
    let half_width = min(max(0.006, 0.45 * away / frame.screen.z), 0.25 * length + 0.001) * (1.0 - t * 0.55);
    let out_to = way * 0.03 * own + lean * t * t * length + side * sides[which] * half_width;
    let up = length * t * (1.0 - 0.28 * dot(lean, lean) * t);

    var out: VertexOut;
    let foot = root + out_to;
    let place = vec3<f32>(foot.x, ground + dot(slope, out_to) + up - 0.01, foot.y);
    out.clip = frame.view_proj * vec4<f32>(place, 1.0);
    out.world = vec3<f32>(root.x, ground + length * 0.5, root.y);
    // Mostly lit as the ground is, or a field of it would look like static.
    let face = vec3<f32>(way.x, 0.6, way.y);
    out.normal = normalize(ground_normal * 1.6 + face * 0.6);
    out.up = t;
    let base = textureSampleLevel(turf_color, ground_sampler, root / 4.0, 5.0).rgb * c.turf_tint;
    let straw = vec3<f32>(1.35, 1.2, 0.95);
    let green = vec3<f32>(0.78, 0.98, 0.60);
    out.color = base * mix(green, straw, chance(id, 3.0) * 0.6 + own * 0.4) * mix(0.85, 1.2, own);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let up = clamp(in.up, 0.0, 1.0);
    let open = mix(0.35, 1.0, up);
    let surface = Surface(in.color * mix(0.55, 1.25, up), in.normal, 0.75, 0.0, vec3<f32>(0.0), open);
    return vec4<f32>(light(surface, in.world, vec3<f32>(0.0, 1.0, 0.0), in.clip), 1.0);
}
