//! HanaCreate's document editing engine.
//!
//! This crate owns document mutations and transaction history. It has no GPU, storage-container,
//! Android, desktop, or UI dependencies. Rendering and persistence consume immutable document
//! state and content IDs through separate adapters.

use hanacreate_document::{
    BlendMode, CanvasExtent, ContentId, ContentObjectProvider, DigestAlgorithm, Document, DocumentError, HybridContent,
    Layer, LayerContent, LayerId, Opacity, OperationRef, PixelFormat, RasterContent, Rational, StandardPaintContent,
    StandardPaintOperation, StandardPaintOperationKind, TileCoord,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::{Arc, mpsc};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    InsertLayer { parent: Option<LayerId>, index: usize, layer: Layer },
    RemoveLayer { id: LayerId },
    SetVisibility { id: LayerId, visible: bool },
    SetOpacity { id: LayerId, opacity: Opacity },
    SetBlendMode { id: LayerId, blend_mode: BlendMode },
    AppendOperation { id: LayerId, operation: OperationRef },
    RemoveOperation { id: LayerId, index: usize },
    InsertOperation { id: LayerId, index: usize, operation: OperationRef },
    AppendPaintOperation { id: LayerId, operation: StandardPaintOperation },
    RemovePaintOperation { id: LayerId, index: usize },
    InsertPaintOperation { id: LayerId, index: usize, operation: StandardPaintOperation },
    SetTile { id: LayerId, coordinate: TileCoord, content: Option<ContentId> },
    SetMaskTile { id: LayerId, coordinate: TileCoord, content: Option<ContentId> },
    SetExtent { extent: CanvasExtent },
}

#[derive(Clone, Debug, Eq, PartialEq, Default, Serialize, Deserialize)]
pub struct Transaction {
    edits: Vec<Edit>,
}

/// The durable user intent represented by one journal entry. Undo and redo are commands, not
/// ordinary inverse edits. Stroke input is journaled as ordered begin/sample/end/cancel events so
/// a restart can reconstruct an unfinished stroke without publishing a partial document edit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum JournalCommand {
    Apply(Transaction),
    Undo(Transaction),
    Redo(Transaction),
    StrokeBegin {
        id: StrokeId,
        layer: LayerId,
        template: StrokeTemplate,
        first_sample: hanacreate_document::StrokeSample,
    },
    StrokeSamples {
        id: StrokeId,
        first_sequence: u64,
        samples: Vec<hanacreate_document::StrokeSample>,
    },
    StrokeEnd {
        id: StrokeId,
        transaction: Transaction,
    },
    StrokeCancel {
        id: StrokeId,
    },
}

impl JournalCommand {
    pub fn edits(&self) -> &[Edit] {
        match self {
            Self::Apply(transaction) | Self::Undo(transaction) | Self::Redo(transaction) => transaction.edits(),
            Self::StrokeEnd { transaction, .. } => transaction.edits(),
            Self::StrokeBegin { .. } | Self::StrokeSamples { .. } | Self::StrokeCancel { .. } => &[],
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, serde_json::Error> {
        #[derive(Serialize)]
        struct JournalRecord<'a> {
            version: u16,
            command: &'a JournalCommand,
        }
        serde_json::to_vec(&JournalRecord { version: 3, command: self })
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        struct JournalRecord {
            version: u16,
            command: JournalCommand,
        }
        let record: JournalRecord = serde_json::from_slice(bytes)?;
        if !matches!(record.version, 2..=3) {
            return Err(<serde_json::Error as serde::de::Error>::custom("unsupported journal command version"));
        }
        if record.version == 2
            && matches!(
                &record.command,
                Self::StrokeBegin { .. }
                    | Self::StrokeSamples { .. }
                    | Self::StrokeEnd { .. }
                    | Self::StrokeCancel { .. }
            )
        {
            return Err(<serde_json::Error as serde::de::Error>::custom(
                "active-stroke journal commands require version 3",
            ));
        }
        Ok(record.command)
    }
}

impl Transaction {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, edit: Edit) {
        self.edits.push(edit);
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    /// Deterministic, versioned journal representation of this transaction. Object payloads are
    /// encoded separately by the session so replay never depends on process-local addresses.
    pub fn encode_journal(&self) -> Result<Vec<u8>, serde_json::Error> {
        #[derive(Serialize)]
        struct JournalTransaction<'a> {
            version: u16,
            edits: &'a [Edit],
        }
        serde_json::to_vec(&JournalTransaction { version: 1, edits: &self.edits })
    }

    pub fn decode_journal(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        struct JournalTransaction {
            version: u16,
            edits: Vec<Edit>,
        }
        let journal: JournalTransaction = serde_json::from_slice(bytes)?;
        if journal.version != 1 {
            return Err(<serde_json::Error as serde::de::Error>::custom(
                "unsupported edit journal transaction version",
            ));
        }
        Ok(Self { edits: journal.edits })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EditError {
    Document(DocumentError),
    LayerNotFound(LayerId),
    ParentNotGroup(LayerId),
    IndexOutOfBounds { index: usize, length: usize },
    DuplicateLayerId(LayerId),
    WrongLayerContent(LayerId),
    OperationNotFound { layer: LayerId, index: usize },
    RollbackFailed,
    HistoryEmpty,
    StrokeAlreadyActive(StrokeId),
    StrokeNotActive(StrokeId),
    StrokeLayerNotStandard(LayerId),
    InvalidStrokeSamples(StrokeId),
    InputSequenceMismatch { stroke: StrokeId, expected: u64, received: u64 },
    InputSequenceExhausted(StrokeId),
    StrokeSampleLimitExceeded(StrokeId),
    InvalidStrokeTemplate(StrokeId),
    ObjectDigestMismatch(ContentId),
    MissingPaintPayload(ContentId),
    MissingContentObject(ContentId),
    UnsupportedContentDigest(ContentId),
    InvalidPaintPayload(ContentId),
    Serialization(String),
    InvalidCropRect,
    CropAllocationFailed(usize),
    CropUnsupportedContent(LayerId),
    JournalCommit(String),
    ObjectProvider(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(formatter, "document validation failed: {error}"),
            Self::LayerNotFound(id) => write!(formatter, "layer {id:?} was not found"),
            Self::ParentNotGroup(id) => write!(formatter, "parent layer {id:?} is not a group"),
            Self::IndexOutOfBounds { index, length } => {
                write!(formatter, "layer index {index} exceeds collection length {length}")
            }
            Self::DuplicateLayerId(id) => write!(formatter, "layer id {id:?} already exists"),
            Self::WrongLayerContent(id) => {
                write!(formatter, "layer {id:?} does not support this edit")
            }
            Self::OperationNotFound { layer, index } => {
                write!(formatter, "operation {index} was not found in layer {layer:?}")
            }
            Self::RollbackFailed => formatter.write_str("transaction rollback failed"),
            Self::HistoryEmpty => formatter.write_str("no transaction is available"),
            Self::StrokeAlreadyActive(id) => write!(formatter, "stroke {id:?} is already active"),
            Self::StrokeNotActive(id) => write!(formatter, "stroke {id:?} is not active"),
            Self::StrokeLayerNotStandard(id) => write!(formatter, "layer {id:?} is not a Standard Paint layer"),
            Self::InvalidStrokeSamples(id) => write!(formatter, "stroke {id:?} contains out-of-order samples"),
            Self::InputSequenceMismatch { stroke, expected, received } => {
                write!(formatter, "stroke {stroke:?} expected input sequence {expected}, received {received}")
            }
            Self::InputSequenceExhausted(id) => write!(formatter, "stroke {id:?} exhausted its input sequence space"),
            Self::StrokeSampleLimitExceeded(id) => write!(formatter, "stroke {id:?} exceeds the retained sample limit"),
            Self::InvalidStrokeTemplate(id) => write!(formatter, "stroke {id:?} has an invalid brush template"),
            Self::ObjectDigestMismatch(id) => write!(formatter, "object bytes do not match content ID {id:?}"),
            Self::MissingPaintPayload(id) => write!(formatter, "Standard Paint payload {id:?} is missing"),
            Self::MissingContentObject(id) => write!(formatter, "document content object {id:?} is missing"),
            Self::UnsupportedContentDigest(id) => {
                write!(formatter, "document content object {id:?} uses an unsupported digest algorithm")
            }
            Self::InvalidPaintPayload(id) => {
                write!(formatter, "Standard Paint payload {id:?} is invalid or unsupported")
            }
            Self::Serialization(message) => write!(formatter, "could not serialize Standard Paint payload: {message}"),
            Self::InvalidCropRect => formatter.write_str("crop rectangle is outside the document or has zero area"),
            Self::CropAllocationFailed(bytes) => write!(formatter, "could not allocate {bytes} bytes for a crop tile"),
            Self::CropUnsupportedContent(id) => write!(
                formatter,
                "layer {id:?} contains content that the current crop operation cannot transform losslessly"
            ),
            Self::JournalCommit(message) => write!(formatter, "could not durably journal stroke: {message}"),
            Self::ObjectProvider(message) => write!(formatter, "could not load document content object: {message}"),
        }
    }
}

impl std::error::Error for EditError {}

impl From<DocumentError> for EditError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

#[derive(Clone, Default)]
pub struct DocumentObjectStore {
    resident: BTreeMap<[u8; 32], Arc<[u8]>>,
    provider: Option<Arc<dyn ContentObjectProvider>>,
}

impl fmt::Debug for DocumentObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DocumentObjectStore")
            .field("resident_objects", &self.resident.len())
            .field("has_provider", &self.provider.is_some())
            .finish()
    }
}

impl DocumentObjectStore {
    fn from_map(resident: BTreeMap<[u8; 32], Arc<[u8]>>) -> Self {
        Self { resident, provider: None }
    }

    pub fn with_provider(provider: Arc<dyn ContentObjectProvider>) -> Self {
        Self { resident: BTreeMap::new(), provider: Some(provider) }
    }

    pub fn get_object(&self, id: ContentId) -> Result<Option<Arc<[u8]>>, EditError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(EditError::UnsupportedContentDigest(id));
        }
        if let Some(bytes) = self.resident.get(id.digest()) {
            return Ok(Some(Arc::clone(bytes)));
        }
        self.provider.as_ref().map_or(Ok(None), |provider| provider.load_object(id).map_err(EditError::ObjectProvider))
    }

    pub fn contains_object(&self, id: ContentId) -> Result<bool, EditError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(EditError::UnsupportedContentDigest(id));
        }
        if self.resident.contains_key(id.digest()) {
            return Ok(true);
        }
        self.provider
            .as_ref()
            .map_or(Ok(false), |provider| provider.contains_object(id).map_err(EditError::ObjectProvider))
    }

    pub fn object_len(&self, id: ContentId) -> Result<Option<u64>, EditError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(EditError::UnsupportedContentDigest(id));
        }
        if let Some(bytes) = self.resident.get(id.digest()) {
            return Ok(Some(u64::try_from(bytes.len()).unwrap_or(u64::MAX)));
        }
        self.provider.as_ref().map_or(Ok(None), |provider| provider.object_len(id).map_err(EditError::ObjectProvider))
    }

    pub fn write_object(&self, id: ContentId, output: &mut dyn std::io::Write) -> Result<Option<u64>, EditError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(EditError::UnsupportedContentDigest(id));
        }
        if let Some(bytes) = self.resident.get(id.digest()) {
            output.write_all(bytes).map_err(|error| EditError::ObjectProvider(error.to_string()))?;
            return Ok(Some(u64::try_from(bytes.len()).unwrap_or(u64::MAX)));
        }
        self.provider
            .as_ref()
            .map_or(Ok(None), |provider| provider.write_object(id, output).map_err(EditError::ObjectProvider))
    }

    fn is_lazy(&self) -> bool {
        self.provider.is_some()
    }

    fn insert(&mut self, digest: [u8; 32], bytes: Arc<[u8]>) {
        self.resident.entry(digest).or_insert(bytes);
    }

    fn remove(&mut self, digest: &[u8; 32]) -> Option<Arc<[u8]>> {
        self.resident.remove(digest)
    }

    /// Number of locally resident payloads; provider-backed objects are not materialized here.
    pub fn len(&self) -> usize {
        self.resident.len()
    }

    /// Whether this store has no locally resident payloads, regardless of provider ownership.
    pub fn is_empty(&self) -> bool {
        self.resident.is_empty()
    }
}

impl ContentObjectProvider for DocumentObjectStore {
    fn contains_object(&self, id: ContentId) -> Result<bool, String> {
        DocumentObjectStore::contains_object(self, id).map_err(|error| error.to_string())
    }

    fn object_len(&self, id: ContentId) -> Result<Option<u64>, String> {
        DocumentObjectStore::object_len(self, id).map_err(|error| error.to_string())
    }

    fn write_object(&self, id: ContentId, output: &mut dyn std::io::Write) -> Result<Option<u64>, String> {
        DocumentObjectStore::write_object(self, id, output).map_err(|error| error.to_string())
    }

    fn load_object(&self, id: ContentId) -> Result<Option<Arc<[u8]>>, String> {
        self.get_object(id).map_err(|error| error.to_string())
    }
}

