//! Headless HanaCreate document session. This composes the document engine, renderer and native
//! SQLite history store without depending on Android, a window surface or the legacy ProCraft core.

use hanacreate_document::{ContentId, DigestAlgorithm, Document, LinearRgba16};
pub use hanacreate_engine::{CropRect, InputQueueError, PendingInput, StrokeId, StrokeInputSender, StrokeTemplate};
use hanacreate_engine::{
    DocumentObjectStore, DocumentSession, Edit, EditError, JournalCommand, RenderSnapshot, StrokeInputReceiver,
    Transaction, stroke_input_channel,
};
use hanacreate_renderer::{
    BudgetError, CpuRenderError, DeviceMemory, LogicalTileSpec, MemoryBudgets, RenderAdmission,
    RendererResourceManager, TilePriority, render_document_scanlines, render_standard_paint_layer_tile,
    standard_paint_tile_dependency,
};
use hanacreate_storage::{
    RecoveryConfidence, RecoveryReport, SqliteDocumentStore, SqliteRevision, SqliteRevisionObjectProvider,
    SqliteRevisionSummary, SqliteSaveReport, StorageError, StreamObjectSource,
};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Render(#[from] CpuRenderError),
    #[error("the SQLite document has no committed revision")]
    NoSavedRevision,
    #[error("the document has no Standard Paint layer to render")]
    NoStandardPaintLayer,
    #[error("renderer resource budget could not be applied: {0:?}")]
    ResourceBudget(BudgetError),
    #[error("document recovery is not complete: {0:?}")]
    RecoveryRequired(RecoveryReport),
    #[error("unsupported or invalid edit journal transaction: {0}")]
    JournalCodec(String),
    #[error("session has no persistent journal target")]
    NoJournalTarget,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct DecodedTileKey {
    layer: hanacreate_document::LayerId,
    dependency: [u8; 32],
    origin_x: u64,
    origin_y: u64,
    width: u32,
    height: u32,
    scale: u64,
}

#[derive(Default)]
struct TileResidency {
    manager: Option<RendererResourceManager<DecodedTileKey>>,
    decoded_tiles: HashMap<DecodedTileKey, Arc<[u8]>>,
}

/// The independently testable native editing session used before any Android bridge is switched.
pub struct HanaCreateSession {
    engine: DocumentSession,
    journal_path: Option<std::path::PathBuf>,
    journal_sequence: i64,
    recovered_transactions: u64,
    object_provider: Option<Arc<SqliteRevisionObjectProvider>>,
    input_sender: StrokeInputSender,
    input_receiver: StrokeInputReceiver,
    tile_residency: Mutex<TileResidency>,
}

impl HanaCreateSession {
    pub fn new(document: Document) -> Result<Self, SessionError> {
        Ok(Self::from_engine(DocumentSession::new(document)?))
    }

    pub fn new_with_objects(
        document: Document,
        objects: std::collections::BTreeMap<[u8; 32], Vec<u8>>,
    ) -> Result<Self, SessionError> {
        Ok(Self::from_engine(DocumentSession::new_with_objects(document, objects)?))
    }

    fn from_engine(engine: DocumentSession) -> Self {
        let (input_sender, input_receiver) = stroke_input_channel();
        Self {
            engine,
            input_sender,
            input_receiver,
            journal_path: None,
            journal_sequence: 0,
            recovered_transactions: 0,
            object_provider: None,
            tile_residency: Mutex::new(TileResidency::default()),
        }
    }

    pub fn document(&self) -> &Document {
        self.engine.document()
    }

    /// Number of durable edit-journal entries replayed while opening this session.
    pub fn recovered_transactions(&self) -> u64 {
        self.recovered_transactions
    }

    pub fn render_snapshot(&self) -> RenderSnapshot {
        self.engine.render_snapshot()
    }

    /// Cloneable non-rendering input endpoint. Sending samples does not acquire a document or GPU lock.
    pub fn input_sender(&self) -> StrokeInputSender {
        self.input_sender.clone()
    }

    pub fn process_input(&mut self) -> Result<usize, SessionError> {
        self.process_input_with_limit(4_096)
    }

    pub fn process_input_with_limit(&mut self, max_commands: usize) -> Result<usize, SessionError> {
        let Some(path) = self.journal_path.clone() else {
            return Ok(self.engine.process_input_with_limit(&mut self.input_receiver, max_commands)?);
        };
        let document_id = *self.engine.document().id.as_bytes();
        let mut committed_sequence = self.journal_sequence;
        let processed = self.engine.process_input_with_limit_and_commit(
            &mut self.input_receiver,
            max_commands,
            |command, objects, revision| {
                committed_sequence = persist_journal_command(&path, document_id, revision, command, objects)?;
                Ok(())
            },
        )?;
        self.journal_sequence = committed_sequence;
        Ok(processed)
    }

    /// Acknowledges and removes the rejected input command at the front of the actor queue.
    /// Call only after handling the semantic error returned by process_input.
    pub fn discard_rejected_input(&mut self) -> bool {
        self.input_receiver.discard_rejected_command()
    }

    /// Applies an axis-aligned crop to procedural Standard Paint content as one native undo step.
    /// Pixel-native layers currently return a typed unsupported-content error without mutation.
    pub fn crop(&mut self, rect: CropRect) -> Result<(), SessionError> {
        let Some(path) = self.journal_path.clone() else {
            self.engine.crop(rect)?;
            return Ok(());
        };
        let document_id = *self.engine.document().id.as_bytes();
        let mut committed_sequence = self.journal_sequence;
        self.engine.crop_with_commit(rect, |transaction, objects, revision| {
            committed_sequence = persist_journal_command(
                &path,
                document_id,
                revision,
                &JournalCommand::Apply(transaction.clone()),
                objects,
            )?;
            Ok(())
        })?;
        self.journal_sequence = committed_sequence;
        Ok(())
    }

    pub fn apply(&mut self, transaction: Transaction) -> Result<(), SessionError> {
        self.apply_durable_transaction(transaction)
    }

    /// Journals a serializable transaction and its complete newly referenced object set before
    /// mutating the live document. On journal failure the engine remains unchanged.
    fn apply_durable_transaction(&mut self, transaction: Transaction) -> Result<(), SessionError> {
        if transaction.is_empty() {
            return Ok(());
        }
        if let Some(path) = self.journal_path.as_deref() {
            // Validate against an isolated engine before making the journal durable. Otherwise an
            // invalid edit could survive a process crash even though the live engine rejected it.
            self.engine.validate_transaction(&transaction)?;

            self.journal_sequence = persist_journal_command(
                path,
                *self.engine.document().id.as_bytes(),
                self.engine.document().revision.saturating_add(1),
                &JournalCommand::Apply(transaction.clone()),
                self.engine.objects().as_ref(),
            )
            .map_err(SessionError::JournalCodec)?;
        }
        self.engine.apply(transaction)?;
        Ok(())
    }

    pub fn undo(&mut self) -> Result<(), SessionError> {
        if let Some(path) = self.journal_path.as_deref() {
            let transaction =
                self.engine.pending_undo_transaction().ok_or(hanacreate_engine::EditError::HistoryEmpty)?;
            self.engine.validate_transaction(&transaction)?;
            self.journal_sequence = persist_journal_command(
                path,
                *self.engine.document().id.as_bytes(),
                self.engine.document().revision.saturating_add(1),
                &JournalCommand::Undo(transaction.clone()),
                self.engine.objects().as_ref(),
            )
            .map_err(SessionError::JournalCodec)?;
        }
        self.engine.undo()?;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), SessionError> {
        if let Some(path) = self.journal_path.as_deref() {
            let transaction =
                self.engine.pending_redo_transaction().ok_or(hanacreate_engine::EditError::HistoryEmpty)?;
            self.engine.validate_transaction(&transaction)?;
            self.journal_sequence = persist_journal_command(
                path,
                *self.engine.document().id.as_bytes(),
                self.engine.document().revision.saturating_add(1),
                &JournalCommand::Redo(transaction.clone()),
                self.engine.objects().as_ref(),
            )
            .map_err(SessionError::JournalCodec)?;
        }
        self.engine.redo()?;
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.engine.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.engine.can_redo()
    }

    /// Inserts an immutable payload and returns its content identity. The object is persisted only
    /// when a document operation references it.
    pub fn insert_object(&mut self, bytes: Vec<u8>) -> ContentId {
        self.engine.insert_object(bytes)
    }

    /// Supplies a platform memory sample. Successful pressure updates evict real decoded tile
    /// buffers from this session before returning; document objects and history are untouched.
    pub fn update_memory(&self, device: DeviceMemory) -> Result<MemoryBudgets, SessionError> {
        let budgets = {
            let mut residency = self.tile_residency.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(manager) = residency.manager.as_mut() {
                let evictions = manager.update_memory(device).map_err(SessionError::ResourceBudget)?;
                for key in evictions.cpu_decoded {
                    residency.decoded_tiles.remove(&key);
                }
                evictions.budgets
            } else {
                let manager = RendererResourceManager::new(device).map_err(SessionError::ResourceBudget)?;
                let budgets = manager.budgets();
                residency.manager = Some(manager);
                budgets
            }
        };
        // Do not evict provider objects until the renderer has accepted the sample. Invalid or
        // rejected telemetry must leave every residency pool unchanged.
        if let Some(provider) = &self.object_provider {
            provider.set_cache_budget(device.available_system_bytes / 16);
        }
        Ok(budgets)
    }

    /// Returns the lazy content-provider cache size and load count, if this session is persistent.
    pub fn object_cache_stats(&self) -> Result<Option<(usize, u64, u64)>, SessionError> {
        self.object_provider.as_ref().map(|provider| provider.cache_stats()).transpose().map_err(SessionError::Storage)
    }

    /// Renders a tile and keeps its decoded RGBA16 bytes only when the shared resource manager
    /// admits them. Eviction drops the actual Arc-backed tile; a cache miss always renders on demand.
    pub fn render_standard_paint_tile_cached(
        &self,
        origin_x: f64,
        origin_y: f64,
        width: u32,
        height: u32,
        pixels_per_logical_unit: f64,
        priority: TilePriority,
    ) -> Result<Arc<[u8]>, SessionError> {
        let snapshot = self.engine.render_snapshot();
        let layer = snapshot.document.layers.first().ok_or(SessionError::NoStandardPaintLayer)?;
        let tile_spec = LogicalTileSpec {
            origin_x,
            origin_y,
            width,
            height,
            pixels_per_logical_unit_x: pixels_per_logical_unit,
            pixels_per_logical_unit_y: pixels_per_logical_unit,
        };
        let dependency = standard_paint_tile_dependency(layer, &snapshot.objects, tile_spec)?;
        let key = DecodedTileKey {
            layer: layer.id,
            dependency,
            origin_x: origin_x.to_bits(),
            origin_y: origin_y.to_bits(),
            width,
            height,
            scale: pixels_per_logical_unit.to_bits(),
        };
        {
            let mut residency = self.tile_residency.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if residency.manager.as_mut().is_some_and(|manager| manager.touch_cpu_decoded(&key, priority))
                && let Some(tile) = residency.decoded_tiles.get(&key)
            {
                return Ok(Arc::clone(tile));
            }
        }

        let bytes = Self::render_snapshot_standard_paint_tile_rgba16(
            &snapshot,
            origin_x,
            origin_y,
            width,
            height,
            pixels_per_logical_unit,
        )?;
        let tile: Arc<[u8]> = Arc::from(bytes);
        let byte_count = u64::try_from(tile.len()).unwrap_or(u64::MAX);
        let mut residency = self.tile_residency.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(manager) = residency.manager.as_mut() else {
            return Ok(tile);
        };
        match manager.reserve_cpu_decoded(key, byte_count, priority) {
            RenderAdmission::Cached(admission) => {
                for evicted in admission.evicted {
                    residency.decoded_tiles.remove(&evicted);
                }
                residency.decoded_tiles.insert(key, Arc::clone(&tile));
            }
            RenderAdmission::RenderOnDemand { .. } => {}
        }
        Ok(tile)
    }

    /// Releases decoded tile buffers on an explicit platform trim callback without changing the
    /// document or forgetting the current resource budget.
    pub fn trim_memory(&self) {
        let mut residency = self.tile_residency.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let keys = residency.decoded_tiles.keys().copied().collect::<Vec<_>>();
        if let Some(manager) = residency.manager.as_mut() {
            for key in keys {
                manager.remove_cpu_decoded(&key);
            }
        }
        residency.decoded_tiles.clear();
    }

    /// Number and byte size of currently retained decoded tiles, for diagnostics and benchmarks.
    pub fn decoded_tile_cache_stats(&self) -> (usize, u64) {
        let residency = self.tile_residency.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let bytes = residency.decoded_tiles.values().fold(0u64, |sum, tile| sum.saturating_add(tile.len() as u64));
        (residency.decoded_tiles.len(), bytes)
    }

    /// Renders one bounded Standard Paint tile as little-endian linear RGBA16 bytes.
    pub fn render_standard_paint_tile_rgba16(
        &self,
        origin_x: f64,
        origin_y: f64,
        width: u32,
        height: u32,
        pixels_per_logical_unit: f64,
    ) -> Result<Vec<u8>, SessionError> {
        let snapshot = self.engine.render_snapshot();
        Self::render_snapshot_standard_paint_tile_rgba16(
            &snapshot,
            origin_x,
            origin_y,
            width,
            height,
            pixels_per_logical_unit,
        )
    }

    /// Renders a previously captured immutable revision. Callers can release the document actor
    /// lock immediately after `render_snapshot`; CPU/GPU work never holds that mutable-state lock.
    pub fn render_snapshot_standard_paint_tile_rgba16(
        snapshot: &RenderSnapshot,
        origin_x: f64,
        origin_y: f64,
        width: u32,
        height: u32,
        pixels_per_logical_unit: f64,
    ) -> Result<Vec<u8>, SessionError> {
        const MAX_TILE_PIXELS: u64 = 1_048_576;
        let tile_pixels = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| SessionError::Storage(StorageError::Manifest("render tile area overflow".into())))?;
        if width == 0
            || height == 0
            || tile_pixels > MAX_TILE_PIXELS
            || !origin_x.is_finite()
            || !origin_y.is_finite()
            || !pixels_per_logical_unit.is_finite()
            || pixels_per_logical_unit <= 0.0
        {
            return Err(SessionError::Storage(StorageError::Manifest(
                "render tile dimensions, origin or scale are invalid".into(),
            )));
        }
        let layer = snapshot.document.layers.first().ok_or(SessionError::NoStandardPaintLayer)?;
        if !matches!(layer.content, hanacreate_document::LayerContent::StandardPaint(_)) {
            return Err(SessionError::NoStandardPaintLayer);
        }
        let tile = render_standard_paint_layer_tile(
            layer,
            &snapshot.objects,
            LogicalTileSpec {
                origin_x,
                origin_y,
                width,
                height,
                pixels_per_logical_unit_x: pixels_per_logical_unit,
                pixels_per_logical_unit_y: pixels_per_logical_unit,
            },
        )?;
        let byte_count =
            tile.pixels.len().checked_mul(8).ok_or_else(|| {
                SessionError::Storage(StorageError::Manifest("render tile byte count overflow".into()))
            })?;
        let mut bytes = Vec::with_capacity(byte_count);
        for pixel in tile.pixels {
            bytes.extend_from_slice(&pixel.red.to_le_bytes());
            bytes.extend_from_slice(&pixel.green.to_le_bytes());
            bytes.extend_from_slice(&pixel.blue.to_le_bytes());
            bytes.extend_from_slice(&pixel.alpha.to_le_bytes());
        }
        Ok(bytes)
    }

    /// Renders the immutable current revision to bounded rows. The callback receives one row at a
    /// time; this method never materializes a full-canvas pixel buffer.
    pub fn render_scanlines(
        &self,
        width: u32,
        height: u32,
        logical_width: f64,
        logical_height: f64,
        write_row: impl FnMut(u32, &[LinearRgba16]) -> Result<(), CpuRenderError>,
    ) -> Result<(), SessionError> {
        let snapshot = self.engine.render_snapshot();
        render_document_scanlines(
            &snapshot.document,
            &snapshot.objects,
            width,
            height,
            logical_width,
            logical_height,
            write_row,
        )?;
        Ok(())
    }

    pub fn save_sqlite(
        &mut self,
        path: impl AsRef<Path>,
        saved_at_unix_ms: u64,
        label: Option<&str>,
    ) -> Result<SqliteSaveReport, SessionError> {
        let snapshot = self.engine.render_snapshot();
        let report = Self::save_snapshot_sqlite(path.as_ref(), &snapshot, saved_at_unix_ms, label)?;
        if self.journal_path.as_deref() == Some(path.as_ref())
            && let Some(provider) = &self.object_provider
        {
            provider.add_revision(report.revision_id)?;
        }
        self.journal_path = Some(path.as_ref().to_path_buf());
        Ok(report)
    }

    /// Persists an already-captured immutable revision. Callers can take the snapshot while
    /// holding the document actor lock, then release it before slow SQLite I/O.
    pub fn save_snapshot_sqlite(
        path: impl AsRef<Path>,
        snapshot: &RenderSnapshot,
        saved_at_unix_ms: u64,
        label: Option<&str>,
    ) -> Result<SqliteSaveReport, SessionError> {
        let source = SessionObjectSource { objects: snapshot.objects.as_ref() };
        let path = path.as_ref();
        let mut store = SqliteDocumentStore::open(path)?;
        let report = store.save(&snapshot.document, &source, saved_at_unix_ms, label)?;
        let progress = store.durability_progress()?;
        if let Some(sequence) = progress.newest_pending_sequence {
            store.acknowledge_journal_checkpoint(sequence, snapshot.document.revision)?;
        }
        Ok(report)
    }

    pub fn open_sqlite(path: impl AsRef<Path>) -> Result<Self, SessionError> {
        let path = path.as_ref().to_path_buf();
        let store = SqliteDocumentStore::open(&path)?;
        let revision = store.current()?.ok_or(SessionError::NoSavedRevision)?;
        let report = store.recovery_report()?;
        if !matches!(report.confidence, RecoveryConfidence::Complete | RecoveryConfidence::PendingEdits)
            || report.issue.is_some()
        {
            return Err(SessionError::RecoveryRequired(report));
        }
        // The engine checks revision ownership without loading payload bytes. Rendering resolves
        // payloads on demand; saves stream them from SQLite without populating the render cache.
        let provider = Arc::new(SqliteRevisionObjectProvider::open(&path, revision.id, 0)?);
        let engine = DocumentSession::new_with_provider(revision.document, Arc::clone(&provider))?;
        let mut session = Self::from_engine(engine);
        session.object_provider = Some(provider);
        let mut after_sequence = 0i64;
        loop {
            let entries = store.pending_journal_batch(after_sequence, 128)?;
            if entries.is_empty() {
                break;
            }
            for entry in entries {
                if !matches!(entry.payload_version, 1..=3)
                    || entry.document_revision != session.document().revision.saturating_add(1)
                {
                    return Err(SessionError::RecoveryRequired(report));
                }
                let command = if entry.payload_version == 1 {
                    JournalCommand::Apply(
                        Transaction::decode_journal(&entry.payload)
                            .map_err(|error| SessionError::JournalCodec(error.to_string()))?,
                    )
                } else {
                    JournalCommand::decode(&entry.payload)
                        .map_err(|error| SessionError::JournalCodec(error.to_string()))?
                };
                for id in store.journal_object_ids(entry.sequence)? {
                    if session.engine.object_bytes(id)?.is_none() {
                        let mut bytes = Vec::new();
                        store.read_object_to(id, &mut bytes)?;
                        let inserted = session.engine.insert_object(bytes);
                        if inserted != id {
                            return Err(SessionError::Storage(StorageError::DigestMismatch(id)));
                        }
                    }
                }
                // Replay the original command, not merely its inverse edit. This reconstructs
                // the same undo/redo stacks that existed before the process stopped.
                match command {
                    JournalCommand::Apply(transaction) => session.engine.apply(transaction)?,
                    JournalCommand::Undo(expected) => {
                        if session.engine.pending_undo_transaction().as_ref() != Some(&expected) {
                            return Err(SessionError::RecoveryRequired(report));
                        }
                        session.engine.undo()?;
                    }
                    JournalCommand::Redo(expected) => {
                        if session.engine.pending_redo_transaction().as_ref() != Some(&expected) {
                            return Err(SessionError::RecoveryRequired(report));
                        }
                        session.engine.redo()?;
                    }
                    stroke @ (JournalCommand::StrokeBegin { .. }
                    | JournalCommand::StrokeSamples { .. }
                    | JournalCommand::StrokeEnd { .. }
                    | JournalCommand::StrokeCancel { .. }) => {
                        session.engine.replay_stroke_command(&stroke)?;
                    }
                }
                after_sequence = entry.sequence;
                session.recovered_transactions = session.recovered_transactions.saturating_add(1);
            }
        }
        session.journal_path = Some(path);
        session.journal_sequence = after_sequence;
        Ok(session)
    }

    /// Restoring a revision creates a new current revision, then replaces the in-memory document
    /// session. Active, uncommitted strokes are intentionally not restored.
    pub fn restore_sqlite_revision(
        &mut self,
        path: impl AsRef<Path>,
        revision_id: i64,
        saved_at_unix_ms: u64,
    ) -> Result<SqliteSaveReport, SessionError> {
        let mut store = SqliteDocumentStore::open(&path)?;
        let current = store.current()?.ok_or(SessionError::NoSavedRevision)?;
        let historical = store.revision(revision_id)?;
        let provider = Arc::new(SqliteRevisionObjectProvider::open(path.as_ref(), revision_id, 0)?);
        let next_document_revision = current.document.revision.max(historical.document.revision).saturating_add(1);
        let mut restored_document = historical.document;
        restored_document.revision = next_document_revision;
        // Build and validate the replacement session before committing the restore revision.
        let restored_engine = DocumentSession::new_with_provider(restored_document, Arc::clone(&provider))?;
        let report = store.restore(revision_id, saved_at_unix_ms)?;
        provider.add_revision(report.revision_id)?;
        let committed = store.current()?.ok_or(SessionError::NoSavedRevision)?;
        if committed.document.revision != next_document_revision {
            return Err(SessionError::Storage(StorageError::Manifest(
                "restored revision did not match the prepared session".into(),
            )));
        }
        self.engine = restored_engine;
        self.object_provider = Some(provider);
        let (sender, receiver) = stroke_input_channel();
        self.input_sender = sender;
        self.input_receiver = receiver;
        Ok(report)
    }

    /// Audits the saved document and reports verified objects and pending durable edits.
    /// This does not replay the journal; callers must not treat PendingEdits as fully recovered.
    pub fn recovery_report(path: impl AsRef<Path>) -> Result<RecoveryReport, SessionError> {
        Ok(SqliteDocumentStore::open(path)?.recovery_report()?)
    }

    /// Returns the current recovery state without constructing an editable session. Android and
    /// desktop launch flows should call this before enabling painting controls.
    pub fn inspect_recovery(path: impl AsRef<Path>) -> Result<RecoveryReport, SessionError> {
        Self::recovery_report(path)
    }

    pub fn history(path: impl AsRef<Path>) -> Result<Vec<SqliteRevision>, SessionError> {
        Ok(SqliteDocumentStore::open(path)?.revisions()?)
    }

    /// Lightweight Version History rows; does not deserialize the historical document graphs.
    pub fn history_summaries(path: impl AsRef<Path>) -> Result<Vec<SqliteRevisionSummary>, SessionError> {
        Ok(SqliteDocumentStore::open(path)?.revision_summaries()?)
    }

    pub fn rename_revision(path: impl AsRef<Path>, revision_id: i64, label: Option<&str>) -> Result<(), SessionError> {
        SqliteDocumentStore::open(path)?.rename_revision(revision_id, label)?;
        Ok(())
    }

    pub fn delete_revision(path: impl AsRef<Path>, revision_id: i64) -> Result<(), SessionError> {
        let mut store = SqliteDocumentStore::open(path)?;
        store.delete_revision(revision_id)?;
        Ok(())
    }
}

