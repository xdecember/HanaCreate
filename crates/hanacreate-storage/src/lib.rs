//! Native `.hanacreate` packages for HanaCreate documents.
//!
//! One package holds every saved generation of one artwork. A snapshot carries the logical
//! document graph; raster tiles, pixel-effect checkpoints and other referenced payloads are
//! content-addressed objects. Standard Paint stroke descriptions remain typed document data until
//! their large sample payloads are externalized into deduplicated objects.
//!
//! `hanacreate-format` from HanaVeronica owns the envelope bytes. This crate owns the manifest
//! schema, which objects a document needs, how a save generation is recorded, and how a package is
//! published without damaging the previous file.

use hanacreate_document::{
    ColorProfile, ContentId, DigestAlgorithm, Document, DocumentError, Layer, LayerContent, ProceduralStroke,
    StandardPaintOperationKind,
};
use hanacreate_format::{
    FormatError, Limits, ObjectSource as FormatObjectSource, PackageReader, PackageWriteError, write_package,
};
use hv_identity::{ObjectId, sha256};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

/// The manifest schema this crate writes.
pub const MANIFEST_FORMAT: u16 = 3;

/// Manifest versions this crate reads. Format 3 adds a self-contained dependency inventory;
/// older packages remain readable and receive an empty inventory until next save.
fn supports_manifest_format(version: u16) -> bool {
    (1..=MANIFEST_FORMAT).contains(&version)
}

/// A saved generation. `document` is the logical graph at that save; its content IDs point at
/// objects in the same package.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: u32,
    pub parent: Option<u32>,
    pub revision: u64,
    pub saved_at_unix_ms: u64,
    pub label: Option<String>,
    pub document: Document,
}

/// Exact procedural brush dependency retained by an artwork snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrushProgramDependency {
    pub brush_id: [u8; 16],
    pub brush_version: u32,
    pub payload: ContentId,
}

/// Resource closure recorded in the package manifest. The package stores the referenced object
/// bytes; this inventory makes the dependency set inspectable before opening or rendering artwork.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ArtworkDependencyManifest {
    #[serde(default)]
    pub content_objects: Vec<ContentId>,
    #[serde(default)]
    pub color_profiles: Vec<ContentId>,
    #[serde(default)]
    pub brush_programs: Vec<BrushProgramDependency>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format_version: u16,
    pub snapshots: Vec<Snapshot>,
    pub current: u32,
    #[serde(default)]
    pub dependencies: ArtworkDependencyManifest,
}

impl Manifest {
    fn empty() -> Self {
        Self {
            format_version: MANIFEST_FORMAT,
            snapshots: Vec::new(),
            current: 0,
            dependencies: ArtworkDependencyManifest::default(),
        }
    }
}

pub trait StreamObjectSource {
    fn object_len(&self, id: ContentId) -> Result<u64, StorageError>;
    fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError>;
}

/// How much history a package keeps.
///
/// A generation survives when it is newer than the newest `keep_recent` generations or carries a
/// label, so a labeled generation is never lost. Everything else goes, along with the objects only
/// it referenced.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HistoryPolicy {
    /// Newest generations to keep whatever their label. `None` keeps every generation.
    pub keep_recent: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct SaveOptions {
    /// Wall clock for the snapshot record. Supplied by the caller so saves are testable.
    pub saved_at_unix_ms: u64,
    pub label: Option<String>,
    /// Read the existing package at the target path and carry its objects and history forward.
    /// A package that exists but cannot be read fails the save instead of being overwritten.
    pub reuse_existing: bool,
    pub history: HistoryPolicy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SaveReport {
    /// Index of the snapshot this save appended, after any history the policy dropped.
    pub snapshot: u32,
    pub snapshots: usize,
    pub snapshots_dropped: usize,
    pub objects_written: usize,
    pub objects_reused: usize,
    pub plain_bytes: u64,
    pub package_bytes: u64,
}

#[derive(Debug)]
pub enum StorageError {
    Io(std::io::Error),
    Format(FormatError),
    Document(DocumentError),
    Manifest(String),
    UnsupportedManifest(u16),
    MissingObject(ContentId),
    InvalidStrokeDependency(ContentId),
    UnsupportedDigest(DigestAlgorithm),
    DigestMismatch(ContentId),
    Sqlite(rusqlite::Error),
    StreamLengthMismatch { expected: u64, written: u64 },
    RevisionWentBack { stored: u64, next: u64 },
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "storage I/O error: {error}"),
            Self::Format(error) => write!(formatter, "{error}"),
            Self::Document(error) => write!(formatter, "invalid document: {error}"),
            Self::Manifest(reason) => write!(formatter, "invalid .hanacreate manifest: {reason}"),
            Self::UnsupportedManifest(version) => {
                write!(formatter, "unsupported .hanacreate manifest version {version}")
            }
            Self::MissingObject(id) => {
                write!(formatter, "no object supplied for content {id:?}")
            }
            Self::InvalidStrokeDependency(id) => {
                write!(formatter, "procedural brush dependency {id:?} is not a valid stroke payload")
            }
            Self::UnsupportedDigest(algorithm) => {
                write!(formatter, ".hanacreate objects are identified by SHA-256, not {algorithm:?}")
            }
            Self::DigestMismatch(id) => {
                write!(formatter, "object bytes do not match content {id:?}")
            }
            Self::Sqlite(error) => write!(formatter, "SQLite storage error: {error}"),
            Self::StreamLengthMismatch { expected, written } => {
                write!(formatter, "object stream length mismatch: expected {expected} bytes, wrote {written}")
            }
            Self::RevisionWentBack { stored, next } => {
                write!(formatter, "document revision {next} is older than the saved revision {stored}")
            }
        }
    }
}