fn validate_paint_payload_references(document: &Document, objects: &DocumentObjectStore) -> Result<(), EditError> {
    fn require_object(id: ContentId, objects: &DocumentObjectStore) -> Result<(), EditError> {
        if objects.contains_object(id)? { Ok(()) } else { Err(EditError::MissingContentObject(id)) }
    }

    fn visit(layers: &[Layer], objects: &DocumentObjectStore) -> Result<(), EditError> {
        for layer in layers {
            match &layer.content {
                LayerContent::StandardPaint(content) => {
                    for operation in &content.operations {
                        match &operation.kind {
                            hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } => {
                                if !objects.contains_object(*payload)? {
                                    return Err(EditError::MissingPaintPayload(*payload));
                                }
                            }
                            hanacreate_document::StandardPaintOperationKind::PixelEffect(effect) => {
                                require_object(effect.source_checkpoint, objects)?;
                                require_object(effect.output_checkpoint, objects)?;
                            }
                        }
                    }
                    for id in content.checkpoints.values() {
                        require_object(*id, objects)?;
                    }
                    for boundary in &content.rasterization_boundaries {
                        require_object(boundary.checkpoint, objects)?;
                    }
                }
                LayerContent::Group(group) => visit(&group.children, objects)?,
                _ => {}
            }
        }
        Ok(())
    }

    visit(&document.layers, objects)
}

fn validate_paint_payloads(document: &Document, objects: &DocumentObjectStore) -> Result<(), EditError> {
    fn require_object(id: ContentId, objects: &DocumentObjectStore) -> Result<Arc<[u8]>, EditError> {
        objects.get_object(id)?.ok_or(EditError::MissingContentObject(id))
    }

    fn visit(layers: &[Layer], objects: &DocumentObjectStore) -> Result<(), EditError> {
        for layer in layers {
            match &layer.content {
                LayerContent::StandardPaint(content) => {
                    for operation in &content.operations {
                        match &operation.kind {
                            hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } => {
                                if payload.algorithm() != DigestAlgorithm::Sha256 {
                                    return Err(EditError::UnsupportedContentDigest(*payload));
                                }
                                let bytes =
                                    objects.get_object(*payload)?.ok_or(EditError::MissingPaintPayload(*payload))?;
                                hanacreate_document::ProceduralStroke::decode_payload(&bytes)
                                    .map_err(|_| EditError::InvalidPaintPayload(*payload))?;
                            }
                            hanacreate_document::StandardPaintOperationKind::PixelEffect(effect) => {
                                require_object(effect.source_checkpoint, objects)?;
                                require_object(effect.output_checkpoint, objects)?;
                            }
                        }
                    }
                    for id in content.checkpoints.values() {
                        require_object(*id, objects)?;
                    }
                    for boundary in &content.rasterization_boundaries {
                        require_object(boundary.checkpoint, objects)?;
                    }
                }
                LayerContent::Group(group) => visit(&group.children, objects)?,
                _ => {}
            }
        }
        Ok(())
    }
    visit(&document.layers, objects)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct StrokeId([u8; 16]);

impl StrokeId {
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StrokeTemplate {
    pub brush_id: hanacreate_document::BrushId,
    pub brush_version: u32,
    pub program: hanacreate_document::BrushProgram,
    pub base_diameter: hanacreate_document::Fixed,
    pub color: hanacreate_document::LinearRgba16,
    pub blend_mode: hanacreate_document::BlendMode,
    pub deterministic_seed: u64,
    pub transform: hanacreate_document::AffineTransform,
}

#[derive(Clone, Debug)]
enum StrokeInputCommand {
    Begin { id: StrokeId, layer: LayerId, template: StrokeTemplate, first_sample: hanacreate_document::StrokeSample },
    Samples { id: StrokeId, first_sequence: Option<u64>, samples: Vec<hanacreate_document::StrokeSample> },
    End { id: StrokeId },
    Cancel { id: StrokeId },
}

pub const STROKE_INPUT_QUEUE_CAPACITY: usize = 256;
pub const MAX_STROKE_INPUT_BATCH_SAMPLES: usize = 1_024;

#[derive(Clone)]
pub struct StrokeInputSender {
    sender: mpsc::SyncSender<StrokeInputCommand>,
}

pub struct StrokeInputReceiver {
    receiver: mpsc::Receiver<StrokeInputCommand>,
    pending: VecDeque<StrokeInputCommand>,
}

/// Retryable suffix of input commands that could not enter the bounded queue yet.
#[must_use = "retry this input before sending later commands"]
#[derive(Debug)]
pub struct PendingInput {
    commands: VecDeque<StrokeInputCommand>,
}

impl PendingInput {
    pub fn command_count(&self) -> usize {
        self.commands.len()
    }

    pub fn sample_count(&self) -> usize {
        self.commands.iter().fold(0usize, |total, command| {
            total.saturating_add(match command {
                StrokeInputCommand::Samples { samples, .. } => samples.len(),
                _ => 0,
            })
        })
    }
}

impl StrokeInputReceiver {
    /// Number of commands retained for retry after the document actor rejected one.
    pub fn pending_commands(&self) -> usize {
        self.pending.len()
    }

    /// Explicitly acknowledges and discards the front command rejected by the document actor.
    ///
    /// Rejected commands otherwise remain ahead of later input so later samples cannot silently
    /// overtake them. The caller may discard only after handling the returned semantic error (for
    /// example, cancelling a stroke whose target layer was removed).
    pub fn discard_rejected_command(&mut self) -> bool {
        self.pending.pop_front().is_some()
    }
}

#[must_use = "queue pressure must be handled without dropping stylus input"]
#[derive(Debug)]
pub enum InputQueueError {
    Full(PendingInput),
    Closed(PendingInput),
}

impl std::fmt::Display for InputQueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Full(pending) => {
                write!(f, "document input queue is full ({} commands retained)", pending.command_count())
            }
            Self::Closed(pending) => {
                write!(f, "document input queue is closed ({} commands retained)", pending.command_count())
            }
        }
    }
}
impl std::error::Error for InputQueueError {}

/// Creates a bounded, non-blocking input channel. Queue pressure is explicit: the sender receives
/// the unsent commands and must retry them before sending later input. No sample is silently lost.
pub fn stroke_input_channel() -> (StrokeInputSender, StrokeInputReceiver) {
    stroke_input_channel_with_capacity(NonZeroUsize::new(STROKE_INPUT_QUEUE_CAPACITY).unwrap_or(NonZeroUsize::MIN))
}

pub fn stroke_input_channel_with_capacity(capacity: NonZeroUsize) -> (StrokeInputSender, StrokeInputReceiver) {
    let (sender, receiver) = mpsc::sync_channel(capacity.get());
    (StrokeInputSender { sender }, StrokeInputReceiver { receiver, pending: VecDeque::new() })
}

impl StrokeInputSender {
    fn enqueue(&self, command: StrokeInputCommand) -> Result<(), InputQueueError> {
        match self.sender.try_send(command) {
            Ok(()) => Ok(()),
            Err(error) => {
                let closed = matches!(error, mpsc::TrySendError::Disconnected(_));
                let command = match error {
                    mpsc::TrySendError::Full(command) | mpsc::TrySendError::Disconnected(command) => command,
                };
                let mut commands = VecDeque::new();
                commands.push_back(command);
                let pending = PendingInput { commands };
                if closed { Err(InputQueueError::Closed(pending)) } else { Err(InputQueueError::Full(pending)) }
            }
        }
    }

    /// Retries the exact unsent suffix. If the queue fills again, the returned value contains
    /// every command that remains unsent, in original order.
    pub fn retry(&self, mut pending: PendingInput) -> Result<(), InputQueueError> {
        while let Some(command) = pending.commands.pop_front() {
            match self.sender.try_send(command) {
                Ok(()) => {}
                Err(error) => {
                    let closed = matches!(error, mpsc::TrySendError::Disconnected(_));
                    let command = match error {
                        mpsc::TrySendError::Full(command) | mpsc::TrySendError::Disconnected(command) => command,
                    };
                    pending.commands.push_front(command);
                    return if closed {
                        Err(InputQueueError::Closed(pending))
                    } else {
                        Err(InputQueueError::Full(pending))
                    };
                }
            }
        }
        Ok(())
    }

    pub fn begin_stroke(
        &self,
        id: StrokeId,
        layer: LayerId,
        template: StrokeTemplate,
        first_sample: hanacreate_document::StrokeSample,
    ) -> Result<(), InputQueueError> {
        self.enqueue(StrokeInputCommand::Begin { id, layer, template, first_sample })
    }

    pub fn append_samples(
        &self,
        id: StrokeId,
        samples: Vec<hanacreate_document::StrokeSample>,
    ) -> Result<(), InputQueueError> {
        if samples.is_empty() {
            return Ok(());
        }
        let mut chunks = samples.chunks(MAX_STROKE_INPUT_BATCH_SAMPLES).map(|chunk| StrokeInputCommand::Samples {
            id,
            first_sequence: None,
            samples: chunk.to_vec(),
        });
        let mut pending = VecDeque::new();
        for command in &mut chunks {
            match self.sender.try_send(command) {
                Ok(()) => {}
                Err(error) => {
                    let closed = matches!(error, mpsc::TrySendError::Disconnected(_));
                    let command = match error {
                        mpsc::TrySendError::Full(command) | mpsc::TrySendError::Disconnected(command) => command,
                    };
                    pending.push_back(command);
                    pending.extend(chunks);
                    let pending = PendingInput { commands: pending };
                    return if closed {
                        Err(InputQueueError::Closed(pending))
                    } else {
                        Err(InputQueueError::Full(pending))
                    };
                }
            }
        }
        Ok(())
    }

    /// Enqueues samples with an explicit per-stroke sequence. The first sample passed to
    /// begin_stroke is sequence 0; this method therefore normally starts at sequence 1.
    /// Gaps, duplicates and reordered batches are rejected by the document actor.
    pub fn append_sequenced_samples(
        &self,
        id: StrokeId,
        first_sequence: u64,
        samples: Vec<hanacreate_document::StrokeSample>,
    ) -> Result<(), InputQueueError> {
        if samples.is_empty() {
            return Ok(());
        }
        let mut next_sequence = first_sequence;
        let mut chunks = samples.chunks(MAX_STROKE_INPUT_BATCH_SAMPLES);
        while let Some(chunk) = chunks.next() {
            let command =
                StrokeInputCommand::Samples { id, first_sequence: Some(next_sequence), samples: chunk.to_vec() };
            match self.sender.try_send(command) {
                Ok(()) => {
                    next_sequence = next_sequence.saturating_add(chunk.len() as u64);
                }
                Err(error) => {
                    let closed = matches!(error, mpsc::TrySendError::Disconnected(_));
                    let command = match error {
                        mpsc::TrySendError::Full(command) | mpsc::TrySendError::Disconnected(command) => command,
                    };
                    let mut pending = VecDeque::from([command]);
                    next_sequence = next_sequence.saturating_add(chunk.len() as u64);
                    for remaining in chunks {
                        let command = StrokeInputCommand::Samples {
                            id,
                            first_sequence: Some(next_sequence),
                            samples: remaining.to_vec(),
                        };
                        pending.push_back(command);
                        next_sequence = next_sequence.saturating_add(remaining.len() as u64);
                    }
                    let pending = PendingInput { commands: pending };
                    return if closed {
                        Err(InputQueueError::Closed(pending))
                    } else {
                        Err(InputQueueError::Full(pending))
                    };
                }
            }
        }
        Ok(())
    }

    pub fn end_stroke(&self, id: StrokeId) -> Result<(), InputQueueError> {
        self.enqueue(StrokeInputCommand::End { id })
    }

    pub fn cancel_stroke(&self, id: StrokeId) -> Result<(), InputQueueError> {
        self.enqueue(StrokeInputCommand::Cancel { id })
    }
}

#[derive(Clone, Debug)]
struct ActiveStroke {
    layer: LayerId,
    template: StrokeTemplate,
    samples: Vec<hanacreate_document::StrokeSample>,
    start_order: u64,
    next_input_sequence: u64,
}

