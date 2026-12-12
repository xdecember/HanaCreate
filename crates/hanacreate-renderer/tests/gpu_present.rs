#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use hanacreate_document::{LinearRgba16, StampShape};
use hanacreate_renderer::{
    DeviceMemory, EvaluatedStamp, GpuBufferAdmission, GpuBufferClass, GpuStampKernel, GpuStampParams,
    GpuTileBufferCache, GpuTilePresenter, LogicalTileSpec, TilePriority, render_evaluated_stamps,
};
use std::sync::mpsc;

const TILE_WIDTH: u32 = 16;
const TILE_HEIGHT: u32 = 16;

fn aligned_row(width: u32) -> u32 {
    (width * 4).div_ceil(256) * 256
}

fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
        {
            Ok(adapter) => adapter,
            Err(error) => {
                eprintln!("skipping tile presenter test: no wgpu adapter available: {error}");
                return None;
            }
        };
        eprintln!("tile presenter adapter: {:?}", adapter.get_info());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("HanaCreate tile presenter test"),
                ..Default::default()
            })
            .await
            .expect("request test GPU device");
        Some((device, queue))
    })
}

fn stamped_tile(device: &wgpu::Device, queue: &wgpu::Queue) -> (wgpu::Buffer, Vec<u16>) {
    let kernel = GpuStampKernel::new(device);
    let tile = kernel.create_tile_buffer(device, TILE_WIDTH, TILE_HEIGHT).expect("allocate tile");
    queue.write_buffer(&tile, 0, &vec![0u8; (TILE_WIDTH * TILE_HEIGHT * 8) as usize]);
    let logical_tile = LogicalTileSpec {
        origin_x: 0.0,
        origin_y: 0.0,
        width: TILE_WIDTH,
        height: TILE_HEIGHT,
        pixels_per_logical_unit_x: 1.0,
        pixels_per_logical_unit_y: 1.0,
    };
    let stamp = EvaluatedStamp {
        center_x: 8.0,
        center_y: 8.0,
        radius: 4.0,
        opacity: u16::MAX,
        color: LinearRgba16 { red: u16::MAX, green: 0, blue: 0, alpha: u16::MAX },
        shape: StampShape::Circle,
    };
    let reference = render_evaluated_stamps(&[stamp], logical_tile).expect("CPU reference render");
    let params = GpuStampParams::from_evaluated_stamp(stamp, logical_tile);
    let params_buffer = kernel.create_params_buffer(device, params);
    let bind_group = kernel.create_bind_group(device, &tile, &params_buffer);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("HanaCreate tile presenter test stamp"),
    });
    kernel.encode_stamp(&mut encoder, &bind_group, TILE_WIDTH, TILE_HEIGHT);
    queue.submit([encoder.finish()]);
    (tile, reference.pixels.iter().flat_map(|p| [p.red, p.green, p.blue, p.alpha]).collect())
}

fn present_to_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tile: &wgpu::Buffer,
    format: wgpu::TextureFormat,
    target_width: u32,
    target_height: u32,
) -> Vec<u8> {
    let presenter = GpuTilePresenter::new(device, format);
    let size = presenter.create_size_buffer(device, TILE_WIDTH, TILE_HEIGHT);
    let bind_group = presenter.create_bind_group(device, tile, &size);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("HanaCreate tile presenter target"),
        size: wgpu::Extent3d { width: target_width, height: target_height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let row = aligned_row(target_width);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("HanaCreate tile presenter readback"),
        size: u64::from(row * target_height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("HanaCreate tile presenter test encode"),
    });
    presenter.encode_present(&mut encoder, &view, &bind_group);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(target_height),
            },
        },
        wgpu::Extent3d { width: target_width, height: target_height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    let (send, receive) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = send.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).expect("poll GPU");
    receive.recv().expect("GPU map callback").expect("map presenter output");
    let data = slice.get_mapped_range().expect("mapped presenter output").to_vec();
    readback.unmap();
    data
}

