//! HanaCreate's native document-domain types.
//!
//! This crate owns logical canvas and layer semantics. It deliberately has no GPU, Android,
//! storage-container, or UI dependencies. Large raster payloads and pixel-effect checkpoints are
//! referenced by content IDs; Standard Paint retains typed procedural stroke descriptions as
//! authoritative document data. Render caches are never the document's source of truth.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use std::fmt;

const OPACITY_MAX: u16 = 10_000;
const DEFAULT_TILE_SIZE: u16 = 256;
/// Maximum nested group depth. Layer count itself is not a document capacity constraint.
pub const MAX_LAYER_GROUP_DEPTH: usize = 128;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DocumentId([u8; 16]);

impl DocumentId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LayerId([u8; 16]);

impl LayerId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// The digest algorithm is part of an object ID's type.
///
/// HVS container-v2 objects use BLAKE2b-256. HanaVeronica's archive identity uses SHA-256.
/// They must never be silently interchanged even though both digests are 32 bytes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum DigestAlgorithm {
    Blake2b256,
    Sha256,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ContentId {
    algorithm: DigestAlgorithm,
    digest: [u8; 32],
}

impl ContentId {
    pub const fn new(algorithm: DigestAlgorithm, digest: [u8; 32]) -> Self {
        Self { algorithm, digest }
    }

    pub const fn algorithm(self) -> DigestAlgorithm {
        self.algorithm
    }

    pub const fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
}

/// Resolves immutable content-addressed payloads without exposing their backing storage.
/// Implementations may load on demand and retain only a bounded working set.
pub trait ContentObjectProvider: Send + Sync {
    /// Checks revision ownership without reading the object payload.
    fn contains_object(&self, id: ContentId) -> Result<bool, String>;
    /// Reads the payload length from metadata without loading its bytes when supported.
    fn object_len(&self, id: ContentId) -> Result<Option<u64>, String> {
        Ok(self.load_object(id)?.map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX)))
    }
    /// Writes a payload to a sink. Storage-backed providers should override this to stream it.
    fn write_object(&self, id: ContentId, output: &mut dyn std::io::Write) -> Result<Option<u64>, String> {
        let Some(bytes) = self.load_object(id)? else {
            return Ok(None);
        };
        output.write_all(&bytes).map_err(|error| error.to_string())?;
        Ok(Some(u64::try_from(bytes.len()).unwrap_or(u64::MAX)))
    }
    fn load_object(&self, id: ContentId) -> Result<Option<std::sync::Arc<[u8]>>, String>;
}

impl ContentObjectProvider for std::collections::BTreeMap<[u8; 32], std::sync::Arc<[u8]>> {
    fn contains_object(&self, id: ContentId) -> Result<bool, String> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(format!("unsupported content digest: {:?}", id.algorithm()));
        }
        Ok(self.contains_key(id.digest()))
    }

    fn load_object(&self, id: ContentId) -> Result<Option<std::sync::Arc<[u8]>>, String> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(format!("unsupported content digest: {:?}", id.algorithm()));
        }
        Ok(self.get(id.digest()).cloned())
    }
}

impl<T: ContentObjectProvider + ?Sized> ContentObjectProvider for std::sync::Arc<T> {
    fn contains_object(&self, id: ContentId) -> Result<bool, String> {
        self.as_ref().contains_object(id)
    }

    fn object_len(&self, id: ContentId) -> Result<Option<u64>, String> {
        self.as_ref().object_len(id)
    }

    fn write_object(&self, id: ContentId, output: &mut dyn std::io::Write) -> Result<Option<u64>, String> {
        self.as_ref().write_object(id, output)
    }

    fn load_object(&self, id: ContentId) -> Result<Option<std::sync::Arc<[u8]>>, String> {
        self.as_ref().load_object(id)
    }
}

/// A reduced, positive rational number. Used for physical canvas dimensions and DPI so repeated
/// unit conversions do not accumulate floating-point drift.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct Rational {
    numerator: u64,
    denominator: u64,
}

impl Rational {
    pub fn new(numerator: u64, denominator: u64) -> Result<Self, ExtentError> {
        if numerator == 0 {
            return Err(ExtentError::ZeroMeasure);
        }
        if denominator == 0 {
            return Err(ExtentError::ZeroDenominator);
        }
        let divisor = gcd(numerator, denominator);
        Ok(Self { numerator: numerator / divisor, denominator: denominator / divisor })
    }

    pub const fn numerator(self) -> u64 {
        self.numerator
    }

    pub const fn denominator(self) -> u64 {
        self.denominator
    }
}

impl<'de> Deserialize<'de> for Rational {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Wire {
            numerator: u64,
            denominator: u64,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.numerator, wire.denominator).map_err(serde::de::Error::custom)
    }
}

const fn gcd(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum CanvasUnit {
    Pixel,
    Millimeter,
    Centimeter,
    Inch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtentError {
    ZeroMeasure,
    ZeroDenominator,
    PixelDimensionMustBeInteger,
    PixelDimensionOutOfRange,
    PhysicalDimensionOutOfRange,
}

impl fmt::Display for ExtentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroMeasure => formatter.write_str("canvas dimensions and DPI must be positive"),
            Self::ZeroDenominator => formatter.write_str("rational denominator must be positive"),
            Self::PixelDimensionMustBeInteger => formatter.write_str("pixel canvas dimensions must be whole numbers"),
            Self::PixelDimensionOutOfRange => {
                formatter.write_str("pixel canvas dimension is outside the supported range")
            }
            Self::PhysicalDimensionOutOfRange => {
                formatter.write_str("physical canvas dimension converts outside the supported range")
            }
        }
    }
}

impl std::error::Error for ExtentError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CanvasExtent {
    width: Rational,
    height: Rational,
    unit: CanvasUnit,
    dpi: Rational,
}

impl CanvasExtent {
    pub fn new(width: Rational, height: Rational, unit: CanvasUnit, dpi: Rational) -> Result<Self, ExtentError> {
        let extent = Self { width, height, unit, dpi };
        extent.pixel_size()?;
        Ok(extent)
    }

    pub const fn width(self) -> Rational {
        self.width
    }

    pub const fn height(self) -> Rational {
        self.height
    }

    pub const fn unit(self) -> CanvasUnit {
        self.unit
    }

    pub const fn dpi(self) -> Rational {
        self.dpi
    }

    /// Returns the backing pixel dimensions. Physical sizes round up so the stored canvas never
    /// clips a fraction of a logical unit at its right or bottom edge.
    pub fn pixel_size(self) -> Result<(u32, u32), ExtentError> {
        match self.unit {
            CanvasUnit::Pixel => Ok((exact_u32(self.width)?, exact_u32(self.height)?)),
            CanvasUnit::Millimeter => Ok((
                physical_to_pixels(self.width, self.dpi, 10, 254)?,
                physical_to_pixels(self.height, self.dpi, 10, 254)?,
            )),
            CanvasUnit::Centimeter => Ok((
                physical_to_pixels(self.width, self.dpi, 100, 254)?,
                physical_to_pixels(self.height, self.dpi, 100, 254)?,
            )),
            CanvasUnit::Inch => {
                Ok((physical_to_pixels(self.width, self.dpi, 1, 1)?, physical_to_pixels(self.height, self.dpi, 1, 1)?))
            }
        }
    }

    pub fn aspect_ratio(self) -> Result<Rational, ExtentError> {
        let (width, height) = self.pixel_size()?;
        Rational::new(u64::from(width), u64::from(height))
    }
}

impl<'de> Deserialize<'de> for CanvasExtent {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Wire {
            width: Rational,
            height: Rational,
            unit: CanvasUnit,
            dpi: Rational,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.width, wire.height, wire.unit, wire.dpi).map_err(serde::de::Error::custom)
    }
}