impl ActiveStroke {
    fn to_stroke(&self) -> hanacreate_document::ProceduralStroke {
        hanacreate_document::ProceduralStroke {
            payload_version: hanacreate_document::CURRENT_PROCEDURAL_STROKE_VERSION,
            brush_id: self.template.brush_id,
            brush_version: self.template.brush_version,
            program: self.template.program.clone(),
            base_diameter: self.template.base_diameter,
            color: self.template.color,
            blend_mode: self.template.blend_mode,
            deterministic_seed: self.template.deterministic_seed,
            transform: self.template.transform,
            samples: self.samples.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveStrokeSnapshot {
    pub id: StrokeId,
    pub layer: LayerId,
    pub stroke: hanacreate_document::ProceduralStroke,
}

#[derive(Clone, Debug)]
pub struct RenderSnapshot {
    pub document: Arc<Document>,
    pub objects: Arc<DocumentObjectStore>,
    pub render_revision: u64,
    pub active_strokes: Vec<ActiveStrokeSnapshot>,
}

#[derive(Clone, Debug)]
struct HistoryEntry {
    forward: Vec<Edit>,
    inverse: Vec<Edit>,
}

/// Integer pixel rectangle retained by an axis-aligned crop. Crop geometry is document data;
/// raster transformation is tile-bounded and independent of the renderer and storage container.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Rebuilds only destination tiles, reading at most one source tile and holding one output tile
/// buffer at a time. Tile payload bytes are copied without color conversion, preserving both
/// supported linear pixel formats exactly. Sparse source tiles remain transparent.
fn crop_streamed_tiles(
    layer_id: LayerId,
    content: &RasterContent,
    objects: &DocumentObjectStore,
    prepared_objects: &mut DocumentObjectStore,
    canvas_width: u32,
    canvas_height: u32,
    rect: CropRect,
) -> Result<BTreeMap<TileCoord, ContentId>, EditError> {
    let tile_size = u32::from(content.tile_size);
    let bytes_per_pixel = match content.pixel_format {
        PixelFormat::Rgba8Linear => 4usize,
        PixelFormat::Rgba16FloatLinear => 8usize,
    };
    let mut cropped = BTreeMap::new();
    let columns = rect.width.div_ceil(tile_size);
    let rows = rect.height.div_ceil(tile_size);
    for output_y in 0..rows {
        for output_x in 0..columns {
            let output_left = output_x * tile_size;
            let output_top = output_y * tile_size;
            let output_width = (rect.width - output_left).min(tile_size);
            let output_height = (rect.height - output_top).min(tile_size);
            // If the crop origin is tile-aligned, complete interior destination tiles are
            // byte-identical to source tiles. Keep their original content IDs instead of
            // decoding and rewriting them just because the crop's far edge is unaligned.
            if rect.x.is_multiple_of(tile_size)
                && rect.y.is_multiple_of(tile_size)
                && output_width == tile_size
                && output_height == tile_size
            {
                let source_coordinate = TileCoord {
                    x: i32::try_from(rect.x / tile_size + output_x).map_err(|_| EditError::InvalidCropRect)?,
                    y: i32::try_from(rect.y / tile_size + output_y).map_err(|_| EditError::InvalidCropRect)?,
                };
                if let Some(id) = content.tiles.get(&source_coordinate).copied() {
                    if id.algorithm() != DigestAlgorithm::Sha256 {
                        return Err(EditError::UnsupportedContentDigest(id));
                    }
                    let bytes = objects.get_object(id)?.ok_or(EditError::MissingContentObject(id))?;
                    let expected = usize::try_from(u64::from(tile_size) * u64::from(tile_size))
                        .map_err(|_| EditError::InvalidCropRect)?
                        .checked_mul(bytes_per_pixel)
                        .ok_or(EditError::InvalidCropRect)?;
                    if bytes.len() != expected {
                        return Err(EditError::CropUnsupportedContent(layer_id));
                    }
                    cropped.insert(
                        TileCoord {
                            x: i32::try_from(output_x).map_err(|_| EditError::InvalidCropRect)?,
                            y: i32::try_from(output_y).map_err(|_| EditError::InvalidCropRect)?,
                        },
                        id,
                    );
                }
                continue;
            }
            let pixel_count = usize::try_from(u64::from(output_width) * u64::from(output_height))
                .map_err(|_| EditError::InvalidCropRect)?;
            let byte_count = pixel_count.checked_mul(bytes_per_pixel).ok_or(EditError::InvalidCropRect)?;
            let mut output = Vec::new();
            output.try_reserve_exact(byte_count).map_err(|_| EditError::CropAllocationFailed(byte_count))?;
            output.resize(byte_count, 0);
            for row in 0..output_height {
                let source_y = rect.y + output_top + row;
                let source_tile_y = source_y / tile_size;
                let local_y = source_y % tile_size;
                for column in 0..output_width {
                    let source_x = rect.x + output_left + column;
                    let coordinate = TileCoord {
                        x: i32::try_from(source_x / tile_size).map_err(|_| EditError::InvalidCropRect)?,
                        y: i32::try_from(source_tile_y).map_err(|_| EditError::InvalidCropRect)?,
                    };
                    let Some(id) = content.tiles.get(&coordinate).copied() else {
                        continue;
                    };
                    if id.algorithm() != DigestAlgorithm::Sha256 {
                        return Err(EditError::UnsupportedContentDigest(id));
                    }
                    let source = objects.get_object(id)?.ok_or(EditError::MissingContentObject(id))?;
                    let source_left = u32::try_from(coordinate.x).map_err(|_| EditError::InvalidCropRect)? * tile_size;
                    let source_top = u32::try_from(coordinate.y).map_err(|_| EditError::InvalidCropRect)? * tile_size;
                    let source_width = (canvas_width - source_left).min(tile_size);
                    let source_height = (canvas_height - source_top).min(tile_size);
                    let expected = usize::try_from(u64::from(source_width) * u64::from(source_height))
                        .map_err(|_| EditError::InvalidCropRect)?
                        .checked_mul(bytes_per_pixel)
                        .ok_or(EditError::InvalidCropRect)?;
                    if source.len() != expected {
                        return Err(EditError::CropUnsupportedContent(layer_id));
                    }
                    let local_x = source_x % tile_size;
                    if local_y >= source_height || local_x >= source_width {
                        return Err(EditError::InvalidCropRect);
                    }
                    let source_offset = (usize::try_from(local_y).map_err(|_| EditError::InvalidCropRect)?
                        * usize::try_from(source_width).map_err(|_| EditError::InvalidCropRect)?
                        + usize::try_from(local_x).map_err(|_| EditError::InvalidCropRect)?)
                    .checked_mul(bytes_per_pixel)
                    .ok_or(EditError::InvalidCropRect)?;
                    let destination_offset = (usize::try_from(row).map_err(|_| EditError::InvalidCropRect)?
                        * usize::try_from(output_width).map_err(|_| EditError::InvalidCropRect)?
                        + usize::try_from(column).map_err(|_| EditError::InvalidCropRect)?)
                    .checked_mul(bytes_per_pixel)
                    .ok_or(EditError::InvalidCropRect)?;
                    let source_pixel = source
                        .get(source_offset..source_offset + bytes_per_pixel)
                        .ok_or(EditError::CropUnsupportedContent(layer_id))?;
                    let destination_end =
                        destination_offset.checked_add(bytes_per_pixel).ok_or(EditError::InvalidCropRect)?;
                    output
                        .get_mut(destination_offset..destination_end)
                        .ok_or(EditError::CropUnsupportedContent(layer_id))?
                        .copy_from_slice(source_pixel);
                }
            }
            if output.iter().any(|byte| *byte != 0) {
                let digest: [u8; 32] = Sha256::digest(&output).into();
                let id = ContentId::new(DigestAlgorithm::Sha256, digest);
                prepared_objects.insert(*id.digest(), Arc::<[u8]>::from(output));
                cropped.insert(
                    TileCoord {
                        x: i32::try_from(output_x).map_err(|_| EditError::InvalidCropRect)?,
                        y: i32::try_from(output_y).map_err(|_| EditError::InvalidCropRect)?,
                    },
                    id,
                );
            }
        }
    }
    Ok(cropped)
}

fn crop_raster_content(
    layer_id: LayerId,
    content: &RasterContent,
    objects: &DocumentObjectStore,
    prepared_objects: &mut DocumentObjectStore,
    canvas_width: u32,
    canvas_height: u32,
    rect: CropRect,
) -> Result<BTreeMap<TileCoord, ContentId>, EditError> {
    let size = u32::from(content.tile_size);
    let right = rect.x.checked_add(rect.width).ok_or(EditError::InvalidCropRect)?;
    let bottom = rect.y.checked_add(rect.height).ok_or(EditError::InvalidCropRect)?;
    let aligned = rect.x.is_multiple_of(size)
        && rect.y.is_multiple_of(size)
        && (right.is_multiple_of(size) || right == canvas_width)
        && (bottom.is_multiple_of(size) || bottom == canvas_height);
    if aligned {
        crop_aligned_tiles(layer_id, content, objects, canvas_width, canvas_height, rect)
    } else {
        crop_streamed_tiles(layer_id, content, objects, prepared_objects, canvas_width, canvas_height, rect)
    }
}

fn crop_aligned_tiles(
    layer_id: LayerId,
    content: &RasterContent,
    objects: &DocumentObjectStore,
    canvas_width: u32,
    canvas_height: u32,
    rect: CropRect,
) -> Result<BTreeMap<TileCoord, ContentId>, EditError> {
    let size = u32::from(content.tile_size);
    let right = rect.x.checked_add(rect.width).ok_or(EditError::InvalidCropRect)?;
    let bottom = rect.y.checked_add(rect.height).ok_or(EditError::InvalidCropRect)?;
    if !rect.x.is_multiple_of(size)
        || !rect.y.is_multiple_of(size)
        || (!right.is_multiple_of(size) && right != canvas_width)
        || (!bottom.is_multiple_of(size) && bottom != canvas_height)
    {
        return Err(EditError::CropUnsupportedContent(layer_id));
    }
    let tile_offset_x = i32::try_from(rect.x / size).map_err(|_| EditError::InvalidCropRect)?;
    let tile_offset_y = i32::try_from(rect.y / size).map_err(|_| EditError::InvalidCropRect)?;
    let mut cropped = BTreeMap::new();
    for (coordinate, content_id) in &content.tiles {
        let left = i64::from(coordinate.x) * i64::from(size);
        let top = i64::from(coordinate.y) * i64::from(size);
        let tile_right = (left + i64::from(size)).min(i64::from(canvas_width));
        let tile_bottom = (top + i64::from(size)).min(i64::from(canvas_height));
        if left < i64::from(rect.x)
            || top < i64::from(rect.y)
            || tile_right > i64::from(right)
            || tile_bottom > i64::from(bottom)
            || tile_right <= left
            || tile_bottom <= top
        {
            continue;
        }
        if content_id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(EditError::UnsupportedContentDigest(*content_id));
        }
        let bytes = objects.get_object(*content_id)?.ok_or(EditError::MissingContentObject(*content_id))?;
        let bytes_per_pixel = match content.pixel_format {
            PixelFormat::Rgba8Linear => 4u64,
            PixelFormat::Rgba16FloatLinear => 8u64,
        };
        let expected = u64::try_from(tile_right - left)
            .ok()
            .and_then(|width| u64::try_from(tile_bottom - top).ok().and_then(|height| width.checked_mul(height)))
            .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
            .ok_or(EditError::InvalidCropRect)?;
        if u64::try_from(bytes.len()).ok() != Some(expected) {
            return Err(EditError::CropUnsupportedContent(layer_id));
        }
        let next = TileCoord {
            x: coordinate.x.checked_sub(tile_offset_x).ok_or(EditError::InvalidCropRect)?,
            y: coordinate.y.checked_sub(tile_offset_y).ok_or(EditError::InvalidCropRect)?,
        };
        cropped.insert(next, *content_id);
    }
    Ok(cropped)
}

pub struct DocumentSession {
    document: Arc<Document>,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    active_strokes: HashMap<StrokeId, ActiveStroke>,
    objects: Arc<DocumentObjectStore>,
    next_stroke_order: u64,
    render_revision: u64,
}

impl DocumentSession {
    pub fn new(document: Document) -> Result<Self, EditError> {
        Self::new_with_objects(document, BTreeMap::new())
    }

    pub fn new_with_objects(document: Document, objects: BTreeMap<[u8; 32], Vec<u8>>) -> Result<Self, EditError> {
        document.validate()?;
        let mut shared_objects = BTreeMap::new();
        for (digest, bytes) in objects {
            let actual: [u8; 32] = Sha256::digest(&bytes).into();
            if actual != digest {
                return Err(EditError::ObjectDigestMismatch(ContentId::new(DigestAlgorithm::Sha256, digest)));
            }
            shared_objects.insert(digest, Arc::<[u8]>::from(bytes));
        }
        Self::new_with_object_store(document, DocumentObjectStore::from_map(shared_objects))
    }

    pub fn new_with_provider<P>(document: Document, provider: Arc<P>) -> Result<Self, EditError>
    where
        P: ContentObjectProvider + 'static,
    {
        let provider: Arc<dyn ContentObjectProvider> = provider;
        Self::new_with_object_store(document, DocumentObjectStore::with_provider(provider))
    }

    fn new_with_object_store(document: Document, objects: DocumentObjectStore) -> Result<Self, EditError> {
        document.validate()?;
        if objects.is_lazy() {
            validate_paint_payload_references(&document, &objects)?;
        } else {
            validate_paint_payloads(&document, &objects)?;
        }
        Ok(Self {
            document: Arc::new(document),
            undo: Vec::new(),
            redo: Vec::new(),
            active_strokes: HashMap::new(),
            objects: Arc::new(objects),
            next_stroke_order: 0,
            render_revision: 0,
        })
    }

    pub fn insert_object(&mut self, bytes: Vec<u8>) -> ContentId {
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        Arc::make_mut(&mut self.objects).insert(digest, Arc::<[u8]>::from(bytes));
        ContentId::new(DigestAlgorithm::Sha256, digest)
    }

    pub fn object_bytes(&self, id: ContentId) -> Result<Option<Arc<[u8]>>, EditError> {
        self.objects.get_object(id)
    }

    pub fn objects(&self) -> Arc<DocumentObjectStore> {
        Arc::clone(&self.objects)
    }

    pub fn document(&self) -> &Document {
        self.document.as_ref()
    }

    /// Cheap immutable publication for render workers. Later edits use copy-on-write and cannot
    /// mutate a revision already held by a renderer.
    pub fn immutable_document(&self) -> Arc<Document> {
        Arc::clone(&self.document)
    }

    pub fn render_snapshot(&self) -> RenderSnapshot {
        let mut active_strokes: Vec<_> = self
            .active_strokes
            .iter()
            .map(|(id, active)| {
                (active.start_order, ActiveStrokeSnapshot { id: *id, layer: active.layer, stroke: active.to_stroke() })
            })
            .collect();
        active_strokes.sort_by_key(|(order, _)| *order);
        RenderSnapshot {
            document: Arc::clone(&self.document),
            objects: Arc::clone(&self.objects),
            render_revision: self.render_revision,
            active_strokes: active_strokes.into_iter().map(|(_, active)| active).collect(),
        }
    }

    /// Consumes queued stylus commands on the document-owning thread. The sender only enqueues
    /// commands; it never calls the renderer or touches GPU state. A rejected command is retained
    /// at the head of the receiver's retry queue, so later input cannot overtake it or be lost.
    pub fn process_input(&mut self, receiver: &mut StrokeInputReceiver) -> Result<usize, EditError> {
        self.process_input_with_limit(receiver, 4_096)
    }

    /// Limits work per actor tick. Commands remain queued in order and are never discarded.
    pub fn process_input_with_limit(
        &mut self,
        receiver: &mut StrokeInputReceiver,
        max_commands: usize,
    ) -> Result<usize, EditError> {
        self.process_input_with_limit_and_commit(receiver, max_commands, |_, _, _| Ok(()))
    }

    /// Runs the input actor while allowing the session to durably record each accepted input
    /// event before active-stroke state or the document transaction becomes visible.
    pub fn process_input_with_limit_and_commit(
        &mut self,
        receiver: &mut StrokeInputReceiver,
        max_commands: usize,
        mut before_commit: impl FnMut(&JournalCommand, &DocumentObjectStore, u64) -> Result<(), String>,
    ) -> Result<usize, EditError> {
        let mut processed = 0usize;
        while processed < max_commands {
            let command = receiver.pending.pop_front().or_else(|| receiver.receiver.try_recv().ok());
            let Some(command) = command else {
                break;
            };
            let retry = command.clone();
            if let Err(error) = self.process_input_command(command, &mut before_commit) {
                receiver.pending.push_front(retry);
                return Err(error);
            }
            processed = processed.saturating_add(1);
        }
        Ok(processed)
    }

    fn process_input_command(
        &mut self,
        command: StrokeInputCommand,
        before_commit: &mut impl FnMut(&JournalCommand, &DocumentObjectStore, u64) -> Result<(), String>,
    ) -> Result<(), EditError> {
        match command {
            StrokeInputCommand::Begin { id, layer, template, first_sample } => {
                if template.brush_version == 0
                    || template.base_diameter.raw() <= 0
                    || hanacreate_document::validate_brush_program(&template.program).is_err()
                {
                    return Err(EditError::InvalidStrokeTemplate(id));
                }
                if self.active_strokes.contains_key(&id) {
                    return Err(EditError::StrokeAlreadyActive(id));
                }
                let target = find_layer(&self.document.layers, layer).ok_or(EditError::LayerNotFound(layer))?;
                if !matches!(target.content, LayerContent::StandardPaint(_)) {
                    return Err(EditError::StrokeLayerNotStandard(layer));
                }
                before_commit(
                    &JournalCommand::StrokeBegin { id, layer, template: template.clone(), first_sample },
                    &self.objects,
                    self.document.revision.saturating_add(1),
                )
                .map_err(EditError::JournalCommit)?;
                self.active_strokes.insert(
                    id,
                    ActiveStroke {
                        layer,
                        template,
                        samples: vec![first_sample],
                        start_order: self.next_stroke_order,
                        next_input_sequence: 1,
                    },
                );
                self.next_stroke_order = self.next_stroke_order.saturating_add(1);
                self.render_revision = self.render_revision.saturating_add(1);
            }
            StrokeInputCommand::Samples { id, first_sequence, samples } => {
                let active = self.active_strokes.get_mut(&id).ok_or(EditError::StrokeNotActive(id))?;
                if let Some(received) = first_sequence
                    && received != active.next_input_sequence
                {
                    return Err(EditError::InputSequenceMismatch {
                        stroke: id,
                        expected: active.next_input_sequence,
                        received,
                    });
                }
                let first_sequence = active.next_input_sequence;
                let next_input_sequence = active
                    .next_input_sequence
                    .checked_add(u64::try_from(samples.len()).map_err(|_| EditError::InputSequenceExhausted(id))?)
                    .ok_or(EditError::InputSequenceExhausted(id))?;
                if active
                    .samples
                    .len()
                    .checked_add(samples.len())
                    .is_none_or(|count| count > hanacreate_document::MAX_PROCEDURAL_STROKE_SAMPLES)
                {
                    return Err(EditError::StrokeSampleLimitExceeded(id));
                }
                let last_timestamp = active.samples.last().map(|sample| sample.timestamp_ns).unwrap_or(0);
                if samples.first().is_some_and(|sample| sample.timestamp_ns < last_timestamp)
                    || samples
                        .windows(2)
                        .any(|pair| pair.first().zip(pair.get(1)).is_some_and(|(a, b)| a.timestamp_ns > b.timestamp_ns))
                {
                    return Err(EditError::InvalidStrokeSamples(id));
                }
                before_commit(
                    &JournalCommand::StrokeSamples { id, first_sequence, samples: samples.clone() },
                    &self.objects,
                    self.document.revision.saturating_add(1),
                )
                .map_err(EditError::JournalCommit)?;
                active.samples.extend(samples);
                active.next_input_sequence = next_input_sequence;
                self.render_revision = self.render_revision.saturating_add(1);
            }
            StrokeInputCommand::End { id } => {
                // Retain the active stroke until its payload and document transaction both succeed.
                let active = self.active_strokes.get(&id).cloned().ok_or(EditError::StrokeNotActive(id))?;
                let stroke_bytes =
                    active.to_stroke().encode_payload().map_err(|error| EditError::Serialization(error.to_string()))?;
                let payload = hanacreate_document::ContentId::new(
                    hanacreate_document::DigestAlgorithm::Sha256,
                    Sha256::digest(&stroke_bytes).into(),
                );
                let object_preexisted = DocumentObjectStore::contains_object(self.objects.as_ref(), payload)?;
                self.insert_object(stroke_bytes);
                let operation = StandardPaintOperation {
                    kind: hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload },
                };
                let mut transaction = Transaction::new();
                transaction.push(Edit::AppendPaintOperation { id: active.layer, operation });
                if let Err(error) = self.validate_transaction(&transaction) {
                    if !object_preexisted && !self.document_references_object(payload) {
                        Arc::make_mut(&mut self.objects).remove(payload.digest());
                    }
                    return Err(error);
                }
                if let Err(message) = before_commit(
                    &JournalCommand::StrokeEnd { id, transaction: transaction.clone() },
                    &self.objects,
                    self.document.revision.saturating_add(1),
                ) {
                    if !object_preexisted && !self.document_references_object(payload) {
                        Arc::make_mut(&mut self.objects).remove(payload.digest());
                    }
                    return Err(EditError::JournalCommit(message));
                }
                if let Err(error) = self.apply(transaction) {
                    if !object_preexisted && !self.document_references_object(payload) {
                        Arc::make_mut(&mut self.objects).remove(payload.digest());
                    }
                    return Err(error);
                }
                self.active_strokes.remove(&id);
            }
            StrokeInputCommand::Cancel { id } => {
                if !self.active_strokes.contains_key(&id) {
                    return Err(EditError::StrokeNotActive(id));
                }
                before_commit(
                    &JournalCommand::StrokeCancel { id },
                    &self.objects,
                    self.document.revision.saturating_add(1),
                )
                .map_err(EditError::JournalCommit)?;
                self.active_strokes.remove(&id);
                self.render_revision = self.render_revision.saturating_add(1);
            }
        }
        Ok(())
    }

    /// Replays a durable active-stroke input event and verifies that it produces the exact
    /// journaled transition. This is used only while reconstructing a session after restart.
    pub fn replay_stroke_command(&mut self, expected: &JournalCommand) -> Result<(), EditError> {
        let input = match expected {
            JournalCommand::StrokeBegin { id, layer, template, first_sample } => StrokeInputCommand::Begin {
                id: *id,
                layer: *layer,
                template: template.clone(),
                first_sample: *first_sample,
            },
            JournalCommand::StrokeSamples { id, first_sequence, samples } => {
                StrokeInputCommand::Samples { id: *id, first_sequence: Some(*first_sequence), samples: samples.clone() }
            }
            JournalCommand::StrokeEnd { id, .. } => StrokeInputCommand::End { id: *id },
            JournalCommand::StrokeCancel { id } => StrokeInputCommand::Cancel { id: *id },
            JournalCommand::Apply(_) | JournalCommand::Undo(_) | JournalCommand::Redo(_) => {
                return Err(EditError::Serialization("journal command is not a stroke input event".into()));
            }
        };
        self.process_input_command(input, &mut |actual, _, _| {
            if actual == expected {
                Ok(())
            } else {
                Err("replayed stroke event differs from its durable journal record".into())
            }
        })
    }

    fn document_references_object(&self, target: ContentId) -> bool {
        fn visit(layers: &[Layer], target: ContentId) -> bool {
            layers.iter().any(|layer| {
                if layer.mask.as_ref().is_some_and(|mask| mask.content.tiles.values().any(|id| *id == target)) {
                    return true;
                }
                match &layer.content {
                    LayerContent::StandardPaint(content) => {
                        content.operations.iter().any(|operation| match &operation.kind {
                            hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } => {
                                *payload == target
                            }
                            hanacreate_document::StandardPaintOperationKind::PixelEffect(effect) => {
                                effect.source_checkpoint == target || effect.output_checkpoint == target
                            }
                        }) || content.checkpoints.values().any(|id| *id == target)
                            || content.rasterization_boundaries.iter().any(|boundary| boundary.checkpoint == target)
                    }
                    LayerContent::Raster(content) => content.tiles.values().any(|id| *id == target),
                    LayerContent::Hybrid(content) => {
                        content.operations.iter().any(|operation| operation.object == target)
                            || content.checkpoints.values().any(|id| *id == target)
                            || content.rasterization_boundaries.iter().any(|boundary| boundary.checkpoint == target)
                    }
                    LayerContent::Group(group) => visit(&group.children, target),
                    _ => false,
                }
            })
        }
        visit(&self.document.layers, target)
    }

