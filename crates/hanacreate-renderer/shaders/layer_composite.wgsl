struct Params {
    size: vec2<u32>,
    opacity: f32,
    mode: u32,
};

@group(0) @binding(0) var<storage, read_write> backdrop_pixels: array<vec2<u32>>;
@group(0) @binding(1) var<storage, read> source_pixels: array<vec2<u32>>;
@group(0) @binding(2) var<uniform> params: Params;

fn unpack_rgba16(words: vec2<u32>) -> vec4<f32> {
    return vec4<f32>(
        f32(words.x & 0xffffu), f32(words.x >> 16u),
        f32(words.y & 0xffffu), f32(words.y >> 16u),
    ) / 65535.0;
}

fn pack_rgba16(value: vec4<f32>) -> vec2<u32> {
    let q = vec4<u32>(round(clamp(value, vec4<f32>(0.0), vec4<f32>(1.0)) * 65535.0));
    return vec2<u32>(q.r | (q.g << 16u), q.b | (q.a << 16u));
}

fn unpremultiply(value: vec4<f32>) -> vec3<f32> {
    if (value.a <= 0.0) { return vec3<f32>(0.0); }
    return clamp(value.rgb / value.a, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.3, 0.59, 0.11)); }
fn sat(c: vec3<f32>) -> f32 { return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)); }

fn clip_color(c: vec3<f32>) -> vec3<f32> {
    let l = lum(c);
    let n = min(c.r, min(c.g, c.b));
    let x = max(c.r, max(c.g, c.b));
    var r = c;
    if (n < 0.0) { r = l + (r - l) * l / max(l - n, 1e-6); }
    if (x > 1.0) { r = l + (r - l) * (1.0 - l) / max(x - l, 1e-6); }
    return clamp(r, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> { return clip_color(c + (l - lum(c))); }
fn set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let n = min(c.r, min(c.g, c.b));
    let x = max(c.r, max(c.g, c.b));
    if (x <= n) { return vec3<f32>(0.0); }
    return (c - n) * s / (x - n);
}

fn burn(b: f32, s: f32) -> f32 {
    if (b >= 1.0) { return 1.0; }
    if (s <= 0.0) { return 0.0; }
    return 1.0 - min(1.0, (1.0 - b) / s);
}
fn dodge(b: f32, s: f32) -> f32 {
    if (b <= 0.0) { return 0.0; }
    if (s >= 1.0) { return 1.0; }
    return min(1.0, b / (1.0 - s));
}
fn hard(b: f32, s: f32) -> f32 {
    if (s <= 0.5) { return b * 2.0 * s; }
    let t = 2.0 * s - 1.0;
    return b + t - b * t;
}
fn soft(b: f32, s: f32) -> f32 {
    if (s <= 0.5) { return b - (1.0 - 2.0 * s) * b * (1.0 - b); }
    var d = sqrt(b);
    if (b <= 0.25) { d = ((16.0 * b - 12.0) * b + 4.0) * b; }
    return b + (2.0 * s - 1.0) * (d - b);
}
fn vivid(b: f32, s: f32) -> f32 {
    if (s <= 0.5) { return burn(b, 2.0 * s); }
    return dodge(b, 2.0 * (s - 0.5));
}
fn pin(b: f32, s: f32) -> f32 {
    if (s <= 0.5) { return min(b, 2.0 * s); }
    return max(b, 2.0 * s - 1.0);
}
fn divide(b: f32, s: f32) -> f32 {
    if (s <= 0.0) { return select(0.0, 1.0, b > 0.0); }
    return min(1.0, b / s);
}

fn blend_rgb(cb: vec3<f32>, cs: vec3<f32>, mode: u32) -> vec3<f32> {
    switch (mode) {
        case 1u: { return cb * cs; }
        case 2u: { return min(cb, cs); }
        case 3u: { return vec3<f32>(burn(cb.r, cs.r), burn(cb.g, cs.g), burn(cb.b, cs.b)); }
        case 4u: { return max(cb + cs - 1.0, vec3<f32>(0.0)); }
        case 5u: { return select(cb, cs, lum(cs) < lum(cb)); }
        case 6u: { return max(cb, cs); }
        case 7u: { return cb + cs - cb * cs; }
        case 8u: { return vec3<f32>(dodge(cb.r, cs.r), dodge(cb.g, cs.g), dodge(cb.b, cs.b)); }
        case 9u: { return min(cb + cs, vec3<f32>(1.0)); }
        case 10u: { return select(cb, cs, lum(cs) > lum(cb)); }
        case 11u: { return vec3<f32>(hard(cs.r, cb.r), hard(cs.g, cb.g), hard(cs.b, cb.b)); }
        case 12u: { return vec3<f32>(soft(cb.r, cs.r), soft(cb.g, cs.g), soft(cb.b, cs.b)); }
        case 13u: { return vec3<f32>(hard(cb.r, cs.r), hard(cb.g, cs.g), hard(cb.b, cs.b)); }
        case 14u: { return vec3<f32>(vivid(cb.r, cs.r), vivid(cb.g, cs.g), vivid(cb.b, cs.b)); }
        case 15u: { return clamp(cb + 2.0 * cs - 1.0, vec3<f32>(0.0), vec3<f32>(1.0)); }
        case 16u: { return vec3<f32>(pin(cb.r, cs.r), pin(cb.g, cs.g), pin(cb.b, cs.b)); }
        case 17u: { return select(vec3<f32>(0.0), vec3<f32>(1.0), cb + cs >= vec3<f32>(1.0)); }
        case 18u: { return abs(cb - cs); }
        case 19u: { return cb + cs - 2.0 * cb * cs; }
        case 20u: { return max(cb - cs, vec3<f32>(0.0)); }
        case 21u: { return vec3<f32>(divide(cb.r, cs.r), divide(cb.g, cs.g), divide(cb.b, cs.b)); }
        case 22u: { return set_lum(set_sat(cs, sat(cb)), lum(cb)); }
        case 23u: { return set_lum(set_sat(cb, sat(cs)), lum(cb)); }
        case 24u: { return set_lum(cs, lum(cb)); }
        case 25u: { return set_lum(cb, lum(cs)); }
        case 26u: { return min(cb, cs); }
        default: { return cs; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn composite_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) { return; }
    let index = gid.y * params.size.x + gid.x;
    let b = unpack_rgba16(backdrop_pixels[index]);
    let raw_s = unpack_rgba16(source_pixels[index]);
    let s = raw_s * clamp(params.opacity, 0.0, 1.0);
    if (params.mode == 26u) {
        backdrop_pixels[index] = pack_rgba16(min(b, s + b * (1.0 - s.a)));
        return;
    }
    let cb = unpremultiply(b);
    let cs = unpremultiply(s);
    let mixed = clamp(blend_rgb(cb, cs, params.mode), vec3<f32>(0.0), vec3<f32>(1.0));
    let rgb = s.a * (1.0 - b.a) * cs + s.a * b.a * mixed + (1.0 - s.a) * b.rgb;
    backdrop_pixels[index] = pack_rgba16(vec4<f32>(rgb, s.a + b.a * (1.0 - s.a)));
}
