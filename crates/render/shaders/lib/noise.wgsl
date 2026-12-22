// Value noise for procedural surfaces.

fn hash2(p: vec2<f32>) -> f32 {
    // Integer hashing: the usual sin() trick differs between GPUs.
    var h = bitcast<u32>(i32(p.x)) * 0x9E3779B1u ^ bitcast<u32>(i32(p.y)) * 0x85EBCA77u;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    return f32(h >> 8u) / 16777216.0;
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x);
    let b = mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), u.x);
    return mix(a, b, u.y);
}

// Layered noise around 0.5. `footprint` is how much of `p` one pixel covers:
// layers finer than that fade out instead of shimmering.
fn fbm(p: vec2<f32>, footprint: f32) -> f32 {
    var q = p;
    var sum = 0.5;
    var amplitude = 0.5;
    var size = footprint;
    for (var i = 0; i < 5; i++) {
        // No early exit once this reaches 0: Mesa's software driver crashes on a `break` here.
        let visible = 1.0 - smoothstep(0.25, 0.7, size);
        sum += (noise(q) - 0.5) * amplitude * visible;
        // Turn each layer so the grid never lines up.
        q = vec2<f32>(q.x * 1.6 - q.y * 1.2, q.x * 1.2 + q.y * 1.6) + 17.3;
        size *= 2.0;
        amplitude *= 0.5;
    }
    return sum;
}
