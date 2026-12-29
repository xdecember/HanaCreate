//! UniFFI boundary for the HanaCreate Standard Paint session.
//!
//! The platform UI owns one session per open artwork. It stays side-by-side for now: the legacy
//! CanvasSession still draws and saves, so canvas, plugin, export and gallery features keep the
//! path they use.

use hanacreate_document::{
    AffineTransform, BlendMode, BrushId, BrushInput, BrushNode, BrushNodeId, BrushNodeKind, BrushProgram, CanvasExtent,
    CanvasUnit, ColorProfile, Document, DocumentId, Fixed, Layer, LayerId, LinearRgba16, Rational, StampShape,
    StrokeSample,
};
use hanacreate_renderer::{DeviceMemory, TilePriority};
use hanacreate_session::{
    CropRect, HanaCreateSession, InputQueueError, PendingInput, StrokeId, StrokeInputSender, StrokeTemplate,
};
use hanacreate_storage::{RecoveryConfidence, RecoveryIssue};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const NATIVE_LAYER_ID: LayerId = LayerId::from_bytes([0x48; 16]);

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum NativeSessionBridgeError {
    #[error("{reason}")]
    Failure { reason: String },
}

impl NativeSessionBridgeError {
    fn failure(error: impl std::fmt::Display) -> Self {
        Self::Failure { reason: error.to_string() }
    }
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct NativePenSample {
    /// Canvas-space logical coordinate, in logical units rather than output pixels.
    pub x: f64,
    pub y: f64,
    /// Normalized pressure, clamped to 0..1.
    pub pressure: f64,
    /// Normalized tilt axes, clamped to -1..1.
    pub tilt_x: f64,
    pub tilt_y: f64,
    /// Pen azimuth in degrees clockwise from the positive x axis.
    pub azimuth_degrees: f64,
    /// Monotonic nanoseconds in the platform input clock domain.
    pub timestamp_ns: u64,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct NativeBrushSettings {
    pub brush_id: u64,
    pub brush_version: u32,
    pub diameter: f64,
    pub red: u16,
    pub green: u16,
    pub blue: u16,
    pub alpha: u16,
    /// Stable BlendMode code from hanacreate-document::BlendMode.
    pub blend_mode: u8,
    pub deterministic_seed: u64,
}

#[derive(uniffi::Enum, Clone, Debug)]
pub enum NativeRecoveryConfidence {
    Complete,
    PendingEdits,
    NoCheckpoint,
    Unrecoverable,
}

#[derive(uniffi::Enum, Clone, Debug)]
pub enum NativeRecoveryIssueKind {
    MissingDependency,
    CorruptObject,
    InvalidOwnership,
    DamagedDatabase,
    StorageUnavailable,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct NativeRecoveryReport {
    pub confidence: NativeRecoveryConfidence,
    pub checkpoint_revision: Option<u64>,
    pub verified_objects: u64,
    pub verified_object_bytes: u64,
    pub pending_transactions: u64,
    pub oldest_pending_revision: Option<u64>,
    pub newest_pending_revision: Option<u64>,
    pub issue: Option<NativeRecoveryIssueKind>,
    pub issue_description: Option<String>,
}

#[derive(uniffi::Record, Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeCanvasSize {
    pub width: u32,
    pub height: u32,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct NativeHistoryEntry {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub document_revision: u64,
    pub saved_at_unix_ms: u64,
    pub label: Option<String>,
    pub object_bytes: u64,
}

struct InputIngress {
    pending: Option<PendingInput>,
}

/// Side-by-side, independently persisted Standard Paint session exposed through UniFFI.
///
/// Stylus submissions use a separate bounded input endpoint and never acquire the session mutex.
/// process_pending_input, render and persistence are explicit worker-side operations.
#[derive(uniffi::Object)]
pub struct NativeStandardPaintSession {
    path: PathBuf,
    inner: Mutex<HanaCreateSession>,
    save_gate: Mutex<()>,
    input: Mutex<StrokeInputSender>,
    ingress: Mutex<InputIngress>,
}

impl NativeStandardPaintSession {
    fn from_session(path: PathBuf, session: HanaCreateSession) -> Arc<Self> {
        let input = session.input_sender();
        Arc::new(Self {
            path,
            inner: Mutex::new(session),
            save_gate: Mutex::new(()),
            input: Mutex::new(input),
            ingress: Mutex::new(InputIngress { pending: None }),
        })
    }

    fn lock_session(&self) -> Result<std::sync::MutexGuard<'_, HanaCreateSession>, NativeSessionBridgeError> {
        self.inner.lock().map_err(|_| NativeSessionBridgeError::failure("native session lock is poisoned"))
    }

    /// Retries the previous unsent suffix before any later command is allowed into the engine.
    fn flush_pending(
        &self,
        ingress: &mut InputIngress,
        input: &StrokeInputSender,
    ) -> Result<bool, NativeSessionBridgeError> {
        let Some(pending) = ingress.pending.take() else {
            return Ok(true);
        };
        match input.retry(pending) {
            Ok(()) => Ok(true),
            Err(InputQueueError::Full(pending)) => {
                ingress.pending = Some(pending);
                Ok(false)
            }
            Err(InputQueueError::Closed(_)) => {
                Err(NativeSessionBridgeError::failure("native input receiver is closed"))
            }
        }
    }

    fn enqueue_command(
        &self,
        ingress: &mut InputIngress,
        input: &StrokeInputSender,
        command: impl FnOnce(&StrokeInputSender) -> Result<(), InputQueueError>,
    ) -> Result<bool, NativeSessionBridgeError> {
        // False means an older retry suffix still owns the queue. The new command was not
        // accepted and the caller must retain it. A newly-full command is retained here and
        // acknowledged so the caller does not submit it twice.
        if !self.flush_pending(ingress, input)? {
            return Ok(false);
        }
        match command(input) {
            Ok(()) => Ok(true),
            Err(InputQueueError::Full(pending)) => {
                ingress.pending = Some(pending);
                Ok(true)
            }
            Err(InputQueueError::Closed(_)) => {
                Err(NativeSessionBridgeError::failure("native input receiver is closed"))
            }
        }
    }

    fn drain_all_input(
        &self,
        ingress: &mut InputIngress,
        input: &StrokeInputSender,
    ) -> Result<(), NativeSessionBridgeError> {
        loop {
            self.lock_session()?.process_input().map_err(NativeSessionBridgeError::failure)?;
            if ingress.pending.is_none() {
                return Ok(());
            }
            let _ = self.flush_pending(ingress, input)?;
        }
    }
}

impl NativeStandardPaintSession {
    /// Inspects durable recovery before enabling an editable UI. Pending or damaged documents
    /// must be presented to the user as recovery states, not as fully recovered artwork.
    pub fn inspect_recovery(path: String) -> Result<NativeRecoveryReport, NativeSessionBridgeError> {
        let report = HanaCreateSession::inspect_recovery(&path).map_err(NativeSessionBridgeError::failure)?;
        let (issue, issue_description) = match report.issue {
            Some(RecoveryIssue::MissingDependency(id)) => {
                (Some(NativeRecoveryIssueKind::MissingDependency), Some(format!("Missing content object {id:?}")))
            }
            Some(RecoveryIssue::CorruptObject(id)) => (
                Some(NativeRecoveryIssueKind::CorruptObject),
                Some(format!("Content object {id:?} failed SHA-256 verification")),
            ),
            Some(RecoveryIssue::InvalidOwnership(reason)) => {
                (Some(NativeRecoveryIssueKind::InvalidOwnership), Some(reason))
            }
            Some(RecoveryIssue::DamagedDatabase(reason)) => {
                (Some(NativeRecoveryIssueKind::DamagedDatabase), Some(reason))
            }
            Some(RecoveryIssue::StorageUnavailable(reason)) => {
                (Some(NativeRecoveryIssueKind::StorageUnavailable), Some(reason))
            }
            None => (None, None),
        };
        let confidence = match report.confidence {
            RecoveryConfidence::Complete => NativeRecoveryConfidence::Complete,
            RecoveryConfidence::PendingEdits => NativeRecoveryConfidence::PendingEdits,
            RecoveryConfidence::NoCheckpoint => NativeRecoveryConfidence::NoCheckpoint,
            RecoveryConfidence::Unrecoverable => NativeRecoveryConfidence::Unrecoverable,
        };
        Ok(NativeRecoveryReport {
            confidence,
            checkpoint_revision: report.checkpoint_revision,
            verified_objects: report.verified_objects,
            verified_object_bytes: report.verified_object_bytes,
            pending_transactions: report.pending_transactions,
            oldest_pending_revision: report.oldest_pending_revision,
            newest_pending_revision: report.newest_pending_revision,
            issue,
            issue_description,
        })
    }
}

/// Inspects a saved Standard Paint document before the UI enables editing.
#[uniffi::export]
pub fn inspect_standard_paint_recovery(path: String) -> Result<NativeRecoveryReport, NativeSessionBridgeError> {
    NativeStandardPaintSession::inspect_recovery(path)
}

#[uniffi::export]
impl NativeStandardPaintSession {
    /// Creates an independent Standard Paint document in the given SQLite file.
    #[uniffi::constructor]
    pub fn create(
        path: String,
        width: u32,
        height: u32,
        dpi: u32,
        title: String,
    ) -> Result<Arc<Self>, NativeSessionBridgeError> {
        if width == 0 || height == 0 || dpi == 0 {
            return Err(NativeSessionBridgeError::failure("canvas width, height and DPI must be positive"));
        }
        let extent = CanvasExtent::new(
            Rational::new(u64::from(width), 1).map_err(NativeSessionBridgeError::failure)?,
            Rational::new(u64::from(height), 1).map_err(NativeSessionBridgeError::failure)?,
            CanvasUnit::Pixel,
            Rational::new(u64::from(dpi), 1).map_err(NativeSessionBridgeError::failure)?,
        )
        .map_err(NativeSessionBridgeError::failure)?;
        let document = Document {
            id: DocumentId::from_bytes(unique_document_id()),
            title,
            extent,
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![Layer::standard(NATIVE_LAYER_ID, "Standard")],
        };
        let mut session = HanaCreateSession::new(document).map_err(NativeSessionBridgeError::failure)?;
        // A durable checkpoint must exist before the input actor accepts samples. Otherwise a
        // newly created session has no journal path and accepted strokes exist only in memory.
        session.save_sqlite(&path, now_unix_ms()?, None).map_err(NativeSessionBridgeError::failure)?;
        Ok(Self::from_session(PathBuf::from(path), session))
    }

    /// Opens the latest committed revision and finishes durably journaled strokes interrupted by
    /// process death. Android pointer state cannot resume after a process restart, so each recovered
    /// stroke is committed as an ordinary undoable document transaction before the session is exposed.
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>, NativeSessionBridgeError> {
        let mut session = HanaCreateSession::open_sqlite(&path).map_err(NativeSessionBridgeError::failure)?;
        let interrupted = session.render_snapshot().active_strokes;
        if !interrupted.is_empty() {
            let input = session.input_sender();
            for stroke in interrupted {
                input.end_stroke(stroke.id).map_err(NativeSessionBridgeError::failure)?;
                session.process_input().map_err(NativeSessionBridgeError::failure)?;
            }
        }
        Ok(Self::from_session(PathBuf::from(path), session))
    }

    /// Non-blocking input ingress. False means the caller must retry this exact begin before
    /// submitting any later sample or end command.
    pub fn begin_stroke(
        &self,
        stroke_id: u64,
        brush: NativeBrushSettings,
        first_sample: NativePenSample,
    ) -> Result<bool, NativeSessionBridgeError> {
        let brush = brush_template(brush)?;
        let sample = convert_sample(first_sample)?;
        let id = stroke_id_from_u64(stroke_id);
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        self.enqueue_command(&mut ingress, &input, |input| input.begin_stroke(id, NATIVE_LAYER_ID, brush, sample))
    }

    /// Appends an ordered sample batch without taking the document/session mutex.
    ///
    /// Returns the number of samples accepted by this bridge. Samples held in its retry suffix
    /// count as accepted here; a zero return means the bridge could not accept any new samples.
    pub fn append_samples(
        &self,
        stroke_id: u64,
        samples: Vec<NativePenSample>,
    ) -> Result<u32, NativeSessionBridgeError> {
        self.append_samples_with_sequence(stroke_id, None, samples)
    }

    /// Appends a sample batch with a per-stroke sequence watermark. The first sample passed to
    /// begin_stroke is sequence zero; later batches must continue at the next sequence.
    /// Returns the accepted sample count, including any suffix retained for ordered retry.
    pub fn append_sequenced_samples(
        &self,
        stroke_id: u64,
        first_sequence: u64,
        samples: Vec<NativePenSample>,
    ) -> Result<u32, NativeSessionBridgeError> {
        self.append_samples_with_sequence(stroke_id, Some(first_sequence), samples)
    }

    fn append_samples_with_sequence(
        &self,
        stroke_id: u64,
        first_sequence: Option<u64>,
        samples: Vec<NativePenSample>,
    ) -> Result<u32, NativeSessionBridgeError> {
        if samples.len() > 4_096 {
            return Err(NativeSessionBridgeError::failure("sample batch exceeds 4096 points"));
        }
        let samples = samples.into_iter().map(convert_sample).collect::<Result<Vec<_>, _>>()?;
        if samples.is_empty() {
            return Ok(0);
        }
        let count = u32::try_from(samples.len())
            .map_err(|_| NativeSessionBridgeError::failure("sample batch exceeds the Kotlin bridge limit"))?;
        let id = stroke_id_from_u64(stroke_id);
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        if !self.flush_pending(&mut ingress, &input)? {
            return Ok(0);
        }
        let result = match first_sequence {
            Some(sequence) => input.append_sequenced_samples(id, sequence, samples),
            None => input.append_samples(id, samples),
        };
        match result {
            Ok(()) => Ok(count),
            Err(InputQueueError::Full(pending)) => {
                ingress.pending = Some(pending);
                Ok(count)
            }
            Err(InputQueueError::Closed(_)) => {
                Err(NativeSessionBridgeError::failure("native input receiver is closed"))
            }
        }
    }

    /// Non-blocking end. False means retry this exact end after the pending input suffix drains.
    pub fn end_stroke(&self, stroke_id: u64) -> Result<bool, NativeSessionBridgeError> {
        let id = stroke_id_from_u64(stroke_id);
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        self.enqueue_command(&mut ingress, &input, |input| input.end_stroke(id))
    }

    /// Non-blocking cancel. False means retry the cancel before submitting another stroke.
    pub fn cancel_stroke(&self, stroke_id: u64) -> Result<bool, NativeSessionBridgeError> {
        let id = stroke_id_from_u64(stroke_id);
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        self.enqueue_command(&mut ingress, &input, |input| input.cancel_stroke(id))
    }

    /// Explicitly acknowledges the semantic error from the rejected command at the actor queue
    /// head. Later samples remain blocked until the platform handles the error and calls this.
    pub fn discard_rejected_input(&self) -> Result<bool, NativeSessionBridgeError> {
        self.lock_session().map(|mut session| session.discard_rejected_input())
    }

    /// Worker-side queue drain; safe to call from Dispatchers.IO, never from the Android input callback.
    pub fn process_pending_input(&self, max_commands: u32) -> Result<u32, NativeSessionBridgeError> {
        let mut session = self.lock_session()?;
        let processed = session
            .process_input_with_limit(usize::try_from(max_commands).unwrap_or(usize::MAX))
            .map_err(NativeSessionBridgeError::failure)?;
        drop(session);
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        let _ = self.flush_pending(&mut ingress, &input)?;
        u32::try_from(processed).map_err(NativeSessionBridgeError::failure)
    }

    /// Crops the native HanaCreate document. Input is drained first so the crop cannot overtake
    /// accepted stylus samples. The crop is one undoable document transaction.
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Result<(), NativeSessionBridgeError> {
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        self.drain_all_input(&mut ingress, &input)?;
        self.lock_session()?.crop(CropRect { x, y, width, height }).map_err(NativeSessionBridgeError::failure)
    }

    pub fn undo(&self) -> Result<(), NativeSessionBridgeError> {
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        self.drain_all_input(&mut ingress, &input)?;
        self.lock_session()?.undo().map_err(NativeSessionBridgeError::failure)
    }

    pub fn redo(&self) -> Result<(), NativeSessionBridgeError> {
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        self.drain_all_input(&mut ingress, &input)?;
        self.lock_session()?.redo().map_err(NativeSessionBridgeError::failure)
    }

    pub fn can_undo(&self) -> Result<bool, NativeSessionBridgeError> {
        Ok(self.lock_session()?.can_undo())
    }

    pub fn can_redo(&self) -> Result<bool, NativeSessionBridgeError> {
        Ok(self.lock_session()?.can_redo())
    }

    pub fn save(&self, label: Option<String>, saved_at_unix_ms: u64) -> Result<i64, NativeSessionBridgeError> {
        let timestamp = if saved_at_unix_ms == 0 { now_unix_ms()? } else { saved_at_unix_ms };
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        // Stop input only while queued commands are drained and the immutable snapshot is taken.
        // Slow SQLite writes happen after releasing all input and document locks.
        let snapshot = {
            let mut ingress =
                self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
            let input =
                self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
            self.drain_all_input(&mut ingress, &input)?;
            self.lock_session()?.render_snapshot()
        };
        let report = HanaCreateSession::save_snapshot_sqlite(&self.path, &snapshot, timestamp, label.as_deref())
            .map_err(NativeSessionBridgeError::failure)?;
        Ok(report.revision_id)
    }

    /// Releases decoded tiles on an explicit low-memory callback while retaining the latest budget.
    pub fn trim_memory(&self) -> Result<(), NativeSessionBridgeError> {
        self.lock_session()?.trim_memory();
        Ok(())
    }

    /// Updates this document session's decoded-tile cache from a platform memory sample.
    pub fn update_memory(
        &self,
        total_system_bytes: u64,
        available_system_bytes: u64,
        gpu_memory_cap_bytes: Option<u64>,
    ) -> Result<(), NativeSessionBridgeError> {
        self.lock_session()?
            .update_memory(DeviceMemory { total_system_bytes, available_system_bytes, gpu_memory_cap_bytes })
            .map(|_| ())
            .map_err(NativeSessionBridgeError::failure)
    }

    /// Renders a bounded tile of the current Standard Paint layer as little-endian linear RGBA16.
    pub fn render_tile_rgba16(
        &self,
        origin_x: f64,
        origin_y: f64,
        width: u32,
        height: u32,
        pixels_per_logical_unit: f64,
    ) -> Result<Vec<u8>, NativeSessionBridgeError> {
        if width == 0
            || height == 0
            || u64::from(width) * u64::from(height) > 1_048_576
            || !origin_x.is_finite()
            || !origin_y.is_finite()
            || !pixels_per_logical_unit.is_finite()
            || pixels_per_logical_unit <= 0.0
        {
            return Err(NativeSessionBridgeError::failure("render tile dimensions, origin or scale are invalid"));
        }
        // The session owns this cache, so the manager and the decoded Arc must change atomically.
        // Cache hits avoid rendering; misses render a bounded preview tile and cache it only when
        // the platform's current CPU budget admits the actual byte buffer.
        self.lock_session()?
            .render_standard_paint_tile_cached(
                origin_x,
                origin_y,
                width,
                height,
                pixels_per_logical_unit,
                TilePriority::Visible,
            )
            .map(|bytes| bytes.to_vec())
            .map_err(NativeSessionBridgeError::failure)
    }

    pub fn recovery_report(&self) -> Result<NativeRecoveryReport, NativeSessionBridgeError> {
        Self::inspect_recovery(self.path.to_string_lossy().into_owned())
    }

    pub fn history(&self) -> Result<Vec<NativeHistoryEntry>, NativeSessionBridgeError> {
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        let rows = HanaCreateSession::history_summaries(&self.path).map_err(NativeSessionBridgeError::failure)?;
        Ok(rows
            .into_iter()
            .map(|row| NativeHistoryEntry {
                id: row.id,
                parent_id: row.parent_id,
                document_revision: row.document_revision,
                saved_at_unix_ms: row.saved_at_unix_ms,
                label: row.label,
                object_bytes: row.object_bytes,
            })
            .collect())
    }

    pub fn rename_revision(&self, revision_id: i64, label: Option<String>) -> Result<(), NativeSessionBridgeError> {
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        HanaCreateSession::rename_revision(&self.path, revision_id, label.as_deref())
            .map_err(NativeSessionBridgeError::failure)
    }

    pub fn delete_revision(&self, revision_id: i64) -> Result<(), NativeSessionBridgeError> {
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        HanaCreateSession::delete_revision(&self.path, revision_id).map_err(NativeSessionBridgeError::failure)
    }

    /// Restores as a new revision. The current session is rebuilt from the selected snapshot;
    /// queued, uncommitted input is intentionally discarded at this history boundary.
    pub fn restore_revision(&self, revision_id: i64, saved_at_unix_ms: u64) -> Result<i64, NativeSessionBridgeError> {
        let timestamp = if saved_at_unix_ms == 0 { now_unix_ms()? } else { saved_at_unix_ms };
        let _save = self.save_gate.lock().map_err(|_| NativeSessionBridgeError::failure("save gate is poisoned"))?;
        let mut ingress =
            self.ingress.lock().map_err(|_| NativeSessionBridgeError::failure("input queue lock is poisoned"))?;
        let mut input =
            self.input.lock().map_err(|_| NativeSessionBridgeError::failure("input sender lock is poisoned"))?;
        let mut session = self.lock_session()?;
        let report = session
            .restore_sqlite_revision(&self.path, revision_id, timestamp)
            .map_err(NativeSessionBridgeError::failure)?;
        *input = session.input_sender();
        ingress.pending = None;
        Ok(report.revision_id)
    }

    /// Returns the persisted document's backing pixel dimensions.
    pub fn canvas_size(&self) -> Result<NativeCanvasSize, NativeSessionBridgeError> {
        let session = self.lock_session()?;
        let (width, height) = session.document().extent.pixel_size().map_err(NativeSessionBridgeError::failure)?;
        Ok(NativeCanvasSize { width, height })
    }

    pub fn document_revision(&self) -> Result<u64, NativeSessionBridgeError> {
        Ok(self.lock_session()?.document().revision)
    }
}

fn brush_template(settings: NativeBrushSettings) -> Result<StrokeTemplate, NativeSessionBridgeError> {
    if settings.brush_version == 0 || !settings.diameter.is_finite() || settings.diameter <= 0.0 {
        return Err(NativeSessionBridgeError::failure("brush version and diameter must be positive"));
    }
    let blend_mode = BlendMode::from_code(settings.blend_mode)
        .ok_or_else(|| NativeSessionBridgeError::failure("unknown Standard Paint blend mode code"))?;
    let raw_diameter = (settings.diameter * Fixed::SCALE as f64).round();
    if !raw_diameter.is_finite() || raw_diameter < 1.0 || raw_diameter > i64::MAX as f64 {
        return Err(NativeSessionBridgeError::failure("brush diameter is outside the fixed-point range"));
    }
    let brush_id = BrushId::from_bytes(settings.brush_id.to_le_bytes().repeat(2).try_into().unwrap_or([0; 16]));
    Ok(StrokeTemplate {
        brush_id,
        brush_version: settings.brush_version,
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
        base_diameter: Fixed::from_raw(raw_diameter as i64),
        color: LinearRgba16 { red: settings.red, green: settings.green, blue: settings.blue, alpha: settings.alpha },
        blend_mode,
        deterministic_seed: settings.deterministic_seed,
        transform: AffineTransform::default(),
    })
}

fn convert_sample(sample: NativePenSample) -> Result<StrokeSample, NativeSessionBridgeError> {
    if !sample.x.is_finite()
        || !sample.y.is_finite()
        || !sample.pressure.is_finite()
        || !sample.tilt_x.is_finite()
        || !sample.tilt_y.is_finite()
        || !sample.azimuth_degrees.is_finite()
    {
        return Err(NativeSessionBridgeError::failure("pen sample contains a non-finite value"));
    }
    let to_fixed = |value: f64| -> Result<Fixed, NativeSessionBridgeError> {
        let raw = (value * Fixed::SCALE as f64).round();
        if raw < i64::MIN as f64 || raw > i64::MAX as f64 {
            return Err(NativeSessionBridgeError::failure("pen coordinate exceeds the fixed-point range"));
        }
        Ok(Fixed::from_raw(raw as i64))
    };
    Ok(StrokeSample {
        x: to_fixed(sample.x)?,
        y: to_fixed(sample.y)?,
        pressure: (sample.pressure.clamp(0.0, 1.0) * 65_535.0).round() as u16,
        tilt_x: (sample.tilt_x.clamp(-1.0, 1.0) * 32_767.0).round() as i16,
        tilt_y: (sample.tilt_y.clamp(-1.0, 1.0) * 32_767.0).round() as i16,
        azimuth: (sample.azimuth_degrees.rem_euclid(360.0) / 360.0 * 65_536.0).round() as u16,
        timestamp_ns: sample.timestamp_ns,
    })
}

fn stroke_id_from_u64(id: u64) -> StrokeId {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&id.to_le_bytes());
    StrokeId::from_bytes(bytes)
}

fn unique_document_id() -> [u8; 16] {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let timestamp =
        SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_nanos() as u64).unwrap_or(0);
    let sequence = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&timestamp.to_le_bytes());
    id[8..].copy_from_slice(&sequence.to_le_bytes());
    id
}

