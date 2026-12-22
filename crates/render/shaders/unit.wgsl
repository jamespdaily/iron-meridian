// Placeholder units: instanced cubes, one colour each.

struct Scene {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    camera_pos: vec4<f32>,
    sky: vec4<f32>,
}

var<immediate> scene: Scene;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    // 0 at the base of the cube, 1 at the top.
    @location(3) height: f32,
}

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // xyz: centre; w: edge length.
    @location(2) centre_size: vec4<f32>,
    @location(3) color: vec4<f32>,
) -> VertexOut {
    let world = centre_size.xyz + position * centre_size.w;
    var out: VertexOut;
    out.clip = scene.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = normal;
    out.color = color.rgb;
    out.height = position.y + 0.5;
    return out;
}

fn tonemap(c: vec3<f32>) -> vec3<f32> {
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let direct = vec3<f32>(1.0, 0.88, 0.7) * 1.5 * max(dot(n, scene.sun_dir.xyz), 0.0);
    let ambient = mix(vec3<f32>(0.22, 0.19, 0.16), scene.sky.rgb, n.y * 0.5 + 0.5) * 0.4;
    // Darken towards the ground so units sit on the terrain instead of floating.
    let contact = mix(0.55, 1.0, smoothstep(0.0, 0.6, in.height));
    let lit = tonemap(in.color * (direct + ambient) * contact);
    let fog = 1.0 - exp(-distance(in.world, scene.camera_pos.xyz) * scene.camera_pos.w);
    return vec4<f32>(mix(lit, scene.sky.rgb, fog), 1.0);
}
