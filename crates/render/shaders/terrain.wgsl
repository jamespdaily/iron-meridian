// Heightfield terrain: lit by the sun and a sky/ground hemisphere, with a faint
// 8 m grid for judging scale and movement, and distance fog.

struct Scene {
    view_proj: mat4x4<f32>,
    // xyz: unit vector towards the sun.
    sun_dir: vec4<f32>,
    // xyz: camera position; w: fog density per metre.
    camera_pos: vec4<f32>,
    // rgb: sky and fog colour (linear).
    sky: vec4<f32>,
}

var<immediate> scene: Scene;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> VertexOut {
    var out: VertexOut;
    out.clip = scene.view_proj * vec4<f32>(position, 1.0);
    out.world = position;
    out.normal = normal;
    return out;
}

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    // Narkowicz's ACES fit.
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn shade(albedo: vec3<f32>, n: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let sun = scene.sun_dir.xyz;
    let direct = vec3<f32>(1.0, 0.88, 0.7) * 1.5 * max(dot(n, sun), 0.0);
    let ambient = mix(vec3<f32>(0.22, 0.19, 0.16), scene.sky.rgb, n.y * 0.5 + 0.5) * 0.4;
    let lit = tonemap(albedo * (direct + ambient));
    let fog = 1.0 - exp(-distance(world, scene.camera_pos.xyz) * scene.camera_pos.w);
    return mix(lit, scene.sky.rgb, fog);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let grass = vec3<f32>(0.075, 0.085, 0.035);
    let earth = vec3<f32>(0.16, 0.115, 0.07);
    let rock = vec3<f32>(0.14, 0.13, 0.12);
    var albedo = mix(grass, earth, smoothstep(-6.0, 18.0, in.world.y));
    albedo = mix(albedo, rock, smoothstep(0.9, 0.75, n.y));

    let cell = in.world.xz / 8.0;
    let width = fwidth(cell);
    let to_line = abs(fract(cell - 0.5) - 0.5) / max(width, vec2<f32>(1e-4));
    let line = 1.0 - min(min(to_line.x, to_line.y), 1.0);
    albedo = albedo * (1.0 - 0.18 * line);

    return vec4<f32>(shade(albedo, n, in.world), 1.0);
}