    /// Crops a procedural Standard Paint document without materializing pixels. Existing stroke
    /// payloads are rewritten as immutable content-addressed objects with a translated document
    /// transform. The transaction is one undo/redo step; unsupported pixel-native layers fail
    /// before the document revision changes.
    pub fn crop(&mut self, rect: CropRect) -> Result<(), EditError> {
        self.crop_with_commit(rect, |_, _, _| Ok(()))
    }

    /// Prepares a crop and lets persistent sessions durably record the resulting transaction and
    /// replacement objects before publishing the new document revision.
    pub fn crop_with_commit(
        &mut self,
        rect: CropRect,
        mut before_commit: impl FnMut(&Transaction, &DocumentObjectStore, u64) -> Result<(), String>,
    ) -> Result<(), EditError> {
        let (canvas_width, canvas_height) = self.document.extent.pixel_size().map_err(DocumentError::InvalidExtent)?;
        let right = rect.x.checked_add(rect.width).ok_or(EditError::InvalidCropRect)?;
        let bottom = rect.y.checked_add(rect.height).ok_or(EditError::InvalidCropRect)?;
        if rect.width == 0 || rect.height == 0 || right > canvas_width || bottom > canvas_height {
            return Err(EditError::InvalidCropRect);
        }
        let old_extent = self.document.extent;
        let width = Rational::new(
            old_extent.width().numerator().checked_mul(u64::from(rect.width)).ok_or(EditError::InvalidCropRect)?,
            old_extent.width().denominator().checked_mul(u64::from(canvas_width)).ok_or(EditError::InvalidCropRect)?,
        )
        .map_err(|_| EditError::InvalidCropRect)?;
        let height = Rational::new(
            old_extent.height().numerator().checked_mul(u64::from(rect.height)).ok_or(EditError::InvalidCropRect)?,
            old_extent
                .height()
                .denominator()
                .checked_mul(u64::from(canvas_height))
                .ok_or(EditError::InvalidCropRect)?,
        )
        .map_err(|_| EditError::InvalidCropRect)?;
        let next_extent = CanvasExtent::new(width, height, old_extent.unit(), old_extent.dpi())
            .map_err(|error| EditError::Document(DocumentError::InvalidExtent(error)))?;

        fn collect(
            layers: &[Layer],
            objects: &DocumentObjectStore,
            prepared_objects: &mut DocumentObjectStore,
            offset_x: i64,
            offset_y: i64,
            canvas_width: u32,
            canvas_height: u32,
            rect: CropRect,
            edits: &mut Vec<Edit>,
            replacements: &mut Vec<Vec<u8>>,
        ) -> Result<(), EditError> {
            for layer in layers {
                if let Some(mask) = &layer.mask {
                    let next_tiles = crop_raster_content(
                        layer.id,
                        &mask.content,
                        objects,
                        prepared_objects,
                        canvas_width,
                        canvas_height,
                        rect,
                    )?;
                    for coordinate in mask.content.tiles.keys() {
                        edits.push(Edit::SetMaskTile { id: layer.id, coordinate: *coordinate, content: None });
                    }
                    for (coordinate, content) in next_tiles {
                        edits.push(Edit::SetMaskTile { id: layer.id, coordinate, content: Some(content) });
                    }
                }
                match &layer.content {
                    LayerContent::Raster(content) => {
                        let next_tiles = crop_raster_content(
                            layer.id,
                            content,
                            objects,
                            prepared_objects,
                            canvas_width,
                            canvas_height,
                            rect,
                        )?;
                        for coordinate in content.tiles.keys() {
                            edits.push(Edit::SetTile { id: layer.id, coordinate: *coordinate, content: None });
                        }
                        for (coordinate, content) in next_tiles {
                            edits.push(Edit::SetTile { id: layer.id, coordinate, content: Some(content) });
                        }
                    }
                    LayerContent::StandardPaint(content) => {
                        if !content.checkpoints.is_empty() || !content.rasterization_boundaries.is_empty() {
                            return Err(EditError::CropUnsupportedContent(layer.id));
                        }
                        for (index, operation) in content.operations.iter().enumerate() {
                            let StandardPaintOperationKind::ProceduralStroke { payload } = &operation.kind else {
                                return Err(EditError::CropUnsupportedContent(layer.id));
                            };
                            let payload = *payload;
                            if payload.algorithm() != DigestAlgorithm::Sha256 {
                                return Err(EditError::UnsupportedContentDigest(payload));
                            }
                            let bytes = objects.get_object(payload)?.ok_or(EditError::MissingPaintPayload(payload))?;
                            let mut stroke = hanacreate_document::ProceduralStroke::decode_payload(&bytes)
                                .map_err(|_| EditError::InvalidPaintPayload(payload))?;
                            stroke.transform.tx = hanacreate_document::Fixed::from_raw(
                                stroke.transform.tx.raw().checked_sub(offset_x).ok_or(EditError::InvalidCropRect)?,
                            );
                            stroke.transform.ty = hanacreate_document::Fixed::from_raw(
                                stroke.transform.ty.raw().checked_sub(offset_y).ok_or(EditError::InvalidCropRect)?,
                            );
                            let transformed =
                                stroke.encode_payload().map_err(|error| EditError::Serialization(error.to_string()))?;
                            let digest: [u8; 32] = Sha256::digest(&transformed).into();
                            let next_id = ContentId::new(DigestAlgorithm::Sha256, digest);
                            replacements.push(transformed);
                            edits.push(Edit::RemovePaintOperation { id: layer.id, index });
                            edits.push(Edit::InsertPaintOperation {
                                id: layer.id,
                                index,
                                operation: StandardPaintOperation {
                                    kind: StandardPaintOperationKind::ProceduralStroke { payload: next_id },
                                },
                            });
                        }
                    }
                    LayerContent::Group(group) => {
                        collect(
                            &group.children,
                            objects,
                            prepared_objects,
                            offset_x,
                            offset_y,
                            canvas_width,
                            canvas_height,
                            rect,
                            edits,
                            replacements,
                        )?;
                    }
                    _ => return Err(EditError::CropUnsupportedContent(layer.id)),
                }
            }
            Ok(())
        }

        fn logical_offset(measure: Rational, pixel_offset: u32, pixel_dimension: u32) -> Result<i64, EditError> {
            let numerator = i128::from(measure.numerator())
                .checked_mul(i128::from(pixel_offset))
                .and_then(|value| value.checked_mul(i128::from(hanacreate_document::Fixed::SCALE)))
                .ok_or(EditError::InvalidCropRect)?;
            let denominator = i128::from(measure.denominator())
                .checked_mul(i128::from(pixel_dimension))
                .ok_or(EditError::InvalidCropRect)?;
            i64::try_from(numerator / denominator).map_err(|_| EditError::InvalidCropRect)
        }
        let offset_x = logical_offset(old_extent.width(), rect.x, canvas_width)?;
        let offset_y = logical_offset(old_extent.height(), rect.y, canvas_height)?;
        let mut edits = Vec::new();
        let mut replacements = Vec::new();
        let mut prepared_objects = self.objects.as_ref().clone();
        collect(
            &self.document.layers,
            &self.objects,
            &mut prepared_objects,
            offset_x,
            offset_y,
            canvas_width,
            canvas_height,
            rect,
            &mut edits,
            &mut replacements,
        )?;
        edits.push(Edit::SetExtent { extent: next_extent });

        // Prepare the new object set separately. No object becomes visible to the live session
        // until every tile/stroke has been transformed and the document transaction can commit.
        let previous_objects = Arc::clone(&self.objects);
        for bytes in replacements {
            let digest: [u8; 32] = Sha256::digest(&bytes).into();
            prepared_objects.insert(digest, Arc::<[u8]>::from(bytes));
        }
        self.objects = Arc::new(prepared_objects);
        let transaction = Transaction { edits };
        if let Err(message) = before_commit(&transaction, &self.objects, self.document.revision.saturating_add(1)) {
            self.objects = previous_objects;
            return Err(EditError::JournalCommit(message));
        }
        match self.apply(transaction) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.objects = previous_objects;
                Err(error)
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns the deterministic document transaction that the next undo would apply.
    pub fn pending_undo_transaction(&self) -> Option<Transaction> {
        self.undo.last().map(|entry| Transaction { edits: entry.inverse.clone() })
    }

    /// Returns the deterministic document transaction that the next redo would apply.
    pub fn pending_redo_transaction(&self) -> Option<Transaction> {
        self.redo.last().map(|entry| Transaction { edits: entry.forward.clone() })
    }

    /// Validates a transaction against an isolated document state while sharing immutable
    /// content objects. This avoids copying large paint payload maps merely to preflight a journal.
    pub fn validate_transaction(&self, transaction: &Transaction) -> Result<(), EditError> {
        let mut candidate = Self {
            document: Arc::new(self.document.as_ref().clone()),
            undo: Vec::new(),
            redo: Vec::new(),
            active_strokes: HashMap::new(),
            objects: Arc::clone(&self.objects),
            next_stroke_order: self.next_stroke_order,
            render_revision: self.render_revision,
        };
        candidate.apply(transaction.clone())
    }

    pub fn apply(&mut self, transaction: Transaction) -> Result<(), EditError> {
        if transaction.is_empty() {
            return Ok(());
        }
        let inverse = execute(Arc::make_mut(&mut self.document), &transaction.edits)?;
        if let Err(error) = validate_paint_payloads(&self.document, &self.objects) {
            if execute(Arc::make_mut(&mut self.document), &inverse).is_err() {
                return Err(EditError::RollbackFailed);
            }
            return Err(error);
        }
        Arc::make_mut(&mut self.document).revision = self.document.revision.saturating_add(1);
        self.render_revision = self.render_revision.saturating_add(1);
        self.undo.push(HistoryEntry { forward: transaction.edits, inverse });
        self.redo.clear();
        Ok(())
    }

    pub fn undo(&mut self) -> Result<(), EditError> {
        let entry = self.undo.pop().ok_or(EditError::HistoryEmpty)?;
        if let Err(error) = execute(Arc::make_mut(&mut self.document), &entry.inverse) {
            self.undo.push(entry);
            return Err(error);
        }
        Arc::make_mut(&mut self.document).revision = self.document.revision.saturating_add(1);
        self.render_revision = self.render_revision.saturating_add(1);
        self.redo.push(entry);
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), EditError> {
        let entry = self.redo.pop().ok_or(EditError::HistoryEmpty)?;
        if let Err(error) = execute(Arc::make_mut(&mut self.document), &entry.forward) {
            self.redo.push(entry);
            return Err(error);
        }
        Arc::make_mut(&mut self.document).revision = self.document.revision.saturating_add(1);
        self.render_revision = self.render_revision.saturating_add(1);
        self.undo.push(entry);
        Ok(())
    }
}

fn execute(document: &mut Document, edits: &[Edit]) -> Result<Vec<Edit>, EditError> {
    let mut inverses = Vec::with_capacity(edits.len());
    for edit in edits {
        match apply_one(document, edit.clone()) {
            Ok(inverse) => inverses.push(inverse),
            Err(error) => {
                for inverse in inverses.iter().rev() {
                    if apply_one(document, inverse.clone()).is_err() {
                        return Err(EditError::RollbackFailed);
                    }
                }
                return Err(error);
            }
        }
    }
    if let Err(error) = document.validate() {
        for inverse in inverses.iter().rev() {
            if apply_one(document, inverse.clone()).is_err() {
                return Err(EditError::RollbackFailed);
            }
        }
        return Err(EditError::Document(error));
    }
    inverses.reverse();
    Ok(inverses)
}

fn apply_one(document: &mut Document, edit: Edit) -> Result<Edit, EditError> {
    match edit {
        Edit::InsertLayer { parent, index, layer } => {
            if contains_layer(&document.layers, layer.id) {
                return Err(EditError::DuplicateLayerId(layer.id));
            }
            let layers = match parent {
                Some(parent_id) => {
                    let parent =
                        find_layer_mut(&mut document.layers, parent_id).ok_or(EditError::LayerNotFound(parent_id))?;
                    let LayerContent::Group(group) = &mut parent.content else {
                        return Err(EditError::ParentNotGroup(parent_id));
                    };
                    &mut group.children
                }
                None => &mut document.layers,
            };
            if index > layers.len() {
                return Err(EditError::IndexOutOfBounds { index, length: layers.len() });
            }
            layers.insert(index, layer.clone());
            Ok(Edit::RemoveLayer { id: layer.id })
        }
        Edit::RemoveLayer { id } => {
            let (parent, index, layer) = remove_layer(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            Ok(Edit::InsertLayer { parent, index, layer })
        }
        Edit::SetVisibility { id, visible } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let previous = std::mem::replace(&mut layer.visible, visible);
            Ok(Edit::SetVisibility { id, visible: previous })
        }
        Edit::SetOpacity { id, opacity } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let previous = std::mem::replace(&mut layer.opacity, opacity);
            Ok(Edit::SetOpacity { id, opacity: previous })
        }
        Edit::SetBlendMode { id, blend_mode } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let previous = std::mem::replace(&mut layer.blend_mode, blend_mode);
            Ok(Edit::SetBlendMode { id, blend_mode: previous })
        }
        Edit::AppendOperation { id, operation } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let operations = match &mut layer.content {
                LayerContent::Hybrid(HybridContent { operations, .. }) => operations,
                _ => return Err(EditError::WrongLayerContent(id)),
            };
            let index = operations.len();
            operations.push(operation);
            Ok(Edit::RemoveOperation { id, index })
        }
        Edit::RemoveOperation { id, index } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let operations = match &mut layer.content {
                LayerContent::Hybrid(HybridContent { operations, .. }) => operations,
                _ => return Err(EditError::WrongLayerContent(id)),
            };
            if index >= operations.len() {
                return Err(EditError::OperationNotFound { layer: id, index });
            }
            let operation = operations.remove(index);
            Ok(Edit::InsertOperation { id, index, operation })
        }
        Edit::AppendPaintOperation { id, operation } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let LayerContent::StandardPaint(content) = &mut layer.content else {
                return Err(EditError::WrongLayerContent(id));
            };
            let index = content.operations.len();
            content.operations.push(operation);
            Ok(Edit::RemovePaintOperation { id, index })
        }
        Edit::RemovePaintOperation { id, index } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let LayerContent::StandardPaint(content) = &mut layer.content else {
                return Err(EditError::WrongLayerContent(id));
            };
            if index >= content.operations.len() {
                return Err(EditError::OperationNotFound { layer: id, index });
            }
            let operation = content.operations.remove(index);
            Ok(Edit::InsertPaintOperation { id, index, operation })
        }
        Edit::InsertPaintOperation { id, index, operation } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let LayerContent::StandardPaint(content) = &mut layer.content else {
                return Err(EditError::WrongLayerContent(id));
            };
            if index > content.operations.len() {
                return Err(EditError::IndexOutOfBounds { index, length: content.operations.len() });
            }
            content.operations.insert(index, operation);
            Ok(Edit::RemovePaintOperation { id, index })
        }
        Edit::SetMaskTile { id, coordinate, content } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let mask = layer.mask.as_mut().ok_or(EditError::WrongLayerContent(id))?;
            let previous = match content {
                Some(content_id) => mask.content.tiles.insert(coordinate, content_id),
                None => mask.content.tiles.remove(&coordinate),
            };
            Ok(Edit::SetMaskTile { id, coordinate, content: previous })
        }
        Edit::SetExtent { extent } => {
            let previous = document.extent;
            document.extent = extent;
            Ok(Edit::SetExtent { extent: previous })
        }
        Edit::SetTile { id, coordinate, content } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let tiles = match &mut layer.content {
                LayerContent::Raster(RasterContent { tiles, .. }) => tiles,
                LayerContent::StandardPaint(StandardPaintContent { checkpoints, .. }) => checkpoints,
                LayerContent::Hybrid(HybridContent { checkpoints, .. }) => checkpoints,
                _ => return Err(EditError::WrongLayerContent(id)),
            };
            let previous = match content {
                Some(content_id) => tiles.insert(coordinate, content_id),
                None => tiles.remove(&coordinate),
            };
            Ok(Edit::SetTile { id, coordinate, content: previous })
        }
        Edit::InsertOperation { id, index, operation } => {
            let layer = find_layer_mut(&mut document.layers, id).ok_or(EditError::LayerNotFound(id))?;
            let operations = match &mut layer.content {
                LayerContent::Hybrid(HybridContent { operations, .. }) => operations,
                _ => return Err(EditError::WrongLayerContent(id)),
            };
            if index > operations.len() {
                return Err(EditError::IndexOutOfBounds { index, length: operations.len() });
            }
            operations.insert(index, operation);
            Ok(Edit::RemoveOperation { id, index })
        }
    }
}