fn pixel(data: &[u8], row: u32, x: u32, y: u32) -> &[u8] {
    &data[(y * row + x * 4) as usize..][..4]
}

#[test]
fn gpu_tile_cache_releases_real_buffer_handles_when_pressure_evicts_them() {
    let Some((device, _queue)) = gpu() else { return };
    let mut cache = GpuTileBufferCache::new(DeviceMemory {
        total_system_bytes: 2 << 30,
        available_system_bytes: 1 << 30,
        gpu_memory_cap_bytes: Some(256 << 20),
    })
    .expect("create GPU tile resource manager");
    let size = 12 << 20;
    assert!(matches!(
        cache.create_buffer(
            &device,
            7u64,
            size,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            TilePriority::Visible,
            GpuBufferClass::WorkingSet,
        ),
        GpuBufferAdmission::Cached { .. }
    ));
    assert_eq!(cache.allocation_stats(), (0, 0, 1, size));
    assert!(cache.buffer(&7, TilePriority::Visible, GpuBufferClass::WorkingSet).is_some());

    let evictions = cache
        .update_memory(DeviceMemory {
            total_system_bytes: 2 << 30,
            available_system_bytes: 100 << 20,
            gpu_memory_cap_bytes: Some(128 << 20),
        })
        .expect("apply GPU memory pressure");
    assert_eq!(evictions.gpu_working, vec![7]);
    assert_eq!(cache.allocation_stats(), (0, 0, 0, 0));
    assert!(cache.buffer(&7, TilePriority::Visible, GpuBufferClass::WorkingSet).is_none());
}

#[test]
fn wgpu_tile_presenter_matches_cpu_reference() {
    let Some((device, queue)) = gpu() else { return };
    let (tile, reference) = stamped_tile(&device, &queue);
    let data = present_to_texture(&device, &queue, &tile, wgpu::TextureFormat::Rgba8Unorm, TILE_WIDTH, TILE_HEIGHT);
    let row = aligned_row(TILE_WIDTH);
    for (index, expected) in reference.chunks_exact(4).enumerate() {
        let actual = pixel(&data, row, index as u32 % TILE_WIDTH, index as u32 / TILE_WIDTH);
        for channel in 0..4 {
            let wanted = (f32::from(expected[channel]) / 65535.0 * 255.0).round() as u8;
            assert!(
                actual[channel].abs_diff(wanted) <= 1,
                "presenter mismatch at pixel {index}, channel {channel}: {} != {wanted}",
                actual[channel]
            );
        }
    }
}

#[test]
fn wgpu_tile_presenter_draws_into_surface_format() {
    let Some((device, queue)) = gpu() else { return };
    let (tile, _) = stamped_tile(&device, &queue);
    let data = present_to_texture(&device, &queue, &tile, wgpu::TextureFormat::Bgra8UnormSrgb, TILE_WIDTH, TILE_HEIGHT);
    let row = aligned_row(TILE_WIDTH);
    assert_eq!(pixel(&data, row, 8, 8), &[0, 0, 255, 255]);
    assert_eq!(pixel(&data, row, 0, 0)[3], 0, "the corner outside the stamp must stay transparent");
}

#[test]
fn wgpu_tile_presenter_leaves_a_larger_target_transparent() {
    let Some((device, queue)) = gpu() else { return };
    let (tile, _) = stamped_tile(&device, &queue);
    let data = present_to_texture(&device, &queue, &tile, wgpu::TextureFormat::Bgra8UnormSrgb, 32, 32);
    let row = aligned_row(32);
    assert_eq!(pixel(&data, row, 8, 8), &[0, 0, 255, 255], "the tile still draws inside its bounds");
    assert_eq!(pixel(&data, row, 15, 15)[3], 0, "the tile's last pixel is transparent outside the stamp");
    assert_eq!(pixel(&data, row, 16, 8)[3], 0, "the first column past the tile must not smear");
    assert_eq!(pixel(&data, row, 8, 16)[3], 0, "the first row past the tile must not smear");
    assert_eq!(pixel(&data, row, 31, 31)[3], 0, "the far corner must stay transparent");
}