fn persist_journal_command(
    path: &Path,
    document_id: [u8; 16],
    revision: u64,
    command: &JournalCommand,
    objects: &DocumentObjectStore,
) -> Result<i64, String> {
    let payload = command.encode().map_err(|error| error.to_string())?;
    let mut dependencies = Vec::new();
    for edit in command.edits() {
        collect_edit_dependencies(edit, &mut dependencies);
    }
    let source = SessionObjectSource { objects };
    let transaction_id = journal_transaction_id(&document_id, revision, &payload);
    let mut store = SqliteDocumentStore::open(path).map_err(|error| error.to_string())?;
    store
        .append_journal_with_objects(transaction_id, revision, 3, &payload, &source, &dependencies)
        .map_err(|error| error.to_string())
}

fn journal_transaction_id(document_id: &[u8; 16], revision: u64, payload: &[u8]) -> [u8; 16] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"HanaCreate-edit-journal-v1");
    hash.update(document_id);
    hash.update(revision.to_le_bytes());
    hash.update(payload);
    let digest = hash.finalize();
    let mut id = [0u8; 16];
    for (target, source) in id.iter_mut().zip(digest.iter()) {
        *target = *source;
    }
    id
}

fn collect_layer_object_ids(layer: &hanacreate_document::Layer, ids: &mut Vec<ContentId>) {
    if let Some(mask) = &layer.mask {
        ids.extend(mask.content.tiles.values().copied());
    }
    match &layer.content {
        hanacreate_document::LayerContent::Raster(content) => ids.extend(content.tiles.values().copied()),
        hanacreate_document::LayerContent::Vector(content) => ids.extend(content.scene),
        hanacreate_document::LayerContent::StandardPaint(content) => {
            for operation in &content.operations {
                match operation.kind {
                    hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } => ids.push(payload),
                    hanacreate_document::StandardPaintOperationKind::PixelEffect(effect) => {
                        ids.push(effect.source_checkpoint);
                        ids.push(effect.output_checkpoint);
                    }
                }
            }
            ids.extend(content.checkpoints.values().copied());
            ids.extend(content.rasterization_boundaries.iter().map(|boundary| boundary.checkpoint));
        }
        hanacreate_document::LayerContent::Hybrid(content) => {
            ids.extend(content.operations.iter().map(|operation| operation.object));
            ids.extend(content.checkpoints.values().copied());
            ids.extend(content.rasterization_boundaries.iter().map(|boundary| boundary.checkpoint));
        }
        hanacreate_document::LayerContent::Adjustment(content) => ids.push(content.parameters),
        hanacreate_document::LayerContent::Group(group) => {
            for child in &group.children {
                collect_layer_object_ids(child, ids);
            }
        }
    }
}

