use hanacreate_document::{CanvasExtent, CanvasUnit, ColorProfile, Document, DocumentId, Layer, LayerId, Rational};
use hanacreate_renderer::{DeviceMemory, TilePriority};
use hanacreate_session::HanaCreateSession;
use std::hint::black_box;
use std::time::{Duration, Instant};

const TRIALS: usize = 5;
const TILES: usize = 256;
const SIDE: u32 = 256;
const TILE_BYTES: u64 = 256 * 256 * 8;

fn document() -> Document {
    Document {
        id: DocumentId::from_bytes([0x31; 16]),
        title: "Tile cache benchmark".into(),
        extent: CanvasExtent::new(
            Rational::new(u64::from(SIDE) * TILES as u64, 1).expect("width"),
            Rational::new(u64::from(SIDE), 1).expect("height"),
            CanvasUnit::Pixel,
            Rational::new(300, 1).expect("dpi"),
        )
        .expect("extent"),
        color_profile: ColorProfile::Srgb,
        revision: 0,
        layers: vec![Layer::standard(LayerId::from_bytes([0x32; 16]), "Ink")],
    }
}

fn median(values: &mut [Duration]) -> Duration {
    values.sort_unstable();
    values[values.len() / 2]
}

fn memory_sample() -> DeviceMemory {
    let meminfo = std::fs::read_to_string("/proc/meminfo").expect("read Linux memory telemetry");
    let bytes = |field: &str| -> u64 {
        let line = meminfo.lines().find(|line| line.starts_with(field)).expect("memory field");
        line.split_whitespace()
            .nth(1)
            .expect("memory value")
            .parse::<u64>()
            .expect("numeric memory value")
            .saturating_mul(1024)
    };
    DeviceMemory {
        total_system_bytes: bytes("MemTotal:"),
        available_system_bytes: bytes("MemAvailable:"),
        gpu_memory_cap_bytes: None,
    }
}

fn main() {
    let mut cold = Vec::with_capacity(TRIALS);
    let mut warm = Vec::with_capacity(TRIALS);
    for trial in 0..TRIALS {
        let session = HanaCreateSession::new(document()).expect("new session");
        let normal_memory = memory_sample();
        session.update_memory(normal_memory).expect("set measured memory budget");
        let critical_available = (normal_memory.total_system_bytes / 40).min(400_u64 << 20).max(1);

        let started = Instant::now();
        let mut retained = Vec::with_capacity(TILES);
        for index in 0..TILES {
            let priority = if index == 0 { TilePriority::ActiveEdit } else { TilePriority::Visible };
            let tile = session
                .render_standard_paint_tile_cached((index as f64) * f64::from(SIDE), 0.0, SIDE, SIDE, 1.0, priority)
                .expect("cold tile render");
            black_box(tile.as_ref());
            retained.push(tile);
        }
        let cold_elapsed = started.elapsed();

        let started = Instant::now();
        for (index, original) in retained.iter().enumerate() {
            let priority = if index == 0 { TilePriority::ActiveEdit } else { TilePriority::Visible };
            let tile = session
                .render_standard_paint_tile_cached((index as f64) * f64::from(SIDE), 0.0, SIDE, SIDE, 1.0, priority)
                .expect("warm tile lookup");
            assert!(std::sync::Arc::ptr_eq(original, &tile), "warm path must return the retained allocation");
            black_box(tile.as_ref());
        }
        let warm_elapsed = started.elapsed();
        let (entries, bytes) = session.decoded_tile_cache_stats();
        assert_eq!(entries, TILES);
        assert_eq!(bytes, TILE_BYTES * TILES as u64);
        drop(retained);

        let critical_budgets = session
            .update_memory(DeviceMemory {
                total_system_bytes: normal_memory.total_system_bytes,
                available_system_bytes: critical_available,
                gpu_memory_cap_bytes: None,
            })
            .expect("apply critical memory pressure");
        let (after_entries, after_bytes) = session.decoded_tile_cache_stats();
        assert!(after_entries < entries, "critical pressure must evict background-visible cache tiles");
        assert!(after_entries >= 1, "the active-edit tile must remain cached");
        assert!(after_bytes <= critical_budgets.cpu_decoded_tiles());
        assert!(after_bytes >= TILE_BYTES, "the active-edit tile allocation must be retained");
        println!(
            "trial={} cold_ms={:.3} warm_ms={:.3} normal_tiles={} normal_mib={:.1} pressure_evicted_tiles={} retained_after_pressure={} retained_after_pressure_mib={:.1} system_memory_bytes={} normal_available_bytes={} critical_available_bytes={}",
            trial + 1,
            cold_elapsed.as_secs_f64() * 1000.0,
            warm_elapsed.as_secs_f64() * 1000.0,
            entries,
            bytes as f64 / (1 << 20) as f64,
            entries - after_entries,
            after_entries,
            after_bytes as f64 / (1 << 20) as f64,
            normal_memory.total_system_bytes,
            normal_memory.available_system_bytes,
            critical_available,
        );
        cold.push(cold_elapsed);
        warm.push(warm_elapsed);
    }
    let cold_median = median(&mut cold);
    let warm_median = median(&mut warm);
    println!(
        "median cold_ms={:.3} warm_ms={:.3} warm_speedup={:.2}x warm_lookups_per_second={:.0}",
        cold_median.as_secs_f64() * 1000.0,
        warm_median.as_secs_f64() * 1000.0,
        cold_median.as_secs_f64() / warm_median.as_secs_f64().max(f64::EPSILON),
        TILES as f64 / warm_median.as_secs_f64().max(f64::EPSILON),
    );
}