impl std::error::Error for StorageError {}

impl From<std::io::Error> for StorageError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<FormatError> for StorageError {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}

impl From<DocumentError> for StorageError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

/// The content ID HanaCreate uses for a package object: SHA-256, as HNCREAT1 requires.
pub fn content_id(bytes: &[u8]) -> ContentId {
    ContentId::new(DigestAlgorithm::Sha256, sha256(bytes))
}

/// Writes `document` as the newest snapshot of the package at `path`.
///
/// The new package is built in a temporary file beside the target, flushed, synced, and only then
/// renamed over it, so an interruption leaves the previous package readable.
pub fn save_atomic(
    path: &Path,
    document: &Document,
    source: &impl StreamObjectSource,
    options: &SaveOptions,
) -> Result<SaveReport, StorageError> {
    document.validate()?;

    let mut existing = if options.reuse_existing && path.exists() { Some(Package::open(path)?) } else { None };

    let mut manifest = match existing.as_ref() {
        Some(package) => package.manifest.clone(),
        None => Manifest::empty(),
    };
    manifest.format_version = MANIFEST_FORMAT;
    if let Some(last) = manifest.snapshots.last()
        && document.revision < last.revision
    {
        return Err(StorageError::RevisionWentBack { stored: last.revision, next: document.revision });
    }

    let id = u32::try_from(manifest.snapshots.len())
        .map_err(|_| StorageError::Manifest("snapshot count does not fit in 32 bits".into()))?;
    manifest.snapshots.push(Snapshot {
        id,
        parent: id.checked_sub(1),
        revision: document.revision,
        saved_at_unix_ms: options.saved_at_unix_ms,
        label: options.label.clone(),
        document: document.clone(),
    });
    manifest.current = id;

    let snapshots_dropped = prune_history(&mut manifest, options.history)?;
    validate_manifest(&manifest)?;

    let mut digests = BTreeSet::new();
    for snapshot in &manifest.snapshots {
        collect_content_digests(&snapshot.document, &mut digests)?;
    }
    manifest.dependencies = build_dependency_manifest(&manifest.snapshots, &digests, existing.as_mut(), source)?;
    let mut objects_written = 0usize;
    let mut objects_reused = 0usize;
    let mut plain_bytes = 0u64;

    for digest in &digests {
        let content = ContentId::new(DigestAlgorithm::Sha256, *digest);
        if let Some(package) = existing.as_mut()
            && let Some(length) = package.object_len(content)?
        {
            objects_reused += 1;
            plain_bytes = plain_bytes.saturating_add(length);
            continue;
        }
        let length = source.object_len(content)?;
        objects_written += 1;
        plain_bytes = plain_bytes.saturating_add(length);
    }

    let manifest_bytes = serde_json::to_vec(&manifest).map_err(|error| StorageError::Manifest(error.to_string()))?;

    let temporary = temporary_path(path);
    let mut save_source = SaveSource { existing: existing.as_mut(), source };
    let ids = digests.iter().map(|digest| ObjectId::from_bytes(*digest));
    let package_bytes = write_package_file(&mut save_source, &manifest_bytes, ids, &temporary)?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        StorageError::Io(error)
    })?;

    Ok(SaveReport {
        snapshot: manifest.current,
        snapshots: manifest.snapshots.len(),
        snapshots_dropped,
        objects_written,
        objects_reused,
        plain_bytes,
        package_bytes,
    })
}

/// An opened package. Objects are read on demand and verified against their digest by the format
/// crate before they are returned.
pub struct Package {
    reader: PackageReader<BufReader<File>>,
    manifest: Manifest,
}

impl Package {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        let file = File::open(path)?;
        let mut reader = PackageReader::open_with_limits(BufReader::new(file), Limits::default())?;
        let bytes = reader.manifest()?;
        let manifest: Manifest =
            serde_json::from_slice(&bytes).map_err(|error| StorageError::Manifest(error.to_string()))?;
        if !supports_manifest_format(manifest.format_version) {
            return Err(StorageError::UnsupportedManifest(manifest.format_version));
        }
        validate_manifest(&manifest)?;
        Ok(Self { reader, manifest })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn snapshots(&self) -> &[Snapshot] {
        &self.manifest.snapshots
    }

    pub fn current(&self) -> Result<&Snapshot, StorageError> {
        self.manifest
            .snapshots
            .get(self.manifest.current as usize)
            .ok_or_else(|| StorageError::Manifest("current snapshot is outside the snapshot table".into()))
    }

    pub fn object(&mut self, id: ContentId) -> Result<Vec<u8>, StorageError> {
        self.find_object(id)?.ok_or(StorageError::MissingObject(id))
    }

    fn find_object(&mut self, id: ContentId) -> Result<Option<Vec<u8>>, StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        match self.reader.read_object(ObjectId::from_bytes(*id.digest())) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(FormatError::MissingObject(_)) => Ok(None),
            Err(error) => Err(StorageError::Format(error)),
        }
    }

    pub fn object_len(&self, id: ContentId) -> Result<Option<u64>, StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        Ok(self.reader.object_plain_len(ObjectId::from_bytes(*id.digest())))
    }

    pub fn package_len(&self) -> u64 {
        self.reader.package_len()
    }

    /// Objects stored in the package.
    pub fn object_count(&self) -> usize {
        self.reader.object_count()
    }
}

