#![allow(clippy::expect_used, clippy::indexing_slicing)]

use hanacreate_document::{LinearRgba16, StampShape};
use hanacreate_renderer::{EvaluatedStamp, GpuStampKernel, GpuStampParams, LogicalTileSpec, render_evaluated_stamps};
use std::sync::mpsc;

#[test]
fn wgpu_stamp_kernel_executes_and_writes_linear_premultiplied_rgba16() {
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
                eprintln!("skipping GPU execution test: no wgpu adapter available: {error}");
                return;
            }
        };
        eprintln!("GPU execution adapter: {:?}", adapter.get_info());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("HanaCreate GPU execution test"),
                ..Default::default()
            })
            .await
            .expect("request test GPU device");

        let width = 16;
        let height = 16;
        let kernel = GpuStampKernel::new(&device);
        let tile = kernel.create_tile_buffer(&device, width, height).expect("allocate tile");
        let zeroes = vec![0u8; (width * height * 8) as usize];
        queue.write_buffer(&tile, 0, &zeroes);
        let logical_tile = LogicalTileSpec {
            origin_x: 0.0,
            origin_y: 0.0,
            width,
            height,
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
        let cpu_reference = render_evaluated_stamps(&[stamp], logical_tile).expect("CPU reference render");
        let params = GpuStampParams::from_evaluated_stamp(stamp, logical_tile);
        let params_buffer = kernel.create_params_buffer(&device, params);
        let bind_group = kernel.create_bind_group(&device, &tile, &params_buffer);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HanaCreate GPU execution test readback"),
            size: u64::from(width * height * 8),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("HanaCreate GPU execution test encoder"),
        });
        kernel.encode_stamp(&mut encoder, &bind_group, width, height);
        encoder.copy_buffer_to_buffer(&tile, 0, &readback, 0, u64::from(width * height * 8));
        queue.submit([encoder.finish()]);

        let slice = readback.slice(..);
        let (send, receive) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = send.send(result);
        });
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll GPU");
        receive.recv().expect("GPU map callback").expect("map GPU output");
        let mapped = slice.get_mapped_range().expect("mapped GPU output range");
        let center = ((8 * width + 8) * 8) as usize;
        let red = u16::from_le_bytes([mapped[center], mapped[center + 1]]);
        let green = u16::from_le_bytes([mapped[center + 2], mapped[center + 3]]);
        let blue = u16::from_le_bytes([mapped[center + 4], mapped[center + 5]]);
        let alpha = u16::from_le_bytes([mapped[center + 6], mapped[center + 7]]);
        let outside = 0;
        let outside_alpha = u16::from_le_bytes([mapped[outside + 6], mapped[outside + 7]]);
        assert_eq!((red, green, blue, alpha), (u16::MAX, 0, 0, u16::MAX));
        assert_eq!(outside_alpha, 0);

        // The shader is an execution backend for retained CPU-evaluated stamp commands. Compare
        // every pixel to the CPU semantic reference; tiny f32/f64 rounding differences are OK.
        let (mapped_pixels, remainder) = mapped.as_chunks::<8>();
        assert!(remainder.is_empty(), "GPU readback has a partial pixel");
        for (pixel_index, (actual, expected)) in mapped_pixels.iter().zip(cpu_reference.pixels.iter()).enumerate() {
            let channels = [
                u16::from_le_bytes([actual[0], actual[1]]),
                u16::from_le_bytes([actual[2], actual[3]]),
                u16::from_le_bytes([actual[4], actual[5]]),
                u16::from_le_bytes([actual[6], actual[7]]),
            ];
            let reference = [expected.red, expected.green, expected.blue, expected.alpha];
            for (channel, (actual, expected)) in channels.into_iter().zip(reference).enumerate() {
                assert!(
                    actual.abs_diff(expected) <= 2,
                    "GPU/CPU mismatch at pixel {pixel_index}, channel {channel}: {actual} != {expected}"
                );
            }
        }
        drop(mapped);
        readback.unmap();
    });
}