fn exact_u32(value: Rational) -> Result<u32, ExtentError> {
    if !value.numerator.is_multiple_of(value.denominator) {
        return Err(ExtentError::PixelDimensionMustBeInteger);
    }
    u32::try_from(value.numerator / value.denominator)
        .ok()
        .filter(|dimension| *dimension > 0)
        .ok_or(ExtentError::PixelDimensionOutOfRange)
}

fn physical_to_pixels(
    measure: Rational,
    dpi: Rational,
    numerator_scale: u64,
    denominator_scale: u64,
) -> Result<u32, ExtentError> {
    let numerator = u128::from(measure.numerator)
        .checked_mul(u128::from(dpi.numerator))
        .and_then(|value| value.checked_mul(u128::from(numerator_scale)))
        .ok_or(ExtentError::PhysicalDimensionOutOfRange)?;
    let denominator = u128::from(measure.denominator)
        .checked_mul(u128::from(dpi.denominator))
        .and_then(|value| value.checked_mul(u128::from(denominator_scale)))
        .ok_or(ExtentError::PhysicalDimensionOutOfRange)?;
    let rounded =
        numerator.checked_add(denominator.saturating_sub(1)).ok_or(ExtentError::PhysicalDimensionOutOfRange)?
            / denominator;
    u32::try_from(rounded).ok().filter(|dimension| *dimension > 0).ok_or(ExtentError::PhysicalDimensionOutOfRange)
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Darken,
    ColorBurn,
    LinearBurn,
    DarkerColor,
    Lighten,
    Screen,
    ColorDodge,
    Add,
    LighterColor,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Shade,
}

impl BlendMode {
    pub const ALL: [Self; 27] = [
        Self::Normal,
        Self::Multiply,
        Self::Darken,
        Self::ColorBurn,
        Self::LinearBurn,
        Self::DarkerColor,
        Self::Lighten,
        Self::Screen,
        Self::ColorDodge,
        Self::Add,
        Self::LighterColor,
        Self::Overlay,
        Self::SoftLight,
        Self::HardLight,
        Self::VividLight,
        Self::LinearLight,
        Self::PinLight,
        Self::HardMix,
        Self::Difference,
        Self::Exclusion,
        Self::Subtract,
        Self::Divide,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
        Self::Shade,
    ];

    pub const fn code(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::Multiply => 1,
            Self::Darken => 2,
            Self::ColorBurn => 3,
            Self::LinearBurn => 4,
            Self::DarkerColor => 5,
            Self::Lighten => 6,
            Self::Screen => 7,
            Self::ColorDodge => 8,
            Self::Add => 9,
            Self::LighterColor => 10,
            Self::Overlay => 11,
            Self::SoftLight => 12,
            Self::HardLight => 13,
            Self::VividLight => 14,
            Self::LinearLight => 15,
            Self::PinLight => 16,
            Self::HardMix => 17,
            Self::Difference => 18,
            Self::Exclusion => 19,
            Self::Subtract => 20,
            Self::Divide => 21,
            Self::Hue => 22,
            Self::Saturation => 23,
            Self::Color => 24,
            Self::Luminosity => 25,
            Self::Shade => 26,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.code() == code)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Opacity(u16);

impl Opacity {
    pub const OPAQUE: Self = Self(OPACITY_MAX);
    pub const TRANSPARENT: Self = Self(0);

    pub const fn from_basis_points(value: u16) -> Option<Self> {
        if value <= OPACITY_MAX { Some(Self(value)) } else { None }
    }

    pub const fn basis_points(self) -> u16 {
        self.0
    }
}

impl<'de> Deserialize<'de> for Opacity {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = u16::deserialize(deserializer)?;
        Self::from_basis_points(value).ok_or_else(|| serde::de::Error::custom("opacity must be between 0 and 10000"))
    }
}

