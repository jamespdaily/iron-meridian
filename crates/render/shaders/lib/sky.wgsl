//!use frame
// The sky as light: what ambient light, reflections, haze and the backdrop all share.

const SUN_COLOR = vec3<f32>(1.0, 0.77, 0.52);
const SUN_STRENGTH = 12.0;
// How bright haze is against the open sky.
const HAZE = 0.6;

// Radiance from the sky in direction `d`, without the sun's disc.
fn sky_radiance(d: vec3<f32>) -> vec3<f32> {
    let zenith = vec3<f32>(0.20, 0.27, 0.38);
    let horizon = vec3<f32>(0.62, 0.52, 0.41);
    let ground = vec3<f32>(0.13, 0.105, 0.08);
    let up = mix(horizon, zenith, pow(clamp(d.y, 0.0, 1.0), 0.45));
    let base = mix(ground, up, smoothstep(-0.25, 0.05, d.y));
    let toward_sun = max(dot(d, frame.sun_dir.xyz), 0.0);
    return base + SUN_COLOR * (0.35 * pow(toward_sun, 6.0) + 0.5 * pow(toward_sun, 48.0));
}

// Blends in the haze between the camera and `world`. It is thickest in the low ground.
fn apply_haze(color: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let ray = world - frame.camera_pos.xyz;
    let dist = length(ray);
    let dir = ray / max(dist, 1e-3);
    // Density falls with height; its mean along the ray has a closed form.
    let falloff = 0.035;
    let rise = ray.y * falloff;
    let mean = select((1.0 - exp(-rise)) / rise, 1.0, abs(rise) < 1e-3);
    let low = frame.camera_pos.w * dist * exp(-(frame.camera_pos.y - 6.0) * falloff) * mean;
    // Far off, the air alone pales everything, however high: that is what makes a giant look its size.
    let depth = low + max(dist - 250.0, 0.0) * 0.0013;
    // Looking down, the haze still glows like the horizon does.
    let flat_dir = normalize(vec3<f32>(dir.x, 0.04, dir.z));
    return mix(sky_radiance(flat_dir) * HAZE, color, exp(-depth));
}