fn collect_edit_dependencies(edit: &Edit, ids: &mut Vec<ContentId>) {
    match edit {
        Edit::InsertLayer { layer, .. } => collect_layer_object_ids(layer, ids),
        Edit::AppendOperation { operation, .. } | Edit::InsertOperation { operation, .. } => ids.push(operation.object),
        Edit::AppendPaintOperation { operation, .. } | Edit::InsertPaintOperation { operation, .. } => {
            match operation.kind {
                hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } => ids.push(payload),
                hanacreate_document::StandardPaintOperationKind::PixelEffect(effect) => {
                    ids.push(effect.source_checkpoint);
                    ids.push(effect.output_checkpoint);
                }
            }
        }
        Edit::SetTile { content: Some(id), .. } | Edit::SetMaskTile { content: Some(id), .. } => ids.push(*id),
        Edit::SetExtent { .. }
        | Edit::RemoveLayer { .. }
        | Edit::SetVisibility { .. }
        | Edit::SetOpacity { .. }
        | Edit::SetBlendMode { .. }
        | Edit::RemoveOperation { .. }
        | Edit::RemovePaintOperation { .. }
        | Edit::SetTile { content: None, .. }
        | Edit::SetMaskTile { content: None, .. } => {}
    }
}

struct SessionObjectSource<'a> {
    objects: &'a DocumentObjectStore,
}