impl Default for Opacity {
    fn default() -> Self {
        Self::OPAQUE
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct TileCoord {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum PixelFormat {
    Rgba8Linear,
    Rgba16FloatLinear,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RasterContent {
    pub tile_size: u16,
    pub pixel_format: PixelFormat,
    #[serde(with = "tile_map")]
    pub tiles: std::collections::BTreeMap<TileCoord, ContentId>,
}

impl Default for RasterContent {
    fn default() -> Self {
        Self {
            tile_size: DEFAULT_TILE_SIZE,
            pixel_format: PixelFormat::Rgba8Linear,
            tiles: std::collections::BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VectorContent {
    pub scene: Option<ContentId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum OperationKind {
    VectorStroke,
    ProceduralBrushStroke,
    RasterStroke,
    Fill,
    Transform,
    Liquify,
    Filter,
    Erase,
    Smudge,
    ColorAdjustment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperationRef {
    pub kind: OperationKind,
    pub object: ContentId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RasterizationReason {
    PixelBrush,
    WetMixing,
    Smudge,
    Liquify,
    UnsupportedEffect,
    ExplicitUserAction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RasterizationBoundary {
    pub after_operation: u32,
    pub checkpoint: ContentId,
    pub reason: RasterizationReason,
}

/// The native Standard layer: a retained, procedural paint program with disposable render
/// checkpoints. Each operation object contains a versioned operation payload; procedural brush
/// strokes carry their brush identity/version, parameters, deterministic seed and sampled input.
/// Checkpoints accelerate replay but are never authoritative artwork.
/// Stable identity of a brush definition. Brush names are presentation metadata and may change.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BrushId([u8; 16]);

impl BrushId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// Signed fixed-point canvas value. One unit is 1/1,000,000 logical canvas units.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Fixed(i64);

impl Fixed {
    pub const SCALE: i64 = 1_000_000;
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(Self::SCALE);
    pub const fn from_raw(raw: i64) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> i64 {
        self.0
    }
    pub fn from_integer(value: i64) -> Option<Self> {
        value.checked_mul(Self::SCALE).map(Self)
    }
    pub fn to_f64(self) -> f64 {
        self.0 as f64 / Self::SCALE as f64
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BrushNodeId(pub u16);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    /// Input domain, normalized to 0..=65535.
    pub input: u16,
    /// Output domain, normalized to 0..=65535.
    pub output: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum BrushInput {
    Pressure,
    TiltMagnitude,
    TiltX,
    TiltY,
    Azimuth,
    Speed,
    Random,
    Constant(Fixed),
}

/// Declarative brush-program instruction. Inputs must refer to earlier nodes, making the program
/// a deterministic, acyclic sequence rather than executable shader code.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum BrushNodeKind {
    Input(BrushInput),
    Curve { input: BrushNodeId, points: Vec<CurvePoint> },
    Multiply { left: BrushNodeId, right: BrushNodeId },
    Add { left: BrushNodeId, right: BrushNodeId },
    ClampUnit { input: BrushNodeId },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrushNode {
    pub id: BrushNodeId,
    pub kind: BrushNodeKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum StampShape {
    Circle,
    Square,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrushProgram {
    pub nodes: Vec<BrushNode>,
    pub diameter_output: BrushNodeId,
    pub opacity_output: BrushNodeId,
    pub shape: StampShape,
    /// Distance between stamps as a fraction of the evaluated stamp diameter.
    pub spacing: Fixed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LinearRgba16 {
    pub red: u16,
    pub green: u16,
    pub blue: u16,
    pub alpha: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StrokeSample {
    /// Logical canvas coordinates in fixed-point units, independent of export DPI.
    pub x: Fixed,
    pub y: Fixed,
    pub pressure: u16,
    /// Signed normalized tilt axes. -32768..=32767 maps to -1..approximately 1.
    pub tilt_x: i16,
    pub tilt_y: i16,
    /// Full rotation represented by one wrapping u16 turn.
    pub azimuth: u16,
    /// Monotonic nanoseconds from the input clock domain.
    pub timestamp_ns: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AffineTransform {
    pub a: Fixed,
    pub b: Fixed,
    pub c: Fixed,
    pub d: Fixed,
    pub tx: Fixed,
    pub ty: Fixed,
}

impl Default for AffineTransform {
    fn default() -> Self {
        Self { a: Fixed::ONE, b: Fixed::ZERO, c: Fixed::ZERO, d: Fixed::ONE, tx: Fixed::ZERO, ty: Fixed::ZERO }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProceduralStroke {
    pub payload_version: u32,
    pub brush_id: BrushId,
    pub brush_version: u32,
    /// Full immutable program snapshot: later brush-library edits cannot alter saved strokes.
    pub program: BrushProgram,
    pub base_diameter: Fixed,
    pub color: LinearRgba16,
    /// Per-stroke compositing rule, distinct from the containing layer blend mode.
    #[serde(default)]
    pub blend_mode: BlendMode,
    pub deterministic_seed: u64,
    pub transform: AffineTransform,
    pub samples: Vec<StrokeSample>,
}

const PROCEDURAL_STROKE_MAGIC: &[u8; 8] = b"HSTROKE1";
const MIN_PROCEDURAL_STROKE_VERSION: u32 = 1;
pub const CURRENT_PROCEDURAL_STROKE_VERSION: u32 = 3;
/// Maximum retained samples in one immutable procedural stroke payload.
pub const MAX_PROCEDURAL_STROKE_SAMPLES: usize = 2_000_000;
const MAX_STROKE_SAMPLES: u32 = MAX_PROCEDURAL_STROKE_SAMPLES as u32;
const MAX_BRUSH_NODES: u16 = 4096;
const MAX_CURVE_POINTS: u16 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StrokePayloadError {
    BadMagic,
    Truncated,
    TrailingBytes,
    UnsupportedVersion(u32),
    InvalidBrushProgram(BrushProgramError),
    InvalidStroke,
    CountTooLarge,
    AllocationFailed,
}

impl std::fmt::Display for StrokePayloadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid Standard Paint stroke payload: {self:?}")
    }
}
impl std::error::Error for StrokePayloadError {}

impl ProceduralStroke {
    /// Compact, versioned binary encoding for content-addressed stroke objects.
    pub fn validate(&self) -> Result<(), StrokePayloadError> {
        self.validate_payload()
    }

    pub fn encode_payload(&self) -> Result<Vec<u8>, StrokePayloadError> {
        self.validate()?;
        let node_count = u16::try_from(self.program.nodes.len()).map_err(|_| StrokePayloadError::CountTooLarge)?;
        let sample_count = u32::try_from(self.samples.len()).map_err(|_| StrokePayloadError::CountTooLarge)?;
        if node_count > MAX_BRUSH_NODES || sample_count > MAX_STROKE_SAMPLES {
            return Err(StrokePayloadError::CountTooLarge);
        }
        let mut output = Vec::new();
        output.extend_from_slice(PROCEDURAL_STROKE_MAGIC);
        push_u32(&mut output, self.payload_version);
        output.extend_from_slice(self.brush_id.as_bytes());
        push_u32(&mut output, self.brush_version);
        push_u16(&mut output, node_count);
        for node in &self.program.nodes {
            push_u16(&mut output, node.id.0);
            match &node.kind {
                BrushNodeKind::Input(input) => {
                    push_u8(&mut output, 0);
                    match input {
                        BrushInput::Pressure => push_u8(&mut output, 0),
                        BrushInput::TiltMagnitude => push_u8(&mut output, 1),
                        BrushInput::Speed => push_u8(&mut output, 2),
                        BrushInput::Random => push_u8(&mut output, 3),
                        BrushInput::Constant(value) => {
                            push_u8(&mut output, 4);
                            push_i64(&mut output, value.raw());
                        }
                        BrushInput::TiltX => {
                            push_u8(&mut output, 5);
                        }
                        BrushInput::TiltY => {
                            push_u8(&mut output, 6);
                        }
                        BrushInput::Azimuth => {
                            push_u8(&mut output, 7);
                        }
                    }
                }
                BrushNodeKind::Curve { input, points } => {
                    push_u8(&mut output, 1);
                    push_u16(&mut output, input.0);
                    let count = u16::try_from(points.len()).map_err(|_| StrokePayloadError::CountTooLarge)?;
                    if count > MAX_CURVE_POINTS {
                        return Err(StrokePayloadError::CountTooLarge);
                    }
                    push_u16(&mut output, count);
                    for point in points {
                        push_u16(&mut output, point.input);
                        push_u16(&mut output, point.output);
                    }
                }
                BrushNodeKind::Multiply { left, right } => {
                    push_u8(&mut output, 2);
                    push_u16(&mut output, left.0);
                    push_u16(&mut output, right.0);
                }
                BrushNodeKind::Add { left, right } => {
                    push_u8(&mut output, 3);
                    push_u16(&mut output, left.0);
                    push_u16(&mut output, right.0);
                }
                BrushNodeKind::ClampUnit { input } => {
                    push_u8(&mut output, 4);
                    push_u16(&mut output, input.0);
                }
            }
        }
        push_u16(&mut output, self.program.diameter_output.0);
        push_u16(&mut output, self.program.opacity_output.0);
        push_u8(
            &mut output,
            match self.program.shape {
                StampShape::Circle => 0,
                StampShape::Square => 1,
            },
        );
        push_i64(&mut output, self.program.spacing.raw());
        push_i64(&mut output, self.base_diameter.raw());
        for channel in [self.color.red, self.color.green, self.color.blue, self.color.alpha] {
            push_u16(&mut output, channel);
        }
        if self.payload_version >= 3 {
            push_u8(&mut output, self.blend_mode.code());
        }
        push_u64(&mut output, self.deterministic_seed);
        for value in [
            self.transform.a,
            self.transform.b,
            self.transform.c,
            self.transform.d,
            self.transform.tx,
            self.transform.ty,
        ] {
            push_i64(&mut output, value.raw());
        }
        push_u32(&mut output, sample_count);
        for sample in &self.samples {
            push_i64(&mut output, sample.x.raw());
            push_i64(&mut output, sample.y.raw());
            push_u16(&mut output, sample.pressure);
            push_i16(&mut output, sample.tilt_x);
            push_i16(&mut output, sample.tilt_y);
            push_u16(&mut output, sample.azimuth);
            push_u64(&mut output, sample.timestamp_ns);
        }
        Ok(output)
    }

    pub fn decode_payload(bytes: &[u8]) -> Result<Self, StrokePayloadError> {
        let mut reader = PayloadReader { bytes, offset: 0 };
        if reader.take::<8>()? != *PROCEDURAL_STROKE_MAGIC {
            return Err(StrokePayloadError::BadMagic);
        }
        let payload_version = reader.u32()?;
        if !(MIN_PROCEDURAL_STROKE_VERSION..=CURRENT_PROCEDURAL_STROKE_VERSION).contains(&payload_version) {
            return Err(StrokePayloadError::UnsupportedVersion(payload_version));
        }
        let brush_id = BrushId::from_bytes(reader.take::<16>()?);
        let brush_version = reader.u32()?;
        let node_count = reader.u16()?;
        if node_count == 0 || node_count > MAX_BRUSH_NODES {
            return Err(StrokePayloadError::CountTooLarge);
        }
        let mut nodes = Vec::new();
        nodes.try_reserve(usize::from(node_count)).map_err(|_| StrokePayloadError::AllocationFailed)?;
        for _ in 0..node_count {
            let id = BrushNodeId(reader.u16()?);
            let tag = reader.u8()?;
            let kind = match tag {
                0 => {
                    let input = match reader.u8()? {
                        0 => BrushInput::Pressure,
                        1 => BrushInput::TiltMagnitude,
                        2 => BrushInput::Speed,
                        3 => BrushInput::Random,
                        4 => BrushInput::Constant(Fixed::from_raw(reader.i64()?)),
                        5 if payload_version >= 2 => BrushInput::TiltX,
                        6 if payload_version >= 2 => BrushInput::TiltY,
                        7 if payload_version >= 2 => BrushInput::Azimuth,
                        _ => return Err(StrokePayloadError::InvalidStroke),
                    };
                    BrushNodeKind::Input(input)
                }
                1 => {
                    let input = BrushNodeId(reader.u16()?);
                    let count = reader.u16()?;
                    if count == 0 || count > MAX_CURVE_POINTS {
                        return Err(StrokePayloadError::CountTooLarge);
                    }
                    let mut points = Vec::new();
                    points.try_reserve(usize::from(count)).map_err(|_| StrokePayloadError::AllocationFailed)?;
                    for _ in 0..count {
                        points.push(CurvePoint { input: reader.u16()?, output: reader.u16()? });
                    }
                    BrushNodeKind::Curve { input, points }
                }
                2 => BrushNodeKind::Multiply { left: BrushNodeId(reader.u16()?), right: BrushNodeId(reader.u16()?) },
                3 => BrushNodeKind::Add { left: BrushNodeId(reader.u16()?), right: BrushNodeId(reader.u16()?) },
                4 => BrushNodeKind::ClampUnit { input: BrushNodeId(reader.u16()?) },
                _ => return Err(StrokePayloadError::InvalidStroke),
            };
            nodes.push(BrushNode { id, kind });
        }
        let diameter_output = BrushNodeId(reader.u16()?);
        let opacity_output = BrushNodeId(reader.u16()?);
        let shape = match reader.u8()? {
            0 => StampShape::Circle,
            1 => StampShape::Square,
            _ => return Err(StrokePayloadError::InvalidStroke),
        };
        let spacing = Fixed::from_raw(reader.i64()?);
        let base_diameter = Fixed::from_raw(reader.i64()?);
        let color =
            LinearRgba16 { red: reader.u16()?, green: reader.u16()?, blue: reader.u16()?, alpha: reader.u16()? };
        let blend_mode = if payload_version >= 3 {
            BlendMode::from_code(reader.u8()?).ok_or(StrokePayloadError::InvalidStroke)?
        } else {
            BlendMode::Normal
        };
        let deterministic_seed = reader.u64()?;
        let transform = AffineTransform {
            a: Fixed::from_raw(reader.i64()?),
            b: Fixed::from_raw(reader.i64()?),
            c: Fixed::from_raw(reader.i64()?),
            d: Fixed::from_raw(reader.i64()?),
            tx: Fixed::from_raw(reader.i64()?),
            ty: Fixed::from_raw(reader.i64()?),
        };
        let sample_count = reader.u32()?;
        if sample_count == 0 || sample_count > MAX_STROKE_SAMPLES {
            return Err(StrokePayloadError::CountTooLarge);
        }
        let required_sample_bytes = usize::try_from(sample_count)
            .map_err(|_| StrokePayloadError::CountTooLarge)?
            .checked_mul(32)
            .ok_or(StrokePayloadError::CountTooLarge)?;
        if reader.remaining() < required_sample_bytes {
            return Err(StrokePayloadError::Truncated);
        }
        let mut samples = Vec::new();
        samples
            .try_reserve(usize::try_from(sample_count).map_err(|_| StrokePayloadError::CountTooLarge)?)
            .map_err(|_| StrokePayloadError::AllocationFailed)?;
        for _ in 0..sample_count {
            samples.push(StrokeSample {
                x: Fixed::from_raw(reader.i64()?),
                y: Fixed::from_raw(reader.i64()?),
                pressure: reader.u16()?,
                tilt_x: reader.i16()?,
                tilt_y: reader.i16()?,
                azimuth: reader.u16()?,
                timestamp_ns: reader.u64()?,
            });
        }
        if !reader.is_finished() {
            return Err(StrokePayloadError::TrailingBytes);
        }
        let stroke = Self {
            payload_version,
            brush_id,
            brush_version,
            program: BrushProgram { nodes, diameter_output, opacity_output, shape, spacing },
            base_diameter,
            color,
            blend_mode,
            deterministic_seed,
            transform,
            samples,
        };
        stroke.validate()?;
        Ok(stroke)
    }

    fn validate_payload(&self) -> Result<(), StrokePayloadError> {
        if !(MIN_PROCEDURAL_STROKE_VERSION..=CURRENT_PROCEDURAL_STROKE_VERSION).contains(&self.payload_version) {
            return Err(StrokePayloadError::UnsupportedVersion(self.payload_version));
        }
        if self.payload_version < 3 && self.blend_mode != BlendMode::Normal {
            return Err(StrokePayloadError::InvalidStroke);
        }
        if self.payload_version == 1
            && self.program.nodes.iter().any(|node| {
                matches!(node.kind, BrushNodeKind::Input(BrushInput::TiltX | BrushInput::TiltY | BrushInput::Azimuth))
            })
        {
            return Err(StrokePayloadError::InvalidStroke);
        }
        validate_brush_program(&self.program).map_err(StrokePayloadError::InvalidBrushProgram)?;
        if self.brush_version == 0
            || self.base_diameter.raw() <= 0
            || self.program.spacing.raw() <= 0
            || self.samples.is_empty()
            || self.samples.len() > MAX_PROCEDURAL_STROKE_SAMPLES
            || self
                .samples
                .windows(2)
                .any(|pair| pair.first().zip(pair.get(1)).is_some_and(|(a, b)| a.timestamp_ns > b.timestamp_ns))
        {
            return Err(StrokePayloadError::InvalidStroke);
        }
        Ok(())
    }
}

fn push_u8(output: &mut Vec<u8>, value: u8) {
    output.push(value);
}
fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn push_i16(output: &mut Vec<u8>, value: i16) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn push_i64(output: &mut Vec<u8>, value: i64) {
    output.extend_from_slice(&value.to_le_bytes());
}

struct PayloadReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl PayloadReader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], StrokePayloadError> {
        let end = self.offset.checked_add(N).ok_or(StrokePayloadError::Truncated)?;
        let slice = self.bytes.get(self.offset..end).ok_or(StrokePayloadError::Truncated)?;
        let result = slice.try_into().map_err(|_| StrokePayloadError::Truncated)?;
        self.offset = end;
        Ok(result)
    }
    fn u8(&mut self) -> Result<u8, StrokePayloadError> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, StrokePayloadError> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn i16(&mut self) -> Result<i16, StrokePayloadError> {
        Ok(i16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32, StrokePayloadError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, StrokePayloadError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn i64(&mut self) -> Result<i64, StrokePayloadError> {
        Ok(i64::from_le_bytes(self.take()?))
    }
    fn is_finished(&self) -> bool {
        self.offset == self.bytes.len()
    }
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PixelEffectKind {
    Smudge,
    WetMix,
    Liquify,
    Filter,
}

/// A deliberately pixel-native operation. Its checkpoint is the authoritative result at the
/// declared sampling density, not a disposable preview tile.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PixelEffectOperation {
    pub kind: PixelEffectKind,
    pub source_checkpoint: ContentId,
    pub output_checkpoint: ContentId,
    pub sampling_dpi: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum StandardPaintOperationKind {
    /// Content-addressed serialized `ProceduralStroke` payload. The referenced object is the
    /// authoritative geometry and brush program; revisions share it without copying samples.
    ProceduralStroke {
        payload: ContentId,
    },
    PixelEffect(PixelEffectOperation),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StandardPaintOperation {
    pub kind: StandardPaintOperationKind,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
pub struct StandardPaintContent {
    pub operations: Vec<StandardPaintOperation>,
    #[serde(with = "tile_map")]
    pub checkpoints: std::collections::BTreeMap<TileCoord, ContentId>,
    pub rasterization_boundaries: Vec<RasterizationBoundary>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
pub struct HybridContent {
    pub operations: Vec<OperationRef>,
    #[serde(with = "tile_map")]
    pub checkpoints: std::collections::BTreeMap<TileCoord, ContentId>,
    pub rasterization_boundaries: Vec<RasterizationBoundary>,
}

/// Tile maps as an ordered entry list. JSON cannot key a map by a struct coordinate, and the
/// sorted `BTreeMap` order keeps the wire form deterministic.
mod tile_map {
    use super::{ContentId, TileCoord};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    #[derive(Serialize, Deserialize)]
    struct Entry {
        x: i32,
        y: i32,
        content: ContentId,
    }

    pub fn serialize<S: Serializer>(tiles: &BTreeMap<TileCoord, ContentId>, serializer: S) -> Result<S::Ok, S::Error> {
        let entries: Vec<Entry> = tiles
            .iter()
            .map(|(coordinate, content)| Entry { x: coordinate.x, y: coordinate.y, content: *content })
            .collect();
        entries.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<TileCoord, ContentId>, D::Error> {
        let entries = Vec::<Entry>::deserialize(deserializer)?;
        let mut tiles = BTreeMap::new();
        for entry in entries {
            let coordinate = TileCoord { x: entry.x, y: entry.y };
            if tiles.insert(coordinate, entry.content).is_some() {
                return Err(serde::de::Error::custom("duplicate tile coordinate"));
            }
        }
        Ok(tiles)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AdjustmentKind {
    Exposure,
    HueSaturation,
    Curves,
    Levels,
    Blur,
    Sharpen,
    ColorBalance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AdjustmentSampling {
    LogicalUnits,
    PixelRadius,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AdjustmentContent {
    pub kind: AdjustmentKind,
    pub parameters: ContentId,
    pub sampling: AdjustmentSampling,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
pub struct GroupContent {
    pub children: Vec<Layer>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LayerContent {
    Raster(RasterContent),
    Vector(VectorContent),
    StandardPaint(StandardPaintContent),
    Hybrid(HybridContent),
    Adjustment(AdjustmentContent),
    Group(GroupContent),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ResolutionCapability {
    Scaleable,
    PixelNative,
    Mixed,
}

impl LayerContent {
    pub fn resolution_capability(&self) -> ResolutionCapability {
        match self {
            Self::Raster(_) => ResolutionCapability::PixelNative,
            Self::Vector(_) => ResolutionCapability::Scaleable,
            Self::StandardPaint(content) => {
                if content.rasterization_boundaries.is_empty()
                    && content
                        .operations
                        .iter()
                        .all(|operation| matches!(operation.kind, StandardPaintOperationKind::ProceduralStroke { .. }))
                {
                    ResolutionCapability::Scaleable
                } else {
                    ResolutionCapability::Mixed
                }
            }
            Self::Hybrid(content) => {
                if content.rasterization_boundaries.is_empty()
                    && content.operations.iter().all(|operation| operation.kind == OperationKind::VectorStroke)
                {
                    ResolutionCapability::Scaleable
                } else {
                    ResolutionCapability::Mixed
                }
            }
            Self::Adjustment(content) => match content.sampling {
                AdjustmentSampling::LogicalUnits => ResolutionCapability::Scaleable,
                AdjustmentSampling::PixelRadius => ResolutionCapability::PixelNative,
            },
            Self::Group(group) => {
                let mut has_pixel_native = false;
                let mut has_scaleable = false;
                let mut has_mixed = false;
                for child in &group.children {
                    match child.resolution_capability() {
                        ResolutionCapability::Scaleable => has_scaleable = true,
                        ResolutionCapability::PixelNative => has_pixel_native = true,
                        ResolutionCapability::Mixed => has_mixed = true,
                    }
                }
                if has_mixed || (has_pixel_native && has_scaleable) {
                    ResolutionCapability::Mixed
                } else if has_pixel_native {
                    ResolutionCapability::PixelNative
                } else {
                    ResolutionCapability::Scaleable
                }
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LayerMask {
    pub id: LayerId,
    #[serde(default = "mask_visible_by_default")]
    pub visible: bool,
    pub content: RasterContent,
}

fn mask_visible_by_default() -> bool {
    true
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub opacity: Opacity,
    pub blend_mode: BlendMode,
    #[serde(default)]
    pub clipped: bool,
    #[serde(default)]
    pub mask: Option<LayerMask>,
    pub content: LayerContent,
}

impl Layer {
    /// The default new layer: independent procedural painting with disposable render checkpoints.
    pub fn standard(id: LayerId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::StandardPaint(StandardPaintContent::default()),
        }
    }

    pub fn resolution_capability(&self) -> ResolutionCapability {
        self.content.resolution_capability()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ColorProfile {
    Srgb,
    DisplayP3,
    Rec2020,
    Icc(ContentId),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Document {
    pub id: DocumentId,
    pub title: String,
    pub extent: CanvasExtent,
    pub color_profile: ColorProfile,
    pub revision: u64,
    pub layers: Vec<Layer>,
}

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Wire {
            id: DocumentId,
            title: String,
            extent: CanvasExtent,
            color_profile: ColorProfile,
            revision: u64,
            layers: Vec<Layer>,
        }

        let wire = Wire::deserialize(deserializer)?;
        let document = Self {
            id: wire.id,
            title: wire.title,
            extent: wire.extent,
            color_profile: wire.color_profile,
            revision: wire.revision,
            layers: wire.layers,
        };
        document.validate().map_err(serde::de::Error::custom)?;
        Ok(document)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DocumentError {
    InvalidExtent(ExtentError),
    DuplicateLayerId(LayerId),
    InvalidRasterTileSize { layer: LayerId, tile_size: u16 },
    InvalidBrushProgram(LayerId),
    InvalidPaintOperation(LayerId),
    MaskOnGroup(LayerId),
    ClippedGroup(LayerId),
    ClippedWithoutBase(LayerId),
    LayerNestingTooDeep { maximum: usize },
}

impl fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidExtent(error) => write!(formatter, "invalid canvas extent: {error}"),
            Self::DuplicateLayerId(id) => write!(formatter, "duplicate layer id: {id:?}"),
            Self::InvalidRasterTileSize { layer, tile_size } => {
                write!(formatter, "layer {layer:?} has invalid tile size {tile_size}")
            }
            Self::InvalidBrushProgram(layer) => write!(formatter, "layer {layer:?} contains an invalid brush program"),
            Self::InvalidPaintOperation(layer) => {
                write!(formatter, "layer {layer:?} contains an invalid paint operation")
            }
            Self::MaskOnGroup(layer) => write!(formatter, "group layer {layer:?} cannot have a mask"),
            Self::ClippedGroup(layer) => write!(formatter, "group layer {layer:?} cannot be clipped"),
            Self::ClippedWithoutBase(layer) => {
                write!(formatter, "clipped layer {layer:?} has no valid clip base")
            }
            Self::LayerNestingTooDeep { maximum } => {
                write!(formatter, "layer group nesting exceeds the supported depth of {maximum}")
            }
        }
    }
}

impl std::error::Error for DocumentError {}

impl Document {
    pub fn validate(&self) -> Result<(), DocumentError> {
        self.extent.pixel_size().map_err(DocumentError::InvalidExtent)?;
        let mut ids = BTreeSet::new();
        validate_layers(&self.layers, &mut ids, 0)?;
        Ok(())
    }

    pub fn standard_layer(&mut self, id: LayerId, name: impl Into<String>) -> Result<(), DocumentError> {
        self.validate()?;
        if self.contains_layer(id) {
            return Err(DocumentError::DuplicateLayerId(id));
        }
        self.layers.push(Layer::standard(id, name));
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    fn contains_layer(&self, id: LayerId) -> bool {
        fn contains(layers: &[Layer], id: LayerId) -> bool {
            layers.iter().any(|layer| {
                layer.id == id
                    || match &layer.content {
                        LayerContent::Group(group) => contains(&group.children, id),
                        _ => false,
                    }
            })
        }
        contains(&self.layers, id)
    }
}

/// Validates the portable brush instruction stream. Every node ID equals its position and all
/// inputs point backward, so cycles and forward references cannot be represented.
pub fn validate_brush_program(program: &BrushProgram) -> Result<(), BrushProgramError> {
    if program.spacing.raw() <= 0 || program.nodes.is_empty() {
        return Err(BrushProgramError::InvalidSpacingOrEmpty);
    }
    if program.nodes.len() > usize::from(MAX_BRUSH_NODES) {
        return Err(BrushProgramError::TooManyNodes);
    }
    let mut diameter_found = false;
    let mut opacity_found = false;
    for (index, node) in program.nodes.iter().enumerate() {
        if usize::from(node.id.0) != index {
            return Err(BrushProgramError::NonSequentialNodeId(node.id));
        }
        let prior = |input: BrushNodeId| usize::from(input.0) < index;
        match &node.kind {
            BrushNodeKind::Input(_) => {}
            BrushNodeKind::Curve { input, points } => {
                if points.len() > usize::from(MAX_CURVE_POINTS) {
                    return Err(BrushProgramError::TooManyCurvePoints);
                }
                if !prior(*input)
                    || points.is_empty()
                    || points.windows(2).any(|pair| {
                        pair.first().zip(pair.get(1)).is_some_and(|(left, right)| left.input >= right.input)
                    })
                {
                    return Err(BrushProgramError::InvalidNodeInput(node.id));
                }
            }
            BrushNodeKind::Multiply { left, right } | BrushNodeKind::Add { left, right } => {
                if !prior(*left) || !prior(*right) {
                    return Err(BrushProgramError::InvalidNodeInput(node.id));
                }
            }
            BrushNodeKind::ClampUnit { input } => {
                if !prior(*input) {
                    return Err(BrushProgramError::InvalidNodeInput(node.id));
                }
            }
        }
        diameter_found |= node.id == program.diameter_output;
        opacity_found |= node.id == program.opacity_output;
    }
    if !diameter_found || !opacity_found {
        return Err(BrushProgramError::MissingOutput);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrushProgramError {
    InvalidSpacingOrEmpty,
    TooManyNodes,
    TooManyCurvePoints,
    NonSequentialNodeId(BrushNodeId),
    InvalidNodeInput(BrushNodeId),
    MissingOutput,
}

impl fmt::Display for BrushProgramError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid brush program: {self:?}")
    }
}

impl std::error::Error for BrushProgramError {}

fn validate_layers(layers: &[Layer], ids: &mut BTreeSet<LayerId>, depth: usize) -> Result<(), DocumentError> {
    if depth > MAX_LAYER_GROUP_DEPTH {
        return Err(DocumentError::LayerNestingTooDeep { maximum: MAX_LAYER_GROUP_DEPTH });
    }
    for (index, layer) in layers.iter().enumerate() {
        if !ids.insert(layer.id) {
            return Err(DocumentError::DuplicateLayerId(layer.id));
        }
        if let Some(mask) = &layer.mask {
            if matches!(layer.content, LayerContent::Group(_)) {
                return Err(DocumentError::MaskOnGroup(layer.id));
            }
            if !ids.insert(mask.id) {
                return Err(DocumentError::DuplicateLayerId(mask.id));
            }
            let size = mask.content.tile_size;
            if !(64..=1024).contains(&size) || !size.is_power_of_two() {
                return Err(DocumentError::InvalidRasterTileSize { layer: layer.id, tile_size: size });
            }
        }
        if layer.clipped {
            if matches!(layer.content, LayerContent::Group(_)) {
                return Err(DocumentError::ClippedGroup(layer.id));
            }
            let Some(previous) = index.checked_sub(1).and_then(|previous| layers.get(previous)) else {
                return Err(DocumentError::ClippedWithoutBase(layer.id));
            };
            let valid_base = !matches!(previous.content, LayerContent::Group(_))
                && (!matches!(previous.content, LayerContent::Adjustment(_)) || previous.clipped);
            if !valid_base {
                return Err(DocumentError::ClippedWithoutBase(layer.id));
            }
        }
        match &layer.content {
            LayerContent::Raster(content) => {
                let size = content.tile_size;
                if !(64..=1024).contains(&size) || !size.is_power_of_two() {
                    return Err(DocumentError::InvalidRasterTileSize { layer: layer.id, tile_size: size });
                }
            }
            LayerContent::Group(group) => validate_layers(&group.children, ids, depth + 1)?,
            LayerContent::StandardPaint(content) => {
                for operation in &content.operations {
                    match &operation.kind {
                        StandardPaintOperationKind::ProceduralStroke { payload }
                            if payload.algorithm() != DigestAlgorithm::Sha256 =>
                        {
                            return Err(DocumentError::InvalidPaintOperation(layer.id));
                        }
                        StandardPaintOperationKind::ProceduralStroke { .. } => {}
                        StandardPaintOperationKind::PixelEffect(effect) if effect.sampling_dpi == 0 => {
                            return Err(DocumentError::InvalidPaintOperation(layer.id));
                        }
                        StandardPaintOperationKind::PixelEffect(_) => {}
                    }
                }
            }
            LayerContent::Vector(_) | LayerContent::Hybrid(_) | LayerContent::Adjustment(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rational(numerator: u64, denominator: u64) -> Rational {
        Rational::new(numerator, denominator).expect("valid rational")
    }

    fn layer_id(value: u8) -> LayerId {
        LayerId::from_bytes([value; 16])
    }

    fn procedural_stroke_fixture() -> ProceduralStroke {
        ProceduralStroke {
            payload_version: 1,
            brush_id: BrushId::from_bytes([7; 16]),
            brush_version: 3,
            program: BrushProgram {
                nodes: vec![
                    BrushNode { id: BrushNodeId(0), kind: BrushNodeKind::Input(BrushInput::Pressure) },
                    BrushNode { id: BrushNodeId(1), kind: BrushNodeKind::Input(BrushInput::Constant(Fixed::ONE)) },
                    BrushNode {
                        id: BrushNodeId(2),
                        kind: BrushNodeKind::Multiply { left: BrushNodeId(0), right: BrushNodeId(1) },
                    },
                    BrushNode {
                        id: BrushNodeId(3),
                        kind: BrushNodeKind::Curve {
                            input: BrushNodeId(2),
                            points: vec![
                                CurvePoint { input: 0, output: 0 },
                                CurvePoint { input: 65_535, output: 65_535 },
                            ],
                        },
                    },
                    BrushNode {
                        id: BrushNodeId(4),
                        kind: BrushNodeKind::Add { left: BrushNodeId(3), right: BrushNodeId(0) },
                    },
                    BrushNode { id: BrushNodeId(5), kind: BrushNodeKind::ClampUnit { input: BrushNodeId(4) } },
                ],
                diameter_output: BrushNodeId(3),
                opacity_output: BrushNodeId(5),
                shape: StampShape::Square,
                spacing: Fixed::from_raw(250_000),
            },
            base_diameter: Fixed::from_raw(8 * Fixed::SCALE),
            color: LinearRgba16 { red: 50_000, green: 25_000, blue: 10_000, alpha: 60_000 },
            blend_mode: BlendMode::Normal,
            deterministic_seed: 0x1234_5678,
            transform: AffineTransform::default(),
            samples: vec![
                StrokeSample {
                    x: Fixed::from_raw(10),
                    y: Fixed::from_raw(20),
                    pressure: 50_000,
                    tilt_x: 100,
                    tilt_y: -50,
                    azimuth: 400,
                    timestamp_ns: 1,
                },
                StrokeSample {
                    x: Fixed::from_raw(30),
                    y: Fixed::from_raw(40),
                    pressure: 40_000,
                    tilt_x: 200,
                    tilt_y: -100,
                    azimuth: 800,
                    timestamp_ns: 2,
                },
            ],
        }
    }

    #[test]
    fn procedural_stroke_payload_binary_round_trips_all_brush_and_sample_fields() {
        let stroke = procedural_stroke_fixture();
        let encoded = stroke.encode_payload().expect("encode compact payload");
        assert!(encoded.starts_with(PROCEDURAL_STROKE_MAGIC));
        let decoded = ProceduralStroke::decode_payload(&encoded).expect("decode compact payload");
        assert_eq!(decoded, stroke);
        assert!(encoded.len() < 256);
    }

    #[test]
    fn procedural_stroke_payload_rejects_truncation_unknown_versions_and_trailing_data() {
        let encoded = procedural_stroke_fixture().encode_payload().expect("encode payload");
        assert_eq!(ProceduralStroke::decode_payload(&encoded[..encoded.len() - 1]), Err(StrokePayloadError::Truncated));
        let mut unknown_version = encoded.clone();
        if let Some(version) = unknown_version.get_mut(8..12) {
            version.copy_from_slice(&4u32.to_le_bytes());
        }
        assert_eq!(ProceduralStroke::decode_payload(&unknown_version), Err(StrokePayloadError::UnsupportedVersion(4)));
        let mut trailing = encoded;
        trailing.push(0);
        assert_eq!(ProceduralStroke::decode_payload(&trailing), Err(StrokePayloadError::TrailingBytes));
    }

    #[test]
    fn procedural_stroke_v2_round_trips_directional_brush_inputs() {
        let mut stroke = procedural_stroke_fixture();
        stroke.payload_version = 2;
        stroke.program.nodes[0].kind = BrushNodeKind::Input(BrushInput::TiltX);
        stroke.program.nodes[1].kind = BrushNodeKind::Input(BrushInput::Azimuth);
        let encoded = stroke.encode_payload().expect("encode v2 directional payload");
        assert_eq!(ProceduralStroke::decode_payload(&encoded), Ok(stroke));
    }

    #[test]
    fn procedural_stroke_v3_round_trips_per_stroke_blend_semantics() {
        let mut stroke = procedural_stroke_fixture();
        stroke.payload_version = 3;
        stroke.blend_mode = BlendMode::Multiply;
        let encoded = stroke.encode_payload().expect("encode v3 compositing payload");
        assert_eq!(ProceduralStroke::decode_payload(&encoded), Ok(stroke));
    }

    #[test]
    fn legacy_stroke_versions_cannot_silently_drop_new_blend_semantics() {
        let mut stroke = procedural_stroke_fixture();
        stroke.payload_version = 2;
        stroke.blend_mode = BlendMode::Multiply;
        assert_eq!(stroke.encode_payload(), Err(StrokePayloadError::InvalidStroke));
    }

    #[test]
    fn procedural_stroke_v1_rejects_inputs_added_in_v2() {
        let mut stroke = procedural_stroke_fixture();
        stroke.program.nodes[0].kind = BrushNodeKind::Input(BrushInput::TiltX);
        assert_eq!(stroke.encode_payload(), Err(StrokePayloadError::InvalidStroke));
    }

    #[test]
    fn pixel_canvas_keeps_exact_dimensions() {
        let extent = CanvasExtent::new(rational(1920, 1), rational(1080, 1), CanvasUnit::Pixel, rational(300, 1))
            .expect("valid extent");

        assert_eq!(extent.pixel_size(), Ok((1920, 1080)));
        assert_eq!(extent.aspect_ratio(), Ok(rational(16, 9)));
    }

    #[test]
    fn native_canvas_extent_does_not_inherit_the_legacy_sixteen_k_edge_cap() {
        let extent = CanvasExtent::new(rational(32_768, 1), rational(24_576, 1), CanvasUnit::Pixel, rational(300, 1))
            .expect("native document extent accepts large logical dimensions");

        assert_eq!(extent.pixel_size(), Ok((32_768, 24_576)));
    }

    #[test]
    fn physical_canvas_converts_using_rational_dpi() {
        let extent = CanvasExtent::new(rational(210, 1), rational(297, 1), CanvasUnit::Millimeter, rational(300, 1))
            .expect("valid extent");

        assert_eq!(extent.pixel_size(), Ok((2481, 3508)));
    }

    #[test]
    fn pixel_dimensions_reject_fractional_values() {
        let result = CanvasExtent::new(rational(3841, 2), rational(1080, 1), CanvasUnit::Pixel, rational(300, 1));

        assert_eq!(result, Err(ExtentError::PixelDimensionMustBeInteger));
    }

    #[test]
    fn standard_layer_is_independent_and_initially_scaleable() {
        let layer = Layer::standard(layer_id(1), "Standard");

        assert_eq!(layer.blend_mode, BlendMode::Normal);
        assert_eq!(layer.resolution_capability(), ResolutionCapability::Scaleable);
        assert!(matches!(layer.content, LayerContent::StandardPaint(_)));
    }

    #[test]
    fn pixel_native_operation_marks_standard_layer_as_mixed_resolution() {
        let content_id = ContentId::new(DigestAlgorithm::Blake2b256, [9; 32]);
        let mut layer = Layer::standard(layer_id(2), "Paint");
        let LayerContent::StandardPaint(content) = &mut layer.content else {
            panic!("standard layer must use StandardPaintContent");
        };
        content.operations.push(StandardPaintOperation {
            kind: StandardPaintOperationKind::PixelEffect(PixelEffectOperation {
                kind: PixelEffectKind::Smudge,
                source_checkpoint: content_id,
                output_checkpoint: content_id,
                sampling_dpi: 300,
            }),
        });

        assert_eq!(layer.resolution_capability(), ResolutionCapability::Mixed);
    }

    #[test]
    fn brush_program_rejects_node_and_curve_limits_before_evaluation() {
        let mut program = procedural_stroke_fixture().program;
        program.nodes.resize_with(usize::from(MAX_BRUSH_NODES) + 1, || BrushNode {
            id: BrushNodeId(0),
            kind: BrushNodeKind::Input(BrushInput::Pressure),
        });
        assert_eq!(validate_brush_program(&program), Err(BrushProgramError::TooManyNodes));

        let mut program = procedural_stroke_fixture().program;
        if let Some(node) = program.nodes.iter_mut().find(|node| matches!(node.kind, BrushNodeKind::Curve { .. }))
            && let BrushNodeKind::Curve { points, .. } = &mut node.kind
        {
            points.resize(usize::from(MAX_CURVE_POINTS) + 1, CurvePoint { input: 0, output: 0 });
        }
        assert_eq!(validate_brush_program(&program), Err(BrushProgramError::TooManyCurvePoints));
    }

    #[test]
    fn brush_program_rejects_forward_references_and_cycles() {
        let mut program = BrushProgram {
            nodes: vec![
                BrushNode { id: BrushNodeId(0), kind: BrushNodeKind::Input(BrushInput::Pressure) },
                BrushNode { id: BrushNodeId(1), kind: BrushNodeKind::Input(BrushInput::Constant(Fixed::ONE)) },
            ],
            diameter_output: BrushNodeId(1),
            opacity_output: BrushNodeId(0),
            shape: StampShape::Circle,
            spacing: Fixed::from_raw(250_000),
        };
        if let Some(node) = program.nodes.first_mut() {
            node.kind = BrushNodeKind::ClampUnit { input: BrushNodeId(1) };
        }
        assert!(matches!(validate_brush_program(&program), Err(BrushProgramError::InvalidNodeInput(BrushNodeId(0)))));
    }

    #[test]
    fn procedural_brush_operation_remains_scaleable() {
        let mut layer = Layer::standard(layer_id(9), "Procedural");
        let LayerContent::StandardPaint(content) = &mut layer.content else {
            panic!("standard layer must use StandardPaintContent");
        };
        content.operations.push(StandardPaintOperation {
            kind: StandardPaintOperationKind::ProceduralStroke {
                payload: ContentId::new(DigestAlgorithm::Sha256, [5; 32]),
            },
        });
        assert_eq!(layer.resolution_capability(), ResolutionCapability::Scaleable);
    }

    #[test]
    fn every_blend_mode_has_a_stable_unique_code() {
        let mut codes = BTreeSet::new();
        for mode in BlendMode::ALL {
            assert!(codes.insert(mode.code()));
            assert_eq!(BlendMode::from_code(mode.code()), Some(mode));
        }
        assert_eq!(codes.len(), 27);
    }

    #[test]
    fn hash_algorithm_is_part_of_content_identity() {
        let bytes = [7; 32];
        let container_id = ContentId::new(DigestAlgorithm::Blake2b256, bytes);
        let archive_id = ContentId::new(DigestAlgorithm::Sha256, bytes);

        assert_ne!(container_id, archive_id);
    }

    #[test]
    fn nested_layer_ids_must_be_unique() {
        let child = Layer::standard(layer_id(3), "Child");
        let root = Layer {
            id: layer_id(4),
            name: "Group".to_owned(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::Group(GroupContent { children: vec![child.clone(), child] }),
        };
        let document = Document {
            id: DocumentId::from_bytes([1; 16]),
            title: "Test".to_owned(),
            extent: CanvasExtent::new(rational(100, 1), rational(100, 1), CanvasUnit::Pixel, rational(300, 1))
                .expect("valid extent"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![root],
        };

        assert!(matches!(document.validate(), Err(DocumentError::DuplicateLayerId(_))));
    }

    #[test]
    fn deserialization_rejects_zero_rational_denominator() {
        let result = serde_json::from_str::<Rational>(r#"{"numerator":10,"denominator":0}"#);
        assert!(result.is_err());
    }

    #[test]
    fn document_deserialization_rejects_duplicate_nested_layer_ids() {
        let child = Layer::standard(layer_id(6), "Child");
        let invalid = Document {
            id: DocumentId::from_bytes([3; 16]),
            title: "Invalid".to_owned(),
            extent: CanvasExtent::new(rational(100, 1), rational(100, 1), CanvasUnit::Pixel, rational(300, 1))
                .expect("valid extent"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![Layer {
                id: layer_id(7),
                name: "Group".to_owned(),
                visible: true,
                opacity: Opacity::OPAQUE,
                blend_mode: BlendMode::Normal,
                clipped: false,
                mask: None,
                content: LayerContent::Group(GroupContent { children: vec![child.clone(), child] }),
            }],
        };
        let bytes = serde_json::to_vec(&invalid).expect("serialize invalid fixture");
        assert!(serde_json::from_slice::<Document>(&bytes).is_err());
    }

    #[test]
    fn deserialization_rejects_out_of_range_opacity() {
        let result = serde_json::from_str::<Opacity>("10001");
        assert!(result.is_err());
    }

    #[test]
    fn tile_maps_round_trip_through_json_in_coordinate_order() {
        let content = ContentId::new(DigestAlgorithm::Sha256, [4; 32]);
        let mut layer = Layer {
            id: layer_id(8),
            name: "Tiles".to_owned(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::Raster(RasterContent::default()),
        };
        let LayerContent::Raster(raster) = &mut layer.content else {
            panic!("raster layer");
        };
        raster.tiles.insert(TileCoord { x: 1, y: 0 }, content);
        raster.tiles.insert(TileCoord { x: -1, y: 5 }, content);

        let bytes = serde_json::to_vec(&layer).expect("serialize raster layer");
        let restored: Layer = serde_json::from_slice(&bytes).expect("deserialize raster layer");

        assert_eq!(restored, layer);
        let text = String::from_utf8(bytes).expect("utf-8 json");
        assert!(text.starts_with(r#"{"id""#), "layer keys stay a JSON object: {text}");
    }

    #[test]
    fn duplicate_tile_coordinates_are_rejected() {
        let text = r#"{"tile_size":256,"pixel_format":"Rgba8Linear","tiles":[{"x":0,"y":0,"content":{"algorithm":"Sha256","digest":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1]}},{"x":0,"y":0,"content":{"algorithm":"Sha256","digest":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1]}}]}"#;
        assert!(serde_json::from_str::<RasterContent>(text).is_err());
    }

    #[test]
    fn document_accepts_more_than_one_thousand_top_level_layers() {
        let document = Document {
            id: DocumentId::from_bytes([9; 16]),
            title: "Large layer stack".to_owned(),
            extent: CanvasExtent::new(rational(4096, 1), rational(4096, 1), CanvasUnit::Pixel, rational(300, 1))
                .expect("valid extent"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: (0..1_500u32)
                .map(|index| {
                    let mut bytes = [0u8; 16];
                    bytes[..4].copy_from_slice(&index.to_le_bytes());
                    Layer::standard(LayerId::from_bytes(bytes), format!("Layer {index}"))
                })
                .collect(),
        };

        assert_eq!(document.validate(), Ok(()));
        assert_eq!(document.layers.len(), 1_500);
    }

    #[test]
    fn document_rejects_excessive_group_nesting_without_limiting_layer_count() {
        let mut nested = Layer::standard(layer_id(99), "Leaf");
        for index in 0..=MAX_LAYER_GROUP_DEPTH {
            let mut id = [0u8; 16];
            id[0] = 100;
            id[1..9].copy_from_slice(&(index as u64).to_le_bytes());
            nested = Layer {
                id: LayerId::from_bytes(id),
                name: format!("Group {index}"),
                visible: true,
                opacity: Opacity::OPAQUE,
                blend_mode: BlendMode::Normal,
                clipped: false,
                mask: None,
                content: LayerContent::Group(GroupContent { children: vec![nested] }),
            };
        }
        let document = Document {
            id: DocumentId::from_bytes([8; 16]),
            title: "Deep groups".to_owned(),
            extent: CanvasExtent::new(rational(100, 1), rational(100, 1), CanvasUnit::Pixel, rational(300, 1))
                .expect("valid extent"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![nested],
        };
        assert_eq!(document.validate(), Err(DocumentError::LayerNestingTooDeep { maximum: MAX_LAYER_GROUP_DEPTH }));
    }

    #[test]
    fn document_model_round_trips_with_standard_paint_layer() {
        let document = Document {
            id: DocumentId::from_bytes([2; 16]),
            title: "16:9 study".to_owned(),
            extent: CanvasExtent::new(rational(1920, 1), rational(1080, 1), CanvasUnit::Pixel, rational(300, 1))
                .expect("valid extent"),
            color_profile: ColorProfile::DisplayP3,
            revision: 1,
            layers: vec![Layer::standard(layer_id(5), "Standard")],
        };

        let bytes = serde_json::to_vec(&document).expect("serialize");
        let restored: Document = serde_json::from_slice(&bytes).expect("deserialize");

        assert_eq!(restored, document);
        assert_eq!(restored.validate(), Ok(()));
    }
}
