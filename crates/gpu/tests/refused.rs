//! Readbacks on a GPU that refuses the work it is sent and says nothing of it (Apple's, from the
//! background): each fails, none gives back what its buffer held before.

use procraft_gpu::{Gpu, start_reading, wgpu};

fn filled(gpu: &Gpu, side: u32, with: u8) -> wgpu::Texture {
    let size = wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes = vec![with; (side * side * 4) as usize];
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) };
    gpu.queue.write_texture(texture.as_image_copy(), &bytes, layout, size);
    texture
}

#[test]
fn a_readback_the_gpu_refused_fails_and_never_gives_another_ones_pixels() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let (one, two) = (filled(&gpu, 100, 7), filled(&gpu, 100, 9));
    let all = |read: Vec<u8>, with: u8| read.len() == 100 * 100 * 4 && read.iter().all(|&b| b == with);
    for _ in 0..3 {
        assert!(gpu.takes_work().is_ok());
        assert!(all(start_reading(&gpu, &one, 100, 100).pixels().unwrap(), 7));
        gpu.refuse_work(true);
        // (its buffer the one just read through, the first texture's pixels in it)
        let read = start_reading(&gpu, &two, 100, 100).pixels();
        let works = gpu.takes_work();
        gpu.refuse_work(false);
        assert!(read.is_err(), "gave back {:?}", read.map(|p| p[0]));
        assert!(works.is_err());
        assert!(all(start_reading(&gpu, &two, 100, 100).pixels().unwrap(), 9));
    }
    assert_eq!(gpu.errors(), 0);
}
