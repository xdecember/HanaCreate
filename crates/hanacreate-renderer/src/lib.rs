//! Resource admission and tile residency policy for the HanaCreate renderer.
//!
//! Platform adapters provide measured memory inputs; this crate owns resource admission, CPU
//! reference rasterization, and the wgpu stamp kernel. A zero value can never mean unlimited GPU
//! residency, and cache admission failure is a render fallback rather than a paint failure.

use hanacreate_document::{
    AffineTransform, BlendMode, BrushInput, BrushNodeKind, BrushProgram, BrushProgramError, ContentId, Fixed, Layer,
    LayerContent, LinearRgba16, Opacity, ProceduralStroke, StampShape, StandardPaintContent,
    StandardPaintOperationKind, StrokeSample, TileCoord,
};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;
use std::num::{NonZeroU64, NonZeroUsize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeviceMemory {
    pub total_system_bytes: u64,
    pub available_system_bytes: u64,
    pub gpu_memory_cap_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryBudgets {
    cpu_decoded_tiles: NonZeroU64,
    gpu_resident_tiles: NonZeroU64,
    gpu_working_set: NonZeroU64,
}

impl MemoryBudgets {
    pub const fn new(
        cpu_decoded_tiles: NonZeroU64,
        gpu_resident_tiles: NonZeroU64,
        gpu_working_set: NonZeroU64,
    ) -> Self {
        Self { cpu_decoded_tiles, gpu_resident_tiles, gpu_working_set }
    }

    pub const fn cpu_decoded_tiles(self) -> u64 {
        self.cpu_decoded_tiles.get()
    }

    pub const fn gpu_resident_tiles(self) -> u64 {
        self.gpu_resident_tiles.get()
    }

    pub const fn gpu_working_set(self) -> u64 {
        self.gpu_working_set.get()
    }

    /// Derives a bounded starting profile from live system memory and an optional platform GPU
    /// cap. The managed pool never exceeds one quarter of total RAM or half of currently
    /// available RAM. GPU working textures receive one quarter of the GPU pool; the remainder is
    /// the resident tile cache. This is a conservative bootstrap policy, not a measured optimum.
    pub fn conservative(device: DeviceMemory) -> Result<Self, BudgetError> {
        if device.total_system_bytes == 0 || device.available_system_bytes == 0 {
            return Err(BudgetError::InvalidMemoryInput);
        }
        let managed = (device.total_system_bytes / 4).min(device.available_system_bytes / 2);
        if managed < 4 {
            return Err(BudgetError::InsufficientMemory);
        }

        let requested_gpu_pool = device.gpu_memory_cap_bytes.unwrap_or(managed / 2);
        let gpu_pool = requested_gpu_pool.min(managed.saturating_mul(2) / 3);
        if gpu_pool < 2 || gpu_pool >= managed {
            return Err(BudgetError::InsufficientMemory);
        }

        let gpu_working = (gpu_pool / 4).max(1);
        let gpu_resident = gpu_pool - gpu_working;
        let cpu_decoded = managed - gpu_pool;

        Ok(Self {
            cpu_decoded_tiles: NonZeroU64::new(cpu_decoded).ok_or(BudgetError::InsufficientMemory)?,
            gpu_resident_tiles: NonZeroU64::new(gpu_resident).ok_or(BudgetError::InsufficientMemory)?,
            gpu_working_set: NonZeroU64::new(gpu_working).ok_or(BudgetError::InsufficientMemory)?,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BudgetError {
    InvalidMemoryInput,
    InsufficientMemory,
    RequestExceedsCapacity,
    WouldExceedBudget,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TilePriority {
    Background,
    Prefetch,
    Visible,
    ActiveEdit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ResidentEntry {
    bytes: u64,
    priority: TilePriority,
    last_used: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Admission<K> {
    pub evicted: Vec<K>,
    pub used_bytes: u64,
}

/// A cache miss is a rendering-quality decision, never a document-editing failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RenderAdmission<K> {
    Cached(Admission<K>),
    RenderOnDemand { reason: BudgetError },
}

pub struct ResidencyPool<K> {
    capacity: NonZeroU64,
    used_bytes: u64,
    clock: u64,
    entries: HashMap<K, ResidentEntry>,
}

impl<K> ResidencyPool<K>
where
    K: Clone + Eq + Hash,
{
    pub fn new(capacity: NonZeroU64) -> Self {
        Self { capacity, used_bytes: 0, clock: 0, entries: HashMap::new() }
    }

    pub fn capacity(&self) -> u64 {
        self.capacity.get()
    }

    pub fn used_bytes(&self) -> u64 {
        self.used_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn reserve(&mut self, key: K, bytes: u64, priority: TilePriority) -> Result<Admission<K>, BudgetError> {
        if bytes > self.capacity() {
            return Err(BudgetError::RequestExceedsCapacity);
        }

        let previous = self.entries.remove(&key);
        let effective_priority = previous.map_or(priority, |entry| entry.priority.max(priority));
        if let Some(entry) = previous {
            self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        }

        let mut evicted = Vec::new();
        let mut evicted_entries: Vec<(K, ResidentEntry)> = Vec::new();
        while self.used_bytes.saturating_add(bytes) > self.capacity() {
            let victim = self
                .entries
                .iter()
                .filter(|(_, entry)| {
                    entry.priority < effective_priority
                        || (entry.priority == effective_priority && effective_priority != TilePriority::ActiveEdit)
                })
                .min_by_key(|(_, entry)| (entry.priority, entry.last_used))
                .map(|(candidate, _)| candidate.clone());

            let Some(victim) = victim else {
                if let Some(entry) = previous {
                    self.used_bytes = self.used_bytes.saturating_add(entry.bytes);
                    self.entries.insert(key, entry);
                }
                for (evicted_key, entry) in evicted_entries {
                    self.used_bytes = self.used_bytes.saturating_add(entry.bytes);
                    self.entries.insert(evicted_key, entry);
                }
                return Err(BudgetError::WouldExceedBudget);
            };

            if let Some(entry) = self.entries.remove(&victim) {
                self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
                evicted.push(victim.clone());
                evicted_entries.push((victim, entry));
            }
        }

        self.clock = self.clock.wrapping_add(1);
        self.entries.insert(key, ResidentEntry { bytes, priority: effective_priority, last_used: self.clock });
        self.used_bytes = self.used_bytes.saturating_add(bytes);
        Ok(Admission { evicted, used_bytes: self.used_bytes })
    }

    /// Attempts to cache a derived render tile. If it cannot fit, the caller should lower LOD,
    /// render a smaller region, or use the CPU path. This API deliberately cannot reject a paint edit.
    pub fn reserve_render_cache(&mut self, key: K, bytes: u64, priority: TilePriority) -> RenderAdmission<K> {
        match self.reserve(key, bytes, priority) {
            Ok(admission) => RenderAdmission::Cached(admission),
            Err(reason) => RenderAdmission::RenderOnDemand { reason },
        }
    }

    pub fn touch(&mut self, key: &K, priority: TilePriority) -> bool {
        let Some(entry) = self.entries.get_mut(key) else {
            return false;
        };
        self.clock = self.clock.wrapping_add(1);
        entry.priority = entry.priority.max(priority);
        entry.last_used = self.clock;
        true
    }

    pub fn remove(&mut self, key: &K) -> bool {
        let Some(entry) = self.entries.remove(key) else {
            return false;
        };
        self.used_bytes = self.used_bytes.saturating_sub(entry.bytes);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nz(value: u64) -> NonZeroU64 {
        NonZeroU64::new(value).expect("positive budget")
    }

    #[test]
    fn conservative_budget_is_nonzero_and_within_managed_memory() {
        let budgets = MemoryBudgets::conservative(DeviceMemory {
            total_system_bytes: 8 * 1024 * 1024 * 1024,
            available_system_bytes: 4 * 1024 * 1024 * 1024,
            gpu_memory_cap_bytes: Some(1024 * 1024 * 1024),
        })
        .expect("valid device memory");

        let managed = budgets.cpu_decoded_tiles() + budgets.gpu_resident_tiles() + budgets.gpu_working_set();
        assert!(managed <= 2 * 1024 * 1024 * 1024);
        assert!(budgets.cpu_decoded_tiles() > 0);
        assert!(budgets.gpu_resident_tiles() > 0);
        assert!(budgets.gpu_working_set() > 0);
    }

    #[test]
    fn zero_memory_inputs_are_rejected() {
        assert_eq!(
            MemoryBudgets::conservative(DeviceMemory {
                total_system_bytes: 0,
                available_system_bytes: 0,
                gpu_memory_cap_bytes: None,
            }),
            Err(BudgetError::InvalidMemoryInput)
        );
    }

    #[test]
    fn pool_evicts_background_before_visible_tiles() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("background", 60, TilePriority::Background).expect("admit background");
        pool.reserve("visible", 30, TilePriority::Visible).expect("admit visible");

        let admission = pool.reserve("active", 50, TilePriority::ActiveEdit).expect("active edit evicts background");

        assert_eq!(admission.evicted, vec!["background"]);
        assert_eq!(pool.used_bytes(), 80);
        assert!(pool.touch(&"active", TilePriority::ActiveEdit));
    }

    #[test]
    fn reserving_an_existing_tile_does_not_demote_its_priority() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("active", 60, TilePriority::ActiveEdit).expect("admit active tile");
        pool.reserve("active", 60, TilePriority::Background).expect("refresh active tile");

        assert_eq!(pool.reserve("next-active", 50, TilePriority::ActiveEdit), Err(BudgetError::WouldExceedBudget));
        assert_eq!(pool.used_bytes(), 60);
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn failed_gpu_cache_admission_falls_back_without_rejecting_the_edit() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("active-a", 60, TilePriority::ActiveEdit).expect("admit first active tile");
        let result = pool.reserve_render_cache("active-b", 60, TilePriority::ActiveEdit);
        assert_eq!(result, RenderAdmission::RenderOnDemand { reason: BudgetError::WouldExceedBudget });
        assert_eq!(pool.used_bytes(), 60);
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn active_edits_cannot_evict_other_active_edits() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("stroke-a", 60, TilePriority::ActiveEdit).expect("admit first stroke");

        assert_eq!(pool.reserve("stroke-b", 60, TilePriority::ActiveEdit), Err(BudgetError::WouldExceedBudget));
        assert_eq!(pool.used_bytes(), 60);
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn failed_admission_restores_tiles_evicted_during_the_attempt() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("background", 30, TilePriority::Background).expect("admit background");
        pool.reserve("active", 60, TilePriority::ActiveEdit).expect("admit active");

        assert_eq!(pool.reserve("next-active", 50, TilePriority::ActiveEdit), Err(BudgetError::WouldExceedBudget));
        assert_eq!(pool.used_bytes(), 90);
        assert_eq!(pool.len(), 2);
        assert!(pool.touch(&"background", TilePriority::Background));
    }

    #[test]
    fn oversized_requests_are_rejected_without_changing_residency() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("tile", 40, TilePriority::Visible).expect("admit tile");

        assert_eq!(pool.reserve("too-large", 101, TilePriority::ActiveEdit), Err(BudgetError::RequestExceedsCapacity));
        assert_eq!(pool.used_bytes(), 40);
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn a_failed_replacement_preserves_the_existing_entry() {
        let mut pool = ResidencyPool::new(nz(100));
        pool.reserve("visible", 70, TilePriority::Visible).expect("admit visible");

        assert_eq!(pool.reserve("visible", 110, TilePriority::ActiveEdit), Err(BudgetError::RequestExceedsCapacity));
        assert_eq!(pool.used_bytes(), 70);
        assert_eq!(pool.len(), 1);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LogicalTileSpec {
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: u32,
    pub height: u32,
    pub pixels_per_logical_unit_x: f64,
    pub pixels_per_logical_unit_y: f64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CpuTile {
    pub width: u32,
    pub height: u32,
    /// Linear-light, premultiplied RGBA16 pixels in row-major order.
    pub pixels: Vec<LinearRgba16>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CpuRenderError {
    InvalidTile,
    TileTooLarge,
    InvalidBrushProgram(BrushProgramError),
    InvalidStroke,
    TooManyStamps,
    WrongLayerContent,
    MissingStrokePayload(ContentId),
    InvalidStrokePayload(ContentId),
    PixelEffectRequiresRasterBackend(ContentId),
    UnsupportedLayerContent,
}

impl std::fmt::Display for CpuRenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CPU render failed: {self:?}")
    }
}
impl std::error::Error for CpuRenderError {}

/// A resolved stamp command. It is derived from the retained stroke and brush program and can be
/// consumed by either the CPU reference rasterizer or the wgpu backend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluatedStamp {
    pub center_x: f64,
    pub center_y: f64,
    pub radius: f64,
    pub opacity: u16,
    pub color: LinearRgba16,
    pub shape: StampShape,
}

/// Evaluates retained samples and the declarative brush program into deterministic stamp commands.
/// This is the semantic brush evaluator; GPU shaders are not the source of truth.
pub fn evaluate_procedural_stroke(stroke: &ProceduralStroke) -> Result<Vec<EvaluatedStamp>, CpuRenderError> {
    stroke.validate().map_err(|error| match error {
        hanacreate_document::StrokePayloadError::InvalidBrushProgram(program) => {
            CpuRenderError::InvalidBrushProgram(program)
        }
        _ => CpuRenderError::InvalidStroke,
    })?;
    let mut stamps = Vec::new();
    if stroke.samples.len() == 1 {
        if let Some(sample) = stroke.samples.first().copied()
            && let Some(stamp) = evaluate_sample(stroke, sample, 0.0, 0)?
        {
            stamps.push(stamp);
        }
        return Ok(stamps);
    }
    let mut next_stamp_index = 0u64;
    for (segment_index, pair) in stroke.samples.windows(2).enumerate() {
        let Some(from) = pair.first().copied() else {
            continue;
        };
        let Some(to) = pair.get(1).copied() else {
            continue;
        };
        let (x0, y0) = transformed_position(from, stroke.transform);
        let (x1, y1) = transformed_position(to, stroke.transform);
        let distance = (x1 - x0).hypot(y1 - y0);
        let step = stroke.base_diameter.to_f64() * stroke.program.spacing.to_f64();
        let stamp_count = (distance / step).ceil().clamp(1.0, 1_000_000.0) as u32;
        let first_stamp = if segment_index == 0 { 0 } else { 1 };
        for index in first_stamp..=stamp_count {
            if stamps.len() >= 1_000_000 {
                return Err(CpuRenderError::TooManyStamps);
            }
            let t = f64::from(index) / f64::from(stamp_count);
            let sample = interpolate_sample(from, to, t);
            let speed = if to.timestamp_ns > from.timestamp_ns {
                distance / ((to.timestamp_ns - from.timestamp_ns) as f64 / 1_000_000_000.0) / 1000.0
            } else {
                0.0
            };
            if let Some(stamp) = evaluate_sample(stroke, sample, speed.clamp(0.0, 1.0), next_stamp_index)? {
                stamps.push(stamp);
            }
            next_stamp_index = next_stamp_index.saturating_add(1);
        }
    }
    Ok(stamps)
}

fn evaluate_sample(
    stroke: &ProceduralStroke,
    sample: StrokeSample,
    speed: f64,
    stamp_index: u64,
) -> Result<Option<EvaluatedStamp>, CpuRenderError> {
    let (diameter_factor, opacity) =
        evaluate_program(&stroke.program, sample, speed, stroke.deterministic_seed, stamp_index)?;
    let radius = stroke.base_diameter.to_f64() * diameter_factor * 0.5;
    if radius <= 0.0 || opacity <= 0.0 {
        return Ok(None);
    }
    let (center_x, center_y) = transformed_position(sample, stroke.transform);
    Ok(Some(EvaluatedStamp {
        center_x,
        center_y,
        radius,
        opacity: (opacity * 65_535.0).round().clamp(0.0, 65_535.0) as u16,
        color: stroke.color,
        shape: stroke.program.shape,
    }))
}

/// CPU reference rasterizer for evaluated stamp commands. Output is linear-light premultiplied RGBA16.
pub fn render_evaluated_stamps(stamps: &[EvaluatedStamp], tile: LogicalTileSpec) -> Result<CpuTile, CpuRenderError> {
    if tile.width == 0
        || tile.height == 0
        || !tile.pixels_per_logical_unit_x.is_finite()
        || !tile.pixels_per_logical_unit_y.is_finite()
        || tile.pixels_per_logical_unit_x <= 0.0
        || tile.pixels_per_logical_unit_y <= 0.0
        || !tile.origin_x.is_finite()
        || !tile.origin_y.is_finite()
    {
        return Err(CpuRenderError::InvalidTile);
    }
    let count = u64::from(tile.width).checked_mul(u64::from(tile.height)).ok_or(CpuRenderError::TileTooLarge)?;
    if count > 16_777_216 {
        return Err(CpuRenderError::TileTooLarge);
    }
    let mut output = CpuTile {
        width: tile.width,
        height: tile.height,
        pixels: vec![LinearRgba16 { red: 0, green: 0, blue: 0, alpha: 0 }; count as usize],
    };
    for stamp in stamps {
        stamp_evaluated(*stamp, tile, &mut output);
    }
    Ok(output)
}

/// Renders a stroke at a requested tile density using the CPU reference evaluator.
pub fn render_procedural_stroke(stroke: &ProceduralStroke, tile: LogicalTileSpec) -> Result<CpuTile, CpuRenderError> {
    let stamps = evaluate_procedural_stroke(stroke)?;
    render_evaluated_stamps(&stamps, tile)
}

/// Resolves content-addressed Standard Paint strokes from the immutable object store.
pub fn resolve_standard_paint_strokes(
    content: &StandardPaintContent,
    objects: &std::collections::BTreeMap<[u8; 32], std::sync::Arc<[u8]>>,
) -> Result<Vec<ProceduralStroke>, CpuRenderError> {
    let mut strokes = Vec::new();
    for operation in &content.operations {
        match &operation.kind {
            StandardPaintOperationKind::ProceduralStroke { payload } => {
                let bytes = objects.get(payload.digest()).ok_or(CpuRenderError::MissingStrokePayload(*payload))?;
                let stroke = ProceduralStroke::decode_payload(bytes)
                    .map_err(|_| CpuRenderError::InvalidStrokePayload(*payload))?;
                strokes.push(stroke);
            }
            StandardPaintOperationKind::PixelEffect(effect) => {
                return Err(CpuRenderError::PixelEffectRequiresRasterBackend(effect.output_checkpoint));
            }
        }
    }
    Ok(strokes)
}

/// CPU reference renderer for an isolated Standard Paint layer. Layer opacity and blend mode are
/// applied later by `composite_layer_tile`, when the layer is composited over its backdrop.
pub fn render_standard_paint_layer_tile(
    layer: &Layer,
    objects: &std::collections::BTreeMap<[u8; 32], std::sync::Arc<[u8]>>,
    tile: LogicalTileSpec,
) -> Result<CpuTile, CpuRenderError> {
    let LayerContent::StandardPaint(content) = &layer.content else {
        return Err(CpuRenderError::WrongLayerContent);
    };
    let strokes = resolve_standard_paint_strokes(content, objects)?;
    let mut layer_pixels = render_evaluated_stamps(&[], tile)?;
    for stroke in &strokes {
        let stroke_tile = render_procedural_stroke(stroke, tile)?;
        composite_layer_tile(&mut layer_pixels, &stroke_tile, 1.0, stroke.blend_mode)?;
    }
    Ok(layer_pixels)
}

/// Composites a premultiplied linear RGBA16 layer over a backdrop using the document's blend mode.
pub fn composite_layer_tile(
    destination: &mut CpuTile,
    source: &CpuTile,
    opacity: f64,
    mode: BlendMode,
) -> Result<(), CpuRenderError> {
    if destination.width != source.width
        || destination.height != source.height
        || !opacity.is_finite()
        || !(0.0..=1.0).contains(&opacity)
    {
        return Err(CpuRenderError::InvalidTile);
    }
    for (backdrop, source_pixel) in destination.pixels.iter_mut().zip(source.pixels.iter()) {
        let b_alpha = f64::from(backdrop.alpha) / 65_535.0;
        let s_alpha = f64::from(source_pixel.alpha) / 65_535.0 * opacity;
        let inverse_source = 1.0 - s_alpha;
        if mode == BlendMode::Shade {
            let shade = |b: u16, s: u16| {
                let backdrop = f64::from(b) / 65_535.0;
                let source = f64::from(s) / 65_535.0 * opacity;
                to_u16(backdrop.min(source + backdrop * inverse_source))
            };
            backdrop.red = shade(backdrop.red, source_pixel.red);
            backdrop.green = shade(backdrop.green, source_pixel.green);
            backdrop.blue = shade(backdrop.blue, source_pixel.blue);
            // Shade uses the upstream component-wise minimum and preserves backdrop alpha.
            continue;
        }
        let backdrop_rgb = straight_rgb(*backdrop);
        let source_rgb = straight_rgb(*source_pixel);
        let mixed = blend_rgb(backdrop_rgb, source_rgb, mode);
        let composite_channel = |backdrop_premul: u16, source_straight: f64, blend: f64| {
            let backdrop_premul = f64::from(backdrop_premul) / 65_535.0;
            let value = s_alpha * (1.0 - b_alpha) * source_straight
                + s_alpha * b_alpha * blend
                + inverse_source * backdrop_premul;
            to_u16(value)
        };
        let [source_red, source_green, source_blue] = source_rgb;
        let [mixed_red, mixed_green, mixed_blue] = mixed;
        backdrop.red = composite_channel(backdrop.red, source_red, mixed_red);
        backdrop.green = composite_channel(backdrop.green, source_green, mixed_green);
        backdrop.blue = composite_channel(backdrop.blue, source_blue, mixed_blue);
        backdrop.alpha = to_u16(s_alpha + b_alpha * inverse_source);
    }
    Ok(())
}

/// Source-over convenience wrapper used when accumulating strokes within one isolated layer.
pub fn composite_source_over(destination: &mut CpuTile, source: &CpuTile, opacity: f64) -> Result<(), CpuRenderError> {
    composite_layer_tile(destination, source, opacity, BlendMode::Normal)
}

fn to_u16(value: f64) -> u16 {
    (value.clamp(0.0, 1.0) * 65_535.0).round() as u16
}

fn straight_rgb(pixel: LinearRgba16) -> [f64; 3] {
    let alpha = f64::from(pixel.alpha) / 65_535.0;
    if alpha <= 0.0 {
        return [0.0; 3];
    }
    [
        (f64::from(pixel.red) / 65_535.0 / alpha).clamp(0.0, 1.0),
        (f64::from(pixel.green) / 65_535.0 / alpha).clamp(0.0, 1.0),
        (f64::from(pixel.blue) / 65_535.0 / alpha).clamp(0.0, 1.0),
    ]
}

fn blend_rgb(backdrop: [f64; 3], source: [f64; 3], mode: BlendMode) -> [f64; 3] {
    let [b_red, b_green, b_blue] = backdrop;
    let [s_red, s_green, s_blue] = source;
    let darker = luminosity(source) < luminosity(backdrop);
    let lighter = luminosity(source) > luminosity(backdrop);
    let result = [
        blend_component(b_red, s_red, mode, darker, lighter),
        blend_component(b_green, s_green, mode, darker, lighter),
        blend_component(b_blue, s_blue, mode, darker, lighter),
    ];
    match mode {
        BlendMode::Hue => set_lum(set_sat(source, saturation(backdrop)), luminosity(backdrop)),
        BlendMode::Saturation => set_lum(set_sat(backdrop, saturation(source)), luminosity(backdrop)),
        BlendMode::Color => set_lum(source, luminosity(backdrop)),
        BlendMode::Luminosity => set_lum(backdrop, luminosity(source)),
        _ => result,
    }
}

fn blend_component(backdrop: f64, source: f64, mode: BlendMode, darker: bool, lighter: bool) -> f64 {
    match mode {
        BlendMode::Normal => source,
        BlendMode::Multiply => backdrop * source,
        BlendMode::Darken => backdrop.min(source),
        BlendMode::ColorBurn => color_burn(backdrop, source),
        BlendMode::LinearBurn => (backdrop + source - 1.0).max(0.0),
        BlendMode::DarkerColor => {
            if darker {
                source
            } else {
                backdrop
            }
        }
        BlendMode::Lighten => backdrop.max(source),
        BlendMode::Screen => backdrop + source - backdrop * source,
        BlendMode::ColorDodge => color_dodge(backdrop, source),
        BlendMode::Add => (backdrop + source).min(1.0),
        BlendMode::LighterColor => {
            if lighter {
                source
            } else {
                backdrop
            }
        }
        BlendMode::Overlay => hard_light(source, backdrop),
        BlendMode::SoftLight => soft_light(backdrop, source),
        BlendMode::HardLight => hard_light(backdrop, source),
        BlendMode::VividLight => vivid_light(backdrop, source),
        BlendMode::LinearLight => (backdrop + 2.0 * source - 1.0).clamp(0.0, 1.0),
        BlendMode::PinLight => {
            if source <= 0.5 {
                backdrop.min(2.0 * source)
            } else {
                backdrop.max(2.0 * source - 1.0)
            }
        }
        BlendMode::HardMix => {
            if backdrop + source >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        BlendMode::Difference => (backdrop - source).abs(),
        BlendMode::Exclusion => backdrop + source - 2.0 * backdrop * source,
        BlendMode::Subtract => (backdrop - source).max(0.0),
        BlendMode::Divide => {
            if source <= 0.0 {
                if backdrop > 0.0 { 1.0 } else { 0.0 }
            } else {
                (backdrop / source).min(1.0)
            }
        }
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => source,
        BlendMode::Shade => backdrop.min(source),
    }
}

fn color_burn(backdrop: f64, source: f64) -> f64 {
    if backdrop >= 1.0 {
        1.0
    } else if source <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - backdrop) / source).min(1.0)
    }
}
fn color_dodge(backdrop: f64, source: f64) -> f64 {
    if backdrop <= 0.0 {
        0.0
    } else if source >= 1.0 {
        1.0
    } else {
        (backdrop / (1.0 - source)).min(1.0)
    }
}
fn hard_light(backdrop: f64, source: f64) -> f64 {
    if source <= 0.5 {
        backdrop * 2.0 * source
    } else {
        let t = 2.0 * source - 1.0;
        backdrop + t - backdrop * t
    }
}
fn soft_light(backdrop: f64, source: f64) -> f64 {
    if source <= 0.5 {
        backdrop - (1.0 - 2.0 * source) * backdrop * (1.0 - backdrop)
    } else {
        let d = if backdrop <= 0.25 { ((16.0 * backdrop - 12.0) * backdrop + 4.0) * backdrop } else { backdrop.sqrt() };
        backdrop + (2.0 * source - 1.0) * (d - backdrop)
    }
}
fn vivid_light(backdrop: f64, source: f64) -> f64 {
    if source <= 0.5 { color_burn(backdrop, 2.0 * source) } else { color_dodge(backdrop, 2.0 * (source - 0.5)) }
}
fn luminosity(color: [f64; 3]) -> f64 {
    let [red, green, blue] = color;
    0.3 * red + 0.59 * green + 0.11 * blue
}
fn saturation(color: [f64; 3]) -> f64 {
    let [red, green, blue] = color;
    red.max(green).max(blue) - red.min(green).min(blue)
}
fn clip_color(color: [f64; 3]) -> [f64; 3] {
    let lum = luminosity(color);
    let min = color[0].min(color[1]).min(color[2]);
    let max = color[0].max(color[1]).max(color[2]);
    let mut result = color;
    if min < 0.0 {
        for value in &mut result {
            *value = lum + (*value - lum) * lum / (lum - min).max(1e-6);
        }
    }
    if max > 1.0 {
        for value in &mut result {
            *value = lum + (*value - lum) * (1.0 - lum) / (max - lum).max(1e-6);
        }
    }
    result.map(|value| value.clamp(0.0, 1.0))
}
fn set_lum(color: [f64; 3], target: f64) -> [f64; 3] {
    clip_color(color.map(|value| value + target - luminosity(color)))
}
fn set_sat(color: [f64; 3], target: f64) -> [f64; 3] {
    let min = color[0].min(color[1]).min(color[2]);
    let max = color[0].max(color[1]).max(color[2]);
    if max <= min {
        return [0.0; 3];
    }
    color.map(|value| (value - min) * target / (max - min))
}

/// Renders a Standard Paint-only document into bounded linear RGBA16 scanlines. The target
/// dimensions are independent of the document's stored extent; encoders can consume each row
/// without allocating a full-canvas buffer. Brush programs are evaluated once per export, not
/// once per output row.
pub fn render_document_scanlines(
    document: &hanacreate_document::Document,
    objects: &std::collections::BTreeMap<[u8; 32], std::sync::Arc<[u8]>>,
    width: u32,
    height: u32,
    logical_width: f64,
    logical_height: f64,
    mut write_row: impl FnMut(u32, &[LinearRgba16]) -> Result<(), CpuRenderError>,
) -> Result<(), CpuRenderError> {
    if width == 0
        || height == 0
        || !logical_width.is_finite()
        || !logical_height.is_finite()
        || logical_width <= 0.0
        || logical_height <= 0.0
    {
        return Err(CpuRenderError::InvalidTile);
    }
    let pixels_per_unit_x = f64::from(width) / logical_width;
    let pixels_per_unit_y = f64::from(height) / logical_height;
    let mut layers = document
        .layers
        .iter()
        .map(|layer| prepare_layer_rows(layer, objects, height, pixels_per_unit_y))
        .collect::<Result<Vec<_>, _>>()?;

    for row in 0..height {
        let tile = LogicalTileSpec {
            origin_x: 0.0,
            origin_y: f64::from(row) / pixels_per_unit_y,
            width,
            height: 1,
            pixels_per_logical_unit_x: pixels_per_unit_x,
            pixels_per_logical_unit_y: pixels_per_unit_y,
        };
        let mut document_row = render_evaluated_stamps(&[], tile)?;
        for layer in &mut layers {
            if !layer.visible {
                continue;
            }
            let layer_row = render_prepared_layer_row(layer, row, tile)?;
            composite_layer_tile(
                &mut document_row,
                &layer_row,
                f64::from(layer.opacity.basis_points()) / 10_000.0,
                layer.blend_mode,
            )?;
        }
        write_row(row, &document_row.pixels)?;
    }
    Ok(())
}

struct StampSweep {
    stamps: Vec<EvaluatedStamp>,
    starts: Vec<(u32, usize)>,
    ends: Vec<(u32, usize)>,
    active: BTreeSet<usize>,
    next_start: usize,
    next_end: usize,
    scratch: Vec<EvaluatedStamp>,
}

impl StampSweep {
    fn new(stamps: Vec<EvaluatedStamp>, height: u32, pixels_per_unit_y: f64) -> Result<Self, CpuRenderError> {
        if !pixels_per_unit_y.is_finite() || pixels_per_unit_y <= 0.0 {
            return Err(CpuRenderError::InvalidTile);
        }
        let mut starts = Vec::with_capacity(stamps.len());
        let mut ends = Vec::with_capacity(stamps.len());
        for (index, stamp) in stamps.iter().enumerate() {
            let center = stamp.center_y * pixels_per_unit_y;
            let radius = stamp.radius * pixels_per_unit_y;
            if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
                return Err(CpuRenderError::InvalidTile);
            }
            // Match stamp_evaluated's one-pixel antialiasing margin and exclusive bottom edge.
            let top = (center - radius - 1.0).floor().clamp(0.0, f64::from(height)) as u32;
            let bottom = (center + radius + 1.0).ceil().clamp(0.0, f64::from(height)) as u32;
            if top < bottom {
                starts.push((top, index));
                ends.push((bottom, index));
            }
        }
        starts.sort_unstable();
        ends.sort_unstable();
        Ok(Self { stamps, starts, ends, active: BTreeSet::new(), next_start: 0, next_end: 0, scratch: Vec::new() })
    }

    fn render_row(&mut self, row: u32, tile: LogicalTileSpec) -> Result<CpuTile, CpuRenderError> {
        while let Some((start, index)) = self.starts.get(self.next_start).copied() {
            if start > row {
                break;
            }
            self.active.insert(index);
            self.next_start += 1;
        }
        while let Some((end, index)) = self.ends.get(self.next_end).copied() {
            if end > row {
                break;
            }
            self.active.remove(&index);
            self.next_end += 1;
        }
        self.scratch.clear();
        self.scratch.extend(self.active.iter().filter_map(|index| self.stamps.get(*index).copied()));
        render_evaluated_stamps(&self.scratch, tile)
    }
}

struct PreparedLayerRows {
    visible: bool,
    opacity: Opacity,
    blend_mode: BlendMode,
    content: PreparedLayerContent,
}

enum PreparedLayerContent {
    StandardPaint(Vec<(BlendMode, StampSweep)>),
    Group(Vec<PreparedLayerRows>),
    Hidden,
}

fn prepare_layer_rows(
    layer: &Layer,
    objects: &std::collections::BTreeMap<[u8; 32], std::sync::Arc<[u8]>>,
    height: u32,
    pixels_per_unit_y: f64,
) -> Result<PreparedLayerRows, CpuRenderError> {
    let content = if !layer.visible {
        PreparedLayerContent::Hidden
    } else {
        match &layer.content {
            LayerContent::StandardPaint(content) => {
                let strokes = resolve_standard_paint_strokes(content, objects)?;
                let mut sweeps = Vec::with_capacity(strokes.len());
                for stroke in &strokes {
                    let stamps = evaluate_procedural_stroke(stroke)?;
                    let sweep = StampSweep::new(stamps, height, pixels_per_unit_y)?;
                    sweeps.push((stroke.blend_mode, sweep));
                }
                PreparedLayerContent::StandardPaint(sweeps)
            }
            LayerContent::Group(group) => PreparedLayerContent::Group(
                group
                    .children
                    .iter()
                    .map(|child| prepare_layer_rows(child, objects, height, pixels_per_unit_y))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            LayerContent::Raster(_)
            | LayerContent::Vector(_)
            | LayerContent::Hybrid(_)
            | LayerContent::Adjustment(_) => {
                return Err(CpuRenderError::UnsupportedLayerContent);
            }
        }
    };
    Ok(PreparedLayerRows { visible: layer.visible, opacity: layer.opacity, blend_mode: layer.blend_mode, content })
}

fn render_prepared_layer_row(
    layer: &mut PreparedLayerRows,
    row: u32,
    tile: LogicalTileSpec,
) -> Result<CpuTile, CpuRenderError> {
    match &mut layer.content {
        PreparedLayerContent::Hidden => render_evaluated_stamps(&[], tile),
        PreparedLayerContent::StandardPaint(sweeps) => {
            let mut output = render_evaluated_stamps(&[], tile)?;
            for (blend_mode, sweep) in sweeps {
                let stroke_row = sweep.render_row(row, tile)?;
                composite_layer_tile(&mut output, &stroke_row, 1.0, *blend_mode)?;
            }
            Ok(output)
        }
        PreparedLayerContent::Group(children) => {
            let mut output = render_evaluated_stamps(&[], tile)?;
            for child in children {
                if !child.visible {
                    continue;
                }
                let child_row = render_prepared_layer_row(child, row, tile)?;
                composite_layer_tile(
                    &mut output,
                    &child_row,
                    f64::from(child.opacity.basis_points()) / 10_000.0,
                    child.blend_mode,
                )?;
            }
            Ok(output)
        }
    }
}

/// Streams one linear RGBA16 row at a time. This is a stroke rasterization primitive, not yet a
/// complete multi-layer/export encoder. Peak pixel-buffer memory is O(width), plus stamp commands.
pub fn render_procedural_scanlines(
    stroke: &ProceduralStroke,
    width: u32,
    height: u32,
    logical_width: f64,
    logical_height: f64,
    mut write_row: impl FnMut(u32, &[LinearRgba16]) -> Result<(), CpuRenderError>,
) -> Result<(), CpuRenderError> {
    if width == 0
        || height == 0
        || !logical_width.is_finite()
        || !logical_height.is_finite()
        || logical_width <= 0.0
        || logical_height <= 0.0
    {
        return Err(CpuRenderError::InvalidTile);
    }
    let stamps = evaluate_procedural_stroke(stroke)?;
    let pixels_per_unit_x = f64::from(width) / logical_width;
    let pixels_per_unit_y = f64::from(height) / logical_height;
    for row in 0..height {
        let tile = render_evaluated_stamps(
            &stamps,
            LogicalTileSpec {
                origin_x: 0.0,
                origin_y: f64::from(row) / pixels_per_unit_y,
                width,
                height: 1,
                pixels_per_logical_unit_x: pixels_per_unit_x,
                pixels_per_logical_unit_y: pixels_per_unit_y,
            },
        )?;
        write_row(row, &tile.pixels)?;
    }
    Ok(())
}

fn transformed_position(sample: StrokeSample, transform: AffineTransform) -> (f64, f64) {
    let x = sample.x.to_f64();
    let y = sample.y.to_f64();
    (
        transform.a.to_f64() * x + transform.c.to_f64() * y + transform.tx.to_f64(),
        transform.b.to_f64() * x + transform.d.to_f64() * y + transform.ty.to_f64(),
    )
}

fn interpolate_sample(a: StrokeSample, b: StrokeSample, t: f64) -> StrokeSample {
    let mix_i64 = |x: i64, y: i64| {
        let delta = (i128::from(y) - i128::from(x)) as f64;
        (x as f64 + delta * t).round() as i64
    };
    let mix_u16 = |x: u16, y: u16| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u16;
    let mix_i16 = |x: i16, y: i16| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as i16;
    // Azimuth is a wrapping turn, not a linear scalar. Interpolate the shortest arc so a
    // sample crossing north (65530 -> 5) does not rotate almost a full revolution.
    let azimuth_delta = (i32::from(b.azimuth) - i32::from(a.azimuth) + 32_768).rem_euclid(65_536) - 32_768;
    let azimuth = (f64::from(a.azimuth) + f64::from(azimuth_delta) * t).round().rem_euclid(65_536.0) as u16;
    let timestamp_delta = b.timestamp_ns.saturating_sub(a.timestamp_ns);
    let timestamp_offset = ((timestamp_delta as f64 * t).round().max(0.0) as u64).min(timestamp_delta);
    StrokeSample {
        x: Fixed::from_raw(mix_i64(a.x.raw(), b.x.raw())),
        y: Fixed::from_raw(mix_i64(a.y.raw(), b.y.raw())),
        pressure: mix_u16(a.pressure, b.pressure),
        tilt_x: mix_i16(a.tilt_x, b.tilt_x),
        tilt_y: mix_i16(a.tilt_y, b.tilt_y),
        azimuth,
        timestamp_ns: a.timestamp_ns.saturating_add(timestamp_offset),
    }
}

fn evaluate_program(
    program: &BrushProgram,
    sample: StrokeSample,
    speed: f64,
    seed: u64,
    stamp_index: u64,
) -> Result<(f64, f64), CpuRenderError> {
    let mut values: Vec<f64> = Vec::with_capacity(program.nodes.len());
    for node in &program.nodes {
        let read = |id: hanacreate_document::BrushNodeId| values.get(usize::from(id.0)).copied().unwrap_or(0.0);
        let value = match &node.kind {
            BrushNodeKind::Input(input) => match input {
                BrushInput::Pressure => f64::from(sample.pressure) / 65_535.0,
                BrushInput::TiltMagnitude => {
                    (f64::from(sample.tilt_x).hypot(f64::from(sample.tilt_y)) / 46_340.0).clamp(0.0, 1.0)
                }
                BrushInput::TiltX => (f64::from(sample.tilt_x) / 32_767.0).max(-1.0),
                BrushInput::TiltY => (f64::from(sample.tilt_y) / 32_767.0).max(-1.0),
                BrushInput::Azimuth => f64::from(sample.azimuth) / 65_535.0,
                BrushInput::Speed => speed,
                BrushInput::Random => {
                    let mut value = seed ^ stamp_index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                    ((value ^ (value >> 31)) >> 11) as f64 / ((1u64 << 53) as f64)
                }
                BrushInput::Constant(value) => value.to_f64(),
            },
            BrushNodeKind::Curve { input, points } => curve_value(read(*input), points),
            BrushNodeKind::Multiply { left, right } => read(*left) * read(*right),
            BrushNodeKind::Add { left, right } => read(*left) + read(*right),
            BrushNodeKind::ClampUnit { input } => read(*input).clamp(0.0, 1.0),
        };
        values.push(value);
    }
    let diameter = values
        .get(usize::from(program.diameter_output.0))
        .copied()
        .ok_or(CpuRenderError::InvalidBrushProgram(BrushProgramError::MissingOutput))?;
    let opacity = values
        .get(usize::from(program.opacity_output.0))
        .copied()
        .ok_or(CpuRenderError::InvalidBrushProgram(BrushProgramError::MissingOutput))?;
    Ok((diameter.clamp(0.0, 1.0), opacity.clamp(0.0, 1.0)))
}

fn curve_value(input: f64, points: &[hanacreate_document::CurvePoint]) -> f64 {
    let Some(first) = points.first() else {
        return 0.0;
    };
    let target = input.clamp(0.0, 1.0) * 65_535.0;
    if target <= f64::from(first.input) {
        return f64::from(first.output) / 65_535.0;
    }
    for pair in points.windows(2) {
        if let Some((left, right)) = pair.first().zip(pair.get(1))
            && target <= f64::from(right.input)
        {
            let span = f64::from(right.input - left.input);
            let t = (target - f64::from(left.input)) / span;
            return (f64::from(left.output) + (f64::from(right.output) - f64::from(left.output)) * t) / 65_535.0;
        }
    }
    points.last().map_or(0.0, |point| f64::from(point.output) / 65_535.0)
}

fn stamp_evaluated(stamp: EvaluatedStamp, tile: LogicalTileSpec, output: &mut CpuTile) {
    let center_x = (stamp.center_x - tile.origin_x) * tile.pixels_per_logical_unit_x;
    let center_y = (stamp.center_y - tile.origin_y) * tile.pixels_per_logical_unit_y;
    let radius_x = stamp.radius * tile.pixels_per_logical_unit_x;
    let radius_y = stamp.radius * tile.pixels_per_logical_unit_y;
    let left = (center_x - radius_x - 1.0).floor().max(0.0) as u32;
    let top = (center_y - radius_y - 1.0).floor().max(0.0) as u32;
    let right = (center_x + radius_x + 1.0).ceil().min(f64::from(output.width)) as u32;
    let bottom = (center_y + radius_y + 1.0).ceil().min(f64::from(output.height)) as u32;
    for y in top..bottom {
        for x in left..right {
            let dx = (f64::from(x) + 0.5 - center_x).abs();
            let dy = (f64::from(y) + 0.5 - center_y).abs();
            let normalized_x = dx / radius_x.max(f64::EPSILON);
            let normalized_y = dy / radius_y.max(f64::EPSILON);
            let distance = match stamp.shape {
                StampShape::Circle => normalized_x.hypot(normalized_y),
                StampShape::Square => normalized_x.max(normalized_y),
            };
            let edge_scale = radius_x.min(radius_y).max(1.0);
            let coverage = ((1.0 - distance) * edge_scale + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let alpha = (f64::from(stamp.color.alpha) * f64::from(stamp.opacity) / 65_535.0 * coverage)
                .round()
                .clamp(0.0, 65_535.0) as u32;
            let index = (y as usize) * (output.width as usize) + x as usize;
            if let Some(destination) = output.pixels.get_mut(index) {
                *destination = source_over(stamp.color, *destination, alpha);
            }
        }
    }
}

fn source_over(source: LinearRgba16, destination: LinearRgba16, source_alpha: u32) -> LinearRgba16 {
    let inverse = 65_535 - source_alpha;
    let dest_alpha = u32::from(destination.alpha);
    let out_alpha = source_alpha + (dest_alpha * inverse + 32_767) / 65_535;
    if out_alpha == 0 {
        return LinearRgba16 { red: 0, green: 0, blue: 0, alpha: 0 };
    }
    let channel = |src: u16, dst_premultiplied: u16| -> u16 {
        let source_premultiplied = (u32::from(src) * source_alpha + 32_767) / 65_535;
        let retained_destination = (u32::from(dst_premultiplied) * inverse + 32_767) / 65_535;
        (source_premultiplied + retained_destination).min(65_535) as u16
    };
    LinearRgba16 {
        red: channel(source.red, destination.red),
        green: channel(source.green, destination.green),
        blue: channel(source.blue, destination.blue),
        alpha: out_alpha.min(65_535) as u16,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogicalRect {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TileDensity {
    level: u8,
}

impl TileDensity {
    pub fn new(level: u8) -> Result<Self, TilePlanError> {
        if level > 30 {
            return Err(TilePlanError::DensityOutOfRange);
        }
        Ok(Self { level })
    }

    pub const fn level(self) -> u8 {
        self.level
    }

    pub fn pixels_per_logical_unit(self) -> u32 {
        1u32 << self.level
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TileDemand {
    pub coordinate: TileCoord,
    pub density: TileDensity,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TileRenderKey {
    pub document_revision: u64,
    pub layer: hanacreate_document::LayerId,
    pub coordinate: TileCoord,
    pub density: TileDensity,
    pub pixel_format: hanacreate_document::PixelFormat,
    pub color_transform_id: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TilePlanError {
    InvalidViewport,
    InvalidTileSize,
    InvalidZoom,
    DensityOutOfRange,
    TooManyTiles,
}

/// Plans per-tile density from the current zoom. The tile containing the stylus focus receives
/// one additional density level; distant visible tiles remain cheaper.
pub fn plan_tile_demands(
    viewport: LogicalRect,
    tile_size: i32,
    screen_pixels_per_logical_unit: f64,
    max_level: u8,
    active_focus: Option<(i32, i32)>,
) -> Result<Vec<TileDemand>, TilePlanError> {
    if viewport.min_x >= viewport.max_x || viewport.min_y >= viewport.max_y {
        return Err(TilePlanError::InvalidViewport);
    }
    if tile_size <= 0 {
        return Err(TilePlanError::InvalidTileSize);
    }
    if !screen_pixels_per_logical_unit.is_finite() || screen_pixels_per_logical_unit <= 0.0 {
        return Err(TilePlanError::InvalidZoom);
    }
    if max_level > 30 {
        return Err(TilePlanError::DensityOutOfRange);
    }
    let base = screen_pixels_per_logical_unit.log2().ceil().max(0.0).min(f64::from(max_level)) as u8;
    let min_x = viewport.min_x.div_euclid(tile_size);
    let min_y = viewport.min_y.div_euclid(tile_size);
    let max_x = (viewport.max_x - 1).div_euclid(tile_size);
    let max_y = (viewport.max_y - 1).div_euclid(tile_size);
    let columns = i64::from(max_x) - i64::from(min_x) + 1;
    let rows = i64::from(max_y) - i64::from(min_y) + 1;
    if columns <= 0 || rows <= 0 || columns.saturating_mul(rows) > 65_536 {
        return Err(TilePlanError::TooManyTiles);
    }
    let mut demands = Vec::with_capacity((columns * rows) as usize);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let active = active_focus.is_some_and(|(focus_x, focus_y)| {
                focus_x.div_euclid(tile_size) == x && focus_y.div_euclid(tile_size) == y
            });
            demands.push(TileDemand {
                coordinate: hanacreate_document::TileCoord { x, y },
                density: TileDensity { level: if active { base.saturating_add(1).min(max_level) } else { base } },
                active,
            });
        }
    }
    Ok(demands)
}

/// Work priority for dynamic tile rendering. Active stylus tiles always precede visible tiles;
/// speculative prefetch and background cache rebuilds cannot block interactive work.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TileWorkPriority {
    Background,
    Prefetch,
    Visible,
    ActiveEdit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TileWorkItem {
    pub key: TileRenderKey,
    pub priority: TileWorkPriority,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TileScheduleOutcome {
    Enqueued,
    PriorityRaised,
    AlreadyQueued,
    EnqueuedAfterEviction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TileScheduleError {
    QueueFull,
    SequenceExhausted,
    DemandKeyMismatch,
}

/// Bounded, deduplicating tile work queue. Higher-priority requests can displace the oldest
/// lower-priority request, but an active-edit tile is never evicted for speculative work.
pub struct TileScheduler {
    capacity: NonZeroUsize,
    next_sequence: u64,
    pending: BTreeMap<(Reverse<TileWorkPriority>, u64), TileRenderKey>,
    by_key: HashMap<TileRenderKey, (TileWorkPriority, u64)>,
}

impl TileScheduler {
    pub fn new(capacity: NonZeroUsize) -> Self {
        Self { capacity, next_sequence: 0, pending: BTreeMap::new(), by_key: HashMap::new() }
    }

    pub fn enqueue(
        &mut self,
        key: TileRenderKey,
        priority: TileWorkPriority,
    ) -> Result<TileScheduleOutcome, TileScheduleError> {
        if let Some((existing_priority, existing_sequence)) = self.by_key.get(&key).copied() {
            if priority <= existing_priority {
                return Ok(TileScheduleOutcome::AlreadyQueued);
            }
            let sequence = self.allocate_sequence()?;
            self.pending.remove(&(Reverse(existing_priority), existing_sequence));
            self.pending.insert((Reverse(priority), sequence), key);
            self.by_key.insert(key, (priority, sequence));
            return Ok(TileScheduleOutcome::PriorityRaised);
        }

        let (evicted, sequence) = if self.by_key.len() >= self.capacity.get() {
            let candidate = self
                .by_key
                .iter()
                .filter(|(_, (queued_priority, _))| *queued_priority < priority)
                .min_by_key(|(_, (queued_priority, sequence))| (*queued_priority, *sequence))
                .map(|(queued_key, queued)| (*queued_key, *queued));
            let Some((queued_key, (queued_priority, queued_sequence))) = candidate else {
                return Err(TileScheduleError::QueueFull);
            };
            let sequence = self.allocate_sequence()?;
            self.pending.remove(&(Reverse(queued_priority), queued_sequence));
            self.by_key.remove(&queued_key);
            (true, sequence)
        } else {
            (false, self.allocate_sequence()?)
        };

        self.pending.insert((Reverse(priority), sequence), key);
        self.by_key.insert(key, (priority, sequence));
        Ok(if evicted { TileScheduleOutcome::EnqueuedAfterEviction } else { TileScheduleOutcome::Enqueued })
    }

    /// Converts a visible-tile demand into visible or active-edit work.
    pub fn enqueue_demand(
        &mut self,
        key: TileRenderKey,
        demand: TileDemand,
    ) -> Result<TileScheduleOutcome, TileScheduleError> {
        if key.coordinate != demand.coordinate || key.density != demand.density {
            return Err(TileScheduleError::DemandKeyMismatch);
        }
        self.enqueue(key, if demand.active { TileWorkPriority::ActiveEdit } else { TileWorkPriority::Visible })
    }

    pub fn pop_next(&mut self) -> Option<TileWorkItem> {
        let ((Reverse(priority), _sequence), key) = self.pending.pop_first()?;
        self.by_key.remove(&key);
        Some(TileWorkItem { key, priority })
    }

    /// Drops queued work for document revisions older than the immutable revision now displayed.
    pub fn cancel_stale_revisions(&mut self, current_revision: u64) -> usize {
        let stale = self
            .by_key
            .iter()
            .filter(|(key, _)| key.document_revision < current_revision)
            .map(|(key, value)| (*key, *value))
            .collect::<Vec<_>>();
        for (key, (priority, sequence)) in &stale {
            self.pending.remove(&(Reverse(*priority), *sequence));
            self.by_key.remove(key);
        }
        stale.len()
    }

    pub fn pending_len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    fn allocate_sequence(&mut self) -> Result<u64, TileScheduleError> {
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.checked_add(1).ok_or(TileScheduleError::SequenceExhausted)?;
        Ok(sequence)
    }
}

impl Default for TileScheduler {
    fn default() -> Self {
        Self::new(NonZeroUsize::new(65_536).unwrap_or(NonZeroUsize::MIN))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod procedural_tests {
    use super::*;
    use hanacreate_document::{
        AffineTransform, BrushId, BrushInput, BrushNode, BrushNodeId, BrushProgram, Fixed, LinearRgba16, StampShape,
        StrokeSample,
    };

    fn stroke() -> ProceduralStroke {
        ProceduralStroke {
            payload_version: 1,
            brush_id: BrushId::from_bytes([9; 16]),
            brush_version: 1,
            program: BrushProgram {
                nodes: vec![
                    BrushNode { id: BrushNodeId(0), kind: BrushNodeKind::Input(BrushInput::Constant(Fixed::ONE)) },
                    BrushNode { id: BrushNodeId(1), kind: BrushNodeKind::Input(BrushInput::Pressure) },
                ],
                diameter_output: BrushNodeId(0),
                opacity_output: BrushNodeId(1),
                shape: StampShape::Circle,
                spacing: Fixed::from_raw(250_000),
            },
            base_diameter: Fixed::from_raw(8 * Fixed::SCALE),
            color: LinearRgba16 { red: 65_535, green: 0, blue: 0, alpha: 65_535 },
            blend_mode: BlendMode::Normal,
            deterministic_seed: 17,
            transform: AffineTransform::default(),
            samples: vec![StrokeSample {
                x: Fixed::from_integer(16).unwrap_or(Fixed::ZERO),
                y: Fixed::from_integer(16).unwrap_or(Fixed::ZERO),
                pressure: 65_535,
                tilt_x: 0,
                tilt_y: 0,
                azimuth: 0,
                timestamp_ns: 1,
            }],
        }
    }

    #[test]
    fn cpu_reference_evaluator_renders_a_pressure_sensitive_stamp() {
        let rendered = render_procedural_stroke(
            &stroke(),
            LogicalTileSpec {
                origin_x: 0.0,
                origin_y: 0.0,
                width: 32,
                height: 32,
                pixels_per_logical_unit_x: 1.0,
                pixels_per_logical_unit_y: 1.0,
            },
        )
        .expect("render tile");
        assert!(rendered.pixels.iter().any(|pixel| pixel.alpha > 0));
        assert!(rendered.pixels.iter().all(|pixel| pixel.red >= pixel.green));
    }

    #[test]
    fn sample_interpolation_wraps_azimuth_and_handles_extreme_fixed_coordinates() {
        let a = StrokeSample {
            x: Fixed::from_raw(i64::MIN),
            y: Fixed::from_raw(i64::MAX),
            pressure: 0,
            tilt_x: i16::MIN,
            tilt_y: i16::MAX,
            azimuth: 65_530,
            timestamp_ns: u64::MAX - 10,
        };
        let b = StrokeSample {
            x: Fixed::from_raw(i64::MAX),
            y: Fixed::from_raw(i64::MIN),
            pressure: u16::MAX,
            tilt_x: i16::MAX,
            tilt_y: i16::MIN,
            azimuth: 5,
            timestamp_ns: u64::MAX,
        };
        let middle = interpolate_sample(a, b, 0.5);
        assert_eq!(middle.azimuth, 0);
        assert_eq!(middle.timestamp_ns, u64::MAX - 5);
        assert!(middle.x.raw().abs_diff(0) <= 1);
        assert!(middle.y.raw().abs_diff(0) <= 1);
    }

    #[test]
    fn cpu_evaluator_rejects_out_of_order_samples_before_interpolation() {
        let mut source = stroke();
        source.samples.push(StrokeSample { timestamp_ns: 0, ..source.samples[0] });
        assert_eq!(evaluate_procedural_stroke(&source), Err(CpuRenderError::InvalidStroke));
    }

    #[test]
    fn directional_brush_inputs_evaluate_from_retained_tilt_and_azimuth_samples() {
        let mut source = stroke();
        source.payload_version = 2;
        source.program.nodes[0].kind = BrushNodeKind::Input(BrushInput::TiltX);
        source.program.nodes[1].kind = BrushNodeKind::Input(BrushInput::Azimuth);
        source.program.diameter_output = BrushNodeId(0);
        source.program.opacity_output = BrushNodeId(1);
        if let Some(sample) = source.samples.first_mut() {
            sample.tilt_x = 32_767;
            sample.azimuth = 16_384;
        }
        let stamps = evaluate_procedural_stroke(&source).expect("evaluate directional inputs");
        let stamp = stamps.first().expect("one directional stamp");
        assert!((stamp.radius - 4.0).abs() < 0.000_001);
        assert!(stamp.opacity.abs_diff(16_384) <= 1);
    }

    #[test]
    fn seeded_brush_randomness_is_repeatable_and_seed_sensitive() {
        let mut first = stroke();
        first.program.nodes[1].kind = BrushNodeKind::Input(BrushInput::Random);
        let mut second = first.clone();
        second.deterministic_seed = first.deterministic_seed;
        let mut changed_seed = first.clone();
        changed_seed.deterministic_seed = first.deterministic_seed.wrapping_add(1);
        let tile = LogicalTileSpec {
            origin_x: 0.0,
            origin_y: 0.0,
            width: 32,
            height: 32,
            pixels_per_logical_unit_x: 1.0,
            pixels_per_logical_unit_y: 1.0,
        };
        let a = render_procedural_stroke(&first, tile).expect("first seeded render");
        let b = render_procedural_stroke(&second, tile).expect("repeat seeded render");
        let c = render_procedural_stroke(&changed_seed, tile).expect("changed seeded render");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn per_stroke_blend_mode_is_preserved_in_tile_and_scanline_rendering() {
        use hanacreate_document::{
            CURRENT_PROCEDURAL_STROKE_VERSION, ColorProfile, ContentId, Document, DocumentId, Layer, LinearRgba16,
            Rational, StandardPaintOperation, StandardPaintOperationKind,
        };
        use std::collections::BTreeMap;
        use std::sync::Arc;

        let mut first = stroke();
        first.payload_version = CURRENT_PROCEDURAL_STROKE_VERSION;
        first.blend_mode = BlendMode::Normal;
        first.color = LinearRgba16 { red: 0, green: 65_535, blue: 0, alpha: 65_535 };
        first.samples[0].x = hanacreate_document::Fixed::from_integer(16).expect("x");
        first.samples[0].y = hanacreate_document::Fixed::from_integer(16).expect("y");
        let mut second = first.clone();
        second.color = LinearRgba16 { red: 65_535, green: 0, blue: 0, alpha: 65_535 };
        second.blend_mode = BlendMode::Multiply;

        let first_bytes = first.encode_payload().expect("first stroke payload");
        let second_bytes = second.encode_payload().expect("second stroke payload");
        let first_id = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [21; 32]);
        let second_id = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [22; 32]);
        let mut objects = BTreeMap::new();
        objects.insert(*first_id.digest(), Arc::<[u8]>::from(first_bytes));
        objects.insert(*second_id.digest(), Arc::<[u8]>::from(second_bytes));

        let mut layer = Layer::standard(hanacreate_document::LayerId::from_bytes([21; 16]), "Ink");
        let LayerContent::StandardPaint(content) = &mut layer.content else {
            panic!("expected Standard Paint");
        };
        content.operations = vec![
            StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload: first_id } },
            StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload: second_id } },
        ];
        let tile = LogicalTileSpec {
            origin_x: 0.0,
            origin_y: 0.0,
            width: 32,
            height: 32,
            pixels_per_logical_unit_x: 1.0,
            pixels_per_logical_unit_y: 1.0,
        };
        let rendered = render_standard_paint_layer_tile(&layer, &objects, tile).expect("render blended strokes");

        let mut document = Document {
            id: DocumentId::from_bytes([22; 16]),
            title: "Stroke blend test".into(),
            extent: hanacreate_document::CanvasExtent::new(
                Rational::new(32, 1).expect("width"),
                Rational::new(32, 1).expect("height"),
                hanacreate_document::CanvasUnit::Pixel,
                Rational::new(72, 1).expect("dpi"),
            )
            .expect("extent"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![layer],
        };
        let mut scanline_pixels = Vec::new();
        render_document_scanlines(&document, &objects, 32, 32, 32.0, 32.0, |row_index, row| {
            if row_index == 16 {
                scanline_pixels.extend_from_slice(row);
            }
            Ok(())
        })
        .expect("render scanlines");
        let normal_second = {
            let mut normal = second.clone();
            normal.blend_mode = BlendMode::Normal;
            let bytes = normal.encode_payload().expect("normal stroke payload");
            let id = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [23; 32]);
            objects.insert(*id.digest(), Arc::<[u8]>::from(bytes));
            let LayerContent::StandardPaint(content) = &mut document.layers[0].content else {
                panic!("expected Standard Paint");
            };
            content.operations[1] =
                StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload: id } };
            render_standard_paint_layer_tile(&document.layers[0], &objects, tile).expect("render normal second stroke")
        };
        assert_ne!(rendered.pixels, normal_second.pixels);
        assert_eq!(scanline_pixels, rendered.pixels[16 * 32..17 * 32]);
    }

    #[test]
    fn layer_opacity_is_applied_after_internal_stroke_compositing() {
        let source = CpuTile {
            width: 1,
            height: 1,
            pixels: vec![LinearRgba16 { red: 20_000, green: 10_000, blue: 0, alpha: 40_000 }],
        };
        let mut destination =
            CpuTile { width: 1, height: 1, pixels: vec![LinearRgba16 { red: 0, green: 0, blue: 0, alpha: 0 }] };
        composite_source_over(&mut destination, &source, 0.5).expect("composite layer opacity");
        let pixel = destination.pixels.first().copied().expect("one pixel");
        assert_eq!(pixel.alpha, 20_000);
        assert_eq!(pixel.red, 10_000);
        assert_eq!(pixel.green, 5_000);
    }

    #[test]
    fn all_twenty_seven_document_blend_modes_composite_valid_premultiplied_pixels() {
        let backdrop = CpuTile {
            width: 1,
            height: 1,
            pixels: vec![LinearRgba16 { red: 32_768, green: 16_384, blue: 49_152, alpha: 65_535 }],
        };
        let source = CpuTile {
            width: 1,
            height: 1,
            pixels: vec![LinearRgba16 { red: 32_768, green: 49_152, blue: 16_384, alpha: 65_535 }],
        };
        for mode in BlendMode::ALL {
            let mut output = backdrop.clone();
            composite_layer_tile(&mut output, &source, 1.0, mode).expect("composite supported mode");
            let pixel = output.pixels.first().copied().expect("single pixel");
            assert_eq!(pixel.alpha, 65_535, "mode {mode:?}");
        }
        let mut multiply = backdrop.clone();
        composite_layer_tile(&mut multiply, &source, 1.0, BlendMode::Multiply).expect("multiply");
        let pixel = multiply.pixels.first().copied().expect("single pixel");
        assert!((i32::from(pixel.red) - 16_384).abs() <= 1);
        let mut zero_opacity = backdrop.clone();
        composite_layer_tile(&mut zero_opacity, &source, 0.0, BlendMode::Hue).expect("zero opacity");
        assert_eq!(zero_opacity, backdrop);
        let mut transparent =
            CpuTile { width: 1, height: 1, pixels: vec![LinearRgba16 { red: 0, green: 0, blue: 0, alpha: 0 }] };
        composite_layer_tile(&mut transparent, &source, 1.0, BlendMode::Shade).expect("shade preserves backdrop alpha");
        assert_eq!(transparent.pixels.first().map(|pixel| pixel.alpha), Some(0));
    }

    #[test]
    fn cpu_and_gpu_backends_share_the_same_evaluated_stamp_commands() {
        let stroke = stroke();
        let stamps = evaluate_procedural_stroke(&stroke).expect("evaluate retained stroke");
        assert_eq!(stamps.len(), 1);
        let tile = LogicalTileSpec {
            origin_x: 0.0,
            origin_y: 0.0,
            width: 32,
            height: 32,
            pixels_per_logical_unit_x: 1.0,
            pixels_per_logical_unit_y: 1.0,
        };
        let cpu_from_document = render_procedural_stroke(&stroke, tile).expect("render source stroke");
        let cpu_from_commands = render_evaluated_stamps(&stamps, tile).expect("render evaluated commands");
        assert_eq!(cpu_from_document, cpu_from_commands);
        let gpu_params = GpuStampParams::from_evaluated_stamp(stamps[0], tile);
        assert_eq!(gpu_params.tile_shape, [32, 32, 0, 0]);
        assert!(gpu_params.center_radius[2] > 0.0);
        assert!(gpu_params.color[3] > 0.0);
    }

    #[test]
    fn document_scanline_renderer_composites_standard_layers_at_requested_output_size() {
        let stroke = stroke();
        let mut second_stroke = stroke.clone();
        second_stroke.samples[0].y = Fixed::from_integer(40).expect("second stroke y");
        let bytes = stroke.encode_payload().expect("encode first stroke payload");
        let second_bytes = second_stroke.encode_payload().expect("encode second stroke payload");
        let payload = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [9; 32]);
        let second_payload = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [8; 32]);
        let objects = std::collections::BTreeMap::from([
            ([9; 32], std::sync::Arc::<[u8]>::from(bytes)),
            ([8; 32], std::sync::Arc::<[u8]>::from(second_bytes)),
        ]);
        let mut layer = Layer::standard(hanacreate_document::LayerId::from_bytes([1; 16]), "Ink");
        layer.opacity = Opacity::from_basis_points(8_000).expect("valid opacity");
        layer.blend_mode = BlendMode::Multiply;
        if let LayerContent::StandardPaint(content) = &mut layer.content {
            content.operations.extend([
                hanacreate_document::StandardPaintOperation {
                    kind: StandardPaintOperationKind::ProceduralStroke { payload },
                },
                hanacreate_document::StandardPaintOperation {
                    kind: StandardPaintOperationKind::ProceduralStroke { payload: second_payload },
                },
            ]);
        }
        let extent = hanacreate_document::CanvasExtent::new(
            hanacreate_document::Rational::new(128, 1).expect("width"),
            hanacreate_document::Rational::new(64, 1).expect("height"),
            hanacreate_document::CanvasUnit::Pixel,
            hanacreate_document::Rational::new(300, 1).expect("dpi"),
        )
        .expect("extent");
        let document = hanacreate_document::Document {
            id: hanacreate_document::DocumentId::from_bytes([2; 16]),
            title: "Scanline".into(),
            extent,
            color_profile: hanacreate_document::ColorProfile::Srgb,
            revision: 0,
            layers: vec![layer],
        };
        let mut rows = 0u32;
        let mut streamed_pixels = Vec::with_capacity(256 * 128);
        render_document_scanlines(&document, &objects, 256, 128, 128.0, 64.0, |row, pixels| {
            assert_eq!(row, rows);
            assert_eq!(pixels.len(), 256);
            streamed_pixels.extend_from_slice(pixels);
            rows += 1;
            Ok(())
        })
        .expect("render scanlines");
        assert_eq!(rows, 128);

        let full_tile = LogicalTileSpec {
            origin_x: 0.0,
            origin_y: 0.0,
            width: 256,
            height: 128,
            pixels_per_logical_unit_x: 2.0,
            pixels_per_logical_unit_y: 2.0,
        };
        let full_layer = render_standard_paint_layer_tile(&document.layers[0], &objects, full_tile)
            .expect("render complete Standard Paint layer");
        let mut expected = render_evaluated_stamps(&[], full_tile).expect("empty document backdrop");
        composite_layer_tile(&mut expected, &full_layer, 0.8, BlendMode::Multiply).expect("composite layer");
        assert_eq!(streamed_pixels, expected.pixels, "scanline output matches the full-tile reference");
        assert!(streamed_pixels.iter().any(|pixel| pixel.alpha > 0));
    }

    #[test]
    fn scanline_export_never_emits_a_full_canvas_buffer() {
        let mut rows = 0;
        render_procedural_scanlines(&stroke(), 32, 24, 32.0, 24.0, |row, pixels| {
            assert_eq!(row, rows);
            assert_eq!(pixels.len(), 32);
            rows += 1;
            Ok(())
        })
        .expect("stream rows");
        assert_eq!(rows, 24);
    }

    #[test]
    fn active_tile_gets_higher_density_without_upscaling_the_entire_viewport() {
        let demands = plan_tile_demands(
            LogicalRect { min_x: 0, min_y: 0, max_x: 1024, max_y: 512 },
            256,
            2.0,
            5,
            Some((300, 300)),
        )
        .expect("plan visible tiles");
        assert_eq!(demands.len(), 8);
        assert_eq!(demands.iter().filter(|demand| demand.active).count(), 1);
        assert!(demands.iter().find(|demand| demand.active).is_some_and(|demand| demand.density.level() == 2));
        assert!(demands.iter().filter(|demand| !demand.active).all(|demand| demand.density.level() == 1));
    }

    #[test]
    fn gpu_compositor_parameters_use_stable_blend_codes_and_fixed_opacity() {
        let params =
            GpuCompositeParams::new(640, 480, Opacity::from_basis_points(7_500).expect("opacity"), BlendMode::Multiply);
        assert_eq!(params.size, [640, 480]);
        assert_eq!(params.opacity, 0.75);
        assert_eq!(params.mode, 1);
    }

    #[test]
    fn tile_scheduler_deduplicates_upgrades_priority_and_evicts_only_lower_priority_work() {
        let key = |revision, x| TileRenderKey {
            document_revision: revision,
            layer: hanacreate_document::LayerId::from_bytes([1; 16]),
            coordinate: TileCoord { x, y: 0 },
            density: TileDensity::new(2).expect("density"),
            pixel_format: hanacreate_document::PixelFormat::Rgba16FloatLinear,
            color_transform_id: 0,
        };
        let mut scheduler = TileScheduler::new(NonZeroUsize::new(2).expect("capacity"));
        let visible = key(1, 0);
        let background = key(1, 1);
        let active = key(1, 2);
        assert_eq!(scheduler.enqueue(visible, TileWorkPriority::Visible), Ok(TileScheduleOutcome::Enqueued));
        assert_eq!(scheduler.enqueue(visible, TileWorkPriority::Visible), Ok(TileScheduleOutcome::AlreadyQueued));
        assert_eq!(scheduler.enqueue(visible, TileWorkPriority::ActiveEdit), Ok(TileScheduleOutcome::PriorityRaised));
        assert_eq!(scheduler.enqueue(background, TileWorkPriority::Background), Ok(TileScheduleOutcome::Enqueued));
        assert_eq!(
            scheduler.enqueue(active, TileWorkPriority::ActiveEdit),
            Ok(TileScheduleOutcome::EnqueuedAfterEviction)
        );
        assert_eq!(scheduler.pending_len(), 2);
        assert_eq!(scheduler.enqueue(key(1, 3), TileWorkPriority::ActiveEdit), Err(TileScheduleError::QueueFull));
        assert_eq!(scheduler.pending_len(), 2);
        assert_eq!(scheduler.pop_next(), Some(TileWorkItem { key: visible, priority: TileWorkPriority::ActiveEdit }));
        assert_eq!(scheduler.pop_next(), Some(TileWorkItem { key: active, priority: TileWorkPriority::ActiveEdit }));
        assert!(scheduler.is_empty());
    }

    #[test]
    fn tile_scheduler_discards_stale_document_revisions() {
        let key = |revision| TileRenderKey {
            document_revision: revision,
            layer: hanacreate_document::LayerId::from_bytes([2; 16]),
            coordinate: TileCoord { x: 0, y: 0 },
            density: TileDensity::new(1).expect("density"),
            pixel_format: hanacreate_document::PixelFormat::Rgba8Linear,
            color_transform_id: 1,
        };
        let mut scheduler = TileScheduler::default();
        scheduler.enqueue(key(3), TileWorkPriority::Visible).expect("queue old revision");
        scheduler.enqueue(key(4), TileWorkPriority::ActiveEdit).expect("queue current revision");
        assert_eq!(scheduler.cancel_stale_revisions(4), 1);
        assert_eq!(scheduler.pop_next().map(|item| item.key.document_revision), Some(4));
        assert!(scheduler.is_empty());
    }

    #[test]
    fn tile_density_rejects_unrepresentable_levels() {
        assert_eq!(TileDensity::new(31), Err(TilePlanError::DensityOutOfRange));
        assert_eq!(TileDensity::new(4).map(TileDensity::pixels_per_logical_unit), Ok(16));
    }

    #[test]
    fn tile_plan_rejects_unbounded_viewport_work() {
        assert_eq!(
            plan_tile_demands(
                LogicalRect { min_x: i32::MIN, min_y: i32::MIN, max_x: i32::MAX, max_y: i32::MAX },
                1,
                1.0,
                4,
                None,
            ),
            Err(TilePlanError::TooManyTiles)
        );
    }
}

/// Portable GPU stamp kernel. Brush-program evaluation remains a document-level semantic and
/// produces these parameters; WGSL is only one execution backend.
pub const STANDARD_PAINT_WGSL: &str = include_str!("../shaders/standard_paint.wgsl");
pub const TILE_PRESENT_WGSL: &str = include_str!("../shaders/tile_present.wgsl");

pub fn validate_standard_paint_wgsl() -> Result<(), String> {
    validate_wgsl(STANDARD_PAINT_WGSL)
}

pub fn validate_layer_composite_wgsl() -> Result<(), String> {
    validate_wgsl(include_str!("../shaders/layer_composite.wgsl"))
}

fn validate_wgsl(source: &str) -> Result<(), String> {
    let module = naga::front::wgsl::parse_str(source).map_err(|error| error.emit_to_string(source))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod shader_tests {
    use super::*;

    #[test]
    fn standard_paint_wgsl_parses_and_validates() {
        validate_standard_paint_wgsl().expect("WGSL stamp shader must validate");
        validate_layer_composite_wgsl().expect("WGSL layer compositor must validate");
        validate_wgsl(TILE_PRESENT_WGSL).expect("WGSL tile presenter must validate");
    }
}

/// Parameters consumed by the GPU stamp kernel. The document and brush graph are evaluated on
/// the CPU/reference path first; this POD is a backend command, never a saved document object.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuStampParams {
    pub center_radius: [f32; 4],
    pub color: [f32; 4],
    pub tile_shape: [u32; 4],
}

impl GpuStampParams {
    pub fn from_evaluated_stamp(stamp: EvaluatedStamp, tile: LogicalTileSpec) -> Self {
        let alpha = f32::from(stamp.color.alpha) / 65_535.0 * f32::from(stamp.opacity) / 65_535.0;
        Self::new(
            [
                ((stamp.center_x - tile.origin_x) * tile.pixels_per_logical_unit_x) as f32,
                ((stamp.center_y - tile.origin_y) * tile.pixels_per_logical_unit_y) as f32,
            ],
            [
                (stamp.radius * tile.pixels_per_logical_unit_x) as f32,
                (stamp.radius * tile.pixels_per_logical_unit_y) as f32,
            ],
            [
                f32::from(stamp.color.red) / 65_535.0,
                f32::from(stamp.color.green) / 65_535.0,
                f32::from(stamp.color.blue) / 65_535.0,
                alpha,
            ],
            stamp.shape,
            tile.width,
            tile.height,
        )
    }

    pub fn new(
        center: [f32; 2],
        radius: [f32; 2],
        color: [f32; 4],
        shape: StampShape,
        width: u32,
        height: u32,
    ) -> Self {
        let [center_x, center_y] = center;
        let [radius_x, radius_y] = radius;
        Self {
            center_radius: [center_x, center_y, radius_x, radius_y],
            color,
            tile_shape: [width, height, u32::from(matches!(shape, StampShape::Square)), 0],
        }
    }
}

/// Reusable wgpu compute pipeline for a single procedural stamp. The caller owns tile buffers and
/// schedules commands; this type never holds document locks or makes allocations on input paths.
pub struct GpuStampKernel {
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

impl GpuStampKernel {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("HanaCreate Standard Paint stamp kernel"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(STANDARD_PAINT_WGSL)),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HanaCreate Standard Paint stamp bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("HanaCreate Standard Paint stamp pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("HanaCreate Standard Paint stamp pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("stamp_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self { pipeline, bind_group_layout }
    }

    pub fn create_tile_buffer(
        &self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Result<wgpu::Buffer, CpuRenderError> {
        if width == 0 || height == 0 {
            return Err(CpuRenderError::InvalidTile);
        }
        let bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(8))
            .ok_or(CpuRenderError::TileTooLarge)?;
        if bytes > device.limits().max_storage_buffer_binding_size {
            return Err(CpuRenderError::TileTooLarge);
        }
        Ok(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HanaCreate Standard Paint tile pixels"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }))
    }

    pub fn create_params_buffer(&self, device: &wgpu::Device, params: GpuStampParams) -> wgpu::Buffer {
        use wgpu::util::DeviceExt;
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("HanaCreate Standard Paint stamp parameters"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }

    pub fn create_bind_group(
        &self,
        device: &wgpu::Device,
        tile: &wgpu::Buffer,
        params: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HanaCreate Standard Paint stamp bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: tile.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params.as_entire_binding() },
            ],
        })
    }

    pub fn encode_stamp(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        bind_group: &wgpu::BindGroup,
        width: u32,
        height: u32,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("HanaCreate Standard Paint stamp dispatch"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
}

/// Draws a finished RGBA16 tile buffer into a canvas render target. The target is any
/// `TextureView`: a window or Android surface, or an offscreen texture the caller reads back.
/// The compute kernels stay buffer-based; this is the one present step between them and a surface.
pub struct GpuTilePresenter {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

impl GpuTilePresenter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("HanaCreate tile presenter"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(TILE_PRESENT_WGSL)),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HanaCreate tile presenter bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("HanaCreate tile presenter pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HanaCreate tile presenter pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("present_vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("present_fs"),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, bind_group_layout }
    }

    pub fn create_size_buffer(&self, device: &wgpu::Device, width: u32, height: u32) -> wgpu::Buffer {
        use wgpu::util::DeviceExt;
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("HanaCreate tile presenter size"),
            contents: bytemuck::bytes_of(&[width, height, 0, 0]),
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }

    pub fn create_bind_group(
        &self,
        device: &wgpu::Device,
        tile: &wgpu::Buffer,
        size: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HanaCreate tile presenter bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: tile.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: size.as_entire_binding() },
            ],
        })
    }

    pub fn encode_present(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        bind_group: &wgpu::BindGroup,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HanaCreate tile present pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            timestamp_writes: None,
            occlusion_query_set: None,
            depth_stencil_attachment: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// GPU command parameters for the shared document-layer compositor.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuCompositeParams {
    pub size: [u32; 2],
    pub opacity: f32,
    pub mode: u32,
}

impl GpuCompositeParams {
    pub fn new(width: u32, height: u32, opacity: Opacity, mode: BlendMode) -> Self {
        Self {
            size: [width, height],
            opacity: f32::from(opacity.basis_points()) / 10_000.0,
            mode: u32::from(mode.code()),
        }
    }
}

/// wgpu compute pipeline implementing the same 27 layer blend modes as the CPU oracle.
pub struct GpuLayerCompositeKernel {
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

impl GpuLayerCompositeKernel {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("HanaCreate Standard Paint layer compositor"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../shaders/layer_composite.wgsl"
            ))),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HanaCreate layer compositor bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("HanaCreate layer compositor pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("HanaCreate layer compositor pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("composite_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self { pipeline, bind_group_layout }
    }

    pub fn create_params_buffer(&self, device: &wgpu::Device, params: GpuCompositeParams) -> wgpu::Buffer {
        use wgpu::util::DeviceExt;
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("HanaCreate layer composite parameters"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        })
    }

    pub fn create_bind_group(
        &self,
        device: &wgpu::Device,
        backdrop: &wgpu::Buffer,
        source: &wgpu::Buffer,
        params: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HanaCreate layer composite bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: backdrop.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: source.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
            ],
        })
    }

    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder, bind_group: &wgpu::BindGroup, width: u32, height: u32) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("HanaCreate layer composite dispatch"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    }
}