fn validate_manifest(manifest: &Manifest) -> Result<(), StorageError> {
    if manifest.snapshots.is_empty() {
        return Err(StorageError::Manifest("package records no snapshots".into()));
    }
    for (index, snapshot) in manifest.snapshots.iter().enumerate() {
        let expected = u32::try_from(index)
            .map_err(|_| StorageError::Manifest("snapshot count does not fit in 32 bits".into()))?;
        if snapshot.id != expected {
            return Err(StorageError::Manifest("snapshot ids are not sequential from zero".into()));
        }
        match snapshot.parent {
            Some(parent) if parent < snapshot.id => {}
            Some(_) => return Err(StorageError::Manifest("a snapshot's parent is not older than it".into())),
            None if snapshot.id == 0 => {}
            None => return Err(StorageError::Manifest("a later snapshot has no parent".into())),
        }
    }
    if manifest.current >= manifest.snapshots.len() as u32 {
        return Err(StorageError::Manifest("current snapshot is outside the snapshot table".into()));
    }
    Ok(())
}

/// Drops the generations `policy` does not keep and renumbers the survivors, returning how many
/// were dropped.
///
/// Snapshots are addressed by position, so a dropped generation renumbers the ones after it. Ids
/// stay sequential from zero, the oldest survivor has no parent, and each later survivor's parent
/// is the one before it, so a chain links across a gap left by a dropped generation.
fn prune_history(manifest: &mut Manifest, policy: HistoryPolicy) -> Result<usize, StorageError> {
    // One generation is always kept: a policy cannot throw away the save it belongs to.
    let Some(keep_recent) = policy.keep_recent.map(|keep| keep.max(1)) else { return Ok(0) };
    let newest = manifest.snapshots.len().saturating_sub(keep_recent);
    let mut kept: Vec<Snapshot> = Vec::new();
    let mut dropped = 0usize;

    for (index, snapshot) in std::mem::take(&mut manifest.snapshots).into_iter().enumerate() {
        if index < newest && snapshot.label.is_none() {
            dropped += 1;
            continue;
        }
        let id = u32::try_from(kept.len())
            .map_err(|_| StorageError::Manifest("snapshot count does not fit in 32 bits".into()))?;
        kept.push(Snapshot { id, parent: id.checked_sub(1), ..snapshot });
    }

    // The snapshot just saved is the newest, so it is never the one dropped: it stays current, at
    // the end of what is kept.
    manifest.current = kept
        .len()
        .checked_sub(1)
        .and_then(|last| u32::try_from(last).ok())
        .ok_or_else(|| StorageError::Manifest("the history policy kept no snapshot".into()))?;
    manifest.snapshots = kept;
    Ok(dropped)
}

fn build_dependency_manifest(
    snapshots: &[Snapshot],
    digests: &BTreeSet<[u8; 32]>,
    mut existing: Option<&mut Package>,
    source: &impl StreamObjectSource,
) -> Result<ArtworkDependencyManifest, StorageError> {
    let content_objects =
        digests.iter().copied().map(|digest| ContentId::new(DigestAlgorithm::Sha256, digest)).collect::<Vec<_>>();
    let mut color_profiles = BTreeSet::new();
    let mut brush_payloads = BTreeSet::new();
    for snapshot in snapshots {
        if let ColorProfile::Icc(id) = snapshot.document.color_profile {
            if id.algorithm() != DigestAlgorithm::Sha256 {
                return Err(StorageError::UnsupportedDigest(id.algorithm()));
            }
            color_profiles.insert(*id.digest());
        }
        collect_brush_payloads(&snapshot.document.layers, &mut brush_payloads)?;
    }

    let mut brush_programs = Vec::new();
    for digest in brush_payloads {
        let payload = ContentId::new(DigestAlgorithm::Sha256, digest);
        let bytes = match existing.as_mut() {
            Some(package) => match package.find_object(payload)? {
                Some(bytes) => bytes,
                None => read_streamed_object(source, payload)?,
            },
            None => read_streamed_object(source, payload)?,
        };
        let stroke =
            ProceduralStroke::decode_payload(&bytes).map_err(|_| StorageError::InvalidStrokeDependency(payload))?;
        brush_programs.push(BrushProgramDependency {
            brush_id: *stroke.brush_id.as_bytes(),
            brush_version: stroke.brush_version,
            payload,
        });
    }
    brush_programs
        .sort_by_key(|dependency| (dependency.brush_id, dependency.brush_version, *dependency.payload.digest()));

    Ok(ArtworkDependencyManifest {
        content_objects,
        color_profiles: color_profiles
            .into_iter()
            .map(|digest| ContentId::new(DigestAlgorithm::Sha256, digest))
            .collect(),
        brush_programs,
    })
}

fn collect_brush_payloads(layers: &[Layer], payloads: &mut BTreeSet<[u8; 32]>) -> Result<(), StorageError> {
    for layer in layers {
        match &layer.content {
            LayerContent::StandardPaint(content) => {
                for operation in &content.operations {
                    if let StandardPaintOperationKind::ProceduralStroke { payload } = &operation.kind {
                        if payload.algorithm() != DigestAlgorithm::Sha256 {
                            return Err(StorageError::UnsupportedDigest(payload.algorithm()));
                        }
                        payloads.insert(*payload.digest());
                    }
                }
            }
            LayerContent::Group(group) => collect_brush_payloads(&group.children, payloads)?,
            _ => {}
        }
    }
    Ok(())
}