fn contains_layer(layers: &[Layer], id: LayerId) -> bool {
    layers.iter().any(|layer| {
        layer.id == id
            || match &layer.content {
                LayerContent::Group(group) => contains_layer(&group.children, id),
                _ => false,
            }
    })
}

fn find_layer(layers: &[Layer], id: LayerId) -> Option<&Layer> {
    for layer in layers {
        if layer.id == id {
            return Some(layer);
        }
        if let LayerContent::Group(group) = &layer.content
            && let Some(found) = find_layer(&group.children, id)
        {
            return Some(found);
        }
    }
    None
}

fn find_layer_mut(layers: &mut [Layer], id: LayerId) -> Option<&mut Layer> {
    for layer in layers {
        if layer.id == id {
            return Some(layer);
        }
        if let LayerContent::Group(group) = &mut layer.content
            && let Some(found) = find_layer_mut(&mut group.children, id)
        {
            return Some(found);
        }
    }
    None
}

fn remove_layer(layers: &mut Vec<Layer>, id: LayerId) -> Option<(Option<LayerId>, usize, Layer)> {
    if let Some(index) = layers.iter().position(|layer| layer.id == id) {
        return Some((None, index, layers.remove(index)));
    }
    for parent in layers.iter_mut() {
        if let LayerContent::Group(group) = &mut parent.content
            && let Some((nested_parent, index, layer)) = remove_layer(&mut group.children, id)
        {
            return Some((nested_parent.or(Some(parent.id)), index, layer));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use hanacreate_document::{
        AffineTransform, BrushId, BrushInput, BrushNode, BrushNodeId, BrushNodeKind, BrushProgram, CanvasExtent,
        CanvasUnit, ColorProfile, DigestAlgorithm, DocumentId, Fixed, LinearRgba16, Rational, ResolutionCapability,
        StampShape, StrokeSample,
    };

    #[test]
    fn journal_command_decoder_keeps_version_two_compatibility_and_gates_stroke_events_to_v3() {
        let legacy = br#"{"version":2,"command":{"Apply":{"edits":[]}}}"#;
        assert_eq!(
            JournalCommand::decode(legacy).expect("decode legacy v2 command"),
            JournalCommand::Apply(Transaction::new())
        );

        let invalid_legacy = br#"{"version":2,"command":{"StrokeCancel":{"id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}}}"#;
        assert!(JournalCommand::decode(invalid_legacy).is_err());

        let current = JournalCommand::StrokeCancel { id: StrokeId::from_bytes([1; 16]) };
        let encoded = current.encode().expect("encode v3 command");
        assert_eq!(JournalCommand::decode(&encoded).expect("decode v3 command"), current);
    }

    fn rational(numerator: u64, denominator: u64) -> Rational {
        Rational::new(numerator, denominator).expect("valid rational")
    }

    fn layer_id(value: u8) -> LayerId {
        LayerId::from_bytes([value; 16])
    }

    fn document() -> Document {
        Document {
            id: DocumentId::from_bytes([1; 16]),
            title: "Test".into(),
            extent: CanvasExtent::new(rational(1920, 1), rational(1080, 1), CanvasUnit::Pixel, rational(300, 1))
                .expect("valid canvas"),
            color_profile: ColorProfile::Srgb,
            revision: 0,
            layers: vec![Layer::standard(layer_id(1), "Standard")],
        }
    }

    fn content_id(value: u8) -> ContentId {
        ContentId::new(DigestAlgorithm::Sha256, [value; 32])
    }

    fn test_stroke() -> hanacreate_document::ProceduralStroke {
        hanacreate_document::ProceduralStroke {
            payload_version: 1,
            brush_id: BrushId::from_bytes([3; 16]),
            brush_version: 1,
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
            base_diameter: Fixed::from_raw(10 * Fixed::SCALE),
            color: LinearRgba16 { red: 65_535, green: 0, blue: 0, alpha: 65_535 },
            blend_mode: hanacreate_document::BlendMode::Normal,
            deterministic_seed: 1,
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
        }
    }

    #[test]
    fn edits_are_atomic_and_undo_redo_restore_the_document() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let initial = session.document().clone();

        let mut transaction = Transaction::new();
        transaction.push(Edit::SetVisibility { id: layer_id(1), visible: false });
        transaction.push(Edit::SetBlendMode { id: layer_id(1), blend_mode: BlendMode::Multiply });
        session.apply(transaction).expect("apply transaction");

        assert!(!session.document().layers[0].visible);
        assert_eq!(session.document().layers[0].blend_mode, BlendMode::Multiply);
        assert!(session.can_undo());

        session.undo().expect("undo transaction");
        assert_eq!(session.document().layers, initial.layers);
        assert!(session.can_redo());

        session.redo().expect("redo transaction");
        assert!(!session.document().layers[0].visible);
        assert_eq!(session.document().layers[0].blend_mode, BlendMode::Multiply);
    }

    #[test]
    fn sequenced_input_rejects_gaps_duplicates_and_invalid_batches() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([31; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("begin");
        input.append_sequenced_samples(stroke_id, 1, vec![sample(10, 2)]).expect("sequence one");
        session.process_input(&mut receiver).expect("process valid prefix");

        input.append_sequenced_samples(stroke_id, 3, vec![sample(20, 3)]).expect("enqueue gap");
        assert!(matches!(
            session.process_input(&mut receiver),
            Err(EditError::InputSequenceMismatch { expected: 2, received: 3, .. })
        ));
        assert_eq!(receiver.pending_commands(), 1);
        assert_eq!(session.render_snapshot().active_strokes[0].stroke.samples.len(), 2);

        assert!(receiver.discard_rejected_command());
        input.append_sequenced_samples(stroke_id, 2, vec![sample(20, 3)]).expect("sequence two");
        session.process_input(&mut receiver).expect("process corrected sequence");
        assert_eq!(session.render_snapshot().active_strokes[0].stroke.samples.len(), 3);

        input.append_sequenced_samples(stroke_id, 2, vec![sample(30, 4)]).expect("enqueue duplicate");
        assert!(matches!(
            session.process_input(&mut receiver),
            Err(EditError::InputSequenceMismatch { expected: 3, received: 2, .. })
        ));
        assert!(receiver.discard_rejected_command());

        input.append_sequenced_samples(stroke_id, 3, vec![sample(30, 2)]).expect("enqueue invalid timestamp");
        assert_eq!(session.process_input(&mut receiver), Err(EditError::InvalidStrokeSamples(stroke_id)));
        assert!(receiver.discard_rejected_command());
        input.append_sequenced_samples(stroke_id, 3, vec![sample(30, 4)]).expect("retry valid sequence");
        session.process_input(&mut receiver).expect("invalid batch did not advance watermark");
        assert_eq!(session.render_snapshot().active_strokes[0].stroke.samples.len(), 4);
    }

    #[test]
    fn failed_transaction_rolls_back_earlier_edits() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let mut transaction = Transaction::new();
        transaction.push(Edit::SetVisibility { id: layer_id(1), visible: false });
        transaction.push(Edit::SetOpacity { id: layer_id(99), opacity: Opacity::TRANSPARENT });

        assert!(session.apply(transaction).is_err());
        assert!(session.document().layers[0].visible);
        assert_eq!(session.document().revision, 0);
        assert!(!session.can_undo());
    }

    #[test]
    fn standard_layer_retains_scaleable_operations_and_raster_checkpoints() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let payload = session.insert_object(test_stroke().encode_payload().expect("encode stroke"));
        let checkpoint = session.insert_object(b"render checkpoint".to_vec());
        let procedural = StandardPaintOperation {
            kind: hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload },
        };
        let mut transaction = Transaction::new();
        transaction.push(Edit::AppendPaintOperation { id: layer_id(1), operation: procedural });
        transaction.push(Edit::SetTile {
            id: layer_id(1),
            coordinate: TileCoord { x: 0, y: 0 },
            content: Some(checkpoint),
        });
        session.apply(transaction).expect("apply Standard paint content");

        assert_eq!(session.document().layers[0].resolution_capability(), ResolutionCapability::Scaleable);
    }

    fn sample(x: i64, timestamp_ns: u64) -> StrokeSample {
        StrokeSample {
            x: Fixed::from_raw(x),
            y: Fixed::ZERO,
            pressure: 65_535,
            tilt_x: 0,
            tilt_y: 0,
            azimuth: 0,
            timestamp_ns,
        }
    }

    fn template() -> StrokeTemplate {
        let stroke = test_stroke();
        StrokeTemplate {
            brush_id: stroke.brush_id,
            brush_version: stroke.brush_version,
            program: stroke.program,
            base_diameter: stroke.base_diameter,
            color: stroke.color,
            blend_mode: stroke.blend_mode,
            deterministic_seed: stroke.deterministic_seed,
            transform: stroke.transform,
        }
    }

    #[test]
    fn queued_strokes_publish_immutable_preview_then_commit_on_end() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([7; 16]);
        let old_document = session.immutable_document();
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");
        input
            .append_samples(stroke_id, vec![sample(10 * Fixed::SCALE, 2), sample(20 * Fixed::SCALE, 3)])
            .expect("enqueue historical samples");
        assert_eq!(session.process_input(&mut receiver).expect("process samples"), 2);
        let preview = session.render_snapshot();
        assert_eq!(preview.active_strokes.len(), 1);
        assert_eq!(preview.active_strokes[0].stroke.samples.len(), 3);
        assert!(preview.document.layers[0].content == LayerContent::StandardPaint(StandardPaintContent::default()));
        assert!(old_document.layers[0].visible);

        input.end_stroke(stroke_id).expect("enqueue end");
        session.process_input(&mut receiver).expect("commit stroke");
        let committed = session.render_snapshot();
        assert!(committed.active_strokes.is_empty());
        let LayerContent::StandardPaint(content) = &committed.document.layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        assert_eq!(content.operations.len(), 1);
        let hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } = &content.operations[0].kind
        else {
            panic!("expected Standard Paint payload reference");
        };
        let stored_bytes = session.object_bytes(*payload).expect("object provider").expect("stroke payload stored");
        let stored_stroke =
            hanacreate_document::ProceduralStroke::decode_payload(&stored_bytes).expect("decode stored stroke");
        assert_eq!(stored_stroke, preview.active_strokes[0].stroke);
        assert_eq!(old_document.revision, 0);
        assert_eq!(committed.document.revision, 1);
    }

    #[test]
    fn zero_brush_version_is_rejected_before_a_stroke_becomes_active() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([0x31; 16]);
        let mut invalid = template();
        invalid.brush_version = 0;
        input.begin_stroke(stroke_id, layer_id(1), invalid, sample(0, 1)).expect("enqueue begin");

        assert_eq!(session.process_input(&mut receiver), Err(EditError::InvalidStrokeTemplate(stroke_id)));
        assert!(session.render_snapshot().active_strokes.is_empty());
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn stroke_sample_limit_is_checked_before_extending_active_input() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([0x32; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");
        assert_eq!(session.process_input_with_limit(&mut receiver, 1).expect("process begin"), 1);

        let active = session.active_strokes.get_mut(&stroke_id).expect("active stroke");
        active.samples.resize(hanacreate_document::MAX_PROCEDURAL_STROKE_SAMPLES, sample(0, 1));
        input.append_samples(stroke_id, vec![sample(1, 2)]).expect("enqueue overflow sample");

        assert_eq!(session.process_input(&mut receiver), Err(EditError::StrokeSampleLimitExceeded(stroke_id)));
        assert_eq!(
            session.active_strokes.get(&stroke_id).expect("stroke retained").samples.len(),
            hanacreate_document::MAX_PROCEDURAL_STROKE_SAMPLES
        );
    }

    #[test]
    fn failed_stroke_commit_does_not_leave_an_unreferenced_payload_object() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([0x33; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");
        assert_eq!(session.process_input_with_limit(&mut receiver, 1).expect("process begin"), 1);

        let mut remove = Transaction::new();
        remove.push(Edit::RemoveLayer { id: layer_id(1) });
        session.apply(remove).expect("remove active stroke layer");

        let objects_before = session.objects.len();
        input.end_stroke(stroke_id).expect("enqueue end");
        assert_eq!(session.process_input(&mut receiver), Err(EditError::LayerNotFound(layer_id(1))));
        assert_eq!(session.objects.len(), objects_before);
        assert!(session.active_strokes.contains_key(&stroke_id));
    }

    #[test]
    fn failed_stroke_commit_preserves_a_preexisting_deduplicated_object() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([0x34; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");
        assert_eq!(session.process_input_with_limit(&mut receiver, 1).expect("process begin"), 1);

        let stroke_bytes = session
            .active_strokes
            .get(&stroke_id)
            .expect("active stroke")
            .to_stroke()
            .encode_payload()
            .expect("encode payload");
        let payload = session.insert_object(stroke_bytes);
        let objects_before = session.objects.len();

        let mut remove = Transaction::new();
        remove.push(Edit::RemoveLayer { id: layer_id(1) });
        session.apply(remove).expect("remove active stroke layer");
        input.end_stroke(stroke_id).expect("enqueue end");
        assert_eq!(session.process_input(&mut receiver), Err(EditError::LayerNotFound(layer_id(1))));
        assert_eq!(session.objects.len(), objects_before);
        assert!(session.object_bytes(payload).expect("object provider").is_some());
    }

    #[test]
    fn bounded_input_queue_returns_retryable_samples_without_blocking_or_dropping_them() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel_with_capacity(NonZeroUsize::new(1).expect("capacity"));
        let stroke_id = StrokeId::from_bytes([5; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");

        let pending = input
            .append_samples(stroke_id, vec![sample(10, 2), sample(20, 3)])
            .expect_err("full queue returns samples immediately");
        let InputQueueError::Full(pending) = pending else {
            panic!("expected bounded queue backpressure");
        };
        assert_eq!(pending.command_count(), 1);
        assert_eq!(pending.sample_count(), 2);

        assert_eq!(session.process_input_with_limit(&mut receiver, 1).expect("process begin"), 1);
        input.retry(pending).expect("retry retained samples");
        assert_eq!(session.process_input(&mut receiver).expect("process samples"), 1);
        input.end_stroke(stroke_id).expect("enqueue end");
        session.process_input(&mut receiver).expect("commit stroke");

        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        let hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload } = &content.operations[0].kind
        else {
            panic!("expected procedural stroke");
        };
        let bytes = session.object_bytes(*payload).expect("object provider").expect("retained stroke object");
        let stroke = hanacreate_document::ProceduralStroke::decode_payload(&bytes).expect("decode stroke");
        assert_eq!(stroke.samples, vec![sample(0, 1), sample(10, 2), sample(20, 3)]);
    }

    #[test]
    fn oversized_motion_batches_are_split_into_bounded_ordered_commands() {
        let (input, receiver) = stroke_input_channel_with_capacity(NonZeroUsize::new(1).expect("capacity"));
        let stroke_id = StrokeId::from_bytes([4; 16]);
        let samples = (0..MAX_STROKE_INPUT_BATCH_SAMPLES + 2)
            .map(|index| sample(index as i64, index as u64 + 1))
            .collect::<Vec<_>>();

        let pending = input.append_samples(stroke_id, samples).expect_err("five chunks exceed four slots");
        let InputQueueError::Full(pending) = pending else {
            panic!("expected queue backpressure");
        };
        assert_eq!(pending.command_count(), 1);
        assert_eq!(pending.sample_count(), 2);
        assert!(
            matches!(receiver.receiver.try_recv(), Ok(StrokeInputCommand::Samples { samples, .. }) if samples.len() == MAX_STROKE_INPUT_BATCH_SAMPLES)
        );
        assert!(matches!(receiver.receiver.try_recv(), Err(mpsc::TryRecvError::Empty)));
        input.retry(pending).expect("retry final bounded batch");
        assert!(
            matches!(receiver.receiver.try_recv(), Ok(StrokeInputCommand::Samples { samples, .. }) if samples.len() == 2)
        );
    }

    #[test]
    fn input_actor_budget_defers_commands_without_dropping_or_reordering_them() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([6; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("begin");
        input.end_stroke(stroke_id).expect("end");
        assert_eq!(session.process_input_with_limit(&mut receiver, 1).expect("first actor tick"), 1);
        assert_eq!(session.render_snapshot().active_strokes.len(), 1);
        assert_eq!(session.document().revision, 0);
        assert_eq!(session.process_input_with_limit(&mut receiver, 1).expect("second actor tick"), 1);
        assert!(session.render_snapshot().active_strokes.is_empty());
        assert_eq!(session.document().revision, 1);
    }

    #[test]
    fn rejected_input_is_retained_and_later_commands_cannot_overtake_it() {
        let mut document = document();
        document.layers[0].content = LayerContent::Raster(hanacreate_document::RasterContent::default());
        let mut session = DocumentSession::new(document).expect("valid raster document");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([9; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");
        input.end_stroke(stroke_id).expect("enqueue end");

        assert_eq!(session.process_input(&mut receiver), Err(EditError::StrokeLayerNotStandard(layer_id(1))));
        assert_eq!(receiver.pending_commands(), 1);
        assert_eq!(session.document().revision, 0);

        assert_eq!(session.process_input(&mut receiver), Err(EditError::StrokeLayerNotStandard(layer_id(1))));
        assert_eq!(receiver.pending_commands(), 1);
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn rejected_input_can_only_be_discarded_by_explicit_acknowledgement() {
        let mut document = document();
        document.layers[0].content = LayerContent::Raster(hanacreate_document::RasterContent::default());
        let mut session = DocumentSession::new(document).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([0x35; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("enqueue begin");
        input.end_stroke(stroke_id).expect("enqueue end");

        assert_eq!(session.process_input(&mut receiver), Err(EditError::StrokeLayerNotStandard(layer_id(1))));
        assert_eq!(receiver.pending_commands(), 1);
        assert!(receiver.discard_rejected_command(), "caller explicitly acknowledges the bad begin");
        assert_eq!(receiver.pending_commands(), 0);

        assert_eq!(session.process_input(&mut receiver), Err(EditError::StrokeNotActive(stroke_id)));
        assert_eq!(receiver.pending_commands(), 1, "the end command is not allowed to overtake implicitly");
        assert!(receiver.discard_rejected_command(), "caller explicitly acknowledges the orphan end");
        assert_eq!(receiver.pending_commands(), 0);
    }

    #[test]
    fn cancelling_a_stroke_never_commits_a_document_operation() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let (input, mut receiver) = stroke_input_channel();
        let stroke_id = StrokeId::from_bytes([8; 16]);
        input.begin_stroke(stroke_id, layer_id(1), template(), sample(0, 1)).expect("begin");
        input.cancel_stroke(stroke_id).expect("cancel");
        session.process_input(&mut receiver).expect("process cancel");
        assert!(session.render_snapshot().active_strokes.is_empty());
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn session_rejects_missing_or_corrupt_standard_paint_payloads() {
        let payload = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [7; 32]);
        let mut document = document();
        let LayerContent::StandardPaint(content) = &mut document.layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        content.operations.push(StandardPaintOperation {
            kind: hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload },
        });
        assert!(
            matches!(DocumentSession::new(document.clone()), Err(EditError::MissingPaintPayload(id)) if id == payload)
        );

        let wrong_bytes = b"not the requested digest".to_vec();
        let wrong_store = BTreeMap::from([(*payload.digest(), wrong_bytes)]);
        assert!(
            matches!(DocumentSession::new_with_objects(document, wrong_store), Err(EditError::ObjectDigestMismatch(id)) if id == payload)
        );
    }

    #[test]
    fn procedural_crop_is_one_transaction_and_undo_redo_restore_geometry_and_extent() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let stroke = hanacreate_document::ProceduralStroke {
            payload_version: hanacreate_document::CURRENT_PROCEDURAL_STROKE_VERSION,
            brush_id: hanacreate_document::BrushId::from_bytes([7; 16]),
            brush_version: 1,
            program: template().program,
            base_diameter: template().base_diameter,
            color: template().color,
            blend_mode: template().blend_mode,
            deterministic_seed: 42,
            transform: template().transform,
            samples: vec![sample(12, 1), sample(24, 2)],
        };
        let payload = session.insert_object(stroke.encode_payload().expect("encode"));
        let mut add = Transaction::new();
        add.push(Edit::AppendPaintOperation {
            id: layer_id(1),
            operation: StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload } },
        });
        session.apply(add).expect("add stroke");
        let revision_before_crop = session.document().revision;

        session.crop(CropRect { x: 10, y: 5, width: 80, height: 70 }).expect("crop procedural document");
        assert_eq!(session.document().extent.pixel_size(), Ok((80, 70)));
        assert_eq!(session.document().revision, revision_before_crop + 1);
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint");
        };
        let StandardPaintOperationKind::ProceduralStroke { payload: cropped_payload } = content.operations[0].kind
        else {
            panic!("expected procedural payload");
        };
        let bytes = session.object_bytes(cropped_payload).expect("object provider").expect("cropped payload retained");
        let cropped = hanacreate_document::ProceduralStroke::decode_payload(&bytes).expect("decode cropped stroke");
        assert_eq!(cropped.transform.tx.raw(), -10 * hanacreate_document::Fixed::SCALE);
        assert_eq!(cropped.transform.ty.raw(), -5 * hanacreate_document::Fixed::SCALE);

        session.undo().expect("undo crop");
        assert_eq!(session.document().extent.pixel_size(), Ok((1_920, 1_080)));
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint");
        };
        assert!(
            matches!(content.operations[0].kind, StandardPaintOperationKind::ProceduralStroke { payload: id } if id == payload)
        );
        session.redo().expect("redo crop");
        assert_eq!(session.document().extent.pixel_size(), Ok((80, 70)));
    }

    #[test]
    fn physical_canvas_crop_translates_strokes_in_logical_units_not_pixels() {
        let mut document = document();
        document.extent = CanvasExtent::new(rational(10, 1), rational(10, 1), CanvasUnit::Centimeter, rational(254, 1))
            .expect("physical extent");
        let mut session = DocumentSession::new(document).expect("valid physical session");
        let stroke = hanacreate_document::ProceduralStroke {
            payload_version: hanacreate_document::CURRENT_PROCEDURAL_STROKE_VERSION,
            brush_id: BrushId::from_bytes([6; 16]),
            brush_version: 1,
            program: template().program,
            base_diameter: template().base_diameter,
            color: template().color,
            blend_mode: template().blend_mode,
            deterministic_seed: 43,
            transform: template().transform,
            samples: vec![sample(100, 1)],
        };
        let payload = session.insert_object(stroke.encode_payload().expect("encode"));
        let mut add = Transaction::new();
        add.push(Edit::AppendPaintOperation {
            id: layer_id(1),
            operation: StandardPaintOperation { kind: StandardPaintOperationKind::ProceduralStroke { payload } },
        });
        session.apply(add).expect("add stroke");

        session.crop(CropRect { x: 100, y: 200, width: 500, height: 400 }).expect("crop physical canvas");
        assert_eq!(session.document().extent.pixel_size(), Ok((500, 400)));
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint");
        };
        let StandardPaintOperationKind::ProceduralStroke { payload: cropped_payload } = content.operations[0].kind
        else {
            panic!("expected procedural payload");
        };
        let bytes = session.object_bytes(cropped_payload).expect("object provider").expect("cropped payload");
        let cropped = hanacreate_document::ProceduralStroke::decode_payload(&bytes).expect("decode");
        assert_eq!(cropped.transform.tx.raw(), -hanacreate_document::Fixed::SCALE);
        assert_eq!(cropped.transform.ty.raw(), -2 * hanacreate_document::Fixed::SCALE);
    }

    #[test]
    fn aligned_raster_crop_reuses_content_objects_and_undo_restores_tile_references() {
        let mut document = document();
        document.layers[0].content = LayerContent::Raster(RasterContent {
            tile_size: 64,
            pixel_format: hanacreate_document::PixelFormat::Rgba8Linear,
            tiles: BTreeMap::new(),
        });
        document.layers[0].mask = Some(hanacreate_document::LayerMask {
            id: layer_id(2),
            visible: true,
            content: RasterContent {
                tile_size: 64,
                pixel_format: hanacreate_document::PixelFormat::Rgba8Linear,
                tiles: BTreeMap::new(),
            },
        });
        let mut session = DocumentSession::new(document).expect("valid raster document");
        let tile_id = session.insert_object(vec![0x7f; 64 * 64 * 4]);
        let mut add_tiles = Transaction::new();
        for y in 0..3 {
            for x in 0..3 {
                add_tiles.push(Edit::SetTile {
                    id: layer_id(1),
                    coordinate: TileCoord { x, y },
                    content: Some(tile_id),
                });
                add_tiles.push(Edit::SetMaskTile {
                    id: layer_id(1),
                    coordinate: TileCoord { x, y },
                    content: Some(tile_id),
                });
            }
        }
        session.apply(add_tiles).expect("add raster and mask tiles");
        let object_count = session.objects.len();

        session.crop(CropRect { x: 64, y: 64, width: 128, height: 128 }).expect("aligned raster crop");
        let layer = session.document().layers.first().expect("raster layer");
        let LayerContent::Raster(raster) = &layer.content else { panic!("expected raster content") };
        let expected = BTreeMap::from([
            (TileCoord { x: 0, y: 0 }, tile_id),
            (TileCoord { x: 1, y: 0 }, tile_id),
            (TileCoord { x: 0, y: 1 }, tile_id),
            (TileCoord { x: 1, y: 1 }, tile_id),
        ]);
        assert_eq!(raster.tiles, expected);
        assert_eq!(layer.mask.as_ref().expect("mask").content.tiles, expected);
        assert_eq!(session.objects.len(), object_count, "aligned crops reuse immutable tile objects");

        session.undo().expect("undo raster crop");
        let layer = session.document().layers.first().expect("raster layer");
        let LayerContent::Raster(raster) = &layer.content else { panic!("expected raster content") };
        assert_eq!(raster.tiles.len(), 9);
        assert_eq!(layer.mask.as_ref().expect("mask").content.tiles.len(), 9);
        session.redo().expect("redo raster crop");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        assert_eq!(raster.tiles, expected);
    }

    #[test]
    fn unaligned_raster_crop_streams_across_source_tiles_and_preserves_exact_pixels() {
        let mut document = document();
        let mut tiles = BTreeMap::new();
        let mut objects = BTreeMap::new();
        for tile_y in 0..2u32 {
            for tile_x in 0..2u32 {
                let mut bytes = Vec::with_capacity(256 * 256 * 4);
                for y in 0..256u32 {
                    for x in 0..256u32 {
                        bytes.extend_from_slice(&[
                            ((tile_x * 256 + x) % 256) as u8,
                            ((tile_y * 256 + y) % 256) as u8,
                            17,
                            255,
                        ]);
                    }
                }
                let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
                tiles.insert(TileCoord { x: tile_x as i32, y: tile_y as i32 }, id);
                objects.insert(*id.digest(), bytes);
            }
        }
        document.layers[0].content = LayerContent::Raster(RasterContent {
            tile_size: 256,
            pixel_format: PixelFormat::Rgba8Linear,
            tiles: tiles.clone(),
        });
        let mut session = DocumentSession::new_with_objects(document, objects).expect("valid raster document");

        session.crop(CropRect { x: 200, y: 200, width: 100, height: 100 }).expect("unaligned crop across tiles");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        let cropped_id = raster.tiles[&TileCoord { x: 0, y: 0 }];
        let cropped = session.object_bytes(cropped_id).expect("object provider").expect("cropped tile payload");
        assert_eq!(cropped.len(), 100 * 100 * 4);
        assert_eq!(&cropped[..4], &[200, 200, 17, 255]);
        assert_eq!(&cropped[(56 * 100 + 56) * 4..(56 * 100 + 56) * 4 + 4], &[0, 0, 17, 255]);
        assert_eq!(&cropped[(99 * 100 + 99) * 4..(99 * 100 + 99) * 4 + 4], &[43, 43, 17, 255]);

        session.undo().expect("undo streamed crop");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        assert_eq!(raster.tiles, tiles);
        session.redo().expect("redo streamed crop");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        assert_eq!(raster.tiles.get(&TileCoord { x: 0, y: 0 }), Some(&cropped_id));
    }

    #[test]
    fn unaligned_extent_crop_reuses_complete_interior_tiles() {
        let mut document = document();
        let mut tiles = BTreeMap::new();
        let mut objects = BTreeMap::new();
        for tile_y in 0..3u8 {
            for tile_x in 0..3u8 {
                let fill = tile_y * 3 + tile_x + 1;
                let bytes = vec![fill; 64 * 64 * 4];
                let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
                tiles.insert(TileCoord { x: i32::from(tile_x), y: i32::from(tile_y) }, id);
                objects.insert(*id.digest(), bytes);
            }
        }
        document.layers[0].content = LayerContent::Raster(RasterContent {
            tile_size: 64,
            pixel_format: PixelFormat::Rgba8Linear,
            tiles: tiles.clone(),
        });
        let mut session = DocumentSession::new_with_objects(document, objects).expect("valid raster document");
        let original_object_count = session.objects.len();
        let retained = tiles[&TileCoord { x: 1, y: 1 }];

        session.crop(CropRect { x: 64, y: 64, width: 100, height: 100 }).expect("unaligned extent crop");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        assert_eq!(raster.tiles[&TileCoord { x: 0, y: 0 }], retained);
        assert_eq!(raster.tiles.len(), 4);
        assert_eq!(
            session.objects.len(),
            original_object_count + 3,
            "only the three partial edge tiles need new objects"
        );
    }

    #[test]
    fn unaligned_crop_preserves_rgba16_float_tile_bytes() {
        let mut document = document();
        let mut source = Vec::with_capacity(64 * 64 * 8);
        for y in 0..64u8 {
            for x in 0..64u8 {
                source.extend_from_slice(&[x, y, 1, 2, 3, 4, 5, 6]);
            }
        }
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&source).into());
        document.layers[0].content = LayerContent::Raster(RasterContent {
            tile_size: 64,
            pixel_format: PixelFormat::Rgba16FloatLinear,
            tiles: BTreeMap::from([(TileCoord { x: 0, y: 0 }, id)]),
        });
        let mut session = DocumentSession::new_with_objects(document, BTreeMap::from([(*id.digest(), source)]))
            .expect("valid RGBA16 raster document");

        session.crop(CropRect { x: 1, y: 1, width: 10, height: 10 }).expect("RGBA16 crop");
        let LayerContent::Raster(raster) = &session.document().layers[0].content else {
            panic!("expected raster content")
        };
        let output = session
            .object_bytes(raster.tiles[&TileCoord { x: 0, y: 0 }])
            .expect("object provider")
            .expect("cropped payload");
        assert_eq!(output.len(), 10 * 10 * 8);
        assert_eq!(&output[..8], &[1, 1, 1, 2, 3, 4, 5, 6]);
        assert_eq!(&output[99 * 8..100 * 8], &[10, 10, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn crop_rejects_pixel_native_content_without_changing_document_or_objects() {
        let mut document = document();
        let checkpoint = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest([]).into());
        document.layers[0].content = LayerContent::StandardPaint(StandardPaintContent {
            operations: vec![StandardPaintOperation {
                kind: StandardPaintOperationKind::PixelEffect(hanacreate_document::PixelEffectOperation {
                    kind: hanacreate_document::PixelEffectKind::WetMix,
                    source_checkpoint: checkpoint,
                    output_checkpoint: checkpoint,
                    sampling_dpi: 300,
                }),
            }],
            checkpoints: BTreeMap::from([(TileCoord { x: 0, y: 0 }, checkpoint)]),
            rasterization_boundaries: Vec::new(),
        });
        let mut session =
            DocumentSession::new_with_objects(document, BTreeMap::from([(*checkpoint.digest(), Vec::new())]))
                .expect("valid pixel-native document");
        let before = session.immutable_document();
        let object_count = session.objects.len();
        assert_eq!(
            session.crop(CropRect { x: 0, y: 0, width: 50, height: 50 }),
            Err(EditError::CropUnsupportedContent(layer_id(1)))
        );
        assert_eq!(session.document(), before.as_ref());
        assert_eq!(session.objects.len(), object_count);
    }

    #[test]
    fn crop_failure_discards_prepared_tile_objects_and_keeps_the_old_revision() {
        let mut document = document();
        let source = vec![91; 256 * 256 * 4];
        let source_id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&source).into());
        document.layers[0].content = LayerContent::Raster(RasterContent {
            tile_size: 256,
            pixel_format: PixelFormat::Rgba8Linear,
            tiles: BTreeMap::from([(TileCoord { x: 0, y: 0 }, source_id)]),
        });
        document.layers.push(Layer {
            id: layer_id(2),
            name: "Unsupported vector".into(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::Vector(hanacreate_document::VectorContent { scene: None }),
        });
        let mut session = DocumentSession::new_with_objects(document, BTreeMap::from([(*source_id.digest(), source)]))
            .expect("valid document");
        let before = session.immutable_document();
        let object_count = session.objects.len();

        assert_eq!(
            session.crop(CropRect { x: 1, y: 1, width: 100, height: 100 }),
            Err(EditError::CropUnsupportedContent(layer_id(2)))
        );
        assert_eq!(session.document(), before.as_ref());
        assert_eq!(session.objects.len(), object_count);
    }

    #[test]
    fn crop_rejects_out_of_bounds_rect_without_mutation() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let before = session.immutable_document();
        assert_eq!(
            session.crop(CropRect { x: 1_910, y: 1_070, width: 20, height: 20 }),
            Err(EditError::InvalidCropRect)
        );
        assert_eq!(session.document(), before.as_ref());
    }

    #[test]
    fn appending_a_missing_payload_rolls_back_the_entire_transaction() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let payload = ContentId::new(hanacreate_document::DigestAlgorithm::Sha256, [8; 32]);
        let mut transaction = Transaction::new();
        transaction.push(Edit::AppendPaintOperation {
            id: layer_id(1),
            operation: StandardPaintOperation {
                kind: hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload },
            },
        });
        assert!(matches!(session.apply(transaction), Err(EditError::MissingPaintPayload(id)) if id == payload));
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        assert!(content.operations.is_empty());
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn typed_standard_paint_operations_participate_in_undo_and_redo() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let payload = session.insert_object(test_stroke().encode_payload().expect("encode stroke"));
        let operation = StandardPaintOperation {
            kind: hanacreate_document::StandardPaintOperationKind::ProceduralStroke { payload },
        };
        let mut transaction = Transaction::new();
        transaction.push(Edit::AppendPaintOperation { id: layer_id(1), operation });
        session.apply(transaction).expect("append typed paint operation");
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        assert_eq!(content.operations.len(), 1);
        session.undo().expect("undo paint operation");
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        assert!(content.operations.is_empty());
        session.redo().expect("redo paint operation");
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        assert_eq!(content.operations.len(), 1);
    }

    #[test]
    fn pixel_native_operations_make_standard_layer_mixed_resolution() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let source_checkpoint = session.insert_object(b"source pixel checkpoint".to_vec());
        let output_checkpoint = session.insert_object(b"output pixel checkpoint".to_vec());
        let pixel_effect = StandardPaintOperation {
            kind: hanacreate_document::StandardPaintOperationKind::PixelEffect(
                hanacreate_document::PixelEffectOperation {
                    kind: hanacreate_document::PixelEffectKind::Smudge,
                    source_checkpoint,
                    output_checkpoint,
                    sampling_dpi: 300,
                },
            ),
        };
        let mut transaction = Transaction::new();
        transaction.push(Edit::AppendPaintOperation { id: layer_id(1), operation: pixel_effect });
        session.apply(transaction).expect("apply raster operation");

        assert_eq!(session.document().layers[0].resolution_capability(), ResolutionCapability::Mixed);
    }

    #[test]
    fn pixel_native_operation_with_missing_checkpoint_rolls_back() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let source_checkpoint = session.insert_object(b"available source checkpoint".to_vec());
        let missing_checkpoint = content_id(99);
        let operation = StandardPaintOperation {
            kind: hanacreate_document::StandardPaintOperationKind::PixelEffect(
                hanacreate_document::PixelEffectOperation {
                    kind: hanacreate_document::PixelEffectKind::Smudge,
                    source_checkpoint,
                    output_checkpoint: missing_checkpoint,
                    sampling_dpi: 300,
                },
            ),
        };
        let mut transaction = Transaction::new();
        transaction.push(Edit::AppendPaintOperation { id: layer_id(1), operation });

        assert!(matches!(
            session.apply(transaction),
            Err(EditError::MissingContentObject(id)) if id == missing_checkpoint
        ));
        let LayerContent::StandardPaint(content) = &session.document().layers[0].content else {
            panic!("expected Standard Paint layer");
        };
        assert!(content.operations.is_empty());
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn nested_duplicate_ids_roll_back_the_whole_transaction() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let duplicate_group = Layer {
            id: layer_id(2),
            name: "Invalid group".into(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::Group(hanacreate_document::GroupContent {
                children: vec![Layer::standard(layer_id(1), "Duplicate nested child")],
            }),
        };
        let mut transaction = Transaction::new();
        transaction.push(Edit::SetVisibility { id: layer_id(1), visible: false });
        transaction.push(Edit::InsertLayer { parent: None, index: 1, layer: duplicate_group });

        assert!(matches!(session.apply(transaction), Err(EditError::Document(_))));
        assert!(session.document().layers[0].visible);
        assert_eq!(session.document().layers.len(), 1);
        assert_eq!(session.document().revision, 0);
    }

    #[test]
    fn duplicate_layer_ids_are_rejected_without_mutation() {
        let mut session = DocumentSession::new(document()).expect("valid session");
        let mut transaction = Transaction::new();
        transaction.push(Edit::InsertLayer {
            parent: None,
            index: 1,
            layer: Layer::standard(layer_id(1), "Duplicate"),
        });

        assert_eq!(session.apply(transaction), Err(EditError::DuplicateLayerId(layer_id(1))));
        assert_eq!(session.document().layers.len(), 1);
    }

    #[test]
    fn nested_layer_removal_restores_its_parent_and_position() {
        let mut doc = document();
        let group_id = layer_id(2);
        let child_id = layer_id(3);
        doc.layers.push(Layer {
            id: group_id,
            name: "Group".into(),
            visible: true,
            opacity: Opacity::OPAQUE,
            blend_mode: BlendMode::Normal,
            clipped: false,
            mask: None,
            content: LayerContent::Group(hanacreate_document::GroupContent {
                children: vec![Layer {
                    id: layer_id(4),
                    name: "Nested group".into(),
                    visible: true,
                    opacity: Opacity::OPAQUE,
                    blend_mode: BlendMode::Normal,
                    clipped: false,
                    mask: None,
                    content: LayerContent::Group(hanacreate_document::GroupContent {
                        children: vec![Layer::standard(child_id, "Child")],
                    }),
                }],
            }),
        });
        let mut session = DocumentSession::new(doc).expect("valid nested document");

        let mut remove = Transaction::new();
        remove.push(Edit::RemoveLayer { id: child_id });
        session.apply(remove).expect("remove child");
        session.undo().expect("restore child");

        assert!(matches!(session.document().layers[1].content, LayerContent::Group(_)));
        let LayerContent::Group(group) = &session.document().layers[1].content else {
            return;
        };
        assert!(matches!(group.children[0].content, LayerContent::Group(_)));
        let LayerContent::Group(nested) = &group.children[0].content else {
            return;
        };
        assert_eq!(nested.children[0].id, child_id);
    }
}
