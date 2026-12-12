#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use hanacreate_document::{LinearRgba16, StampShape};
use hanacreate_renderer::{
    DeviceMemory, EvaluatedStamp, GpuBufferAdmission, GpuBufferClass, GpuStampKernel, GpuStampParams,
    GpuTileBufferCache, LogicalTileSpec, TilePriority,
};
use std::time::{Duration, Instant};

const SIDE: u32 = 256;
const TILE_BYTES: u64 = SIDE as u64 * SIDE as u64 * 8;
const TILES: u64 = 128;
const WARMUP_FRAMES: usize = 60;
const MEASURED_FRAMES: usize = 600;

fn gpu() -> (wgpu::Device, wgpu::Queue, wgpu::AdapterInfo) {
    pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
            .expect("a GPU adapter is required for the allocation benchmark");
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("HanaCreate GPU tile benchmark"),
                ..Default::default()
            })
            .await
            .expect("request GPU device");
        (device, queue, info)
    })
}

fn percentile(sorted: &[u128], percent: usize) -> u128 {
    let index = sorted.len().saturating_sub(1) * percent / 100;
    sorted[index]
}

fn memory_sample() -> DeviceMemory {
    let meminfo = std::fs::read_to_string("/proc/meminfo").expect("read Linux memory telemetry");
    let bytes = |field: &str| -> u64 {
        let line = meminfo.lines().find(|line| line.starts_with(field)).expect("memory field");
        let kib = line.split_whitespace().nth(1).expect("memory value").parse::<u64>().expect("numeric memory value");
        kib.saturating_mul(1024)
    };
    DeviceMemory {
        total_system_bytes: bytes("MemTotal:"),
        available_system_bytes: bytes("MemAvailable:"),
        // Integrated GPUs share system memory. No synthetic dedicated-VRAM cap is imposed.
        gpu_memory_cap_bytes: None,
    }
}

fn render_frames(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    kernel: &GpuStampKernel,
    bind_group: &wgpu::BindGroup,
    count: usize,
) -> Vec<u128> {
    let mut timings = Vec::with_capacity(count);
    for _ in 0..count {
        let started = Instant::now();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("HanaCreate interactive tile frame"),
        });
        kernel.encode_stamp(&mut encoder, bind_group, SIDE, SIDE);
        let submission = queue.submit([encoder.finish()]);
        device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
            .expect("wait for tile frame completion");
        timings.push(started.elapsed().as_nanos());
    }
    timings.sort_unstable();
    timings
}

fn main() {
    let (device, queue, adapter) = gpu();
    let normal = memory_sample();
    let total = normal.total_system_bytes;
    let critical_available = (total / 20).min(400_u64 << 20).max(1);
    let mut cache = GpuTileBufferCache::new(normal).expect("initial GPU budgets");
    let kernel = GpuStampKernel::new(&device);
    let started = Instant::now();
    let mut admitted = 0_u64;
    let zero_tile = vec![0_u8; TILE_BYTES as usize];
    for id in 0..TILES {
        let priority = if id == 0 { TilePriority::ActiveEdit } else { TilePriority::Visible };
        if matches!(
            cache.create_buffer(
                &device,
                id,
                TILE_BYTES,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                priority,
                GpuBufferClass::WorkingSet,
            ),
            GpuBufferAdmission::Cached { .. }
        ) {
            if let Some(buffer) = cache.buffer(&id, priority, GpuBufferClass::WorkingSet) {
                queue.write_buffer(buffer, 0, &zero_tile);
                admitted += 1;
            }
        }
    }
    let allocation_submission = queue.submit([]);
    device
        .poll(wgpu::PollType::Wait { submission_index: Some(allocation_submission), timeout: None })
        .expect("initialize allocated tile buffers");
    let allocation_ms = started.elapsed().as_secs_f64() * 1000.0;

    let logical = LogicalTileSpec {
        origin_x: 0.0,
        origin_y: 0.0,
        width: SIDE,
        height: SIDE,
        pixels_per_logical_unit_x: 1.0,
        pixels_per_logical_unit_y: 1.0,
    };
    let stamp = EvaluatedStamp {
        center_x: f64::from(SIDE) / 2.0,
        center_y: f64::from(SIDE) / 2.0,
        radius: f64::from(SIDE) / 5.0,
        opacity: u16::MAX,
        color: LinearRgba16 { red: u16::MAX, green: 12000, blue: 5000, alpha: u16::MAX },
        shape: StampShape::Circle,
    };
    let params = kernel.create_params_buffer(&device, GpuStampParams::from_evaluated_stamp(stamp, logical));
    let tile = cache.buffer(&0, TilePriority::ActiveEdit, GpuBufferClass::WorkingSet).expect("active edit tile");
    let bind_group = kernel.create_bind_group(&device, tile, &params);

    let _ = render_frames(&device, &queue, &kernel, &bind_group, WARMUP_FRAMES);
    let before = render_frames(&device, &queue, &kernel, &bind_group, MEASURED_FRAMES);
    let (_, _, before_working_count, before_working_bytes) = cache.allocation_stats();

    let pressure_started = Instant::now();
    let evictions = cache
        .update_memory(DeviceMemory {
            total_system_bytes: total,
            available_system_bytes: critical_available,
            gpu_memory_cap_bytes: None,
        })
        .expect("critical pressure transition");
    let pressure_ms = pressure_started.elapsed().as_secs_f64() * 1000.0;
    let after = render_frames(&device, &queue, &kernel, &bind_group, MEASURED_FRAMES);
    let (_, _, after_working_count, after_working_bytes) = cache.allocation_stats();

    println!("adapter={:?}", adapter);
    println!(
        "system_memory_bytes={total} normal_available_bytes={} critical_available_bytes={critical_available} gpu_memory_cap=shared_system_memory",
        normal.available_system_bytes
    );
    println!("tile_side={SIDE} tile_bytes={TILE_BYTES} requested_tiles={TILES} admitted_tiles={admitted}");
    println!(
        "allocation_ms={allocation_ms:.3} normal_gpu_working_count={before_working_count} normal_gpu_working_bytes={before_working_bytes}"
    );
    println!(
        "pressure=critical pressure_ms={pressure_ms:.3} evicted_resident={} evicted_working={} retained_gpu_working_count={after_working_count} retained_gpu_working_bytes={after_working_bytes}",
        evictions.gpu_resident.len(),
        evictions.gpu_working.len()
    );
    println!(
        "normal_frame_us_p50={:.3} normal_frame_us_p95={:.3} normal_frame_us_p99={:.3} normal_frame_us_max={:.3}",
        percentile(&before, 50) as f64 / 1000.0,
        percentile(&before, 95) as f64 / 1000.0,
        percentile(&before, 99) as f64 / 1000.0,
        *before.last().unwrap() as f64 / 1000.0
    );
    println!(
        "critical_frame_us_p50={:.3} critical_frame_us_p95={:.3} critical_frame_us_p99={:.3} critical_frame_us_max={:.3}",
        percentile(&after, 50) as f64 / 1000.0,
        percentile(&after, 95) as f64 / 1000.0,
        percentile(&after, 99) as f64 / 1000.0,
        *after.last().unwrap() as f64 / 1000.0
    );
    println!("frames={} warmup_frames={} frame_wait=GPU_completion", MEASURED_FRAMES, WARMUP_FRAMES);
    assert!(after_working_bytes <= (64_u64 << 20));
    assert!(after_working_count <= before_working_count);
    assert!(after_working_bytes <= before_working_bytes);
    assert!(Duration::from_nanos(*after.last().unwrap() as u64) > Duration::ZERO);
}