fn collect_content_digests(document: &Document, digests: &mut BTreeSet<[u8; 32]>) -> Result<(), StorageError> {
    if let ColorProfile::Icc(id) = document.color_profile {
        push_digest(id, digests)?;
    }
    for layer in &document.layers {
        collect_layer_digests(layer, digests)?;
    }
    Ok(())
}

fn collect_layer_digests(layer: &Layer, digests: &mut BTreeSet<[u8; 32]>) -> Result<(), StorageError> {
    if let Some(mask) = &layer.mask {
        for id in mask.content.tiles.values() {
            push_digest(*id, digests)?;
        }
    }
    match &layer.content {
        LayerContent::Raster(content) => {
            for id in content.tiles.values() {
                push_digest(*id, digests)?;
            }
        }
        LayerContent::Vector(content) => {
            if let Some(id) = content.scene {
                push_digest(id, digests)?;
            }
        }
        LayerContent::StandardPaint(content) => {
            for operation in &content.operations {
                match &operation.kind {
                    StandardPaintOperationKind::ProceduralStroke { payload } => push_digest(*payload, digests)?,
                    StandardPaintOperationKind::PixelEffect(effect) => {
                        push_digest(effect.source_checkpoint, digests)?;
                        push_digest(effect.output_checkpoint, digests)?;
                    }
                }
            }
            for id in content.checkpoints.values() {
                push_digest(*id, digests)?;
            }
            for boundary in &content.rasterization_boundaries {
                push_digest(boundary.checkpoint, digests)?;
            }
        }
        LayerContent::Hybrid(content) => {
            for operation in &content.operations {
                push_digest(operation.object, digests)?;
            }
            for id in content.checkpoints.values() {
                push_digest(*id, digests)?;
            }
            for boundary in &content.rasterization_boundaries {
                push_digest(boundary.checkpoint, digests)?;
            }
        }
        LayerContent::Adjustment(content) => push_digest(content.parameters, digests)?,
        LayerContent::Group(group) => {
            for child in &group.children {
                collect_layer_digests(child, digests)?;
            }
        }
    }
    Ok(())
}

fn push_digest(id: ContentId, digests: &mut BTreeSet<[u8; 32]>) -> Result<(), StorageError> {
    if id.algorithm() != DigestAlgorithm::Sha256 {
        return Err(StorageError::UnsupportedDigest(id.algorithm()));
    }
    digests.insert(*id.digest());
    Ok(())
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|name| name.to_os_string()).unwrap_or_else(|| "artwork.hanacreate".into());
    name.push(".tmp");
    path.with_file_name(name)
}

struct SaveSource<'a, S> {
    existing: Option<&'a mut Package>,
    source: &'a S,
}

impl<S: StreamObjectSource> FormatObjectSource for SaveSource<'_, S> {
    type Error = StorageError;

    fn object_len(&self, id: ObjectId) -> Result<u64, StorageError> {
        let content = ContentId::new(DigestAlgorithm::Sha256, *id.as_bytes());
        if let Some(package) = self.existing.as_ref()
            && let Some(length) = package.object_len(content)?
        {
            return Ok(length);
        }
        self.source.object_len(content)
    }

    fn write_object(&mut self, id: ObjectId, output: &mut dyn Write) -> Result<(), StorageError> {
        let content = ContentId::new(DigestAlgorithm::Sha256, *id.as_bytes());
        if let Some(package) = self.existing.as_mut()
            && let Some(bytes) = package.find_object(content)?
        {
            output.write_all(&bytes)?;
            return Ok(());
        }
        self.source.write_object(content, output)
    }
}

struct LimitedVecWriter {
    bytes: Vec<u8>,
    total: u64,
    limit: u64,
}

impl Write for LimitedVecWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let room = self.limit.saturating_sub(self.total);
        let room = usize::try_from(room).unwrap_or(usize::MAX).min(data.len());
        if let Some(prefix) = data.get(..room) {
            self.bytes.extend_from_slice(prefix);
        }
        self.total = self.total.saturating_add(data.len() as u64);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn read_streamed_object(source: &impl StreamObjectSource, id: ContentId) -> Result<Vec<u8>, StorageError> {
    let expected = source.object_len(id)?;
    let mut writer = LimitedVecWriter { bytes: Vec::new(), total: 0, limit: expected };
    source.write_object(id, &mut writer)?;
    if writer.total != expected {
        return Err(StorageError::StreamLengthMismatch { expected, written: writer.total });
    }
    if sha256(&writer.bytes) != *id.digest() {
        return Err(StorageError::DigestMismatch(id));
    }
    Ok(writer.bytes)
}