fn now_unix_ms() -> Result<u64, NativeSessionBridgeError> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).map_err(NativeSessionBridgeError::failure)?;
    u64::try_from(elapsed.as_millis()).map_err(NativeSessionBridgeError::failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_conversion_preserves_pressure_tilt_and_wrapping_azimuth() {
        let converted = convert_sample(NativePenSample {
            x: 12.5,
            y: -4.0,
            pressure: 0.75,
            tilt_x: -0.5,
            tilt_y: 0.25,
            azimuth_degrees: 450.0,
            timestamp_ns: 99,
        })
        .expect("convert sample");
        assert_eq!(converted.x, Fixed::from_raw(12_500_000));
        assert_eq!(converted.y, Fixed::from_raw(-4_000_000));
        assert_eq!(converted.pressure, 49_151);
        assert_eq!(converted.tilt_x, -16_384);
        assert_eq!(converted.tilt_y, 8_192);
        assert_eq!(converted.azimuth, 16_384);
        assert_eq!(converted.timestamp_ns, 99);
    }

    #[test]
    fn ffi_session_paints_saves_reopens_restores_and_accepts_new_strokes() {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "hanacreate-ffi-{}-{}.hanacreate",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let _ = std::fs::remove_file(&path);
        let path_text = path.to_string_lossy().into_owned();
        let session = NativeStandardPaintSession::create(path_text.clone(), 64, 64, 300, "FFI Standard Paint".into())
            .expect("create bridge session");
        let brush = NativeBrushSettings {
            brush_id: 7,
            brush_version: 1,
            diameter: 12.0,
            red: 65_535,
            green: 8_000,
            blue: 2_000,
            alpha: 65_535,
            blend_mode: BlendMode::Multiply.code(),
            deterministic_seed: 123,
        };
        let sample = |x: f64, timestamp_ns: u64| NativePenSample {
            x,
            y: 24.0,
            pressure: 0.75,
            tilt_x: -0.25,
            tilt_y: 0.5,
            azimuth_degrees: 45.0,
            timestamp_ns,
        };

        assert!(session.begin_stroke(1, brush.clone(), sample(12.0, 1)).expect("begin stroke"));
        assert_eq!(session.append_sequenced_samples(1, 1, vec![sample(20.0, 2)]).expect("append sequenced sample"), 1);
        assert!(session.end_stroke(1).expect("end stroke"));
        assert_eq!(session.canvas_size().expect("created canvas size"), NativeCanvasSize { width: 64, height: 64 });
        let first_revision = session.save(Some("First stroke".into()), 1_000).expect("save first revision");
        assert_eq!(first_revision, 2);
        assert_eq!(session.history().expect("first history").len(), 2);

        let rendered = session.render_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render current tile");
        assert_eq!(rendered.len(), 64 * 64 * 8);
        assert!(rendered.chunks_exact(8).any(|pixel| u16::from_le_bytes([pixel[6], pixel[7]]) > 0));

        let reopened = NativeStandardPaintSession::open(path_text.clone()).expect("reopen saved session");
        assert_eq!(reopened.canvas_size().expect("reopened canvas size"), NativeCanvasSize { width: 64, height: 64 });
        assert_eq!(reopened.document_revision().expect("document revision"), 1);
        assert_eq!(reopened.history().expect("reopened history")[0].label.as_deref(), Some("First stroke"));
        assert_eq!(reopened.render_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render reopened tile"), rendered,);

        assert!(reopened.begin_stroke(2, brush.clone(), sample(32.0, 3)).expect("begin second stroke"));
        assert!(reopened.end_stroke(2).expect("end second stroke"));
        let second_revision = reopened.save(Some("Second stroke".into()), 2_000).expect("save second revision");
        assert_eq!(second_revision, 3);
        assert_eq!(reopened.history().expect("three history rows").len(), 3);

        let restored = reopened.restore_revision(first_revision, 3_000).expect("restore first revision");
        assert_eq!(restored, 4);
        assert_eq!(reopened.document_revision().expect("restored document revision"), 3);
        assert_eq!(reopened.history().expect("four history rows").len(), 4);

        // Restore replaces the engine input channel. New stylus input must use the new sender.
        assert!(reopened.begin_stroke(3, brush, sample(40.0, 4)).expect("begin after restore"));
        assert!(reopened.end_stroke(3).expect("end after restore"));
        assert_eq!(reopened.save(Some("After restore".into()), 4_000).expect("save after restore"), 5);
        assert_eq!(reopened.history().expect("five history rows").len(), 5);

        drop(reopened);
        drop(session);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("hanacreate-wal"));
        let _ = std::fs::remove_file(path.with_extension("hanacreate-shm"));
    }

    #[test]
    fn opening_finishes_a_durably_journaled_interrupted_stroke() {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "hanacreate-ffi-recovery-{}-{}.hanacreate",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let _ = std::fs::remove_file(&path);
        let path_text = path.to_string_lossy().into_owned();
        let session = NativeStandardPaintSession::create(path_text.clone(), 64, 64, 300, "Interrupted stroke".into())
            .expect("create bridge session");
        let brush = NativeBrushSettings {
            brush_id: 7,
            brush_version: 1,
            diameter: 12.0,
            red: 65_535,
            green: 8_000,
            blue: 2_000,
            alpha: 65_535,
            blend_mode: BlendMode::Normal.code(),
            deterministic_seed: 123,
        };
        let sample = |x: f64, timestamp_ns: u64| NativePenSample {
            x,
            y: 24.0,
            pressure: 0.75,
            tilt_x: -0.25,
            tilt_y: 0.5,
            azimuth_degrees: 45.0,
            timestamp_ns,
        };
        assert!(session.begin_stroke(41, brush, sample(12.0, 1)).expect("begin interrupted stroke"));
        assert_eq!(
            session.append_sequenced_samples(41, 1, vec![sample(24.0, 2)]).expect("append interrupted sample"),
            1
        );
        assert_eq!(session.process_pending_input(64).expect("journal accepted stroke input"), 2);
        drop(session);

        let replayed = HanaCreateSession::open_sqlite(&path).expect("replay interrupted stroke journal");
        assert_eq!(replayed.render_snapshot().active_strokes.len(), 1);
        drop(replayed);

        let before_open = NativeStandardPaintSession::inspect_recovery(path_text.clone())
            .expect("inspect pending recovery before opening");
        assert!(matches!(before_open.confidence, NativeRecoveryConfidence::PendingEdits));
        assert_eq!(before_open.pending_transactions, 2);

        let reopened = NativeStandardPaintSession::open(path_text.clone()).expect("open and finish interrupted stroke");
        assert_eq!(reopened.document_revision().expect("recovered document revision"), 1);
        assert!(reopened.can_undo().expect("recovered stroke is undoable"));
        let rendered = reopened.render_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render recovered stroke");
        assert!(rendered.chunks_exact(8).any(|pixel| u16::from_le_bytes([pixel[6], pixel[7]]) > 0));

        // Simulate another process death after recovery but before a full checkpoint. The durable
        // StrokeEnd journal record must make the next open idempotent instead of duplicating it.
        drop(reopened);
        let reopened = NativeStandardPaintSession::open(path_text.clone()).expect("reopen completed journal recovery");
        assert_eq!(reopened.document_revision().expect("idempotent recovered revision"), 1);
        assert!(reopened.can_undo().expect("recovered stroke remains one undo step"));
        let reopened_pixels =
            reopened.render_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render idempotently recovered stroke");
        assert_eq!(reopened_pixels, rendered);
        reopened.undo().expect("undo recovered stroke");
        assert!(reopened.can_redo().expect("recovered stroke is redoable"));
        let undone = reopened.render_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render undone recovered stroke");
        assert!(undone.chunks_exact(8).all(|pixel| u16::from_le_bytes([pixel[6], pixel[7]]) == 0));
        reopened.redo().expect("redo recovered stroke");
        assert!(reopened.can_undo().expect("redone recovered stroke is undoable"));
        let redone = reopened.render_tile_rgba16(0.0, 0.0, 64, 64, 1.0).expect("render redone recovered stroke");
        assert!(redone.chunks_exact(8).any(|pixel| u16::from_le_bytes([pixel[6], pixel[7]]) > 0));
        assert!(
            reopened
                .begin_stroke(
                    42,
                    NativeBrushSettings {
                        brush_id: 7,
                        brush_version: 1,
                        diameter: 12.0,
                        red: 65_535,
                        green: 8_000,
                        blue: 2_000,
                        alpha: 65_535,
                        blend_mode: BlendMode::Normal.code(),
                        deterministic_seed: 124,
                    },
                    sample(36.0, 3)
                )
                .expect("new stroke after recovery")
        );
        assert!(reopened.end_stroke(42).expect("finish new stroke"));
        assert_eq!(reopened.save(Some("After recovery".into()), 2_000).expect("save recovered session"), 2);

        drop(reopened);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("hanacreate-wal"));
        let _ = std::fs::remove_file(path.with_extension("hanacreate-shm"));
    }

    #[test]
    fn brush_template_keeps_its_per_stroke_blend_mode() {
        let template = brush_template(NativeBrushSettings {
            brush_id: 7,
            brush_version: 1,
            diameter: 10.0,
            red: 65_535,
            green: 10_000,
            blue: 0,
            alpha: 65_535,
            blend_mode: BlendMode::Multiply.code(),
            deterministic_seed: 123,
        })
        .expect("brush settings");
        assert_eq!(template.blend_mode, BlendMode::Multiply);
        assert_eq!(template.base_diameter, Fixed::from_raw(10_000_000));
    }
}
