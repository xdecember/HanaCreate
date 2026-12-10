struct StampParams {
    center_radius: vec4<f32>, // center x/y, radius x/y in output pixels
    color: vec4<f32>,         // linear unassociated RGBA
    tile_shape: vec4<u32>,    // width, height, shape (0 circle, 1 square), reserved
};

@group(0) @binding(0)
var<storage, read_write> pixels: array<vec2<u32>>; // packed linear premultiplied RGBA16

@group(0) @binding(1)
var<uniform> params: StampParams;

@compute @workgroup_size(8, 8, 1)
fn stamp_main(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let x = invocation.x;
    let y = invocation.y;
    let width = params.tile_shape.x;
    let height = params.tile_shape.y;
    if (x >= width || y >= height) {
        return;
    }

    let pixel_center = vec2<f32>(f32(x) + 0.5, f32(y) + 0.5);
    let delta = abs(pixel_center - params.center_radius.xy);
    let radius = max(params.center_radius.zw, vec2<f32>(0.0001, 0.0001));
    let normalized = delta / radius;
    var distance = max(normalized.x, normalized.y);
    if (params.tile_shape.z == 0u) {
        distance = length(normalized);
    }
    let edge_scale = max(min(radius.x, radius.y), 1.0);
    let coverage = clamp((1.0 - distance) * edge_scale + 0.5, 0.0, 1.0);
    if (coverage <= 0.0) {
        return;
    }

    let source_alpha = clamp(params.color.a * coverage, 0.0, 1.0);
    let index = y * width + x;
    let packed_destination = pixels[index];
    let destination = vec4<f32>(
        f32(packed_destination.x & 0xffffu),
        f32(packed_destination.x >> 16u),
        f32(packed_destination.y & 0xffffu),
        f32(packed_destination.y >> 16u),
    ) / 65535.0;
    let output_alpha = source_alpha + destination.a * (1.0 - source_alpha);
    let output_rgb = params.color.rgb * source_alpha + destination.rgb * (1.0 - source_alpha);
    let quantized = vec4<u32>(round(clamp(vec4<f32>(output_rgb, output_alpha), vec4<f32>(0.0), vec4<f32>(1.0)) * 65535.0));
    pixels[index] = vec2<u32>(quantized.r | (quantized.g << 16u), quantized.b | (quantized.a << 16u));
}