fn write_package_file<S>(
    source: &mut S,
    manifest: &[u8],
    ids: impl IntoIterator<Item = ObjectId>,
    temporary: &Path,
) -> Result<u64, StorageError>
where
    S: FormatObjectSource<Error = StorageError>,
{
    let file = File::create(temporary)?;
    let mut writer = BufWriter::new(file);
    if let Err(error) = write_package(manifest, ids, source, &mut writer) {
        let _ = fs::remove_file(temporary);
        return Err(match error {
            PackageWriteError::Format(error) => StorageError::Format(error),
            PackageWriteError::Source(error) => error,
        });
    }
    let file = match writer.into_inner() {
        Ok(file) => file,
        Err(error) => {
            let _ = fs::remove_file(temporary);
            return Err(StorageError::Io(error.into_error()));
        }
    };
    let length = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    if let Err(error) = file.sync_all() {
        let _ = fs::remove_file(temporary);
        return Err(StorageError::Io(error));
    }
    drop(file);
    sync_parent_directory(temporary);
    Ok(length)
}

fn sync_parent_directory(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(directory) = File::open(parent)
    {
        let _ = directory.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;
    use hanacreate_document::{
        AffineTransform, BlendMode, BrushId, BrushInput, BrushNode, BrushNodeId, BrushNodeKind, BrushProgram,
        CanvasExtent, CanvasUnit, ColorProfile, Document, DocumentId, Fixed, Layer, LayerContent, LayerId,
        LinearRgba16, Opacity, PixelFormat, ProceduralStroke, RasterContent, Rational, ResolutionCapability,
        StampShape, StandardPaintContent, StandardPaintOperation, StandardPaintOperationKind, StrokeSample, TileCoord,
        VectorContent,
    };
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn canvas_extent(width: u64, height: u64, unit: CanvasUnit, dpi: u64) -> CanvasExtent {
        let rational = |value: u64| Rational::new(value, 1).expect("unit rational");
        CanvasExtent::new(rational(width), rational(height), unit, rational(dpi)).expect("extent")
    }

    fn scratch(name: &str) -> PathBuf {
        let mut directory = std::env::temp_dir();
        directory.push(format!("hanacreate-storage-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    fn tile(fill: u8, size: usize) -> Vec<u8> {
        (0..size).map(|index| fill.wrapping_add(index as u8)).collect()
    }

    fn document(tile_ids: &[u8], revision: u64, unit: CanvasUnit) -> Document {
        let extent = match unit {
            CanvasUnit::Pixel => canvas_extent(1920, 1080, unit, 300),
            CanvasUnit::Millimeter => canvas_extent(210, 297, unit, 300),
            CanvasUnit::Centimeter => canvas_extent(21, 29, unit, 300),
            CanvasUnit::Inch => canvas_extent(8, 11, unit, 300),
        };
        let tiles = tile_ids
            .iter()
            .enumerate()
            .map(|(index, fill)| {
                (TileCoord { x: i32::try_from(index).unwrap_or(i32::MAX), y: 0 }, content_id(&tile(*fill, 64 * 64 * 4)))
            })
            .collect();
        let vector_scene = b"shared vector scene payload";
        Document {
            id: DocumentId::from_bytes([9; 16]),
            title: "Storage test artwork".into(),
            extent,
            color_profile: ColorProfile::Srgb,
            revision,
            layers: vec![
                Layer {
                    id: LayerId::from_bytes([1; 16]),
                    name: "Raster".into(),
                    visible: true,
                    opacity: Opacity::OPAQUE,
                    blend_mode: BlendMode::Normal,
                    clipped: false,
                    mask: None,
                    content: LayerContent::Raster(RasterContent {
                        tile_size: 64,
                        pixel_format: PixelFormat::Rgba8Linear,
                        tiles,
                    }),
                },
                Layer {
                    id: LayerId::from_bytes([2; 16]),
                    name: "Vector".into(),
                    visible: true,
                    opacity: Opacity::OPAQUE,
                    blend_mode: BlendMode::Normal,
                    clipped: false,
                    mask: None,
                    content: LayerContent::Vector(VectorContent { scene: Some(content_id(vector_scene)) }),
                },
            ],
        }
    }

    struct MemorySource<'a> {
        objects: &'a BTreeMap<[u8; 32], Vec<u8>>,
    }

    impl StreamObjectSource for MemorySource<'_> {
        fn object_len(&self, id: ContentId) -> Result<u64, StorageError> {
            self.objects.get(id.digest()).map(|bytes| bytes.len() as u64).ok_or(StorageError::MissingObject(id))
        }

        fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
            let bytes = self.objects.get(id.digest()).ok_or(StorageError::MissingObject(id))?;
            output.write_all(bytes)?;
            Ok(())
        }
    }

    fn save(
        path: &Path,
        document: &Document,
        objects: &BTreeMap<[u8; 32], Vec<u8>>,
        reuse_existing: bool,
        saved_at_unix_ms: u64,
    ) -> Result<SaveReport, StorageError> {
        let source = MemorySource { objects };
        save_atomic(
            path,
            document,
            &source,
            &SaveOptions { saved_at_unix_ms, label: None, reuse_existing, history: HistoryPolicy::default() },
        )
    }

    fn objects() -> BTreeMap<[u8; 32], Vec<u8>> {
        let mut objects = BTreeMap::new();
        for fill in 1..=3 {
            let bytes = tile(fill, 64 * 64 * 4);
            objects.insert(*content_id(&bytes).digest(), bytes);
        }
        let vector = b"shared vector scene payload".to_vec();
        objects.insert(*content_id(&vector).digest(), vector);
        objects
    }

    #[test]
    fn manifest_versions_one_through_three_open_and_others_do_not() {
        assert!(!supports_manifest_format(0));
        assert!(supports_manifest_format(1));
        assert!(supports_manifest_format(2));
        assert!(supports_manifest_format(3));
        assert!(!supports_manifest_format(4));
    }

    #[test]
    fn package_manifest_records_brush_versions_profiles_and_content_closure() {
        let directory = scratch("dependency-manifest");
        let path = directory.join("artwork.hanacreate");
        let mut artwork = document(&[], 1, CanvasUnit::Pixel);
        let profile_bytes = b"embedded ICC profile".to_vec();
        let profile_id = content_id(&profile_bytes);
        artwork.color_profile = ColorProfile::Icc(profile_id);

        let stroke = ProceduralStroke {
            payload_version: 1,
            brush_id: BrushId::from_bytes([42; 16]),
            brush_version: 7,
            program: BrushProgram {
                nodes: vec![
                    BrushNode { id: BrushNodeId(0), kind: BrushNodeKind::Input(BrushInput::Pressure) },
                    BrushNode { id: BrushNodeId(1), kind: BrushNodeKind::Input(BrushInput::Constant(Fixed::ONE)) },
                ],
                diameter_output: BrushNodeId(1),
                opacity_output: BrushNodeId(0),
                shape: StampShape::Circle,
                spacing: Fixed::from_raw(250_000),
            },
            base_diameter: Fixed::from_raw(8 * Fixed::SCALE),
            color: LinearRgba16 { red: 65_535, green: 0, blue: 0, alpha: 65_535 },
            blend_mode: BlendMode::Normal,
            deterministic_seed: 99,
            transform: AffineTransform::default(),
            samples: vec![StrokeSample {
                x: Fixed::ZERO,
                y: Fixed::ZERO,
                pressure: 65_535,
                tilt_x: 0,
                tilt_y: 0,
                azimuth: 0,
                timestamp_ns: 1,
            }],
        };
        let stroke_bytes = stroke.encode_payload().expect("encode procedural stroke");
        let stroke_id = content_id(&stroke_bytes);
        let mut paint = Layer::standard(LayerId::from_bytes([8; 16]), "Procedural");
        let LayerContent::StandardPaint(content) = &mut paint.content else {
            panic!("expected Standard Paint");
        };
        content
            .operations
            .push(StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload: stroke_id } });
        artwork.layers.push(paint);

        let mut objects = objects();
        objects.insert(*profile_id.digest(), profile_bytes);
        objects.insert(*stroke_id.digest(), stroke_bytes);
        let source = MemorySource { objects: &objects };
        save_atomic(&path, &artwork, &source, &SaveOptions::default()).expect("save artwork with dependency closure");
        let package = Package::open(&path).expect("reopen package");
        let dependencies = &package.manifest.dependencies;
        assert!(dependencies.content_objects.contains(&profile_id));
        assert!(dependencies.content_objects.contains(&stroke_id));
        assert_eq!(dependencies.color_profiles, vec![profile_id]);
        assert_eq!(dependencies.brush_programs.len(), 1);
        assert_eq!(dependencies.brush_programs[0].brush_id, [42; 16]);
        assert_eq!(dependencies.brush_programs[0].brush_version, 7);
        assert_eq!(dependencies.brush_programs[0].payload, stroke_id);

        let legacy: Manifest = serde_json::from_str(r#"{"format_version":2,"snapshots":[],"current":0}"#)
            .expect("old manifest remains readable");
        assert!(legacy.dependencies.content_objects.is_empty());
    }

    #[test]
    fn three_generations_reuse_unchanged_objects_and_report_bytes() {
        let directory = scratch("generations");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();

        let first = save(&path, &document(&[1, 2], 1, CanvasUnit::Pixel), &objects, false, 1_000).unwrap();
        let second = save(&path, &document(&[1, 3], 2, CanvasUnit::Pixel), &objects, true, 2_000).unwrap();
        let third = save(&path, &document(&[1, 3], 3, CanvasUnit::Pixel), &objects, true, 3_000).unwrap();

        println!(
            "gen1 package {} B plain {} B wrote {} reused {}\n\
             gen2 package {} B plain {} B wrote {} reused {}\n\
             gen3 package {} B plain {} B wrote {} reused {}",
            first.package_bytes,
            first.plain_bytes,
            first.objects_written,
            first.objects_reused,
            second.package_bytes,
            second.plain_bytes,
            second.objects_written,
            second.objects_reused,
            third.package_bytes,
            third.plain_bytes,
            third.objects_written,
            third.objects_reused,
        );

        assert_eq!(third.snapshots, 3);
        assert_eq!(second.objects_reused, 3, "both kept tiles and the vector scene come from the previous package");
        assert_eq!(second.objects_written, 1, "only the new tile is written");
        assert_eq!(third.objects_written, 0, "a save with no new content writes no objects");

        let mut package = Package::open(&path).unwrap();
        assert_eq!(package.snapshots().len(), 3);
        let current = package.current().unwrap();
        assert_eq!(current.revision, 3);
        assert_eq!(package.snapshots()[1].parent, Some(0));
        assert_eq!(current.parent, Some(1));
        assert_eq!(current.document, document(&[1, 3], 3, CanvasUnit::Pixel));

        let tile_id = content_id(&tile(2, 64 * 64 * 4));
        assert_eq!(package.object(tile_id).unwrap(), tile(2, 64 * 64 * 4));
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn physical_canvas_units_survive_a_round_trip() {
        let directory = scratch("units");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();
        let mm = document(&[1], 1, CanvasUnit::Millimeter);
        save(&path, &mm, &objects, false, 1).unwrap();

        let package = Package::open(&path).unwrap();
        let restored = &package.current().unwrap().document;
        assert_eq!(restored.extent, mm.extent);
        assert_eq!(restored.extent.pixel_size().unwrap(), (2481, 3508));
        assert_eq!(restored.layers[1].resolution_capability(), ResolutionCapability::Scaleable);
        let _ = fs::remove_dir_all(&directory);
    }

    struct Failing {
        calls: AtomicUsize,
        fail_on: usize,
        objects: BTreeMap<[u8; 32], Vec<u8>>,
    }

    impl StreamObjectSource for Failing {
        fn object_len(&self, id: ContentId) -> Result<u64, StorageError> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == self.fail_on {
                return Err(StorageError::Io(std::io::Error::other("simulated interruption")));
            }
            self.objects.get(id.digest()).map(|bytes| bytes.len() as u64).ok_or(StorageError::MissingObject(id))
        }

        fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == self.fail_on {
                return Err(StorageError::Io(std::io::Error::other("simulated interruption")));
            }
            let bytes = self.objects.get(id.digest()).ok_or(StorageError::MissingObject(id))?;
            output.write_all(bytes)?;
            Ok(())
        }
    }

    #[test]
    fn interrupted_save_keeps_the_previous_generation() {
        let directory = scratch("interrupted");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();
        let first = document(&[1], 1, CanvasUnit::Pixel);
        save(&path, &first, &objects, false, 1_000).unwrap();

        let failing = Failing { calls: AtomicUsize::new(0), fail_on: 1, objects: objects.clone() };
        let result = save_atomic(
            &path,
            &document(&[1, 2, 3], 2, CanvasUnit::Pixel),
            &failing,
            &SaveOptions {
                saved_at_unix_ms: 2_000,
                label: None,
                reuse_existing: false,
                history: HistoryPolicy::default(),
            },
        );
        assert!(result.is_err());

        let package = Package::open(&path).unwrap();
        assert_eq!(package.snapshots().len(), 1);
        assert_eq!(package.current().unwrap().document, first);
        assert!(!path.with_file_name("artwork.hanacreate.tmp").exists());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn corrupted_package_is_rejected() {
        let directory = scratch("corrupt");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();
        save(&path, &document(&[1], 1, CanvasUnit::Pixel), &objects, false, 1).unwrap();

        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&path, &bytes).unwrap();

        let tile_id = content_id(&tile(1, 64 * 64 * 4));
        let outcome = Package::open(&path).and_then(|mut package| package.object(tile_id));
        assert!(outcome.is_err());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn revision_cannot_go_back_past_the_saved_one() {
        let directory = scratch("revision");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();
        save(&path, &document(&[1], 4, CanvasUnit::Pixel), &objects, false, 1).unwrap();

        let result = save(&path, &document(&[1], 3, CanvasUnit::Pixel), &objects, true, 2);
        assert!(matches!(result, Err(StorageError::RevisionWentBack { stored: 4, next: 3 })));

        let package = Package::open(&path).unwrap();
        assert_eq!(package.snapshots().len(), 1);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn standard_paint_program_and_checkpoint_objects_round_trip() {
        let directory = scratch("standard-paint");
        let path = directory.join("standard.hanacreate");
        let checkpoint = b"derived-render-checkpoint".to_vec();
        let checkpoint_id = content_id(&checkpoint);
        let stroke = ProceduralStroke {
            payload_version: 1,
            brush_id: BrushId::from_bytes([42; 16]),
            brush_version: 7,
            program: BrushProgram {
                nodes: vec![
                    BrushNode { id: BrushNodeId(0), kind: BrushNodeKind::Input(BrushInput::Pressure) },
                    BrushNode { id: BrushNodeId(1), kind: BrushNodeKind::Input(BrushInput::Constant(Fixed::ONE)) },
                ],
                diameter_output: BrushNodeId(1),
                opacity_output: BrushNodeId(0),
                shape: StampShape::Circle,
                spacing: Fixed::from_raw(250_000),
            },
            base_diameter: Fixed::from_raw(8 * Fixed::SCALE),
            color: LinearRgba16 { red: 65_535, green: 0, blue: 0, alpha: 65_535 },
            blend_mode: BlendMode::Normal,
            deterministic_seed: 99,
            transform: AffineTransform::default(),
            samples: vec![StrokeSample {
                x: Fixed::ZERO,
                y: Fixed::ZERO,
                pressure: 65_535,
                tilt_x: 0,
                tilt_y: 0,
                azimuth: 0,
                timestamp_ns: 1,
            }],
        };
        let stroke_payload = stroke.encode_payload().expect("encode procedural stroke");
        let stroke_id = content_id(&stroke_payload);
        let mut objects = objects();
        objects.insert(*checkpoint_id.digest(), checkpoint.clone());
        objects.insert(*stroke_id.digest(), stroke_payload.clone());

        let mut document = document(&[], 1, CanvasUnit::Pixel);
        document.layers.pop();
        document.layers.push(Layer {
            id: LayerId::from_bytes([8; 16]),
            name: "Standard Paint".into(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::StandardPaint(StandardPaintContent {
                operations: vec![StandardPaintOperation {
                    kind: StandardPaintOperationKind::ProceduralStroke { payload: stroke_id },
                }],
                checkpoints: BTreeMap::from([(TileCoord { x: 2, y: 3 }, checkpoint_id)]),
                ..StandardPaintContent::default()
            }),
        });

        save(&path, &document, &objects, false, 1_000).unwrap();
        let mut package = Package::open(&path).unwrap();
        assert_eq!(package.current().unwrap().document, document);
        assert_eq!(package.object(checkpoint_id).unwrap(), checkpoint);
        assert_eq!(package.object(stroke_id).unwrap(), stroke_payload);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn objects_must_be_identified_by_sha256() {
        let directory = scratch("digest");
        let path = directory.join("artwork.hanacreate");
        let mut wrong = document(&[1], 1, CanvasUnit::Pixel);
        if let LayerContent::Raster(content) = &mut wrong.layers[0].content {
            let bytes = tile(1, 64 * 64 * 4);
            content.tiles.insert(
                TileCoord { x: 0, y: 0 },
                ContentId::new(DigestAlgorithm::Blake2b256, *content_id(&bytes).digest()),
            );
        }

        let result = save(&path, &wrong, &objects(), false, 1);
        assert!(matches!(result, Err(StorageError::UnsupportedDigest(DigestAlgorithm::Blake2b256))));
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn missing_object_fails_without_creating_a_file() {
        let directory = scratch("missing");
        let path = directory.join("artwork.hanacreate");
        let result = save(&path, &document(&[1, 3], 1, CanvasUnit::Pixel), &BTreeMap::new(), false, 1);

        assert!(matches!(result, Err(StorageError::MissingObject(_))));
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&directory);
    }

    fn bounded(label: Option<&str>, keep_recent: usize) -> SaveOptions {
        SaveOptions {
            saved_at_unix_ms: 0,
            label: label.map(str::to_owned),
            history: HistoryPolicy { keep_recent: Some(keep_recent) },
            reuse_existing: true,
        }
    }

    fn source_of(objects: &BTreeMap<[u8; 32], Vec<u8>>) -> MemorySource<'_> {
        MemorySource { objects }
    }

    #[test]
    fn bounded_history_drops_old_generations_and_their_objects() {
        let directory = scratch("bounded");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();
        let source = source_of(&objects);

        save_atomic(&path, &document(&[1], 1, CanvasUnit::Pixel), &source, &bounded(None, 1)).unwrap();
        let second = save_atomic(&path, &document(&[2], 2, CanvasUnit::Pixel), &source, &bounded(None, 1)).unwrap();

        assert_eq!(second.snapshots, 1, "only the newest generation stays in the package");
        assert_eq!(second.snapshots_dropped, 1);

        let mut package = Package::open(&path).unwrap();
        assert_eq!(package.snapshots().len(), 1);
        assert_eq!(package.snapshots()[0].id, 0, "the survivor is renumbered from zero");
        assert_eq!(package.snapshots()[0].parent, None);
        let current = package.current().unwrap().clone();
        assert_eq!(current.revision, 2);
        assert_eq!(current.document, document(&[2], 2, CanvasUnit::Pixel));

        let kept = content_id(&tile(2, 64 * 64 * 4));
        let dropped = content_id(&tile(1, 64 * 64 * 4));
        assert_eq!(package.object(kept).unwrap(), tile(2, 64 * 64 * 4), "current content still opens");
        assert!(
            matches!(package.object(dropped), Err(StorageError::MissingObject(_))),
            "the dropped generation's tile left the package"
        );
        assert_eq!(package.object_count(), 2, "the current tile and the shared vector scene remain");
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn labeled_generations_survive_a_bounded_history() {
        let directory = scratch("labeled");
        let path = directory.join("artwork.hanacreate");
        let objects = objects();
        let source = source_of(&objects);

        save_atomic(&path, &document(&[1], 1, CanvasUnit::Pixel), &source, &bounded(Some("milestone"), 1)).unwrap();
        save_atomic(&path, &document(&[2], 2, CanvasUnit::Pixel), &source, &bounded(None, 1)).unwrap();
        let third = save_atomic(&path, &document(&[3], 3, CanvasUnit::Pixel), &source, &bounded(None, 1)).unwrap();
        assert_eq!(third.snapshots_dropped, 1, "the unlabeled middle generation goes");

        let mut package = Package::open(&path).unwrap();
        let revisions: Vec<u64> = package.snapshots().iter().map(|snapshot| snapshot.revision).collect();
        assert_eq!(revisions, [1, 3]);
        assert_eq!(package.snapshots()[0].label.as_deref(), Some("milestone"));
        assert_eq!(package.snapshots()[1].parent, Some(0), "the chain links across the dropped generation");
        assert_eq!(package.current().unwrap().revision, 3);

        assert!(package.object(content_id(&tile(1, 64 * 64 * 4))).is_ok(), "the labeled generation still opens");
        assert!(package.object(content_id(&tile(3, 64 * 64 * 4))).is_ok(), "the current content still opens");
        assert!(matches!(package.object(content_id(&tile(2, 64 * 64 * 4))), Err(StorageError::MissingObject(_))));
        let _ = fs::remove_dir_all(&directory);
    }
}

mod sqlite;
pub use sqlite::{
    DurabilityProgress, JournalEntry, RecoveryConfidence, RecoveryIssue, RecoveryReport, SqliteDocumentStore,
    SqliteMetrics, SqliteRevision, SqliteRevisionObjectProvider, SqliteRevisionSummary, SqliteSaveReport,
};
