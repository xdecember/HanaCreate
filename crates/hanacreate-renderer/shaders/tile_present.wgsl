struct TileSize {
    size: vec2<u32>,
    pad: vec2<u32>,
};

@group(0) @binding(0)
var<storage, read> pixels: array<vec2<u32>>; // packed linear premultiplied RGBA16

@group(0) @binding(1)
var<uniform> tile: TileSize;

@vertex
fn present_vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(positions[index], 0.0, 1.0);
}

@fragment
fn present_fs(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let x = u32(position.x);
    let y = u32(position.y);
    if (x >= tile.size.x || y >= tile.size.y) {
        return vec4<f32>(0.0);
    }
    let block = pixels[y * tile.size.x + x];
    let red = f32(block.x & 0xffffu) / 65535.0;
    let green = f32(block.x >> 16u) / 65535.0;
    let blue = f32(block.y & 0xffffu) / 65535.0;
    let alpha = f32(block.y >> 16u) / 65535.0;
    // Premultiplied linear values. An *-Srgb target encodes them; a plain target shows them linear.
    return vec4<f32>(red, green, blue, alpha);
}