impl StreamObjectSource for SessionObjectSource<'_> {
    fn object_len(&self, id: ContentId) -> Result<u64, StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        hanacreate_document::ContentObjectProvider::object_len(self.objects, id)
            .map_err(StorageError::Manifest)?
            .ok_or(StorageError::MissingObject(id))
    }

    fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        hanacreate_document::ContentObjectProvider::write_object(self.objects, id, output)
            .map_err(StorageError::Manifest)?
            .ok_or(StorageError::MissingObject(id))?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use hanacreate_document::{
        AffineTransform, BlendMode, BrushId, BrushInput, BrushNode, BrushNodeId, BrushNodeKind, BrushProgram,
        CURRENT_PROCEDURAL_STROKE_VERSION, CanvasExtent, CanvasUnit, ColorProfile, DocumentId, Fixed, Layer,
        LayerContent, LayerId, LinearRgba16, Opacity, PixelFormat, RasterContent, Rational, StampShape,
        StandardPaintOperation, StandardPaintOperationKind, TileCoord,
    };
    use hanacreate_engine::{CropRect, Edit, StrokeId, StrokeTemplate};

    fn document() -> Document {
        Document {
            id: DocumentId::from_bytes([7; 16]),
            title: "Session integration".into(),
            extent: CanvasExtent::new(
                Rational::new(64, 1).expect("width"),
                Rational::new(64, 1).expect("height"),
                CanvasUnit::Pixel,
                Rational::new(300, 1).expect("dpi"),
            )
            .expect("extent"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![Layer::standard(LayerId::from_bytes([8; 16]), "Ink")],
        }
    }

    fn stroke_payload_at(x: i64, y: i64) -> Vec<u8> {
        hanacreate_document::ProceduralStroke {
            payload_version: CURRENT_PROCEDURAL_STROKE_VERSION,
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
            base_diameter: Fixed::from_integer(8).expect("diameter"),
            color: LinearRgba16 { red: u16::MAX, green: 0, blue: 0, alpha: u16::MAX },
            blend_mode: hanacreate_document::BlendMode::Normal,
            deterministic_seed: 17,
            transform: AffineTransform::default(),
            samples: vec![hanacreate_document::StrokeSample {
                x: Fixed::from_integer(x).expect("sample x"),
                y: Fixed::from_integer(y).expect("sample y"),
                pressure: u16::MAX,
                tilt_x: 0,
                tilt_y: 0,
                azimuth: 0,
                timestamp_ns: 1,
            }],
        }
        .encode_payload()
        .expect("encode stroke")
    }

    fn append_stroke(session: &mut HanaCreateSession) {
        append_stroke_at(session, 16, 16);
    }

    fn append_stroke_at(session: &mut HanaCreateSession, x: i64, y: i64) {
        let payload = session.insert_object(stroke_payload_at(x, y));
        let mut transaction = Transaction::new();
        transaction.push(Edit::AppendPaintOperation {
            id: LayerId::from_bytes([8; 16]),
            operation: StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload } },
        });
        session.apply(transaction).expect("append Standard Paint stroke");
    }

    #[test]
    fn persistent_apply_writes_dependency_and_transaction_before_mutation() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("journal-session.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial durable checkpoint");
        append_stroke(&mut session);
        let report = HanaCreateSession::recovery_report(&path).expect("recovery report");
        assert_eq!(report.confidence, RecoveryConfidence::PendingEdits);
        assert_eq!(report.pending_transactions, 1);
        let store = SqliteDocumentStore::open(&path).expect("open journal store");
        let entry = store.pending_journal_batch(0, 8).expect("read journal").remove(0);
        assert_eq!(entry.payload_version, 3);
        let JournalCommand::Apply(transaction) =
            JournalCommand::decode(&entry.payload).expect("decode journal command")
        else {
            panic!("expected apply command");
        };
        assert_eq!(transaction.edits().len(), 1);
        let snapshot = session.render_snapshot();
        let payload = match transaction.edits()[0].clone() {
            Edit::AppendPaintOperation { operation, .. } => match operation.kind {
                StandardPaintOperationKind::ProceduralStroke { payload } => payload,
                _ => panic!("expected procedural stroke"),
            },
            _ => panic!("expected append paint operation"),
        };
        assert!(snapshot.objects.get_object(payload).expect("object provider").is_some());
        let mut stored = Vec::new();
        store.read_object_to(payload, &mut stored).expect("journal dependency is durable");
        assert_eq!(
            stored.as_slice(),
            snapshot.objects.get_object(payload).expect("object provider").expect("stored object").as_ref()
        );
    }

    #[test]
    fn rejected_persistent_transaction_is_never_written_to_the_journal() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("rejected-journal-edit.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        let mut invalid = Transaction::new();
        invalid.push(Edit::SetVisibility { id: LayerId::from_bytes([0xEE; 16]), visible: false });
        assert!(session.apply(invalid).is_err());
        let report = HanaCreateSession::recovery_report(&path).expect("recovery report");
        assert_eq!(report.confidence, RecoveryConfidence::Complete);
        assert_eq!(report.pending_transactions, 0);
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn opening_replays_pending_edits_and_keeps_them_durable_until_checkpoint() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("pending-open.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        append_stroke(&mut session);
        let expected = session.document().clone();
        let mut reopened = HanaCreateSession::open_sqlite(&path).expect("replay pending edit");
        assert_eq!(reopened.recovered_transactions(), 1);
        assert_eq!(reopened.document(), &expected);
        assert_eq!(HanaCreateSession::recovery_report(&path).expect("journal remains").pending_transactions, 1);
        reopened.save_sqlite(&path, 2_000, Some("Recovered checkpoint")).expect("checkpoint replayed edit");
        assert_eq!(HanaCreateSession::recovery_report(&path).expect("checkpoint report").pending_transactions, 0);
    }

    #[test]
    fn persistent_crop_is_journaled_and_replays_without_losing_extent() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("persistent-crop.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        session.crop(CropRect { x: 0, y: 0, width: 32, height: 32 }).expect("journal crop");
        let expected = session.document().clone();
        let reopened = HanaCreateSession::open_sqlite(&path).expect("replay crop");
        assert_eq!(reopened.recovered_transactions(), 1);
        assert_eq!(reopened.document(), &expected);
    }

    #[test]
    fn persistent_undo_and_redo_are_journaled_and_replay_to_the_same_state() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("persistent-history.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        append_stroke(&mut session);
        session.undo().expect("journal undo");
        assert_eq!(session.document().revision, 2);
        session.redo().expect("journal redo");
        assert_eq!(session.document().revision, 3);
        let expected = session.document().clone();
        let mut reopened = HanaCreateSession::open_sqlite(&path).expect("replay apply, undo and redo");
        assert_eq!(reopened.recovered_transactions(), 3);
        assert_eq!(reopened.document(), &expected);
        assert!(reopened.can_undo());
        assert!(!reopened.can_redo());
        reopened.undo().expect("undo remains available after restart");
        assert!(
            reopened.document().layers[0].content
                == hanacreate_document::LayerContent::StandardPaint(
                    hanacreate_document::StandardPaintContent::default()
                )
        );
        assert!(reopened.can_redo());
        reopened.redo().expect("redo remains available after restart");
        assert_eq!(reopened.document().layers[0].content, expected.layers[0].content);
    }

    #[test]
    fn persistent_stylus_stroke_is_journaled_before_document_commit_and_replays() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("persistent-stylus.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        let stroke = hanacreate_document::ProceduralStroke::decode_payload(&stroke_payload_at(18, 20))
            .expect("decode test stroke");
        let template = StrokeTemplate {
            brush_id: stroke.brush_id,
            brush_version: stroke.brush_version,
            program: stroke.program,
            base_diameter: stroke.base_diameter,
            color: stroke.color,
            blend_mode: stroke.blend_mode,
            deterministic_seed: stroke.deterministic_seed,
            transform: stroke.transform,
        };
        let sender = session.input_sender();
        let id = StrokeId::from_bytes([0x31; 16]);
        sender.begin_stroke(id, LayerId::from_bytes([8; 16]), template, stroke.samples[0]).expect("begin stroke");
        sender.end_stroke(id).expect("end stroke");
        assert_eq!(session.process_input().expect("process durable stroke"), 2);
        assert_eq!(HanaCreateSession::recovery_report(&path).expect("journal report").pending_transactions, 2);
        let expected = session.document().clone();
        let reopened = HanaCreateSession::open_sqlite(&path).expect("replay durable stylus stroke");
        assert_eq!(reopened.recovered_transactions(), 2);
        assert_eq!(reopened.document(), &expected);
    }

    #[test]
    fn interrupted_active_stroke_is_recovered_and_can_be_completed_after_restart() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("interrupted-stroke.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        let stroke = hanacreate_document::ProceduralStroke::decode_payload(&stroke_payload_at(18, 20))
            .expect("decode test stroke");
        let template = StrokeTemplate {
            brush_id: stroke.brush_id,
            brush_version: stroke.brush_version,
            program: stroke.program,
            base_diameter: stroke.base_diameter,
            color: stroke.color,
            blend_mode: stroke.blend_mode,
            deterministic_seed: stroke.deterministic_seed,
            transform: stroke.transform,
        };
        let id = StrokeId::from_bytes([0x42; 16]);
        let sender = session.input_sender();
        sender.begin_stroke(id, LayerId::from_bytes([8; 16]), template, stroke.samples[0]).expect("begin stroke");
        let mut second_sample = stroke.samples[0];
        second_sample.x = hanacreate_document::Fixed::from_integer(20).expect("second sample x");
        second_sample.timestamp_ns = 2;
        sender.append_sequenced_samples(id, 1, vec![second_sample]).expect("append samples");
        assert_eq!(session.process_input().expect("journal active stroke"), 2);
        assert_eq!(session.document().revision, 0, "unfinished input does not publish a document edit");
        assert_eq!(HanaCreateSession::recovery_report(&path).expect("pending report").pending_transactions, 2);

        let mut reopened = HanaCreateSession::open_sqlite(&path).expect("recover unfinished stroke");
        assert_eq!(reopened.recovered_transactions(), 2);
        let active = reopened.render_snapshot().active_strokes;
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, id);
        assert_eq!(active[0].stroke.samples, vec![stroke.samples[0], second_sample]);

        let resumed = reopened.input_sender();
        resumed.end_stroke(id).expect("finish recovered stroke");
        assert_eq!(reopened.process_input().expect("commit recovered stroke"), 1);
        assert_eq!(reopened.document().revision, 1);
        assert!(reopened.document().layers[0].content != session.document().layers[0].content);
        reopened.save_sqlite(&path, 2_000, Some("Recovered stroke")).expect("checkpoint recovered stroke");
        let final_open = HanaCreateSession::open_sqlite(&path).expect("reopen completed stroke");
        assert_eq!(final_open.document(), reopened.document());
        assert!(final_open.render_snapshot().active_strokes.is_empty());
    }

    #[test]
    fn cancelled_active_stroke_does_not_reappear_after_restart() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("cancelled-stroke.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        let stroke = hanacreate_document::ProceduralStroke::decode_payload(&stroke_payload_at(18, 20))
            .expect("decode test stroke");
        let template = StrokeTemplate {
            brush_id: stroke.brush_id,
            brush_version: stroke.brush_version,
            program: stroke.program,
            base_diameter: stroke.base_diameter,
            color: stroke.color,
            blend_mode: stroke.blend_mode,
            deterministic_seed: stroke.deterministic_seed,
            transform: stroke.transform,
        };
        let id = StrokeId::from_bytes([0x43; 16]);
        let sender = session.input_sender();
        sender.begin_stroke(id, LayerId::from_bytes([8; 16]), template, stroke.samples[0]).expect("begin stroke");
        sender.cancel_stroke(id).expect("cancel stroke");
        assert_eq!(session.process_input().expect("journal cancellation"), 2);
        assert!(session.render_snapshot().active_strokes.is_empty());

        let reopened = HanaCreateSession::open_sqlite(&path).expect("replay cancelled stroke");
        assert_eq!(reopened.recovered_transactions(), 2);
        assert!(reopened.render_snapshot().active_strokes.is_empty());
        assert_eq!(reopened.document(), session.document());
    }

    #[test]
    fn persistent_checkpoint_acknowledges_only_after_revision_commit() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("checkpoint-ack.sqlite");
        let mut session = HanaCreateSession::new(document()).expect("new session");
        session.save_sqlite(&path, 1_000, None).expect("initial checkpoint");
        append_stroke(&mut session);
        assert_eq!(HanaCreateSession::recovery_report(&path).expect("pending report").pending_transactions, 1);
        session.save_sqlite(&path, 2_000, Some("Journal checkpoint")).expect("checkpoint and acknowledge");
        let report = HanaCreateSession::recovery_report(&path).expect("clean report");
        assert_eq!(report.confidence, RecoveryConfidence::Complete);
        assert_eq!(report.pending_transactions, 0);
        let reopened = HanaCreateSession::open_sqlite(&path).expect("open fully recovered session");
        assert_eq!(reopened.document(), session.document());
    }

    #[test]
    fn headless_session_saves_reopens_and_renders_a_retained_procedural_stroke() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("session.hanacreate");
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        append_stroke(&mut session);
        session.save_sqlite(&path, 1_000, Some("First paint")).expect("save revision");

        let mut reopened = HanaCreateSession::open_sqlite(&path).expect("reopen native session");
        assert_eq!(reopened.document(), session.document());
        let snapshot = reopened.render_snapshot();
        assert_eq!(snapshot.objects.len(), 0, "reopened revision payloads are not eagerly materialized");
        assert_eq!(reopened.object_cache_stats().expect("object cache stats"), Some((0, 0, 0)));
        let previous_revision = SqliteDocumentStore::open(&path)
            .expect("open saved store")
            .current()
            .expect("read current revision")
            .expect("current revision")
            .id;
        reopened.save_sqlite(&path, 1_100, Some("Streamed copy")).expect("save through lazy provider");
        let mut store = SqliteDocumentStore::open(&path).expect("open saved store");
        let current_revision = store.current().expect("read current revision").expect("current revision").id;
        assert_ne!(previous_revision, current_revision);
        store.delete_revision(previous_revision).expect("delete superseded revision");
        assert_eq!(
            reopened.object_cache_stats().expect("object cache stats"),
            Some((0, 0, 0)),
            "streaming a save must not materialize the payload in the render cache",
        );

        let mut rows = 0u32;
        let mut saw_paint = false;
        reopened
            .render_scanlines(64, 64, 64.0, 64.0, |row, pixels| {
                assert_eq!(row, rows);
                assert_eq!(pixels.len(), 64);
                saw_paint |= pixels.iter().any(|pixel| pixel.alpha > 0);
                rows += 1;
                Ok(())
            })
            .expect("render native session");
        assert_eq!(rows, 64);
        assert!(saw_paint);
        let (_, _, loads_without_cache) =
            reopened.object_cache_stats().expect("object cache stats").expect("persistent provider");
        assert!(loads_without_cache > 0, "rendering resolves payloads from SQLite on demand");

        reopened
            .update_memory(DeviceMemory {
                total_system_bytes: 2 << 30,
                available_system_bytes: 1 << 30,
                gpu_memory_cap_bytes: Some(256 << 20),
            })
            .expect("admit object cache budget");
        reopened.render_scanlines(64, 64, 64.0, 64.0, |_, _| Ok(())).expect("render with cache enabled");
        let (cached_objects, cached_bytes, _) =
            reopened.object_cache_stats().expect("object cache stats").expect("persistent provider");
        assert!(cached_objects > 0 && cached_bytes > 0, "accepted memory budget retains the resolved payload");
        let before_invalid_sample = reopened.object_cache_stats().expect("object cache stats");
        assert!(
            reopened
                .update_memory(DeviceMemory {
                    total_system_bytes: 0,
                    available_system_bytes: 0,
                    gpu_memory_cap_bytes: Some(0)
                })
                .is_err()
        );
        assert_eq!(reopened.object_cache_stats().expect("object cache stats"), before_invalid_sample);
    }

    #[test]
    fn cropped_session_renders_and_persists_the_new_revision_without_full_canvas_pixels() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("cropped.hanacreate");
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        append_stroke_at(&mut session, 16, 16);
        let mut source_rows = Vec::new();
        session
            .render_scanlines(64, 64, 64.0, 64.0, |_, pixels| {
                source_rows.push(pixels.to_vec());
                Ok(())
            })
            .expect("render source revision");

        session.crop(CropRect { x: 8, y: 8, width: 32, height: 32 }).expect("native crop");
        assert_eq!(session.document().extent.pixel_size(), Ok((32, 32)));

        let mut rows = 0u32;
        session
            .render_scanlines(32, 32, 32.0, 32.0, |row, pixels| {
                assert_eq!(row, rows);
                let source = source_rows.get(usize::try_from(row + 8).expect("row index")).expect("source row");
                assert_eq!(pixels, &source[8..40], "cropped output must equal the corresponding source pixels");
                rows += 1;
                Ok(())
            })
            .expect("render cropped revision");
        assert_eq!(rows, 32);

        session.save_sqlite(&path, 2_000, Some("Cropped")).expect("save crop revision");
        let reopened = HanaCreateSession::open_sqlite(&path).expect("reopen cropped revision");
        assert_eq!(reopened.document(), session.document());
        assert_eq!(reopened.document().extent.pixel_size(), Ok((32, 32)));
    }

    #[test]
    fn unaligned_raster_crop_saves_and_reopens_the_transformed_tile_objects() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("raster-crop.hanacreate");
        let mut source = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64u8 {
            for x in 0..64u8 {
                source.extend_from_slice(&[x, y, 33, 255]);
            }
        }
        let id = hanacreate_storage::content_id(&source);
        let mut artwork = document();
        artwork.layers[0].content = LayerContent::Raster(RasterContent {
            tile_size: 64,
            pixel_format: PixelFormat::Rgba8Linear,
            tiles: std::collections::BTreeMap::from([(TileCoord { x: 0, y: 0 }, id)]),
        });
        let mut session =
            HanaCreateSession::new_with_objects(artwork, std::collections::BTreeMap::from([(*id.digest(), source)]))
                .expect("new raster session");

        session.crop(CropRect { x: 8, y: 8, width: 32, height: 32 }).expect("unaligned raster crop");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        let cropped_id = raster.tiles[&TileCoord { x: 0, y: 0 }];
        let cropped_snapshot = session.render_snapshot();
        let cropped_bytes =
            cropped_snapshot.objects.get_object(cropped_id).expect("object provider").expect("cropped tile object");
        assert_eq!(cropped_bytes.len(), 32 * 32 * 4);
        assert_eq!(&cropped_bytes[..4], &[8, 8, 33, 255]);

        session.save_sqlite(&path, 3_000, Some("Raster crop")).expect("save raster crop");
        let reopened = HanaCreateSession::open_sqlite(&path).expect("reopen raster crop");
        let LayerContent::Raster(reopened_raster) = &reopened.document().layers[0].content else {
            panic!("expected reopened raster content")
        };
        assert_eq!(reopened_raster.tiles[&TileCoord { x: 0, y: 0 }], cropped_id);
        assert_eq!(
            reopened
                .render_snapshot()
                .objects
                .get_object(cropped_id)
                .expect("object provider")
                .expect("reopened tile object")
                .as_ref(),
            cropped_bytes.as_ref(),
        );
    }

    #[test]
    fn rendering_a_published_snapshot_is_independent_of_later_document_edits() {
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        append_stroke(&mut session);
        let published = session.render_snapshot();
        let published_pixels =
            HanaCreateSession::render_snapshot_standard_paint_tile_rgba16(&published, 0.0, 0.0, 64, 64, 1.0)
                .expect("render published revision");
        assert!(
            published_pixels.as_chunks::<8>().0.iter().any(|pixel| { u16::from_le_bytes([pixel[6], pixel[7]]) > 0 })
        );

        let mut remove = Transaction::new();
        remove.push(Edit::RemovePaintOperation { id: LayerId::from_bytes([8; 16]), index: 0 });
        session.apply(remove).expect("remove current operation");
        let current_pixels =
            session.render_standard_paint_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render current revision");
        assert!(
            current_pixels.as_chunks::<8>().0.iter().all(|pixel| { u16::from_le_bytes([pixel[6], pixel[7]]) == 0 })
        );

        let rendered_again =
            HanaCreateSession::render_snapshot_standard_paint_tile_rgba16(&published, 0.0, 0.0, 64, 64, 1.0)
                .expect("render retained published revision");
        assert_eq!(rendered_again, published_pixels);
    }

    #[test]
    fn tile_cache_keeps_unaffected_tiles_when_a_distant_stroke_is_added() {
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        append_stroke(&mut session);
        session
            .update_memory(DeviceMemory {
                total_system_bytes: 2 << 30,
                available_system_bytes: 1 << 30,
                gpu_memory_cap_bytes: Some(256 << 20),
            })
            .expect("initial memory sample");

        let near_before = session
            .render_standard_paint_tile_cached(0.0, 0.0, 32, 32, 1.0, TilePriority::Visible)
            .expect("render near tile");
        let far_before = session
            .render_standard_paint_tile_cached(32.0, 32.0, 32, 32, 1.0, TilePriority::Visible)
            .expect("render far tile before edit");

        append_stroke_at(&mut session, 56, 56);

        let near_after = session
            .render_standard_paint_tile_cached(0.0, 0.0, 32, 32, 1.0, TilePriority::Visible)
            .expect("reuse unaffected near tile");
        let far_after = session
            .render_standard_paint_tile_cached(32.0, 32.0, 32, 32, 1.0, TilePriority::Visible)
            .expect("rerender affected far tile");

        assert!(Arc::ptr_eq(&near_before, &near_after));
        assert!(!Arc::ptr_eq(&far_before, &far_after));
        assert_ne!(&*far_before, &*far_after);
    }

    #[test]
    fn decoded_tile_cache_owns_real_bytes_and_releases_them_on_pressure_eviction() {
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        append_stroke(&mut session);
        session
            .update_memory(DeviceMemory {
                total_system_bytes: 2 << 30,
                available_system_bytes: 1 << 30,
                gpu_memory_cap_bytes: Some(256 << 20),
            })
            .expect("initial memory sample");

        let first = session
            .render_standard_paint_tile_cached(0.0, 0.0, 64, 64, 1.0, TilePriority::Visible)
            .expect("render and cache tile");
        let second = session
            .render_standard_paint_tile_cached(0.0, 0.0, 64, 64, 1.0, TilePriority::Visible)
            .expect("reuse decoded tile");
        assert!(Arc::ptr_eq(&first, &second));
        for index in 1..500 {
            session
                .render_standard_paint_tile_cached(index as f64 * 64.0, 0.0, 64, 64, 1.0, TilePriority::Visible)
                .expect("fill decoded tile cache");
        }
        let before_pressure = session.decoded_tile_cache_stats();
        assert_eq!(before_pressure, (500, 500 * 64 * 64 * 8));

        session
            .update_memory(DeviceMemory {
                total_system_bytes: 2 << 30,
                available_system_bytes: 100 << 20,
                gpu_memory_cap_bytes: Some(128 << 20),
            })
            .expect("pressure sample");
        let after_pressure = session.decoded_tile_cache_stats();
        assert!(after_pressure.0 < before_pressure.0);
        assert!(after_pressure.1 < before_pressure.1);

        session.trim_memory();
        assert_eq!(session.decoded_tile_cache_stats(), (0, 0));

        let rendered_after_eviction = session
            .render_standard_paint_tile_cached(0.0, 0.0, 64, 64, 1.0, TilePriority::Visible)
            .expect("render after eviction");
        assert_eq!(&*rendered_after_eviction, &*first);
    }

    #[test]
    fn restore_creates_a_new_history_revision_instead_of_rewinding() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("history.hanacreate");
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        append_stroke(&mut session);
        let first = session.save_sqlite(&path, 1_000, Some("Initial")).expect("save first");

        let mut edit = Transaction::new();
        edit.push(Edit::SetOpacity {
            id: LayerId::from_bytes([8; 16]),
            opacity: Opacity::from_basis_points(5_000).expect("opacity"),
        });
        session.apply(edit).expect("change opacity");
        session.save_sqlite(&path, 2_000, Some("Dimmed")).expect("save second");
        assert_eq!(HanaCreateSession::history(&path).expect("history").len(), 2);

        let restored =
            session.restore_sqlite_revision(&path, first.revision_id, 3_000).expect("restore historical version");
        assert_eq!(restored.revision_id, 3);
        assert_eq!(session.document().revision, 3);
        assert_eq!(session.document().layers[0].opacity, Opacity::from_basis_points(10_000).expect("full opacity"));
        let history = HanaCreateSession::history(&path).expect("history after restore");
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].label.as_deref(), Some("Restored version"));
        assert_eq!(history[0].parent_id, Some(2));

        let summaries = HanaCreateSession::history_summaries(&path).expect("lightweight history");
        assert_eq!(summaries.len(), 3);
        assert_eq!(summaries[0].id, 3);
        assert_eq!(summaries[0].document_revision, 3);
        assert_eq!(summaries[0].label.as_deref(), Some("Restored version"));
    }

    #[test]
    fn session_exposes_undo_redo_without_mutating_published_snapshots() {
        let mut session = HanaCreateSession::new(document()).expect("new native session");
        let published = session.render_snapshot();
        let mut edit = Transaction::new();
        edit.push(Edit::SetBlendMode { id: LayerId::from_bytes([8; 16]), blend_mode: BlendMode::Multiply });
        session.apply(edit).expect("apply blend mode");
        assert_eq!(published.document.layers[0].blend_mode, BlendMode::Normal);
        assert!(session.can_undo());
        session.undo().expect("undo");
        assert_eq!(session.document().layers[0].blend_mode, BlendMode::Normal);
        assert!(session.can_redo());
        session.redo().expect("redo");
        assert_eq!(session.document().layers[0].blend_mode, BlendMode::Multiply);
    }
}
