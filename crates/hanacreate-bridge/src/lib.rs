//! Layer pixels as a native HanaCreate document, and back.
//!
//! The application holds a flat stack of layers, each a full-canvas buffer. The native document
//! holds a tree of layers whose raster content is a map of tiles to content objects. This crate is
//! the only place that converts between the two, so a save and its reopen agree on tile size, pixel
//! format, omitted tiles and layer order.

use hanacreate_document::{
    BlendMode, CanvasExtent, CanvasUnit, ColorProfile, ContentId, ContentObjectProvider, Document, DocumentError,
    DocumentId, ExtentError, GroupContent, Layer, LayerContent, LayerId, LayerMask, Opacity, PixelFormat,
    RasterContent, Rational, TileCoord,
};
use hanacreate_engine::DocumentSession;
use hanacreate_storage::{ObjectSource, Package, StorageError, StreamObjectSource, content_id};
use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;

/// Adapts the native session's immutable object store to both package and SQLite writers.
/// The adapter streams retained brush payloads and raster/checkpoint objects without copying them
/// into a second full object map.
pub struct SessionObjectSource<'a> {
    session: &'a DocumentSession,
}

impl<'a> SessionObjectSource<'a> {
    pub fn new(session: &'a DocumentSession) -> Self {
        Self { session }
    }
}

impl ObjectSource for SessionObjectSource<'_> {
    fn object(&self, id: ContentId) -> Result<Vec<u8>, StorageError> {
        self.session
            .object_bytes(id)
            .map_err(|error| StorageError::Manifest(error.to_string()))?
            .map(|bytes| bytes.to_vec())
            .ok_or(StorageError::MissingObject(id))
    }
}

impl StreamObjectSource for SessionObjectSource<'_> {
    fn object_len(&self, id: ContentId) -> Result<u64, StorageError> {
        ContentObjectProvider::object_len(self.session.objects().as_ref(), id)
            .map_err(StorageError::Manifest)?
            .ok_or(StorageError::MissingObject(id))
    }

    fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
        ContentObjectProvider::write_object(self.session.objects().as_ref(), id, output)
            .map_err(StorageError::Manifest)?
            .ok_or(StorageError::MissingObject(id))?;
        Ok(())
    }
}

/// Pixels a layer is cut into: 256 a side, the document model's default tile.
pub const TILE_SIZE: u16 = 256;

/// A document ID for documents this crate makes. A package does not carry a caller-chosen document
/// ID yet, so a saved artwork has this one.
const DOCUMENT_ID: DocumentId = DocumentId::from_bytes([0; 16]);

/// The canvas the layers are as large as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
}

/// A canvas's sizes, as arithmetics that cannot overflow the platform's index.
#[derive(Clone, Copy)]
struct Measured {
    width: u64,
    height: u64,
    stride: u64,
    bytes: usize,
}

impl Measured {
    fn of(canvas: Canvas) -> Result<Self, BridgeError> {
        let width = u64::from(canvas.width);
        let height = u64::from(canvas.height);
        let bytes = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .filter(|bytes| *bytes > 0)
            .ok_or(BridgeError::CanvasTooLarge)?;
        Ok(Self { width, height, stride: width * 4, bytes })
    }

    fn at(offset: u64) -> Result<usize, BridgeError> {
        usize::try_from(offset).map_err(|_| BridgeError::CanvasTooLarge)
    }
}

/// One painted layer: straight RGBA8, the whole canvas, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub clipped: bool,
    pub mask: Option<Mask>,
    pub pixels: Vec<u8>,
}

/// A layer's alpha modifier: straight RGBA8, the whole canvas, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub visible: bool,
    pub pixels: Vec<u8>,
}

/// A group of layers, bottom first, as the document holds them.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub children: Vec<SavedLayer>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SavedLayer {
    Paint(Paint),
    Group(Group),
}

impl SavedLayer {
    fn name(&self) -> &str {
        match self {
            Self::Paint(paint) => &paint.name,
            Self::Group(group) => &group.name,
        }
    }

    fn visible(&self) -> bool {
        match self {
            Self::Paint(paint) => paint.visible,
            Self::Group(group) => group.visible,
        }
    }

    fn opacity(&self) -> f32 {
        match self {
            Self::Paint(paint) => paint.opacity,
            Self::Group(group) => group.opacity,
        }
    }

    fn blend(&self) -> BlendMode {
        match self {
            Self::Paint(paint) => paint.blend,
            Self::Group(group) => group.blend,
        }
    }
}

