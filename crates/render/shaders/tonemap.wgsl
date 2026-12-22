//!use post
//!use noise
// The last step before the UI: bloom, exposure, film response, grade, vignette.

@group(0) @binding(1) var hdr: texture_2d<f32>;
@group(0) @binding(2) var bloom: texture_2d<f32>;

const EXPOSURE = 1.6;
const BLOOM = 0.05;

// Stephen Hill's fit of the ACES film response, which keeps bright colours from skewing.
fn film(color: vec3<f32>) -> vec3<f32> {
    let to_aces = mat3x3<f32>(
        vec3<f32>(0.59719, 0.07600, 0.02840),
        vec3<f32>(0.35458, 0.90834, 0.13383),
        vec3<f32>(0.04823, 0.01566, 0.83777),
    );
    let from_aces = mat3x3<f32>(
        vec3<f32>(1.60475, -0.10208, -0.00327),
        vec3<f32>(-0.53108, 1.10813, -0.07276),
        vec3<f32>(-0.07367, -0.00605, 1.07602),
    );
    let v = to_aces * color;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(from_aces * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: ScreenVertex) -> @location(0) vec4<f32> {
    let scene = textureLoad(hdr, vec2<i32>(in.clip.xy), 0).rgb;
    // The chain adds its levels up, so divide by how many there are.
    let glow = textureSampleLevel(bloom, linear_clamp, in.uv, 0.0).rgb / push.params.x;
    var color = mix(scene, glow, BLOOM) * EXPOSURE;

    let from_centre = in.uv - 0.5;
    color *= 1.0 - 0.7 * dot(from_centre, from_centre);
    color = film(color);

    // Cool the shadows and warm the lights a little.
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color *= mix(vec3<f32>(0.94, 1.0, 1.08), vec3<f32>(1.03, 1.0, 0.95), smoothstep(0.0, 0.5, luma));

    // Under one step of 8-bit noise hides banding in the haze.
    color += (hash2(floor(in.clip.xy)) - 0.5) * sqrt(max(color, vec3<f32>(0.0))) / 160.0;
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
