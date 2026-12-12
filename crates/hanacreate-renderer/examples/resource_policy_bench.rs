use hanacreate_renderer::{DeviceMemory, MemoryPressure, RenderAdmission, RendererResourceManager, TilePriority};
use std::time::Instant;

const CPU_TILE_BYTES: u64 = 256 * 256 * 4;
const GPU_TILE_BYTES: u64 = 256 * 256 * 8;
const REQUESTS: u64 = 20_000;
const LEGACY_CANVAS_BYTES: u64 = 6_103 * 1_500 * 4;
const LEGACY_TOTAL_MEMORY_BYTES: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Default)]
struct Stats {
    cached: u64,
    on_demand: u64,
    evicted: u64,
}

fn account<K>(admission: RenderAdmission<K>, stats: &mut Stats) {
    match admission {
        RenderAdmission::Cached(result) => {
            stats.cached += 1;
            stats.evicted += result.evicted.len() as u64;
        }
        RenderAdmission::RenderOnDemand { .. } => stats.on_demand += 1,
    }
}

fn main() {
    let samples =
        [("normal", 4 * 1024 * 1024 * 1024), ("moderate", 1024 * 1024 * 1024), ("critical", 400 * 1024 * 1024)];
    let total = 8 * 1024 * 1024 * 1024;
    let gpu_cap = Some(1024 * 1024 * 1024);
    let mut manager = RendererResourceManager::new(DeviceMemory {
        total_system_bytes: total,
        available_system_bytes: samples[0].1,
        gpu_memory_cap_bytes: gpu_cap,
    })
    .expect("normal device sample");

    for (index, (label, available)) in samples.into_iter().enumerate() {
        let resize_started = Instant::now();
        let resize_evictions = if index > 0 {
            let evicted = manager
                .update_memory(DeviceMemory {
                    total_system_bytes: total,
                    available_system_bytes: available,
                    gpu_memory_cap_bytes: gpu_cap,
                })
                .expect("pressure transition with live pools");
            (evicted.cpu_decoded.len() as u64, evicted.gpu_resident.len() as u64, evicted.gpu_working.len() as u64)
        } else {
            (0, 0, 0)
        };
        let resize_us = resize_started.elapsed().as_micros();
        let budgets = manager.budgets();
        let legacy_budget = LEGACY_TOTAL_MEMORY_BYTES / 2;
        let legacy_full_canvas_layers =
            legacy_budget.saturating_sub(LEGACY_CANVAS_BYTES.saturating_mul(4)) / LEGACY_CANVAS_BYTES;
        let mut cpu = Stats::default();
        let mut gpu = Stats::default();
        let mut working = Stats::default();
        let started = Instant::now();

        for id in 0..REQUESTS {
            // Active edits are deliberately rare so they remain protectable even in critical mode.
            let priority = match id % 1_000 {
                0 => TilePriority::ActiveEdit,
                1..=300 => TilePriority::Visible,
                301..=600 => TilePriority::Prefetch,
                _ => TilePriority::Background,
            };
            account(manager.reserve_cpu_decoded(id, CPU_TILE_BYTES, priority), &mut cpu);
            account(manager.reserve_gpu_resident(id, GPU_TILE_BYTES, priority), &mut gpu);
            account(manager.reserve_gpu_working(id, GPU_TILE_BYTES, priority), &mut working);
        }

        println!(
            "case={label} pressure={:?} legacy_full_canvas_layer_cap={} cpu_budget={} cpu_cached={} cpu_on_demand={} cpu_evicted={} cpu_resize_evicted={} gpu_resident_budget={} gpu_cached={} gpu_on_demand={} gpu_evicted={} gpu_resize_evicted={} gpu_working_budget={} working_cached={} working_on_demand={} working_evicted={} working_resize_evicted={} background_jobs={} requests={} resize_us={} elapsed_us={}",
            manager.pressure(),
            legacy_full_canvas_layers,
            budgets.cpu_decoded_tiles(),
            cpu.cached,
            cpu.on_demand,
            cpu.evicted,
            resize_evictions.0,
            budgets.gpu_resident_tiles(),
            gpu.cached,
            gpu.on_demand,
            gpu.evicted,
            resize_evictions.1,
            budgets.gpu_working_set(),
            working.cached,
            working.on_demand,
            working.evicted,
            resize_evictions.2,
            manager.pressure().background_job_limit(),
            REQUESTS,
            resize_us,
            started.elapsed().as_micros(),
        );
        assert!(manager.cpu_decoded_used_bytes() <= budgets.cpu_decoded_tiles());
        assert!(manager.gpu_resident_used_bytes() <= budgets.gpu_resident_tiles());
        assert!(manager.gpu_working_used_bytes() <= budgets.gpu_working_set());
        if label == "critical" {
            assert_eq!(manager.pressure(), MemoryPressure::Critical);
        }
    }
}