/// A document and the object bytes its content IDs name, ready for a save.
pub struct Packed {
    pub document: Document,
    pub objects: Objects,
}

#[derive(Default)]
pub struct Objects {
    bytes: BTreeMap<[u8; 32], Vec<u8>>,
}

impl Objects {
    /// Objects held: one per distinct non-transparent tile.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

impl ObjectSource for Objects {
    fn object(&self, id: ContentId) -> Result<Vec<u8>, StorageError> {
        self.bytes.get(id.digest()).cloned().ok_or(StorageError::MissingObject(id))
    }
}

#[derive(Debug)]
pub enum BridgeError {
    Storage(StorageError),
    Document(DocumentError),
    Extent(ExtentError),
    CanvasTooLarge,
    WrongPixelLength { expected: usize, found: usize },
    WrongObjectLength { expected: u64, found: usize },
    NotPaintOrGroup(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(formatter, "{error}"),
            Self::Document(error) => write!(formatter, "{error}"),
            Self::Extent(error) => write!(formatter, "invalid canvas extent: {error}"),
            Self::CanvasTooLarge => formatter.write_str("the canvas is too large to hold its pixels"),
            Self::WrongPixelLength { expected, found } => {
                write!(formatter, "a layer's pixels are {found} bytes, not the canvas's {expected}")
            }
            Self::WrongObjectLength { expected, found } => {
                write!(formatter, "a tile's object is {found} bytes, not the tile's {expected}")
            }
            Self::NotPaintOrGroup(layer) => {
                write!(formatter, "layer \"{layer}\" holds neither pixels nor a group")
            }
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<StorageError> for BridgeError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<DocumentError> for BridgeError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<ExtentError> for BridgeError {
    fn from(error: ExtentError) -> Self {
        Self::Extent(error)
    }
}

/// `layers` as a document over `canvas`, with every non-transparent tile held in `objects`.
pub fn pack(canvas: Canvas, title: &str, revision: u64, layers: &[SavedLayer]) -> Result<Packed, BridgeError> {
    let mut objects = Objects::default();
    let mut next = 1u64;
    let layers = pack_layers(layers, canvas, &mut next, &mut objects)?;
    let document = Document {
        id: DOCUMENT_ID,
        title: title.to_owned(),
        extent: CanvasExtent::new(
            Rational::new(u64::from(canvas.width), 1)?,
            Rational::new(u64::from(canvas.height), 1)?,
            CanvasUnit::Pixel,
            Rational::new(u64::from(canvas.dpi.max(1)), 1)?,
        )?,
        color_profile: ColorProfile::Srgb,
        revision,
        layers,
    };
    document.validate()?;
    Ok(Packed { document, objects })
}

fn pack_layers(
    layers: &[SavedLayer],
    canvas: Canvas,
    next: &mut u64,
    objects: &mut Objects,
) -> Result<Vec<Layer>, BridgeError> {
    layers.iter().map(|saved| pack_layer(saved, canvas, next, objects)).collect()
}

fn pack_layer(saved: &SavedLayer, canvas: Canvas, next: &mut u64, objects: &mut Objects) -> Result<Layer, BridgeError> {
    let id = layer_id(next);
    let (content, clipped, mask) = match saved {
        SavedLayer::Paint(paint) => {
            let content = LayerContent::Raster(RasterContent {
                tile_size: TILE_SIZE,
                pixel_format: PixelFormat::Rgba8Linear,
                tiles: tiles(canvas, &paint.pixels, objects)?,
            });
            let mask = paint.mask.as_ref().map(|mask| -> Result<LayerMask, BridgeError> {
                Ok(LayerMask {
                    id: layer_id(next),
                    visible: mask.visible,
                    content: RasterContent {
                        tile_size: TILE_SIZE,
                        pixel_format: PixelFormat::Rgba8Linear,
                        tiles: tiles(canvas, &mask.pixels, objects)?,
                    },
                })
            });
            (content, paint.clipped, mask.transpose()?)
        }
        SavedLayer::Group(group) => (
            LayerContent::Group(GroupContent { children: pack_layers(&group.children, canvas, next, objects)? }),
            false,
            None,
        ),
    };
    Ok(Layer {
        id,
        name: saved.name().to_owned(),
        visible: saved.visible(),
        opacity: opacity(saved.opacity()),
        blend_mode: saved.blend(),
        clipped,
        mask,
        content,
    })
}

fn layer_id(next: &mut u64) -> LayerId {
    let id = *next;
    *next = next.saturating_add(1);
    let [a, b, c, d, e, f, g, h] = id.to_le_bytes();
    LayerId::from_bytes([a, b, c, d, e, f, g, h, 0, 0, 0, 0, 0, 0, 0, 0])
}

fn opacity(value: f32) -> Opacity {
    let basis_points = (value.clamp(0.0, 1.0) * 10_000.0).round();
    u16::try_from(basis_points as u32).ok().and_then(Opacity::from_basis_points).unwrap_or(Opacity::OPAQUE)
}

/// The non-transparent tiles of `pixels`, each stored in `objects` and named by its content ID.
fn tiles(canvas: Canvas, pixels: &[u8], objects: &mut Objects) -> Result<BTreeMap<TileCoord, ContentId>, BridgeError> {
    let measured = Measured::of(canvas)?;
    if pixels.len() != measured.bytes {
        return Err(BridgeError::WrongPixelLength { expected: measured.bytes, found: pixels.len() });
    }
    let step = u64::from(TILE_SIZE);
    let mut tiles = BTreeMap::new();
    let mut top = 0;
    while top < measured.height {
        let mut left = 0;
        while left < measured.width {
            let width = (measured.width - left).min(step);
            let height = (measured.height - top).min(step);
            let bytes = tile_bytes(measured, pixels, left, top, width, height)?;
            if bytes.iter().any(|byte| *byte != 0) {
                let id = content_id(&bytes);
                objects.bytes.insert(*id.digest(), bytes);
                let column = i32::try_from(left / step).map_err(|_| BridgeError::CanvasTooLarge)?;
                let row = i32::try_from(top / step).map_err(|_| BridgeError::CanvasTooLarge)?;
                tiles.insert(TileCoord { x: column, y: row }, id);
            }
            left += step;
        }
        top += step;
    }
    Ok(tiles)
}

fn tile_bytes(
    measured: Measured,
    pixels: &[u8],
    left: u64,
    top: u64,
    width: u64,
    height: u64,
) -> Result<Vec<u8>, BridgeError> {
    let row_bytes = usize::try_from(width * 4).map_err(|_| BridgeError::CanvasTooLarge)?;
    let mut bytes = Vec::with_capacity(row_bytes.saturating_mul(Measured::at(height)?));
    for row in 0..height {
        let start = Measured::at((top + row) * measured.stride + left * 4)?;
        let source = pixels
            .get(start..start + row_bytes)
            .ok_or(BridgeError::WrongPixelLength { expected: measured.bytes, found: pixels.len() })?;
        bytes.extend_from_slice(source);
    }
    Ok(bytes)
}

/// The layers `document` holds, their pixels read from `package`.
pub fn unpack(document: &Document, package: &mut Package) -> Result<Vec<SavedLayer>, BridgeError> {
    let (width, height) = document.extent.pixel_size()?;
    let measured = Measured::of(Canvas { width, height, dpi: 1 })?;
    unpack_layers(&document.layers, measured, package)
}

fn unpack_layers(layers: &[Layer], measured: Measured, package: &mut Package) -> Result<Vec<SavedLayer>, BridgeError> {
    layers
        .iter()
        .map(|layer| match &layer.content {
            LayerContent::Raster(content) => {
                let mask = match &layer.mask {
                    Some(mask) => {
                        Some(Mask { visible: mask.visible, pixels: layer_pixels(measured, &mask.content, package)? })
                    }
                    None => None,
                };
                Ok(SavedLayer::Paint(Paint {
                    name: layer.name.clone(),
                    visible: layer.visible,
                    opacity: f32::from(layer.opacity.basis_points()) / 10_000.0,
                    blend: layer.blend_mode,
                    clipped: layer.clipped,
                    mask,
                    pixels: layer_pixels(measured, content, package)?,
                }))
            }
            LayerContent::Group(group) => Ok(SavedLayer::Group(Group {
                name: layer.name.clone(),
                visible: layer.visible,
                opacity: f32::from(layer.opacity.basis_points()) / 10_000.0,
                blend: layer.blend_mode,
                children: unpack_layers(&group.children, measured, package)?,
            })),
            _ => Err(BridgeError::NotPaintOrGroup(layer.name.clone())),
        })
        .collect()
}

fn layer_pixels(measured: Measured, content: &RasterContent, package: &mut Package) -> Result<Vec<u8>, BridgeError> {
    let step = u64::from(content.tile_size.max(1));
    let mut pixels = vec![0u8; measured.bytes];
    for (coordinate, id) in &content.tiles {
        let (Ok(column), Ok(row)) = (u64::try_from(coordinate.x), u64::try_from(coordinate.y)) else {
            // A tile off the top or left edge of the canvas shows nothing.
            continue;
        };
        let (left, top) = (column.saturating_mul(step), row.saturating_mul(step));
        if left >= measured.width || top >= measured.height {
            continue;
        }
        let width = (measured.width - left).min(step);
        let height = (measured.height - top).min(step);
        let bytes = package.object(*id)?;
        let expected = width * height * 4;
        if u64::try_from(bytes.len()).ok() != Some(expected) {
            return Err(BridgeError::WrongObjectLength { expected, found: bytes.len() });
        }
        let row_bytes = usize::try_from(width * 4).map_err(|_| BridgeError::CanvasTooLarge)?;
        for offset in 0..height {
            let source = Measured::at(offset * width * 4)?;
            let destination = Measured::at((top + offset) * measured.stride + left * 4)?;
            let tile = bytes
                .get(source..source + row_bytes)
                .ok_or(BridgeError::WrongObjectLength { expected: u64::from(content.tile_size), found: bytes.len() })?;
            if let Some(row) = pixels.get_mut(destination..destination + row_bytes) {
                row.copy_from_slice(tile);
            }
        }
    }
    Ok(pixels)
}

/// The blend mode `name` names, as [`blend_name`] gives them.
pub fn blend_from_name(name: &str) -> Option<BlendMode> {
    BlendMode::ALL.into_iter().find(|blend| blend_name(*blend) == name)
}

/// The blend mode's name, for storage that names it: the same names the app shows.
pub fn blend_name(blend: BlendMode) -> &'static str {
    match blend {
        BlendMode::Normal => "Normal",
        BlendMode::Multiply => "Multiply",
        BlendMode::Darken => "Darken",
        BlendMode::ColorBurn => "Color Burn",
        BlendMode::LinearBurn => "Linear Burn",
        BlendMode::DarkerColor => "Darker Color",
        BlendMode::Lighten => "Lighten",
        BlendMode::Screen => "Screen",
        BlendMode::ColorDodge => "Color Dodge",
        BlendMode::Add => "Add",
        BlendMode::LighterColor => "Lighter Color",
        BlendMode::Overlay => "Overlay",
        BlendMode::SoftLight => "Soft Light",
        BlendMode::HardLight => "Hard Light",
        BlendMode::VividLight => "Vivid Light",
        BlendMode::LinearLight => "Linear Light",
        BlendMode::PinLight => "Pin Light",
        BlendMode::HardMix => "Hard Mix",
        BlendMode::Difference => "Difference",
        BlendMode::Exclusion => "Exclusion",
        BlendMode::Subtract => "Subtract",
        BlendMode::Divide => "Divide",
        BlendMode::Hue => "Hue",
        BlendMode::Saturation => "Saturation",
        BlendMode::Color => "Color",
        BlendMode::Luminosity => "Luminosity",
        BlendMode::Shade => "Shade",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hanacreate_storage::{HistoryPolicy, SaveOptions, SaveReport, save_atomic};
    use std::path::Path;

    fn scratch(name: &str) -> std::path::PathBuf {
        let mut directory = std::env::temp_dir();
        directory.push(format!("hanacreate-bridge-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    /// `fill` laid over the canvas as a gradient, so no two layers have the same tiles.
    fn gradient(fill: u8, canvas: Canvas) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(canvas.width as usize * canvas.height as usize * 4);
        for y in 0..canvas.height {
            for x in 0..canvas.width {
                let shade = |value: u32| u8::try_from(value % 251).unwrap_or(0);
                pixels.extend_from_slice(&[fill.wrapping_add(shade(x)), fill.wrapping_add(shade(y)), fill, 255]);
            }
        }
        pixels
    }

    /// A group over a layer, the canvas narrower than two tiles so an edge tile is partial.
    fn scene(fill: u8, canvas: Canvas) -> Vec<SavedLayer> {
        let paint = |name: &str, fill: u8, blend: BlendMode, opacity: f32| {
            SavedLayer::Paint(Paint {
                name: name.to_owned(),
                visible: true,
                opacity,
                blend,
                clipped: false,
                mask: None,
                pixels: gradient(fill, canvas),
            })
        };
        vec![
            paint("Paint", fill, BlendMode::Normal, 1.0),
            SavedLayer::Group(Group {
                name: "Ink".to_owned(),
                visible: true,
                opacity: 0.5,
                blend: BlendMode::Multiply,
                children: vec![paint("Line", fill.wrapping_add(7), BlendMode::Screen, 0.75)],
            }),
        ]
    }

    fn save(path: &Path, packed: &Packed, reuse: bool) -> Result<SaveReport, StorageError> {
        save_atomic(
            path,
            &packed.document,
            &packed.objects,
            &SaveOptions {
                saved_at_unix_ms: 0,
                label: None,
                reuse_existing: reuse,
                history: HistoryPolicy { keep_recent: Some(1) },
            },
        )
    }

    fn first_tile(document: &Document) -> Option<ContentId> {
        document.layers.iter().find_map(|layer| match &layer.content {
            LayerContent::Raster(content) => content.tiles.values().next().copied(),
            _ => None,
        })
    }

    #[test]
    fn native_session_objects_stream_to_storage_without_a_second_object_map() {
        let extent = CanvasExtent::new(
            Rational::new(1920, 1).expect("width"),
            Rational::new(1080, 1).expect("height"),
            CanvasUnit::Pixel,
            Rational::new(300, 1).expect("dpi"),
        )
        .expect("extent");
        let document = Document {
            id: DocumentId::from_bytes([9; 16]),
            title: "Object source test".into(),
            extent,
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![Layer::standard(LayerId::from_bytes([8; 16]), "Standard")],
        };
        let mut session = DocumentSession::new(document).expect("session");
        let payload = b"content-addressed stroke".to_vec();
        let id = session.insert_object(payload.clone());
        let source = SessionObjectSource::new(&session);
        assert_eq!(source.object_len(id).expect("object length"), payload.len() as u64);
        assert_eq!(source.object(id).expect("object read"), payload);
        let mut streamed = Vec::new();
        source.write_object(id, &mut streamed).expect("stream object");
        assert_eq!(streamed, payload);
    }

    #[test]
    fn a_bounded_history_keeps_the_newest_generation_whole() {
        let directory = scratch("history");
        let path = directory.join("artwork.hanacreate");
        let canvas = Canvas { width: 300, height: 200, dpi: 300 };

        let first = pack(canvas, "Study", 1, &scene(1, canvas)).unwrap();
        save(&path, &first, false).unwrap();
        let second = pack(canvas, "Study", 2, &scene(9, canvas)).unwrap();
        let report = save(&path, &second, true).unwrap();
        assert_eq!(report.snapshots, 1, "the older generation leaves the package");
        assert_eq!(report.snapshots_dropped, 1);
        assert_eq!(report.objects_written, second.objects.len(), "the new generation's tiles are written");

        let mut package = Package::open(&path).unwrap();
        let document = package.current().unwrap().document.clone();
        assert_eq!(unpack(&document, &mut package).unwrap(), scene(9, canvas), "the artwork reopens as it was saved");

        let dropped = first_tile(&first.document).expect("the first generation has a tile");
        assert!(
            matches!(package.object(dropped), Err(StorageError::MissingObject(_))),
            "the dropped generation's tile left the package"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_clipped_layer_and_its_mask_round_trip_with_exact_pixels() {
        let directory = scratch("mask");
        let path = directory.join("artwork.hanacreate");
        let canvas = Canvas { width: 64, height: 64, dpi: 300 };
        let mask_pixels = gradient(7, canvas);
        let layers = vec![
            SavedLayer::Paint(Paint {
                name: "Base".to_owned(),
                visible: true,
                opacity: 1.0,
                blend: BlendMode::Normal,
                clipped: false,
                mask: None,
                pixels: gradient(2, canvas),
            }),
            SavedLayer::Paint(Paint {
                name: "Clipped".to_owned(),
                visible: true,
                opacity: 0.75,
                blend: BlendMode::Multiply,
                clipped: true,
                mask: Some(Mask { visible: false, pixels: mask_pixels.clone() }),
                pixels: gradient(5, canvas),
            }),
        ];

        let packed = pack(canvas, "Masked", 1, &layers).unwrap();
        save(&path, &packed, false).unwrap();

        let mut package = Package::open(&path).unwrap();
        let document = package.current().unwrap().document.clone();
        let tile = document.layers[1]
            .mask
            .as_ref()
            .and_then(|mask| mask.content.tiles.values().next().copied())
            .expect("the mask has a tile");
        assert_eq!(package.object(tile).unwrap(), mask_pixels, "the mask tile object opens from the package");
        assert_eq!(unpack(&document, &mut package).unwrap(), layers, "the clipped layer and mask reopen as they were");
        let _ = std::fs::remove_dir_all(&directory);
    }
}
