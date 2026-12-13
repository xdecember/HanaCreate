//! Device observations and multi-resource admission primitives.
//!
//! Platform adapters populate snapshots. This module never guesses a device's capacity from its
//! marketing name, and it never owns document data. Resource allowances govern disposable work.

use std::time::Duration;

/// A bounded observation. `None` means the platform does not expose the measurement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CpuTelemetry {
    pub logical_processors: Option<u16>,
    pub utilization_basis_points: Option<u16>,
    pub sustained_frequency_khz: Option<u64>,
    pub thermal_throttled: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GpuTelemetry {
    pub allocated_bytes: Option<u64>,
    pub recommended_working_set_bytes: Option<u64>,
    pub utilization_basis_points: Option<u16>,
    pub recent_execution: Option<Duration>,
    pub queue_depth: Option<u32>,
    pub shared_with_system_memory: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MemoryTelemetry {
    pub total_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub process_resident_bytes: Option<u64>,
    pub allocation_rate_bytes_per_second: Option<u64>,
    pub swap_in_bytes_per_second: Option<u64>,
    pub swap_out_bytes_per_second: Option<u64>,
    /// Linux reports paging counters in pages; keep them distinct from byte rates until page size
    /// has been obtained from the operating system.
    pub swap_in_pages_per_second: Option<u64>,
    pub swap_out_pages_per_second: Option<u64>,
    pub major_faults_per_second: Option<u64>,
    pub compressed_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StorageTelemetry {
    pub read_bytes_per_second: Option<u64>,
    pub write_bytes_per_second: Option<u64>,
    pub read_latency: Option<Duration>,
    pub write_latency: Option<Duration>,
}

/// Immutable hardware/OS observation distributed to workers. Missing fields are unknown, never
/// interpreted as zero capacity or unlimited capacity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeviceSnapshot {
    pub sampled_at_micros: u64,
    pub cpu: CpuTelemetry,
    pub gpu: GpuTelemetry,
    pub memory: MemoryTelemetry,
    pub storage: StorageTelemetry,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ResourceCost {
    /// Relative measured CPU execution cost, normalized by the calibration harness.
    pub cpu: u32,
    /// Relative measured GPU execution cost, normalized by the calibration harness.
    pub gpu: u32,
    /// Estimated transient memory footprint in bytes.
    pub memory_bytes: u64,
    /// Relative memory-bandwidth cost.
    pub memory_bandwidth: u32,
    /// Relative storage I/O cost.
    pub storage_io: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkClass {
    InteractiveInput,
    ActiveStrokeRender,
    VisibleTile,
    PredictiveTile,
    Import,
    Export,
    Thumbnail,
    HistoryPreview,
}

impl WorkClass {
    pub const fn is_interactive(self) -> bool {
        matches!(self, Self::InteractiveInput | Self::ActiveStrokeRender | Self::VisibleTile)
    }

    pub const fn may_be_deferred(self) -> bool {
        !self.is_interactive()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkloadDemand {
    pub class: WorkClass,
    pub cost: ResourceCost,
    pub deadline_after: Option<Duration>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ResourceCredits {
    pub cpu: u64,
    pub gpu: u64,
    pub memory_bytes: u64,
    pub memory_bandwidth: u64,
    pub storage_io: u64,
}

impl ResourceCredits {
    pub fn fits(self, cost: ResourceCost) -> bool {
        u64::from(cost.cpu) <= self.cpu
            && u64::from(cost.gpu) <= self.gpu
            && cost.memory_bytes <= self.memory_bytes
            && u64::from(cost.memory_bandwidth) <= self.memory_bandwidth
            && u64::from(cost.storage_io) <= self.storage_io
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourcePressure {
    Normal,
    Contended,
    Critical,
}

/// Conservative classification from independent signals. Unknown telemetry does not trigger a
/// false critical state; OS-provided pressure should be added by platform adapters when available.
pub fn classify_pressure(snapshot: DeviceSnapshot) -> ResourcePressure {
    let memory = snapshot.memory;
    // Byte rates and page rates have different units. Never add them or compare page counts
    // against a byte threshold: page size is platform-specific and intentionally not guessed.
    let swap_bytes_per_second =
        memory.swap_in_bytes_per_second.unwrap_or(0).saturating_add(memory.swap_out_bytes_per_second.unwrap_or(0));
    let swap_pages_per_second =
        memory.swap_in_pages_per_second.unwrap_or(0).saturating_add(memory.swap_out_pages_per_second.unwrap_or(0));
    let swap_active = swap_bytes_per_second > 0 || swap_pages_per_second > 0;
    let major_faults = memory.major_faults_per_second.unwrap_or(0);
    let memory_ratio = memory
        .available_bytes
        .zip(memory.total_bytes)
        .filter(|(_, total)| *total > 0)
        .map(|(available, total)| available as f64 / total as f64);
    let gpu_busy = snapshot.gpu.utilization_basis_points.is_some_and(|v| v >= 9_000)
        || snapshot.gpu.queue_depth.is_some_and(|v| v >= 3);
    let cpu_busy = snapshot.cpu.utilization_basis_points.is_some_and(|v| v >= 9_000);
    let thermal = snapshot.cpu.thermal_throttled;

    if memory_ratio.is_some_and(|ratio| ratio <= 0.04)
        || swap_bytes_per_second >= 32 * 1024 * 1024
        || major_faults >= 128
    {
        ResourcePressure::Critical
    } else if memory_ratio.is_some_and(|ratio| ratio <= 0.12)
        || swap_active
        || major_faults > 0
        || gpu_busy
        || cpu_busy
        || thermal
    {
        ResourcePressure::Contended
    } else {
        ResourcePressure::Normal
    }
}

/// A resource allowance is a snapshot, not a lock or a shared mutable counter. Subsystems account
/// their own live allocations and periodically request a new allowance from the coordinator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceAllowance {
    pub credits: ResourceCredits,
    pub pressure: ResourcePressure,
    pub allow_speculation: bool,
}

/// Stateless admission policy. Interactive input is always admitted: it must append to the
/// authoritative document transaction stream without waiting for renderer resources.
pub fn admit_work(demand: WorkloadDemand, allowance: ResourceAllowance) -> bool {
    if demand.class == WorkClass::InteractiveInput {
        return true;
    }
    if demand.class.may_be_deferred()
        && !allowance.allow_speculation
        && matches!(demand.class, WorkClass::PredictiveTile | WorkClass::Thumbnail | WorkClass::HistoryPreview)
    {
        return false;
    }
    if allowance.pressure == ResourcePressure::Critical && demand.class.may_be_deferred() {
        return false;
    }
    allowance.credits.fits(demand.cost)
}

/// Feedback for tuning a workload's estimate. The sample is explicit about missed deadlines and
/// allocation failures; no device-model name is involved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PerformanceFeedback {
    pub cpu_elapsed: Duration,
    pub gpu_elapsed: Duration,
    pub allocation_elapsed: Duration,
    pub deadline_missed: bool,
    pub allocation_failed: bool,
}

/// Identity and expiry for speculative resource reservations. A lease reserves disposable
/// capacity only; it can never reserve or own authoritative document data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceReservationLease {
    pub owner: u64,
    pub expires_at_micros: u64,
    pub priority: u8,
    pub expected_work_micros: u64,
}

impl ResourceReservationLease {
    pub fn is_valid_at(self, now_micros: u64) -> bool {
        now_micros < self.expires_at_micros
    }
}

/// Measurement provenance. In particular, an OS working-set recommendation is not free memory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelemetryKind {
    Measured,
    Estimated,
    Recommended,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelemetrySource {
    OperatingSystem,
    GpuBackend,
    RuntimeBenchmark,
    ApplicationAccounting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelemetryConfidence {
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TelemetryObservation<T> {
    pub value: T,
    pub sampled_at_micros: u64,
    pub source: TelemetrySource,
    pub kind: TelemetryKind,
    pub confidence: TelemetryConfidence,
}

impl<T> TelemetryObservation<T> {
    pub fn is_fresh_at(self, now_micros: u64, max_age_micros: u64) -> bool {
        now_micros >= self.sampled_at_micros && now_micros - self.sampled_at_micros <= max_age_micros
    }
}

/// Queue and presentation timings for causal bottleneck attribution. Durations are independently
/// measured; consumers must not infer a GPU bottleneck merely from a slow presented frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AllocationTelemetry {
    pub requested_bytes: u64,
    pub available_bytes: Option<u64>,
    pub largest_successful_allocation_bytes: Option<u64>,
    pub attempts: u64,
    pub failures: u64,
    pub allocation_latency: Duration,
    pub churn_bytes: u64,
}

impl AllocationTelemetry {
    /// A failed large allocation despite nominal headroom is evidence of fragmentation, not
    /// proof: allocator-specific telemetry must corroborate it before changing policy.
    pub fn fragmentation_suspected(self) -> bool {
        self.failures > 0
            && self.available_bytes.is_some_and(|available| available >= self.requested_bytes)
            && self.largest_successful_allocation_bytes.is_some_and(|largest| largest < self.requested_bytes)
    }

    pub fn failure_basis_points(self) -> Option<u16> {
        (self.attempts > 0).then(|| (self.failures.min(self.attempts) * 10_000 / self.attempts).min(10_000) as u16)
    }
}

/// Stable brush workload identity for per-pipeline execution-cost calibration. Hashes are
/// produced by the caller from canonical brush parameters, not process-random hash state.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BrushWorkloadFingerprint {
    pub program_id: u128,
    pub program_version: u64,
    pub parameter_hash: u64,
    pub tile_density: u8,
    pub pixel_format: u8,
    pub backend_id: u64,
    pub pipeline_version: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RenderLatencyBreakdown {
    pub input_to_transaction: Duration,
    pub cpu_queue_wait: Duration,
    pub cpu_execution: Duration,
    pub gpu_queue_wait: Duration,
    pub gpu_execution: Duration,
    pub allocation_wait: Duration,
    pub presentation_wait: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Bottleneck {
    InputOrTransaction,
    CpuQueue,
    CpuExecution,
    GpuQueue,
    GpuExecution,
    Allocation,
    Presentation,
    Unattributed,
}

pub fn dominant_bottleneck(latency: RenderLatencyBreakdown) -> Bottleneck {
    let stages = [
        (Bottleneck::InputOrTransaction, latency.input_to_transaction),
        (Bottleneck::CpuQueue, latency.cpu_queue_wait),
        (Bottleneck::CpuExecution, latency.cpu_execution),
        (Bottleneck::GpuQueue, latency.gpu_queue_wait),
        (Bottleneck::GpuExecution, latency.gpu_execution),
        (Bottleneck::Allocation, latency.allocation_wait),
        (Bottleneck::Presentation, latency.presentation_wait),
    ];
    stages
        .into_iter()
        .max_by_key(|(_, duration)| *duration)
        .filter(|(_, duration)| !duration.is_zero())
        .map_or(Bottleneck::Unattributed, |(cause, _)| cause)
}

/// Priority aging lets background work make progress without allowing it to overtake live input.
pub fn aged_priority(base: u8, waited: Duration, aging_interval: Duration, maximum: u8) -> u8 {
    if aging_interval.is_zero() {
        return base.min(maximum);
    }
    let steps = (waited.as_nanos() / aging_interval.as_nanos()).min(u128::from(u8::MAX)) as u8;
    base.saturating_add(steps).min(maximum)
}

/// Multiplicative, bounded cost correction. A missed deadline or allocation failure raises the
/// estimate quickly; successful work slowly converges it downward without oscillating sharply.
pub fn update_cost_estimate(current: u32, feedback: PerformanceFeedback) -> u32 {
    let pressure = feedback.deadline_missed || feedback.allocation_failed;
    if pressure { current.saturating_mul(5).div_ceil(4).max(1) } else { current.saturating_mul(15).div_ceil(16).max(1) }
}

/// Chooses the next GPU submission size from measured completion time while retaining an API- or
/// driver-derived hard upper bound. The hard bound is a safety constraint, not a performance tier.
pub fn next_gpu_chunk_bytes(
    current_bytes: u64,
    measured: Duration,
    target: Duration,
    minimum_bytes: u64,
    device_safe_max_bytes: u64,
) -> u64 {
    let minimum = minimum_bytes.max(1).min(device_safe_max_bytes.max(1));
    let maximum = device_safe_max_bytes.max(minimum);
    let current = current_bytes.clamp(minimum, maximum);
    if measured.is_zero() || target.is_zero() {
        return current;
    }
    let scaled = u128::from(current).saturating_mul(target.as_nanos()) / measured.as_nanos();
    let lower = u128::from(current / 2).max(u128::from(minimum));
    let upper = u128::from(current).saturating_mul(2).min(u128::from(maximum));
    u64::try_from(scaled.clamp(lower, upper)).unwrap_or(maximum).clamp(minimum, maximum)
}

/// Linux `/proc` sampler. It reports only portable kernel counters; GPU and thermal telemetry
/// remain unknown unless a backend-specific adapter supplies them.
#[cfg(target_os = "linux")]
pub struct LinuxTelemetrySampler {
    previous: Option<(std::time::Instant, u64, u64, u64, u64, u64)>,
}

#[cfg(target_os = "linux")]
impl Default for LinuxTelemetrySampler {
    fn default() -> Self {
        Self { previous: None }
    }
}

#[cfg(target_os = "linux")]
impl LinuxTelemetrySampler {
    pub fn sample(&mut self) -> std::io::Result<DeviceSnapshot> {
        let meminfo = std::fs::read_to_string("/proc/meminfo")?;
        let vmstat = std::fs::read_to_string("/proc/vmstat")?;
        let stat = std::fs::read_to_string("/proc/stat")?;
        let process = std::fs::read_to_string("/proc/self/status")?;
        let now = std::time::Instant::now();
        let total = proc_kib(&meminfo, "MemTotal:").unwrap_or(0).saturating_mul(1024);
        let available = proc_kib(&meminfo, "MemAvailable:").unwrap_or(0).saturating_mul(1024);
        let rss = proc_kib(&process, "VmRSS:").unwrap_or(0).saturating_mul(1024);
        let (cpu_total, cpu_idle) = proc_cpu(&stat).unwrap_or((0, 0));
        let swap_in = proc_counter(&vmstat, "pswpin").unwrap_or(0);
        let swap_out = proc_counter(&vmstat, "pswpout").unwrap_or(0);
        let major_faults = proc_counter(&vmstat, "pgmajfault").unwrap_or(0);
        let rates = self.previous.map(|(at, old_total, old_idle, old_in, old_out, old_faults)| {
            let elapsed = now.duration_since(at).as_secs_f64().max(f64::MIN_POSITIVE);
            let cpu_delta = cpu_total.saturating_sub(old_total);
            let idle_delta = cpu_idle.saturating_sub(old_idle);
            let utilization = if cpu_delta == 0 {
                None
            } else {
                Some(((cpu_delta.saturating_sub(idle_delta) as f64 / cpu_delta as f64) * 10_000.0).clamp(0.0, 10_000.0)
                    as u16)
            };
            let rate = |current: u64, previous: u64| Some((current.saturating_sub(previous) as f64 / elapsed) as u64);
            (utilization, rate(swap_in, old_in), rate(swap_out, old_out), rate(major_faults, old_faults))
        });
        self.previous = Some((now, cpu_total, cpu_idle, swap_in, swap_out, major_faults));
        let utilization = rates.and_then(|sample| sample.0);
        let swap_in_rate = rates.and_then(|sample| sample.1);
        let swap_out_rate = rates.and_then(|sample| sample.2);
        let fault_rate = rates.and_then(|sample| sample.3);
        Ok(DeviceSnapshot {
            sampled_at_micros: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros()
                .min(u128::from(u64::MAX)) as u64,
            cpu: CpuTelemetry {
                logical_processors: std::thread::available_parallelism().ok().and_then(|n| u16::try_from(n.get()).ok()),
                utilization_basis_points: utilization,
                ..Default::default()
            },
            memory: MemoryTelemetry {
                total_bytes: (total > 0).then_some(total),
                available_bytes: (available > 0).then_some(available),
                process_resident_bytes: (rss > 0).then_some(rss),
                swap_in_pages_per_second: swap_in_rate,
                swap_out_pages_per_second: swap_out_rate,
                major_faults_per_second: fault_rate,
                ..Default::default()
            },
            ..Default::default()
        })
    }
}

#[cfg(target_os = "linux")]
fn proc_kib(contents: &str, key: &str) -> Option<u64> {
    contents.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        let mut fields = rest.split_whitespace();
        let value = fields.next()?.parse::<u64>().ok()?;
        (fields.next()? == "kB").then_some(value)
    })
}

#[cfg(target_os = "linux")]
fn proc_counter(contents: &str, key: &str) -> Option<u64> {
    contents.lines().find_map(|line| {
        let (name, value) = line.split_once(char::is_whitespace)?;
        (name == key).then(|| value.trim().parse().ok()).flatten()
    })
}

#[cfg(target_os = "linux")]
fn proc_cpu(contents: &str) -> Option<(u64, u64)> {
    let line = contents.lines().find(|line| line.starts_with("cpu "))?;
    let values = line.split_whitespace().skip(1).map(str::parse::<u64>).collect::<Result<Vec<_>, _>>().ok()?;
    if values.len() < 4 {
        return None;
    }
    let total = values.iter().copied().fold(0u64, u64::saturating_add);
    Some((total, values[3].saturating_add(values.get(4).copied().unwrap_or(0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowance(pressure: ResourcePressure, allow_speculation: bool) -> ResourceAllowance {
        ResourceAllowance {
            credits: ResourceCredits { cpu: 10, gpu: 10, memory_bytes: 1024, memory_bandwidth: 10, storage_io: 10 },
            pressure,
            allow_speculation,
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_sampler_reads_live_process_and_system_memory() {
        let mut sampler = LinuxTelemetrySampler::default();
        let snapshot = sampler.sample().expect("read Linux telemetry");
        assert!(snapshot.memory.total_bytes.is_some_and(|bytes| bytes > 0));
        assert!(snapshot.memory.available_bytes.is_some_and(|bytes| bytes > 0));
        assert!(snapshot.memory.process_resident_bytes.is_some_and(|bytes| bytes > 0));
        assert!(snapshot.cpu.logical_processors.is_some_and(|count| count > 0));
        assert!(sampler.sample().is_ok(), "subsequent samples must remain available");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_proc_parsers_read_memory_vmstat_and_cpu_counters() {
        assert_eq!(proc_kib("MemTotal: 8192 kB\nMemAvailable: 4096 kB", "MemTotal:"), Some(8192));
        assert_eq!(proc_counter("pswpin 12\npgmajfault 8", "pgmajfault"), Some(8));
        assert_eq!(proc_cpu("cpu 10 2 3 40 5 1 1 0 0 0"), Some((62, 45)));
    }

    #[test]
    fn linux_page_rates_are_not_mistaken_for_byte_thresholds() {
        let snapshot = DeviceSnapshot {
            memory: MemoryTelemetry { swap_in_pages_per_second: Some(1_000_000), ..Default::default() },
            ..Default::default()
        };
        assert_eq!(classify_pressure(snapshot), ResourcePressure::Contended);
    }

    #[test]
    fn thermal_pressure_defers_speculation_without_changing_render_fidelity() {
        let snapshot = DeviceSnapshot {
            cpu: CpuTelemetry { thermal_throttled: true, ..Default::default() },
            ..Default::default()
        };
        assert_eq!(classify_pressure(snapshot), ResourcePressure::Contended);
        let visible =
            WorkloadDemand { class: WorkClass::VisibleTile, cost: ResourceCost::default(), deadline_after: None };
        assert!(admit_work(visible, allowance(ResourcePressure::Contended, false)));
    }

    #[test]
    fn reservation_leases_expire_and_are_owner_scoped_values() {
        let lease =
            ResourceReservationLease { owner: 42, expires_at_micros: 1_500, priority: 2, expected_work_micros: 300 };
        assert!(lease.is_valid_at(1_499));
        assert!(!lease.is_valid_at(1_500));
    }

    #[test]
    fn future_telemetry_timestamp_is_not_fresh() {
        let observation = TelemetryObservation {
            value: 1u8,
            sampled_at_micros: 101,
            source: TelemetrySource::OperatingSystem,
            kind: TelemetryKind::Measured,
            confidence: TelemetryConfidence::High,
        };
        assert!(!observation.is_fresh_at(100, 10));
    }

    #[test]
    fn allocation_failures_with_headroom_flag_fragmentation_for_investigation() {
        let allocation = AllocationTelemetry {
            requested_bytes: 16 << 20,
            available_bytes: Some(64 << 20),
            largest_successful_allocation_bytes: Some(8 << 20),
            attempts: 100,
            failures: 4,
            allocation_latency: Duration::from_millis(12),
            churn_bytes: 128 << 20,
        };
        assert!(allocation.fragmentation_suspected());
        assert_eq!(allocation.failure_basis_points(), Some(400));
    }

    #[test]
    fn telemetry_observations_preserve_provenance_and_age() {
        let observation = TelemetryObservation {
            value: 1024u64,
            sampled_at_micros: 100,
            source: TelemetrySource::GpuBackend,
            kind: TelemetryKind::Recommended,
            confidence: TelemetryConfidence::Medium,
        };
        assert!(observation.is_fresh_at(150, 100));
        assert!(!observation.is_fresh_at(250, 100));
        assert_eq!(observation.kind, TelemetryKind::Recommended);
    }

    #[test]
    fn latency_breakdown_identifies_the_largest_measured_stage() {
        let latency = RenderLatencyBreakdown {
            cpu_queue_wait: Duration::from_millis(2),
            gpu_execution: Duration::from_millis(18),
            presentation_wait: Duration::from_millis(4),
            ..Default::default()
        };
        assert_eq!(dominant_bottleneck(latency), Bottleneck::GpuExecution);
        assert_eq!(dominant_bottleneck(RenderLatencyBreakdown::default()), Bottleneck::Unattributed);
    }

    #[test]
    fn priority_aging_is_bounded_and_never_wraps() {
        assert_eq!(aged_priority(2, Duration::from_secs(9), Duration::from_secs(2), 8), 6);
        assert_eq!(aged_priority(250, Duration::from_secs(99), Duration::from_millis(1), 255), 255);
    }

    #[test]
    fn missing_telemetry_is_unknown_not_zero_capacity() {
        assert_eq!(classify_pressure(DeviceSnapshot::default()), ResourcePressure::Normal);
    }

    #[test]
    fn swap_and_major_faults_raise_pressure_before_ram_exhaustion() {
        let snapshot = DeviceSnapshot {
            memory: MemoryTelemetry {
                total_bytes: Some(8 * 1024 * 1024 * 1024),
                available_bytes: Some(4 * 1024 * 1024 * 1024),
                swap_out_bytes_per_second: Some(1024 * 1024),
                major_faults_per_second: Some(2),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(classify_pressure(snapshot), ResourcePressure::Contended);
    }

    #[test]
    fn independent_cpu_gpu_and_memory_credits_gate_expensive_work() {
        let demand = WorkloadDemand {
            class: WorkClass::VisibleTile,
            cost: ResourceCost { cpu: 2, gpu: 12, memory_bytes: 512, memory_bandwidth: 2, storage_io: 0 },
            deadline_after: Some(Duration::from_millis(16)),
        };
        assert!(!admit_work(demand, allowance(ResourcePressure::Normal, true)));
        let input = WorkloadDemand { class: WorkClass::InteractiveInput, ..demand };
        assert!(admit_work(input, allowance(ResourcePressure::Critical, false)));
    }

    #[test]
    fn critical_pressure_defers_speculation_but_not_visible_work_within_allowance() {
        let predictive = WorkloadDemand {
            class: WorkClass::PredictiveTile,
            cost: ResourceCost { cpu: 1, gpu: 1, memory_bytes: 1, memory_bandwidth: 1, storage_io: 0 },
            deadline_after: None,
        };
        assert!(!admit_work(predictive, allowance(ResourcePressure::Critical, true)));
        let visible = WorkloadDemand { class: WorkClass::VisibleTile, ..predictive };
        assert!(admit_work(visible, allowance(ResourcePressure::Critical, true)));
    }

    #[test]
    fn gpu_chunk_size_tracks_measured_execution_with_a_hard_device_bound() {
        let target = Duration::from_millis(8);
        assert_eq!(next_gpu_chunk_bytes(8_000, Duration::from_millis(16), target, 1_000, 32_000), 4_000);
        assert_eq!(next_gpu_chunk_bytes(8_000, Duration::from_millis(4), target, 1_000, 10_000), 10_000);
        assert_eq!(next_gpu_chunk_bytes(8_000, Duration::ZERO, target, 1_000, 32_000), 8_000);
    }

    #[test]
    fn feedback_increases_cost_after_deadline_miss_and_slowly_decays_after_success() {
        let failed = PerformanceFeedback {
            cpu_elapsed: Duration::ZERO,
            gpu_elapsed: Duration::from_millis(30),
            allocation_elapsed: Duration::ZERO,
            deadline_missed: true,
            allocation_failed: false,
        };
        assert!(update_cost_estimate(100, failed) > 100);
        let success = PerformanceFeedback { deadline_missed: false, ..failed };
        assert!(update_cost_estimate(100, success) < 100);
    }
}
