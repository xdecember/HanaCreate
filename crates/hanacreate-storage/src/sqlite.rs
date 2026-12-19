//! SQLite-backed working document store. Immutable content objects and revision metadata are
//! committed atomically. Large objects can be streamed directly into SQLite incremental BLOB I/O.

use super::{StorageError, collect_content_digests};
use hanacreate_document::{ContentId, ContentObjectProvider, DigestAlgorithm, Document};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const SCHEMA_VERSION: i64 = 1;
const COPY_BUFFER_BYTES: usize = 64 * 1024;
const MAX_SQLITE_BLOB_BYTES: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SaveBoundary {
    Objects,
    Revision,
    Ownership,
    CurrentPointer,
}

/// Supplies immutable object bytes without requiring the storage layer to materialize them.
pub trait StreamObjectSource {
    fn object_len(&self, id: ContentId) -> Result<u64, StorageError>;
    fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SqliteRevision {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub document_revision: u64,
    pub saved_at_unix_ms: u64,
    pub label: Option<String>,
    pub document: Document,
    pub object_bytes: u64,
}

/// Lightweight history-list row. It deliberately excludes the serialized document graph and
/// object payloads so a Version History panel can list many revisions without loading them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SqliteRevisionSummary {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub document_revision: u64,
    pub saved_at_unix_ms: u64,
    pub label: Option<String>,
    pub object_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SqliteSaveReport {
    pub revision_id: i64,
    pub objects_inserted: usize,
    pub objects_reused: usize,
    pub streamed_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SqliteMetrics {
    pub revisions: u64,
    pub unique_objects: u64,
    pub unique_object_bytes: u64,
    pub database_pages: u64,
    pub page_size: u64,
}

/// Durable-work state for scheduling checkpoints from actual outstanding work, rather than a
/// fixed autosave interval. Throughput is supplied by the platform's measured storage telemetry.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DurabilityProgress {
    pub latest_accepted_revision: Option<u64>,
    pub latest_durable_revision: Option<u64>,
    pub oldest_undurable_revision: Option<u64>,
    pub pending_transactions: u64,
    pub pending_journal_bytes: u64,
    pub oldest_pending_sequence: Option<i64>,
    pub newest_pending_sequence: Option<i64>,
}

impl DurabilityProgress {
    /// Estimates journal write time using caller-supplied measured throughput. Returns `None`
    /// when there is no pending work or no valid throughput measurement. This is a lower-bound
    /// estimate; checkpoint serialization and object writes are additional measured costs.
    pub fn estimated_journal_write_ns(self, measured_bytes_per_second: u64) -> Option<u64> {
        if self.pending_journal_bytes == 0 || measured_bytes_per_second == 0 {
            return None;
        }
        let numerator = u128::from(self.pending_journal_bytes) * 1_000_000_000;
        let denominator = u128::from(measured_bytes_per_second);
        let rounded = numerator.saturating_add(denominator - 1) / denominator;
        Some(u64::try_from(rounded).unwrap_or(u64::MAX))
    }
}

/// One accepted editing transaction waiting to be covered by a durable document checkpoint.
/// The payload is versioned and opaque to storage; the engine/session owns its encoding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalEntry {
    pub sequence: i64,
    pub transaction_id: [u8; 16],
    pub document_revision: u64,
    pub payload_version: u16,
    pub payload: Vec<u8>,
}

/// Recovery classification derived from persisted evidence, never from a manifest alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryConfidence {
    Complete,
    PendingEdits,
    NoCheckpoint,
    Unrecoverable,
}

/// A concrete reason an artwork cannot currently be declared fully recoverable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecoveryIssue {
    MissingDependency(ContentId),
    CorruptObject(ContentId),
    InvalidOwnership(String),
    DamagedDatabase(String),
    StorageUnavailable(String),
}

/// A bounded summary of what was verified while opening or diagnosing an artwork.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryReport {
    pub confidence: RecoveryConfidence,
    pub checkpoint_revision: Option<u64>,
    pub verified_objects: u64,
    pub verified_object_bytes: u64,
    pub pending_transactions: u64,
    pub oldest_pending_revision: Option<u64>,
    pub newest_pending_revision: Option<u64>,
    pub issue: Option<RecoveryIssue>,
}

pub struct SqliteDocumentStore {
    connection: Connection,
}

fn read_object_row_to(
    connection: &Connection,
    id: ContentId,
    row_id: i64,
    expected_length: i64,
    output: &mut dyn Write,
) -> Result<u64, StorageError> {
    let mut blob = connection.blob_open("main", "objects", "payload", row_id, true)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; COPY_BUFFER_BYTES];
    let mut copied = 0u64;
    loop {
        let read = blob.read(&mut buffer).map_err(StorageError::Io)?;
        if read == 0 {
            break;
        }
        let chunk = buffer.get(..read).ok_or_else(|| {
            StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "SQLite returned an invalid BLOB read length",
            ))
        })?;
        hasher.update(chunk);
        output.write_all(chunk).map_err(StorageError::Io)?;
        copied = copied.saturating_add(read as u64);
    }
    let actual: [u8; 32] = hasher.finalize().into();
    if actual != *id.digest() {
        return Err(StorageError::DigestMismatch(id));
    }
    let expected = u64::try_from(expected_length).unwrap_or(0);
    if copied != expected {
        return Err(StorageError::StreamLengthMismatch { expected, written: copied });
    }
    Ok(copied)
}

/// A revision-scoped, on-demand object source. It verifies ownership and SHA-256 on every
/// cache miss, then retains only a bounded FIFO working set. The SQLite connection is serialized
/// behind a mutex; callers can share the provider between render and document workers.
pub struct SqliteRevisionObjectProvider {
    store: Mutex<SqliteDocumentStore>,
    revision_ids: Mutex<BTreeSet<i64>>,
    max_cache_bytes: AtomicU64,
    cache: Mutex<RevisionObjectCache>,
}

#[derive(Default)]
struct RevisionObjectCache {
    objects: BTreeMap<[u8; 32], Arc<[u8]>>,
    order: VecDeque<[u8; 32]>,
    bytes: u64,
    loads: u64,
}

impl SqliteRevisionObjectProvider {
    pub fn open(path: impl AsRef<Path>, revision_id: i64, max_cache_bytes: u64) -> Result<Self, StorageError> {
        let store = SqliteDocumentStore::open(path)?;
        let exists: bool = store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1)",
            params![revision_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(StorageError::Manifest(format!("revision {revision_id} does not exist")));
        }
        Ok(Self {
            store: Mutex::new(store),
            revision_ids: Mutex::new(BTreeSet::from([revision_id])),
            max_cache_bytes: AtomicU64::new(max_cache_bytes),
            cache: Mutex::new(RevisionObjectCache::default()),
        })
    }

    /// Adds a committed generation as another ownership root for this live session. Keeping
    /// both roots lets snapshots and the active document resolve shared objects across saves.
    pub fn add_revision(&self, revision_id: i64) -> Result<(), StorageError> {
        let store =
            self.store.lock().map_err(|_| StorageError::Manifest("SQLite object provider lock is poisoned".into()))?;
        let exists: bool = store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1)",
            params![revision_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(StorageError::Manifest(format!(
                "revision {revision_id} does not exist in the provider database"
            )));
        }
        self.revision_ids
            .lock()
            .map_err(|_| StorageError::Manifest("revision ownership lock is poisoned".into()))?
            .insert(revision_id);
        Ok(())
    }

    fn owned_revisions(&self) -> Result<Vec<i64>, String> {
        self.revision_ids
            .lock()
            .map(|revisions| revisions.iter().copied().collect())
            .map_err(|_| "revision ownership lock is poisoned".to_owned())
    }

    /// Reconciles cache residency with a newly measured memory budget.
    pub fn set_cache_budget(&self, max_cache_bytes: u64) {
        self.max_cache_bytes.store(max_cache_bytes, Ordering::Relaxed);
        let mut cache = match self.cache.lock() {
            Ok(cache) => cache,
            Err(poisoned) => {
                let mut cache = poisoned.into_inner();
                cache.objects.clear();
                cache.order.clear();
                cache.bytes = 0;
                cache
            }
        };
        while cache.bytes > max_cache_bytes {
            let Some(oldest) = cache.order.pop_front() else {
                break;
            };
            if let Some(evicted) = cache.objects.remove(&oldest) {
                cache.bytes = cache.bytes.saturating_sub(u64::try_from(evicted.len()).unwrap_or(u64::MAX));
            }
        }
    }

    /// Number of cached objects, retained bytes, and cache misses served from SQLite.
    pub fn cache_stats(&self) -> Result<(usize, u64, u64), StorageError> {
        let cache = self.cache.lock().map_err(|_| StorageError::Manifest("object cache lock is poisoned".into()))?;
        Ok((cache.objects.len(), cache.bytes, cache.loads))
    }
}

impl ContentObjectProvider for SqliteRevisionObjectProvider {
    fn contains_object(&self, id: ContentId) -> Result<bool, String> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(format!("unsupported content digest: {:?}", id.algorithm()));
        }
        let revisions = self.owned_revisions()?;
        let store = self.store.lock().map_err(|_| "SQLite object provider lock is poisoned".to_owned())?;
        for revision_id in revisions {
            let owned: bool = store
                .connection
                .query_row(
                    "SELECT EXISTS(
                        SELECT 1 FROM revision_objects ro
                        JOIN objects o ON o.object_id=ro.object_id
                        WHERE ro.revision_id=?1 AND ro.object_id=?2
                    )",
                    params![revision_id, id.digest().as_slice()],
                    |row| row.get(0),
                )
                .map_err(|error| error.to_string())?;
            if owned {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn object_len(&self, id: ContentId) -> Result<Option<u64>, String> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(format!("unsupported content digest: {:?}", id.algorithm()));
        }
        let revisions = self.owned_revisions()?;
        let store = self.store.lock().map_err(|_| "SQLite object provider lock is poisoned".to_owned())?;
        for revision_id in revisions {
            let length: Option<i64> = store
                .connection
                .query_row(
                    "SELECT o.byte_length
                     FROM revision_objects ro
                     JOIN objects o ON o.object_id=ro.object_id
                     WHERE ro.revision_id=?1 AND ro.object_id=?2",
                    params![revision_id, id.digest().as_slice()],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            if let Some(length) = length {
                return u64::try_from(length).map(Some).map_err(|_| "SQLite object length is negative".to_owned());
            }
        }
        Ok(None)
    }

    fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<Option<u64>, String> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(format!("unsupported content digest: {:?}", id.algorithm()));
        }
        let revisions = self.owned_revisions()?;
        let store = self.store.lock().map_err(|_| "SQLite object provider lock is poisoned".to_owned())?;
        for revision_id in revisions {
            match store.read_revision_object_to(revision_id, id, output) {
                Ok(length) => return Ok(Some(length)),
                Err(StorageError::MissingObject(_)) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(None)
    }

    fn load_object(&self, id: ContentId) -> Result<Option<Arc<[u8]>>, String> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(format!("unsupported content digest: {:?}", id.algorithm()));
        }
        {
            let cache = self.cache.lock().map_err(|_| "object cache lock is poisoned".to_owned())?;
            if let Some(bytes) = cache.objects.get(id.digest()) {
                return Ok(Some(Arc::clone(bytes)));
            }
        }
        let revisions = self.owned_revisions()?;
        let mut bytes = Vec::new();
        {
            let store = self.store.lock().map_err(|_| "SQLite object provider lock is poisoned".to_owned())?;
            let mut found = false;
            for revision_id in revisions {
                match store.read_revision_object_to(revision_id, id, &mut bytes) {
                    Ok(_) => {
                        found = true;
                        break;
                    }
                    Err(StorageError::MissingObject(_)) => {}
                    Err(error) => return Err(error.to_string()),
                }
            }
            if !found {
                return Ok(None);
            }
        }
        let bytes: Arc<[u8]> = Arc::from(bytes);
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let mut cache = self.cache.lock().map_err(|_| "object cache lock is poisoned".to_owned())?;
        cache.loads = cache.loads.saturating_add(1);
        // Another worker may have filled this key while SQLite was being read. Reuse its
        // resident Arc rather than double-counting bytes or inserting duplicate FIFO entries.
        if let Some(existing) = cache.objects.get(id.digest()) {
            return Ok(Some(Arc::clone(existing)));
        }
        let max_cache_bytes = self.max_cache_bytes.load(Ordering::Relaxed);
        if length <= max_cache_bytes {
            while cache.bytes.saturating_add(length) > max_cache_bytes {
                let Some(oldest) = cache.order.pop_front() else {
                    break;
                };
                if let Some(evicted) = cache.objects.remove(&oldest) {
                    cache.bytes = cache.bytes.saturating_sub(u64::try_from(evicted.len()).unwrap_or(u64::MAX));
                }
            }
            cache.bytes = cache.bytes.saturating_add(length);
            cache.order.push_back(*id.digest());
            cache.objects.insert(*id.digest(), Arc::clone(&bytes));
        }
        Ok(Some(bytes))
    }
}

impl SqliteDocumentStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let connection = Connection::open(path)?;
        Self::initialize(connection, true)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        Self::initialize(Connection::open_in_memory()?, false)
    }

    fn initialize(connection: Connection, file_backed: bool) -> Result<Self, StorageError> {
        connection.pragma_update(None, "foreign_keys", "ON")?;
        // FULL makes a committed revision durable across power loss, not only process crashes.
        connection.pragma_update(None, "synchronous", "FULL")?;
        if file_backed {
            connection.pragma_update(None, "journal_mode", "WAL")?;
        }
        connection.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS store_meta (
                 key TEXT PRIMARY KEY NOT NULL,
                 value INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS objects (
                 row_id INTEGER PRIMARY KEY,
                 object_id BLOB NOT NULL UNIQUE CHECK(length(object_id) = 32),
                 payload BLOB NOT NULL,
                 byte_length INTEGER NOT NULL CHECK(byte_length >= 0)
             );
             CREATE TABLE IF NOT EXISTS revisions (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 parent_id INTEGER REFERENCES revisions(id) ON DELETE SET NULL,
                 document_revision INTEGER NOT NULL,
                 saved_at_unix_ms INTEGER NOT NULL,
                 label TEXT,
                 document_json BLOB NOT NULL,
                 object_bytes INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS revision_objects (
                 revision_id INTEGER NOT NULL REFERENCES revisions(id) ON DELETE CASCADE,
                 object_id BLOB NOT NULL REFERENCES objects(object_id) ON DELETE RESTRICT,
                 PRIMARY KEY(revision_id, object_id)
             );
             CREATE TABLE IF NOT EXISTS edit_journal (
                 sequence INTEGER PRIMARY KEY AUTOINCREMENT,
                 transaction_id BLOB NOT NULL UNIQUE CHECK(length(transaction_id) = 16),
                 document_revision INTEGER NOT NULL CHECK(document_revision > 0),
                 payload_version INTEGER NOT NULL CHECK(payload_version > 0),
                 payload BLOB NOT NULL
             );
             CREATE INDEX IF NOT EXISTS edit_journal_revision_idx ON edit_journal(document_revision);
             CREATE TABLE IF NOT EXISTS journal_objects (
                 sequence INTEGER NOT NULL REFERENCES edit_journal(sequence) ON DELETE CASCADE,
                 object_id BLOB NOT NULL REFERENCES objects(object_id) ON DELETE RESTRICT,
                 PRIMARY KEY(sequence, object_id)
             );
             CREATE TABLE IF NOT EXISTS journal_receipts (
                 transaction_id BLOB PRIMARY KEY NOT NULL CHECK(length(transaction_id) = 16),
                 sequence INTEGER NOT NULL,
                 document_revision INTEGER NOT NULL,
                 payload_version INTEGER NOT NULL,
                 payload_hash BLOB NOT NULL CHECK(length(payload_hash) = 32)
             );
             CREATE INDEX IF NOT EXISTS revisions_parent_idx ON revisions(parent_id);
             INSERT OR IGNORE INTO store_meta(key, value) VALUES('schema_version', 1);
             COMMIT;",
        )?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS journal_objects (
                sequence INTEGER NOT NULL REFERENCES edit_journal(sequence) ON DELETE CASCADE,
                object_id BLOB NOT NULL REFERENCES objects(object_id) ON DELETE RESTRICT,
                PRIMARY KEY(sequence, object_id)
            );",
        )?;
        let schema: i64 =
            connection.query_row("SELECT value FROM store_meta WHERE key='schema_version'", [], |row| row.get(0))?;
        if schema != SCHEMA_VERSION {
            return Err(StorageError::Manifest(format!("unsupported SQLite document schema {schema}")));
        }
        Ok(Self { connection })
    }

    /// Appends one durable edit or input command and all of its newly referenced content objects
    /// in one SQLite transaction. Several ordered input commands may target the same next
    /// document revision while a stroke is active; sequence is the event order. The journal
    /// receipt is not visible until every dependency is hashed and durable.
    pub fn append_journal_with_objects(
        &mut self,
        transaction_id: [u8; 16],
        document_revision: u64,
        payload_version: u16,
        payload: &[u8],
        source: &dyn StreamObjectSource,
        dependencies: &[ContentId],
    ) -> Result<i64, StorageError> {
        if document_revision == 0 || payload_version == 0 {
            return Err(StorageError::Manifest("journal revision and payload version must be non-zero".into()));
        }
        let revision = i64::try_from(document_revision)
            .map_err(|_| StorageError::Manifest("journal revision exceeds SQLite integer range".into()))?;
        let version = i64::from(payload_version);
        let mut unique = BTreeSet::new();
        for id in dependencies {
            if id.algorithm() != DigestAlgorithm::Sha256 {
                return Err(StorageError::Manifest("journal dependencies must use SHA-256".into()));
            }
            unique.insert(*id.digest());
        }
        let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let payload_hash: [u8; 32] = Sha256::digest(payload).into();
        let existing: Option<(i64, i64, i64, Vec<u8>)> = transaction.query_row(
            "SELECT sequence, document_revision, payload_version, payload_hash FROM journal_receipts WHERE transaction_id=?1",
            params![transaction_id.as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ).optional()?;
        if let Some((sequence, stored_revision, stored_version, stored_hash)) = existing {
            if stored_revision != revision || stored_version != version || stored_hash != payload_hash {
                return Err(StorageError::Manifest("journal transaction ID was reused with different content".into()));
            }
            transaction.commit()?;
            return Ok(sequence);
        }
        let latest_journal: Option<i64> =
            transaction.query_row("SELECT MAX(document_revision) FROM edit_journal", [], |row| row.get(0))?;
        let checkpoint: Option<i64> = transaction.query_row(
            "SELECT r.document_revision FROM store_meta m JOIN revisions r ON r.id=m.value WHERE m.key='current_revision'",
            [], |row| row.get(0),
        ).optional()?;
        if latest_journal.into_iter().chain(checkpoint).max().is_some_and(|latest| revision < latest) {
            return Err(StorageError::Manifest(
                "journal document revisions must not precede the latest accepted revision".into(),
            ));
        }
        let mut streamed = 0u64;
        for digest in &unique {
            let id = ContentId::new(DigestAlgorithm::Sha256, *digest);
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM objects WHERE object_id=?1)",
                params![digest.as_slice()],
                |row| row.get(0),
            )?;
            if exists {
                continue;
            }
            let length = source.object_len(id)?;
            if length > MAX_SQLITE_BLOB_BYTES {
                return Err(StorageError::Manifest(
                    "journal dependency exceeds SQLite's configured 1 GB BLOB limit".into(),
                ));
            }
            let sqlite_length = i64::try_from(length)
                .map_err(|_| StorageError::Manifest("journal dependency exceeds SQLite BLOB size limit".into()))?;
            transaction.execute(
                "INSERT INTO objects(object_id, payload, byte_length) VALUES(?1, zeroblob(?2), ?2)",
                params![digest.as_slice(), sqlite_length],
            )?;
            let row_id = transaction.last_insert_rowid();
            if length == 0 {
                let hash: [u8; 32] = Sha256::digest([]).into();
                if hash != *digest {
                    return Err(StorageError::DigestMismatch(id));
                }
            } else {
                let blob = transaction.blob_open("main", "objects", "payload", row_id, false)?;
                let mut writer = HashingBlobWriter::new(blob);
                source.write_object(id, &mut writer)?;
                if writer.bytes_written != length {
                    return Err(StorageError::StreamLengthMismatch { expected: length, written: writer.bytes_written });
                }
                let hash: [u8; 32] = writer.hasher.finalize().into();
                if hash != *digest {
                    return Err(StorageError::DigestMismatch(id));
                }
                streamed = streamed.saturating_add(length);
            }
        }
        transaction.execute(
            "INSERT INTO edit_journal(transaction_id, document_revision, payload_version, payload) VALUES(?1, ?2, ?3, ?4)",
            params![transaction_id.as_slice(), revision, version, payload],
        )?;
        let sequence = transaction.last_insert_rowid();
        for digest in unique {
            transaction.execute(
                "INSERT INTO journal_objects(sequence, object_id) VALUES(?1, ?2)",
                params![sequence, digest.as_slice()],
            )?;
        }
        transaction.execute(
            "INSERT INTO journal_receipts(transaction_id, sequence, document_revision, payload_version, payload_hash) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![transaction_id.as_slice(), sequence, revision, version, payload_hash.as_slice()],
        )?;
        let _ = streamed;
        transaction.commit()?;
        Ok(sequence)
    }

    pub fn save(
        &mut self,
        document: &Document,
        source: &dyn StreamObjectSource,
        saved_at_unix_ms: u64,
        label: Option<&str>,
    ) -> Result<SqliteSaveReport, StorageError> {
        self.save_with_hook(document, source, saved_at_unix_ms, label, |_| Ok(()))
    }

    fn save_with_hook(
        &mut self,
        document: &Document,
        source: &dyn StreamObjectSource,
        saved_at_unix_ms: u64,
        label: Option<&str>,
        mut at_boundary: impl FnMut(SaveBoundary) -> Result<(), StorageError>,
    ) -> Result<SqliteSaveReport, StorageError> {
        document.validate()?;
        let mut object_ids = std::collections::BTreeSet::new();
        collect_content_digests(document, &mut object_ids)?;
        let json = serde_json::to_vec(document).map_err(|error| StorageError::Manifest(error.to_string()))?;
        let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parent_id: Option<i64> = transaction
            .query_row("SELECT value FROM store_meta WHERE key='current_revision'", [], |row| row.get(0))
            .optional()?;
        let mut inserted = 0usize;
        let mut reused = 0usize;
        let mut streamed_bytes = 0u64;
        let mut object_bytes = 0u64;
        for digest in &object_ids {
            let id = ContentId::new(DigestAlgorithm::Sha256, *digest);
            let existing: Option<i64> = transaction
                .query_row("SELECT byte_length FROM objects WHERE object_id=?1", params![digest.as_slice()], |row| {
                    row.get(0)
                })
                .optional()?;
            if let Some(length) = existing {
                object_bytes = object_bytes.saturating_add(u64::try_from(length).unwrap_or(0));
                reused += 1;
                continue;
            }
            let length = source.object_len(id)?;
            if length > MAX_SQLITE_BLOB_BYTES {
                return Err(StorageError::Manifest("object exceeds SQLite's configured 1 GB BLOB limit".into()));
            }
            let sqlite_length = i64::try_from(length)
                .map_err(|_| StorageError::Manifest("object exceeds SQLite's BLOB size limit".into()))?;
            transaction.execute(
                "INSERT INTO objects(object_id, payload, byte_length) VALUES(?1, zeroblob(?2), ?2)",
                params![digest.as_slice(), sqlite_length],
            )?;
            let row_id = transaction.last_insert_rowid();
            let written = if length == 0 {
                let hash: [u8; 32] = Sha256::digest([]).into();
                if hash != *digest {
                    return Err(StorageError::DigestMismatch(id));
                }
                0
            } else {
                let blob = transaction.blob_open("main", "objects", "payload", row_id, false)?;
                let mut writer = HashingBlobWriter::new(blob);
                source.write_object(id, &mut writer)?;
                let written = writer.bytes_written;
                let hash: [u8; 32] = writer.hasher.finalize().into();
                if written != length {
                    return Err(StorageError::StreamLengthMismatch { expected: length, written });
                }
                if hash != *digest {
                    return Err(StorageError::DigestMismatch(id));
                }
                written
            };
            inserted += 1;
            streamed_bytes = streamed_bytes.saturating_add(written);
            object_bytes = object_bytes.saturating_add(written);
        }
        at_boundary(SaveBoundary::Objects)?;
        let parent_document_revision = match parent_id {
            Some(id) => transaction
                .query_row("SELECT document_revision FROM revisions WHERE id=?1", params![id], |row| {
                    row.get::<_, i64>(0)
                })
                .optional()?,
            None => None,
        };
        let document_revision = i64::try_from(document.revision)
            .map_err(|_| StorageError::Manifest("document revision exceeds SQLite integer range".into()))?;
        if let Some(previous) = parent_document_revision
            && document_revision < previous
        {
            return Err(StorageError::RevisionWentBack {
                stored: u64::try_from(previous).unwrap_or(0),
                next: document.revision,
            });
        }
        let saved_at = i64::try_from(saved_at_unix_ms)
            .map_err(|_| StorageError::Manifest("timestamp exceeds SQLite integer range".into()))?;
        let object_bytes_sql = i64::try_from(object_bytes)
            .map_err(|_| StorageError::Manifest("object storage size exceeds SQLite integer range".into()))?;
        transaction.execute(
            "INSERT INTO revisions(parent_id, document_revision, saved_at_unix_ms, label, document_json, object_bytes)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![parent_id, document_revision, saved_at, label, json, object_bytes_sql],
        )?;
        let revision_id = transaction.last_insert_rowid();
        at_boundary(SaveBoundary::Revision)?;
        {
            let mut statement =
                transaction.prepare("INSERT INTO revision_objects(revision_id, object_id) VALUES(?1, ?2)")?;
            for digest in &object_ids {
                statement.execute(params![revision_id, digest.as_slice()])?;
            }
        }
        at_boundary(SaveBoundary::Ownership)?;
        transaction.execute(
            "INSERT INTO store_meta(key, value) VALUES('current_revision', ?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![revision_id],
        )?;
        at_boundary(SaveBoundary::CurrentPointer)?;
        // Journal retirement is deliberately explicit. Storage cannot infer that an arbitrary
        // snapshot actually contains every journal operation merely from its revision number.
        transaction.commit()?;
        Ok(SqliteSaveReport { revision_id, objects_inserted: inserted, objects_reused: reused, streamed_bytes })
    }

    /// Durably appends an accepted journal command before its caller acknowledges it. Repeating
    /// the same command ID and bytes is idempotent; reusing an ID for different content fails.
    pub fn append_journal(
        &mut self,
        transaction_id: [u8; 16],
        document_revision: u64,
        payload_version: u16,
        payload: &[u8],
    ) -> Result<i64, StorageError> {
        if document_revision == 0 || payload_version == 0 {
            return Err(StorageError::Manifest("journal revision and payload version must be non-zero".into()));
        }
        let revision = i64::try_from(document_revision)
            .map_err(|_| StorageError::Manifest("journal revision exceeds SQLite integer range".into()))?;
        let version = i64::from(payload_version);
        let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let payload_hash: [u8; 32] = Sha256::digest(payload).into();
        let existing: Option<(i64, i64, i64, Vec<u8>)> = transaction
            .query_row(
                "SELECT sequence, document_revision, payload_version, payload_hash FROM journal_receipts WHERE transaction_id=?1",
                params![transaction_id.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        if let Some((sequence, stored_revision, stored_version, stored_hash)) = existing {
            if stored_revision != revision || stored_version != version || stored_hash != payload_hash {
                return Err(StorageError::Manifest("journal transaction ID was reused with different content".into()));
            }
            transaction.commit()?;
            return Ok(sequence);
        }
        let latest_journal_revision: Option<i64> =
            transaction.query_row("SELECT MAX(document_revision) FROM edit_journal", [], |row| row.get(0))?;
        let checkpoint_revision: Option<i64> = transaction
            .query_row(
                "SELECT r.document_revision FROM store_meta m JOIN revisions r ON r.id=m.value WHERE m.key='current_revision'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let latest_revision = latest_journal_revision.into_iter().chain(checkpoint_revision).max();
        if latest_revision.is_some_and(|latest| revision < latest) {
            return Err(StorageError::Manifest(
                "journal document revisions must not precede the latest accepted revision".into(),
            ));
        }
        transaction.execute(
            "INSERT INTO edit_journal(transaction_id, document_revision, payload_version, payload) VALUES(?1, ?2, ?3, ?4)",
            params![transaction_id.as_slice(), revision, version, payload],
        )?;
        let sequence = transaction.last_insert_rowid();
        transaction.execute(
            "INSERT INTO journal_receipts(transaction_id, sequence, document_revision, payload_version, payload_hash) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![transaction_id.as_slice(), sequence, revision, version, payload_hash.as_slice()],
        )?;
        transaction.commit()?;
        Ok(sequence)
    }

    /// Acknowledges journal entries only after the caller has replayed them into a checkpoint.
    /// The current saved revision must exactly match the checkpoint revision; entries beyond the
    /// acknowledged sequence or newer than the checkpoint remain pending.
    pub fn acknowledge_journal_checkpoint(
        &mut self,
        through_sequence: i64,
        checkpoint_revision: u64,
    ) -> Result<u64, StorageError> {
        let checkpoint_revision = i64::try_from(checkpoint_revision)
            .map_err(|_| StorageError::Manifest("checkpoint revision exceeds SQLite integer range".into()))?;
        let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: Option<(i64, i64)> = transaction.query_row(
            "SELECT r.id, r.document_revision FROM store_meta m JOIN revisions r ON r.id=m.value WHERE m.key='current_revision'",
            [], |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?;
        let (revision_id, revision) =
            current.ok_or_else(|| StorageError::Manifest("cannot acknowledge journal without a checkpoint".into()))?;
        if revision != checkpoint_revision {
            return Err(StorageError::Manifest(
                "journal acknowledgement does not match the current durable checkpoint".into(),
            ));
        }
        let invalid: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM edit_journal WHERE sequence <= ?1 AND document_revision > ?2",
            params![through_sequence, checkpoint_revision],
            |row| row.get(0),
        )?;
        if invalid != 0 {
            return Err(StorageError::Manifest(
                "journal acknowledgement would retire edits newer than the checkpoint".into(),
            ));
        }
        // Before retiring journal roots, prove the checkpoint itself owns every object that
        // those journal records pinned. This prevents a malformed checkpoint from dropping the
        // only durable owner of a newly created tile or brush payload.
        let unowned: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM journal_objects jo JOIN edit_journal j ON j.sequence=jo.sequence
             WHERE j.sequence <= ?1 AND j.document_revision <= ?2
               AND NOT EXISTS (SELECT 1 FROM revision_objects ro WHERE ro.revision_id=?3 AND ro.object_id=jo.object_id)",
            params![through_sequence, checkpoint_revision, revision_id], |row| row.get(0),
        )?;
        if unowned != 0 {
            return Err(StorageError::Manifest(format!("checkpoint does not own {unowned} journal dependencies")));
        }
        let deleted =
            transaction.execute("DELETE FROM edit_journal WHERE sequence <= ?1", params![through_sequence])?;
        transaction.execute(
            "DELETE FROM objects WHERE NOT EXISTS (SELECT 1 FROM revision_objects ro WHERE ro.object_id=objects.object_id)
             AND NOT EXISTS (SELECT 1 FROM journal_objects jo WHERE jo.object_id=objects.object_id)", [],
        )?;
        transaction.commit()?;
        Ok(u64::try_from(deleted).unwrap_or(0))
    }

    /// Returns the immutable content dependencies pinned by one pending journal transaction.
    pub fn journal_object_ids(&self, sequence: i64) -> Result<Vec<ContentId>, StorageError> {
        let mut statement =
            self.connection.prepare("SELECT object_id FROM journal_objects WHERE sequence=?1 ORDER BY object_id")?;
        let rows = statement.query_map(params![sequence], |row| {
            let bytes: Vec<u8> = row.get(0)?;
            let digest: [u8; 32] = bytes.try_into().map_err(|_| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Blob,
                    Box::new(std::io::Error::other("invalid journal dependency digest")),
                )
            })?;
            Ok(ContentId::new(DigestAlgorithm::Sha256, digest))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
    }

    /// Reads a bounded page of pending transactions after a durable sequence cursor.
    pub fn pending_journal_batch(&self, after_sequence: i64, limit: u32) -> Result<Vec<JournalEntry>, StorageError> {
        let mut statement = self.connection.prepare(
            "SELECT sequence, transaction_id, document_revision, payload_version, payload FROM edit_journal WHERE sequence > ?1 ORDER BY sequence LIMIT ?2",
        )?;
        let rows = statement.query_map(params![after_sequence, i64::from(limit)], |row| {
            let id: Vec<u8> = row.get(1)?;
            let transaction_id: [u8; 16] = id.try_into().map_err(|_| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Blob,
                    Box::new(std::io::Error::other("invalid journal transaction ID")),
                )
            })?;
            let revision: i64 = row.get(2)?;
            let version: i64 = row.get(3)?;
            let document_revision = u64::try_from(revision).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Integer, Box::new(error))
            })?;
            let payload_version = u16::try_from(version).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Integer, Box::new(error))
            })?;
            Ok(JournalEntry {
                sequence: row.get(0)?,
                transaction_id,
                document_revision,
                payload_version,
                payload: row.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
    }

    /// Convenience API for small journals. Recovery code should use `pending_journal_batch`.
    pub fn pending_journal(&self) -> Result<Vec<JournalEntry>, StorageError> {
        self.pending_journal_batch(0, u32::MAX)
    }

    /// Returns the amount and revision range of work not yet covered by a durable checkpoint.
    /// The query reads only SQLite aggregates; it never loads journal payloads into memory.
    pub fn durability_progress(&self) -> Result<DurabilityProgress, StorageError> {
        let durable: Option<i64> = self.connection.query_row(
            "SELECT r.document_revision FROM store_meta m JOIN revisions r ON r.id=m.value WHERE m.key='current_revision'",
            [], |row| row.get(0),
        ).optional()?;
        let (count, bytes, oldest_revision, newest_revision, oldest_sequence, newest_sequence):
            (i64, i64, Option<i64>, Option<i64>, Option<i64>, Option<i64>) = self.connection.query_row(
                "SELECT COUNT(*), COALESCE(SUM(length(payload)), 0), MIN(document_revision), MAX(document_revision), MIN(sequence), MAX(sequence) FROM edit_journal",
                [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            )?;
        let latest_durable_revision = durable.and_then(|value| u64::try_from(value).ok());
        let latest_pending_revision = newest_revision.and_then(|value| u64::try_from(value).ok());
        let latest_accepted_revision = latest_durable_revision.into_iter().chain(latest_pending_revision).max();
        Ok(DurabilityProgress {
            latest_accepted_revision,
            latest_durable_revision,
            oldest_undurable_revision: oldest_revision.and_then(|value| u64::try_from(value).ok()),
            pending_transactions: u64::try_from(count).unwrap_or(0),
            pending_journal_bytes: u64::try_from(bytes).unwrap_or(0),
            oldest_pending_sequence: oldest_sequence,
            newest_pending_sequence: newest_sequence,
        })
    }

    /// Audits persisted state and reports whether recovery has pending committed edits.
    /// A successful report verifies SQLite structure, ownership and every object digest.
    pub fn recovery_report(&self) -> Result<RecoveryReport, StorageError> {
        let issue = match self.verify_integrity() {
            Ok(()) => None,
            Err(StorageError::MissingObject(id)) => Some(RecoveryIssue::MissingDependency(id)),
            Err(StorageError::DigestMismatch(id)) => Some(RecoveryIssue::CorruptObject(id)),
            Err(StorageError::StreamLengthMismatch { .. }) => {
                Some(RecoveryIssue::DamagedDatabase("stored object length does not match its recorded length".into()))
            }
            Err(StorageError::Manifest(reason)) if reason.contains("ownership") => {
                Some(RecoveryIssue::InvalidOwnership(reason))
            }
            Err(StorageError::Sqlite(error)) => Some(RecoveryIssue::DamagedDatabase(error.to_string())),
            Err(StorageError::Io(error)) => Some(RecoveryIssue::StorageUnavailable(error.to_string())),
            Err(error) => Some(RecoveryIssue::DamagedDatabase(error.to_string())),
        };
        // Read only the current revision's scalar metadata. A recovery report must remain
        // available even when deserializing the current document graph itself is what failed.
        let current: Option<(i64, i64)> = self.connection.query_row(
            "SELECT r.id, r.document_revision FROM store_meta m JOIN revisions r ON r.id=m.value WHERE m.key='current_revision'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?;
        let (pending_transactions, oldest_pending_revision, newest_pending_revision): (i64, Option<i64>, Option<i64>) =
            self.connection.query_row(
                "SELECT COUNT(*), MIN(document_revision), MAX(document_revision) FROM edit_journal",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
        let (verified_objects, verified_object_bytes) = if let Some((revision_id, _)) = current {
            let (count, bytes): (i64, i64) = self.connection.query_row(
                "SELECT COUNT(*), COALESCE(SUM(o.byte_length), 0) FROM revision_objects ro JOIN objects o ON o.object_id=ro.object_id WHERE ro.revision_id=?1",
                params![revision_id], |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            (u64::try_from(count).unwrap_or(0), u64::try_from(bytes).unwrap_or(0))
        } else {
            (0, 0)
        };
        let pending_transactions = u64::try_from(pending_transactions).unwrap_or(0);
        Ok(RecoveryReport {
            confidence: if issue.is_some() {
                RecoveryConfidence::Unrecoverable
            } else if current.is_none() {
                RecoveryConfidence::NoCheckpoint
            } else if pending_transactions > 0 {
                RecoveryConfidence::PendingEdits
            } else {
                RecoveryConfidence::Complete
            },
            checkpoint_revision: current.and_then(|(_, revision)| u64::try_from(revision).ok()),
            verified_objects,
            verified_object_bytes,
            pending_transactions,
            oldest_pending_revision: oldest_pending_revision.and_then(|value| u64::try_from(value).ok()),
            newest_pending_revision: newest_pending_revision.and_then(|value| u64::try_from(value).ok()),
            issue,
        })
    }

    pub fn current(&self) -> Result<Option<SqliteRevision>, StorageError> {
        let id: Option<i64> = self
            .connection
            .query_row("SELECT value FROM store_meta WHERE key='current_revision'", [], |row| row.get(0))
            .optional()?;
        id.map(|id| self.revision(id)).transpose()
    }

    pub fn revision(&self, id: i64) -> Result<SqliteRevision, StorageError> {
        let (parent_id, document_revision, saved_at, label, json, object_bytes): (
            Option<i64>,
            i64,
            i64,
            Option<String>,
            Vec<u8>,
            i64,
        ) = self.connection.query_row(
            "SELECT parent_id, document_revision, saved_at_unix_ms, label, document_json, object_bytes
             FROM revisions WHERE id=?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
        )?;
        let document: Document =
            serde_json::from_slice(&json).map_err(|error| StorageError::Manifest(error.to_string()))?;
        document.validate()?;
        Ok(SqliteRevision {
            id,
            parent_id,
            document_revision: u64::try_from(document_revision).unwrap_or(0),
            saved_at_unix_ms: u64::try_from(saved_at).unwrap_or(0),
            label,
            document,
            object_bytes: u64::try_from(object_bytes).unwrap_or(0),
        })
    }

    pub fn revisions(&self) -> Result<Vec<SqliteRevision>, StorageError> {
        let mut statement = self.connection.prepare("SELECT id FROM revisions ORDER BY id DESC")?;
        let ids = statement.query_map([], |row| row.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.revision(id)).collect()
    }

    /// Lists history metadata without deserializing each revision's document graph.
    pub fn revision_summaries(&self) -> Result<Vec<SqliteRevisionSummary>, StorageError> {
        let mut statement = self.connection.prepare(
            "SELECT id, parent_id, document_revision, saved_at_unix_ms, label, object_bytes
             FROM revisions ORDER BY id DESC",
        )?;
        let rows = statement.query_map([], |row| {
            let document_revision: i64 = row.get(2)?;
            let saved_at_unix_ms: i64 = row.get(3)?;
            let object_bytes: i64 = row.get(5)?;
            Ok(SqliteRevisionSummary {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                document_revision: u64::try_from(document_revision).unwrap_or(0),
                saved_at_unix_ms: u64::try_from(saved_at_unix_ms).unwrap_or(0),
                label: row.get(4)?,
                object_bytes: u64::try_from(object_bytes).unwrap_or(0),
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
    }

    /// Pages a revision's content IDs without loading any object payloads. The digest cursor is
    /// exclusive; callers can enumerate arbitrarily large revisions with bounded memory.
    pub fn revision_object_ids_batch(
        &self,
        revision_id: i64,
        after: Option<[u8; 32]>,
        limit: u32,
    ) -> Result<Vec<ContentId>, StorageError> {
        let exists: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1)",
            params![revision_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(StorageError::Manifest(format!("revision {revision_id} does not exist")));
        }
        let mut statement = self.connection.prepare(
            "SELECT object_id FROM revision_objects WHERE revision_id=?1 AND (?2 IS NULL OR object_id>?2) ORDER BY object_id LIMIT ?3",
        )?;
        let rows = statement.query_map(
            params![revision_id, after.as_ref().map(|digest| digest.as_slice()), i64::from(limit)],
            |row| {
                let bytes: Vec<u8> = row.get(0)?;
                if bytes.len() != 32 {
                    return Err(rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Blob,
                        Box::new(std::io::Error::other(format!("invalid content digest length: {}", bytes.len()))),
                    ));
                }
                let mut digest = [0u8; 32];
                digest.copy_from_slice(&bytes);
                Ok(ContentId::new(DigestAlgorithm::Sha256, digest))
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
    }

    /// Streams one object only if the selected revision explicitly owns it. This is the storage
    /// boundary required by a lazy engine object provider; payload memory is bounded by the caller.
    /// Number of durable revision roots and pending journal roots that own this immutable object.
    pub fn object_owner_counts(&self, id: ContentId) -> Result<(u64, u64), StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        let (revisions, journal): (i64, i64) = self.connection.query_row(
            "SELECT
                (SELECT COUNT(*) FROM revision_objects WHERE object_id=?1),
                (SELECT COUNT(*) FROM journal_objects WHERE object_id=?1)",
            params![id.digest().as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((u64::try_from(revisions).unwrap_or(0), u64::try_from(journal).unwrap_or(0)))
    }

    pub fn read_revision_object_to(
        &self,
        revision_id: i64,
        id: ContentId,
        output: &mut dyn Write,
    ) -> Result<u64, StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        let transaction = self.connection.unchecked_transaction()?;
        let object: Option<(i64, i64)> = transaction
            .query_row(
                "SELECT o.row_id, o.byte_length
                 FROM revision_objects ro
                 JOIN objects o ON o.object_id=ro.object_id
                 WHERE ro.revision_id=?1 AND ro.object_id=?2",
                params![revision_id, id.digest().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let (row_id, expected_length) = object.ok_or(StorageError::MissingObject(id))?;
        let copied = read_object_row_to(&transaction, id, row_id, expected_length, output)?;
        transaction.commit()?;
        Ok(copied)
    }

    /// Reads and verifies every immutable object referenced by a revision into a map.
    /// This compatibility helper is intended for small-document callers; persistent sessions use
    /// `SqliteRevisionObjectProvider` to resolve revision-owned objects on demand.
    pub fn read_revision_objects(
        &self,
        revision_id: i64,
    ) -> Result<std::collections::BTreeMap<[u8; 32], Vec<u8>>, StorageError> {
        let exists: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1)",
            params![revision_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(StorageError::Manifest(format!("revision {revision_id} does not exist")));
        }
        let mut statement = self
            .connection
            .prepare("SELECT object_id FROM revision_objects WHERE revision_id=?1 ORDER BY object_id")?;
        let digests = statement
            .query_map(params![revision_id], |row| row.get::<_, Vec<u8>>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut objects = std::collections::BTreeMap::new();
        for digest in digests {
            let digest: [u8; 32] = digest
                .try_into()
                .map_err(|_| StorageError::Manifest("revision contains an invalid object digest".into()))?;
            let id = ContentId::new(DigestAlgorithm::Sha256, digest);
            let mut bytes = Vec::new();
            self.read_object_to(id, &mut bytes)?;
            objects.insert(digest, bytes);
        }
        Ok(objects)
    }

    /// Restore is a new revision with the selected historical document, never destructive rewind.
    /// Restore by creating a new revision that references the historical revision's existing
    /// immutable objects. No payload is copied through application memory or re-streamed.
    pub fn restore(&mut self, revision_id: i64, saved_at_unix_ms: u64) -> Result<SqliteSaveReport, StorageError> {
        let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut document, object_bytes): (Document, i64) = transaction.query_row(
            "SELECT document_json, object_bytes FROM revisions WHERE id=?1",
            params![revision_id],
            |row| {
                let json: Vec<u8> = row.get(0)?;
                let object_bytes: i64 = row.get(1)?;
                let document = serde_json::from_slice(&json).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(json.len(), rusqlite::types::Type::Blob, Box::new(error))
                })?;
                Ok((document, object_bytes))
            },
        )?;
        document.validate()?;
        let parent_id: Option<i64> = transaction
            .query_row("SELECT value FROM store_meta WHERE key='current_revision'", [], |row| row.get(0))
            .optional()?;
        let current_document_revision = match parent_id {
            Some(parent) => transaction.query_row(
                "SELECT document_revision FROM revisions WHERE id=?1",
                params![parent],
                |row| row.get::<_, i64>(0),
            )?,
            None => 0,
        };
        let next_document_revision =
            u64::try_from(current_document_revision).unwrap_or(0).max(document.revision).saturating_add(1);
        document.revision = next_document_revision;
        let document_revision = i64::try_from(next_document_revision)
            .map_err(|_| StorageError::Manifest("document revision exceeds SQLite integer range".into()))?;
        let saved_at = i64::try_from(saved_at_unix_ms)
            .map_err(|_| StorageError::Manifest("timestamp exceeds SQLite integer range".into()))?;
        let json = serde_json::to_vec(&document).map_err(|error| StorageError::Manifest(error.to_string()))?;
        transaction.execute(
            "INSERT INTO revisions(parent_id, document_revision, saved_at_unix_ms, label, document_json, object_bytes)
             VALUES(?1, ?2, ?3, 'Restored version', ?4, ?5)",
            params![parent_id, document_revision, saved_at, json, object_bytes],
        )?;
        let restored_revision_id = transaction.last_insert_rowid();
        let copied_objects = transaction.execute(
            "INSERT INTO revision_objects(revision_id, object_id)
             SELECT ?1, object_id FROM revision_objects WHERE revision_id=?2",
            params![restored_revision_id, revision_id],
        )?;
        transaction.execute(
            "INSERT INTO store_meta(key, value) VALUES('current_revision', ?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![restored_revision_id],
        )?;
        transaction.commit()?;
        Ok(SqliteSaveReport {
            revision_id: restored_revision_id,
            objects_inserted: 0,
            objects_reused: copied_objects,
            streamed_bytes: 0,
        })
    }

    pub fn rename_revision(&self, id: i64, label: Option<&str>) -> Result<(), StorageError> {
        let changed = self.connection.execute("UPDATE revisions SET label=?1 WHERE id=?2", params![label, id])?;
        if changed == 0 {
            return Err(StorageError::Manifest(format!("revision {id} does not exist")));
        }
        Ok(())
    }

    pub fn delete_revision(&mut self, id: i64) -> Result<(), StorageError> {
        let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Check the current root after acquiring the write reservation. Checking before the
        // transaction permits another connection to publish this revision between check/delete.
        let current: Option<i64> = transaction
            .query_row("SELECT value FROM store_meta WHERE key='current_revision'", [], |row| row.get(0))
            .optional()?;
        if current == Some(id) {
            return Err(StorageError::Manifest("cannot delete the current revision".into()));
        }
        let changed = transaction.execute("DELETE FROM revisions WHERE id=?1", params![id])?;
        if changed == 0 {
            return Err(StorageError::Manifest(format!("revision {id} does not exist")));
        }
        transaction.execute(
            "DELETE FROM objects WHERE NOT EXISTS (SELECT 1 FROM revision_objects WHERE revision_objects.object_id=objects.object_id)", [],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn read_object_to(&self, id: ContentId, output: &mut dyn Write) -> Result<u64, StorageError> {
        if id.algorithm() != DigestAlgorithm::Sha256 {
            return Err(StorageError::UnsupportedDigest(id.algorithm()));
        }
        let object: Option<(i64, i64)> = self
            .connection
            .query_row(
                "SELECT row_id, byte_length FROM objects WHERE object_id=?1",
                params![id.digest().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let (row_id, expected_length) = object.ok_or(StorageError::MissingObject(id))?;
        read_object_row_to(&self.connection, id, row_id, expected_length, output)
    }

    pub fn metrics(&self) -> Result<SqliteMetrics, StorageError> {
        let revisions = self.connection.query_row("SELECT COUNT(*) FROM revisions", [], |row| row.get::<_, i64>(0))?;
        let (unique_objects, unique_object_bytes): (i64, i64) =
            self.connection.query_row("SELECT COUNT(*), COALESCE(SUM(byte_length), 0) FROM objects", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let page_count: i64 = self.connection.query_row("PRAGMA page_count", [], |row| row.get(0))?;
        let page_size: i64 = self.connection.query_row("PRAGMA page_size", [], |row| row.get(0))?;
        Ok(SqliteMetrics {
            revisions: u64::try_from(revisions).unwrap_or(0),
            unique_objects: u64::try_from(unique_objects).unwrap_or(0),
            unique_object_bytes: u64::try_from(unique_object_bytes).unwrap_or(0),
            database_pages: u64::try_from(page_count).unwrap_or(0),
            page_size: u64::try_from(page_size).unwrap_or(0),
        })
    }

    /// Verifies SQLite structure, foreign-key ownership, revision roots, and every stored
    /// content digest. This is an explicit full-store audit; it is intentionally not run on
    /// every open because large artwork packages may contain many gigabytes of immutable data.
    pub fn verify_integrity(&self) -> Result<(), StorageError> {
        let integrity: String = self.connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if integrity != "ok" {
            return Err(StorageError::Manifest(format!("SQLite integrity check failed: {integrity}")));
        }
        let foreign_key_failure: Option<String> = self
            .connection
            .query_row(
                r#"SELECT printf('%s:%d -> %s', "table", rowid, parent) FROM pragma_foreign_key_check LIMIT 1"#,
                [],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(failure) = foreign_key_failure {
            return Err(StorageError::Manifest(format!("SQLite foreign-key check failed: {failure}")));
        }
        let orphan_count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM objects o WHERE NOT EXISTS (SELECT 1 FROM revision_objects ro WHERE ro.object_id=o.object_id) AND NOT EXISTS (SELECT 1 FROM journal_objects jo WHERE jo.object_id=o.object_id)",
            [],
            |row| row.get(0),
        )?;
        if orphan_count != 0 {
            return Err(StorageError::Manifest(format!("SQLite contains {orphan_count} unowned content objects")));
        }
        let current_exists: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM store_meta m JOIN revisions r ON r.id=m.value WHERE m.key='current_revision')",
            [],
            |row| row.get(0),
        )?;
        let has_current: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM store_meta WHERE key='current_revision')",
            [],
            |row| row.get(0),
        )?;
        if has_current && !current_exists {
            return Err(StorageError::Manifest("current revision pointer references a missing revision".into()));
        }

        // Prove the explicit ownership graph matches each serialized document, not merely that
        // foreign keys are valid. A missing link can otherwise hide an object still referenced by
        // a document whenever another retained revision happens to own the same object.
        let mut revisions = self.connection.prepare("SELECT id, document_json FROM revisions ORDER BY id")?;
        let rows = revisions.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)))?;
        for row in rows {
            let (revision_id, json) = row?;
            let document: Document = serde_json::from_slice(&json).map_err(|error| {
                StorageError::Manifest(format!("revision {revision_id} has invalid document data: {error}"))
            })?;
            document.validate()?;
            let mut expected = BTreeSet::new();
            collect_content_digests(&document, &mut expected)?;
            let mut ownership = self
                .connection
                .prepare("SELECT object_id FROM revision_objects WHERE revision_id=?1 ORDER BY object_id")?;
            let actual_rows = ownership.query_map(params![revision_id], |row| row.get::<_, Vec<u8>>(0))?;
            let mut actual = BTreeSet::new();
            for object_id in actual_rows {
                let digest: [u8; 32] = object_id?.try_into().map_err(|_| {
                    StorageError::Manifest(format!("revision {revision_id} contains an invalid object reference"))
                })?;
                actual.insert(digest);
            }
            if let Some(missing) = expected.difference(&actual).next() {
                return Err(StorageError::MissingObject(ContentId::new(DigestAlgorithm::Sha256, *missing)));
            }
            if let Some(unexpected) = actual.difference(&expected).next() {
                return Err(StorageError::Manifest(format!(
                    "revision {revision_id} ownership contains unreferenced object {:?}",
                    ContentId::new(DigestAlgorithm::Sha256, *unexpected)
                )));
            }
        }

        let journal_count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM edit_journal j LEFT JOIN journal_receipts r ON r.transaction_id=j.transaction_id WHERE r.transaction_id IS NULL OR r.sequence != j.sequence OR r.document_revision != j.document_revision OR r.payload_version != j.payload_version", [], |row| row.get(0)
        )?;
        if journal_count != 0 {
            return Err(StorageError::Manifest(format!(
                "{journal_count} journal entries have missing or inconsistent receipts"
            )));
        }
        let missing_journal_objects: Option<Vec<u8>> = self.connection.query_row(
            "SELECT jo.object_id FROM journal_objects jo LEFT JOIN objects o ON o.object_id=jo.object_id WHERE o.object_id IS NULL LIMIT 1",
            [], |row| row.get(0),
        ).optional()?;
        if let Some(digest) = missing_journal_objects {
            let digest: [u8; 32] =
                digest.try_into().map_err(|_| StorageError::Manifest("journal object has an invalid digest".into()))?;
            return Err(StorageError::MissingObject(ContentId::new(DigestAlgorithm::Sha256, digest)));
        }
        let mut journal =
            self.connection.prepare("SELECT transaction_id, payload FROM edit_journal ORDER BY sequence")?;
        let journal_rows = journal.query_map([], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?)))?;
        for row in journal_rows {
            let (transaction_id, payload) = row?;
            let expected: Vec<u8> = self.connection.query_row(
                "SELECT payload_hash FROM journal_receipts WHERE transaction_id=?1",
                params![transaction_id],
                |row| row.get(0),
            )?;
            let actual: [u8; 32] = Sha256::digest(&payload).into();
            if expected.as_slice() != actual {
                return Err(StorageError::Manifest("edit journal payload hash mismatch".into()));
            }
        }
        let mut statement = self.connection.prepare("SELECT object_id FROM objects ORDER BY object_id")?;
        let digests = statement.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        // Keep verification memory bounded to one digest and the fixed-size BLOB copy buffer,
        // even when the artwork contains millions of immutable objects.
        for digest in digests {
            let digest: [u8; 32] = digest?
                .try_into()
                .map_err(|_| StorageError::Manifest("object table contains an invalid content digest".into()))?;
            self.read_object_to(ContentId::new(DigestAlgorithm::Sha256, digest), &mut std::io::sink())?;
        }
        Ok(())
    }

    pub fn checkpoint_wal(&self) -> Result<(), StorageError> {
        self.connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    pub fn compact(&self) -> Result<(), StorageError> {
        self.connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA optimize;")?;
        Ok(())
    }
}

struct HashingBlobWriter<'connection> {
    blob: rusqlite::blob::Blob<'connection>,
    hasher: Sha256,
    bytes_written: u64,
}

impl<'connection> HashingBlobWriter<'connection> {
    fn new(blob: rusqlite::blob::Blob<'connection>) -> Self {
        Self { blob, hasher: Sha256::new(), bytes_written: 0 }
    }
}

impl Write for HashingBlobWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let written = self.blob.write(buffer)?;
        let chunk = buffer.get(..written).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "SQLite wrote an invalid BLOB length")
        })?;
        self.hasher.update(chunk);
        self.bytes_written = self.bytes_written.saturating_add(written as u64);
        Ok(written)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.blob.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hanacreate_document::{
        CanvasExtent, CanvasUnit, ColorProfile, DigestAlgorithm, DocumentId, Layer, LayerId, Rational,
        StandardPaintOperation, StandardPaintOperationKind,
    };
    use std::collections::BTreeMap;

    struct MemoryObjects(BTreeMap<[u8; 32], Vec<u8>>);
    impl StreamObjectSource for MemoryObjects {
        fn object_len(&self, id: ContentId) -> Result<u64, StorageError> {
            self.0.get(id.digest()).map(|bytes| bytes.len() as u64).ok_or(StorageError::MissingObject(id))
        }
        fn write_object(&self, id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
            let bytes = self.0.get(id.digest()).ok_or(StorageError::MissingObject(id))?;
            output.write_all(bytes).map_err(StorageError::Io)
        }
    }

    fn document(revision: u64, title: &str) -> Document {
        let rational = |value| Rational::new(value, 1).expect("rational");
        Document {
            id: DocumentId::from_bytes([1; 16]),
            title: title.into(),
            extent: CanvasExtent::new(rational(1920), rational(1080), CanvasUnit::Pixel, rational(300))
                .expect("extent"),
            color_profile: ColorProfile::Srgb,
            revision,
            layers: vec![Layer::standard(LayerId::from_bytes([2; 16]), "Paint")],
        }
    }

    #[test]
    fn revisions_are_atomic_deduplicate_objects_and_restore_without_erasing_history() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"immutable-object-payload".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes.clone())]));
        let mut first = document(1, "First");
        first.color_profile = ColorProfile::Icc(id);
        let saved = store.save(&first, &source, 100, Some("Initial")).expect("save first");
        assert_eq!(saved.objects_inserted, 1);
        let mut second = document(2, "Second");
        second.color_profile = ColorProfile::Icc(id);
        let saved_second = store.save(&second, &source, 200, None).expect("save second");
        assert_eq!(saved_second.objects_reused, 1);
        assert_eq!(store.metrics().expect("metrics").unique_objects, 1);
        store.verify_integrity().expect("verify saved revisions and objects");
        let restored = store.restore(saved.revision_id, 300).expect("restore first");
        assert_eq!(store.revisions().expect("history").len(), 3);
        let summaries = store.revision_summaries().expect("history summaries");
        assert_eq!(summaries.len(), 3);
        assert_eq!(summaries[0].id, restored.revision_id);
        assert_eq!(summaries[0].parent_id, Some(saved_second.revision_id));
        assert_eq!(summaries[0].label.as_deref(), Some("Restored version"));
        assert_eq!(summaries[1].id, saved_second.revision_id);
        assert_eq!(summaries[2].id, saved.revision_id);
        assert_eq!(store.current().expect("current").expect("revision").document.title, "First");
        assert_eq!(store.revision(restored.revision_id).expect("restored").parent_id, Some(saved_second.revision_id));
        let mut read_back = Vec::new();
        store.read_object_to(id, &mut read_back).expect("read object");
        assert_eq!(read_back, bytes);
    }

    #[test]
    fn injected_save_failures_at_each_publication_boundary_preserve_previous_revision() {
        let boundaries =
            [SaveBoundary::Objects, SaveBoundary::Revision, SaveBoundary::Ownership, SaveBoundary::CurrentPointer];
        for boundary in boundaries {
            let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
            let initial = document(1, "Committed");
            let empty = MemoryObjects(BTreeMap::new());
            store.save(&initial, &empty, 1, None).expect("save initial revision");

            let payload = format!("object for {boundary:?}").into_bytes();
            let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&payload).into());
            let source = MemoryObjects(BTreeMap::from([(*id.digest(), payload)]));
            let mut candidate = document(2, "Uncommitted");
            candidate.color_profile = hanacreate_document::ColorProfile::Icc(id);

            let result = store.save_with_hook(&candidate, &source, 2, None, |current| {
                if current == boundary {
                    return Err(StorageError::Io(std::io::Error::other("injected crash boundary")));
                }
                Ok(())
            });
            assert!(result.is_err(), "failure at {boundary:?} must abort the save");
            let current = store.current().expect("read current revision").expect("previous revision remains");
            assert_eq!(current.document, initial, "failure at {boundary:?} must not publish candidate");
            assert_eq!(
                store.revisions().expect("list revisions").len(),
                1,
                "failure at {boundary:?} must roll back revision rows"
            );
            assert_eq!(
                store.metrics().expect("metrics").unique_objects,
                0,
                "failure at {boundary:?} must roll back new objects"
            );
        }
    }

    #[test]
    fn sqlite_process_crash_at_each_save_boundary_keeps_previous_revision() {
        const CHILD_PATH: &str = "HANACREATE_SQLITE_CRASH_TEST_PATH";
        const CHILD_BOUNDARY: &str = "HANACREATE_SQLITE_CRASH_TEST_BOUNDARY";
        let boundaries =
            [SaveBoundary::Objects, SaveBoundary::Revision, SaveBoundary::Ownership, SaveBoundary::CurrentPointer];

        if let (Ok(path), Ok(target)) = (std::env::var(CHILD_PATH), std::env::var(CHILD_BOUNDARY)) {
            let mut store = SqliteDocumentStore::open(path).expect("child opens store");
            let payload = format!("process-crash-object-{target}").into_bytes();
            let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&payload).into());
            let source = MemoryObjects(BTreeMap::from([(*id.digest(), payload)]));
            let mut candidate = document(2, "Candidate");
            candidate.color_profile = ColorProfile::Icc(id);
            let _ = store.save_with_hook(&candidate, &source, 2, None, |boundary| {
                if format!("{boundary:?}") == target {
                    // Do not unwind or run destructors: the parent must observe SQLite recovery
                    // after the operating system closes the child's open file descriptors.
                    std::process::abort();
                }
                Ok(())
            });
            panic!("child did not reach requested save boundary {target}");
        }

        for boundary in boundaries {
            let path = std::env::temp_dir()
                .join(format!("hanacreate-sqlite-crash-{}-{boundary:?}.sqlite", std::process::id()));
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
            let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
            {
                let mut store = SqliteDocumentStore::open(&path).expect("open parent store");
                let initial = document(1, "Committed");
                store.save(&initial, &MemoryObjects(BTreeMap::new()), 1, None).expect("save initial revision");
            }

            let status = std::process::Command::new(std::env::current_exe().expect("test executable"))
                .arg("--exact")
                .arg("sqlite::tests::sqlite_process_crash_at_each_save_boundary_keeps_previous_revision")
                .arg("--nocapture")
                .env(CHILD_PATH, &path)
                .env(CHILD_BOUNDARY, format!("{boundary:?}"))
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .expect("run crash-injection child");
            assert!(!status.success(), "child must terminate abruptly at {boundary:?}");

            let store = SqliteDocumentStore::open(&path).expect("reopen after process crash");
            let current = store.current().expect("recover current pointer").expect("previous revision remains");
            assert_eq!(
                current.document,
                document(1, "Committed"),
                "crash at {boundary:?} must preserve previous revision"
            );
            assert_eq!(
                store.revisions().expect("list revisions").len(),
                1,
                "crash at {boundary:?} must not publish revision rows"
            );
            assert_eq!(
                store.metrics().expect("metrics").unique_objects,
                0,
                "crash at {boundary:?} must not leak unowned objects"
            );
            drop(store);
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
            let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
        }
    }

    #[test]
    fn malformed_stream_rolls_back_object_and_revision_together() {
        struct WrongLength;
        impl StreamObjectSource for WrongLength {
            fn object_len(&self, _id: ContentId) -> Result<u64, StorageError> {
                Ok(20)
            }
            fn write_object(&self, _id: ContentId, output: &mut dyn Write) -> Result<(), StorageError> {
                output.write_all(b"short").map_err(StorageError::Io)
            }
        }
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"expected-long-payload";
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(bytes).into());
        let mut document = document(1, "Broken");
        document.color_profile = ColorProfile::Icc(id);
        assert!(matches!(store.save(&document, &WrongLength, 1, None), Err(StorageError::StreamLengthMismatch { .. })));
        assert_eq!(store.metrics().expect("metrics").unique_objects, 0);
        assert_eq!(store.revisions().expect("history").len(), 0);
    }

    #[test]
    fn sqlite_file_reopens_with_revision_history_and_wal_checkpoint() {
        let path = std::env::temp_dir().join(format!("hanacreate-sqlite-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
        let stroke_payload = b"persisted typed Standard Paint stroke".to_vec();
        let stroke_id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&stroke_payload).into());
        let source = MemoryObjects(BTreeMap::from([(*stroke_id.digest(), stroke_payload.clone())]));
        {
            let mut store = SqliteDocumentStore::open(&path).expect("open file store");
            let mut persistent = document(1, "Persistent");
            if let hanacreate_document::LayerContent::StandardPaint(content) = &mut persistent.layers[0].content {
                content.operations.push(StandardPaintOperation {
                    kind: StandardPaintOperationKind::ProceduralStroke { payload: stroke_id },
                });
            }
            store.save(&persistent, &source, 123, Some("Saved")).expect("save revision");
            store.append_journal([9; 16], 2, 1, b"durable edit before process exit").expect("append durable edit");
            store.verify_integrity().expect("verify persisted revision and journal");
            store.checkpoint_wal().expect("checkpoint WAL");
        }
        {
            let store = SqliteDocumentStore::open(&path).expect("reopen file store");
            let current = store.current().expect("current lookup").expect("saved revision");
            assert_eq!(current.document.title, "Persistent");
            assert_eq!(current.label.as_deref(), Some("Saved"));
            let hanacreate_document::LayerContent::StandardPaint(content) = &current.document.layers[0].content else {
                panic!("Standard Paint layer should persist");
            };
            assert_eq!(content.operations.len(), 1);
            let StandardPaintOperationKind::ProceduralStroke { payload } = content.operations[0].kind else {
                panic!("expected procedural payload reference");
            };
            let mut stored_payload = Vec::new();
            store.read_object_to(payload, &mut stored_payload).expect("read stroke payload");
            assert_eq!(stored_payload, stroke_payload);
            let recovery = store.recovery_report().expect("recovery report after reopen");
            assert_eq!(recovery.confidence, RecoveryConfidence::PendingEdits);
            assert_eq!(recovery.pending_transactions, 1);
            let pending = store.pending_journal_batch(0, 1).expect("bounded pending journal after reopen");
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].transaction_id, [9; 16]);
            assert_eq!(pending[0].payload, b"durable edit before process exit");
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    }

    #[test]
    fn journal_transaction_and_dependency_objects_commit_with_explicit_ownership() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("store");
        let bytes = b"journal-owned payload".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes.clone())]));
        store
            .append_journal_with_objects([55; 16], 1, 1, b"edit uses payload", &source, &[id])
            .expect("atomic journal append");
        store.verify_integrity().expect("journal object is a valid owner");
        let mut read = Vec::new();
        store.read_object_to(id, &mut read).expect("journal dependency survived");
        assert_eq!(read, bytes);
        let deleted = store.pending_journal_batch(0, 4).expect("pending").remove(0);
        let _ = deleted;
    }

    #[test]
    fn journal_append_is_idempotent_ordered_and_checkpointed_atomically() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let first = store.append_journal([1; 16], 1, 1, b"edit-one").expect("append first");
        assert_eq!(store.append_journal([1; 16], 1, 1, b"edit-one").expect("idempotent retry"), first);
        assert!(store.append_journal([1; 16], 1, 1, b"different").is_err());
        assert!(store.append_journal([1; 16], 2, 1, b"edit-one").is_err());
        let second = store.append_journal([2; 16], 2, 1, b"edit-two").expect("append second");
        // Several durable input events can target the same next document revision while a
        // stylus stroke is in progress. Sequence, not document revision, orders those events.
        let third = store.append_journal([3; 16], 2, 1, b"edit-three").expect("append same-revision event");
        let progress = store.durability_progress().expect("durability progress");
        assert_eq!(progress.latest_accepted_revision, Some(2));
        assert_eq!(progress.latest_durable_revision, None);
        assert_eq!(progress.oldest_undurable_revision, Some(1));
        assert_eq!(progress.pending_transactions, 3);
        assert_eq!(
            progress.pending_journal_bytes,
            u64::try_from(b"edit-one".len() + b"edit-two".len() + b"edit-three".len()).unwrap()
        );
        assert_eq!(progress.oldest_pending_sequence, Some(first));
        assert_eq!(progress.newest_pending_sequence, Some(third));
        assert_eq!(progress.estimated_journal_write_ns(8), Some(3_250_000_000));
        assert_eq!(progress.estimated_journal_write_ns(0), None);
        assert!(store.append_journal([4; 16], 1, 1, b"stale-order").is_err());
        assert!(second > first && third > second);
        let pending = store.pending_journal().expect("read pending journal");
        assert_eq!(pending.len(), 3);
        assert_eq!(pending[0].transaction_id, [1; 16]);
        assert_eq!(pending[1].transaction_id, [2; 16]);
        assert_eq!(pending[2].transaction_id, [3; 16]);

        let document = document(1, "Checkpoint");
        let source = MemoryObjects(BTreeMap::new());
        store.save(&document, &source, 10, None).expect("publish checkpoint");
        assert_eq!(store.append_journal([1; 16], 1, 1, b"edit-one").expect("retry after checkpoint"), first);
        let pending = store.pending_journal().expect("save does not implicitly retire journal entries");
        assert_eq!(pending.len(), 3);
        assert_eq!(store.acknowledge_journal_checkpoint(first, 1).expect("acknowledge replayed edit"), 1);
        let pending = store.pending_journal().expect("read journal after explicit acknowledgement");
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].transaction_id, [2; 16]);
        assert_eq!(pending[1].transaction_id, [3; 16]);
    }

    #[test]
    fn recovery_report_distinguishes_checkpoint_and_pending_edits() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let empty = store.recovery_report().expect("empty store report");
        assert_eq!(empty.confidence, RecoveryConfidence::NoCheckpoint);
        let source = MemoryObjects(BTreeMap::new());
        store.save(&document(1, "Checkpoint"), &source, 1, None).expect("save checkpoint");
        let clean = store.recovery_report().expect("clean checkpoint report");
        assert_eq!(clean.confidence, RecoveryConfidence::Complete);
        store.append_journal([7; 16], 2, 1, b"committed edit").expect("append journal");
        let pending = store.recovery_report().expect("pending recovery report");
        assert_eq!(pending.confidence, RecoveryConfidence::PendingEdits);
        assert_eq!(pending.pending_transactions, 1);
        assert_eq!(pending.oldest_pending_revision, Some(2));
        let page = store.pending_journal_batch(0, 1).expect("bounded journal page");
        assert_eq!(page.len(), 1);
    }

    #[test]
    fn integrity_audit_detects_missing_revision_ownership_even_when_object_is_shared() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"shared revision object".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes)]));
        let mut first = document(1, "First");
        first.color_profile = ColorProfile::Icc(id);
        let first_revision = store.save(&first, &source, 1, None).expect("save first").revision_id;
        let mut second = first.clone();
        second.revision = 2;
        let second_revision = store.save(&second, &source, 2, None).expect("save second").revision_id;
        store.verify_integrity().expect("valid shared ownership graph");
        store
            .connection
            .execute(
                "DELETE FROM revision_objects WHERE revision_id=?1 AND object_id=?2",
                params![first_revision, id.digest().as_slice()],
            )
            .expect("corrupt first revision ownership");
        assert!(matches!(store.verify_integrity(), Err(StorageError::MissingObject(found)) if found == id));
        assert!(store.revision(second_revision).is_ok());
    }

    #[test]
    fn revision_object_cursor_and_reader_are_payload_lazy_and_revision_scoped() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let first_bytes = b"first lazy object".to_vec();
        let second_bytes = b"second lazy object".to_vec();
        let first_id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&first_bytes).into());
        let second_id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&second_bytes).into());
        let source = MemoryObjects(BTreeMap::from([
            (*first_id.digest(), first_bytes.clone()),
            (*second_id.digest(), second_bytes.clone()),
        ]));
        let mut doc = document(1, "Lazy object reader");
        doc.color_profile = ColorProfile::Icc(first_id);
        let revision = store.save(&doc, &source, 1, None).expect("save first dependency");
        let first_page = store.revision_object_ids_batch(revision.revision_id, None, 1).expect("first ID page");
        assert_eq!(first_page, vec![first_id]);
        assert!(
            store
                .revision_object_ids_batch(revision.revision_id, Some(*first_id.digest()), 10)
                .expect("next ID page")
                .is_empty()
        );
        let mut output = Vec::new();
        store.read_revision_object_to(revision.revision_id, first_id, &mut output).expect("stream owned object");
        assert_eq!(output, first_bytes);
        assert!(
            matches!(store.read_revision_object_to(revision.revision_id, second_id, &mut Vec::new()), Err(StorageError::MissingObject(id)) if id == second_id)
        );
    }

    #[test]
    fn revision_provider_loads_on_demand_and_keeps_a_bounded_verified_cache() {
        let path = std::env::temp_dir().join(format!("hanacreate-lazy-provider-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
        let bytes = b"content-addressed payload loaded only when requested".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let revision_id = {
            let mut store = SqliteDocumentStore::open(&path).expect("open store");
            let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes.clone())]));
            let mut doc = document(1, "Lazy provider");
            doc.color_profile = ColorProfile::Icc(id);
            store.save(&doc, &source, 1, None).expect("save revision").revision_id
        };
        let provider = SqliteRevisionObjectProvider::open(&path, revision_id, 64).expect("open provider");
        assert_eq!(provider.cache_stats().expect("empty cache"), (0, 0, 0));
        assert_eq!(provider.object_len(id).expect("metadata length"), Some(bytes.len() as u64));
        let mut streamed = Vec::new();
        assert_eq!(provider.write_object(id, &mut streamed).expect("stream object"), Some(bytes.len() as u64));
        assert_eq!(streamed, bytes);
        assert_eq!(provider.cache_stats().expect("metadata and streaming do not populate cache"), (0, 0, 0));
        assert_eq!(provider.load_object(id).expect("lazy load").as_deref(), Some(bytes.as_slice()));
        assert_eq!(provider.cache_stats().expect("one cached object"), (1, bytes.len() as u64, 1));
        assert_eq!(provider.load_object(id).expect("cache hit").as_deref(), Some(bytes.as_slice()));
        assert_eq!(provider.cache_stats().expect("cache hit does not reload"), (1, bytes.len() as u64, 1));
        provider.set_cache_budget(0);
        assert_eq!(provider.cache_stats().expect("cache evicted"), (0, 0, 1));
        assert_eq!(provider.load_object(id).expect("reload after eviction").as_deref(), Some(bytes.as_slice()));
        assert_eq!(provider.cache_stats().expect("zero budget does not retain object"), (0, 0, 2));
        let missing = ContentId::new(DigestAlgorithm::Sha256, [0xA5; 32]);
        assert!(provider.load_object(missing).expect("missing object lookup").is_none());
        drop(provider);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
    }

    #[test]
    fn recovery_report_survives_an_unreadable_current_document_manifest() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let source = MemoryObjects(BTreeMap::new());
        let saved = store.save(&document(1, "Malformed manifest"), &source, 1, None).expect("save");
        store
            .connection
            .execute(
                "UPDATE revisions SET document_json=?1 WHERE id=?2",
                params![b"{not valid json".as_slice(), saved.revision_id],
            )
            .expect("corrupt manifest fixture");
        let report = store.recovery_report().expect("report remains available");
        assert_eq!(report.confidence, RecoveryConfidence::Unrecoverable);
        assert!(
            matches!(report.issue, Some(RecoveryIssue::DamagedDatabase(reason)) if reason.contains("invalid document data"))
        );
        assert_eq!(report.checkpoint_revision, Some(1));
    }

    #[test]
    fn recovery_report_identifies_corrupt_object_content() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"recovery diagnostic object".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes)]));
        let mut doc = document(1, "Recovery diagnostic");
        doc.color_profile = ColorProfile::Icc(id);
        store.save(&doc, &source, 1, None).expect("save");
        store
            .connection
            .execute(
                "UPDATE objects SET payload=?1 WHERE object_id=?2",
                params![b"corrupted payload".as_slice(), id.digest().as_slice()],
            )
            .expect("corrupt fixture");
        let report = store.recovery_report().expect("report classifies corruption");
        assert_eq!(report.confidence, RecoveryConfidence::Unrecoverable);
        assert_eq!(report.issue, Some(RecoveryIssue::CorruptObject(id)));
    }

    #[test]
    fn recovery_report_identifies_missing_dependencies() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"missing dependency object".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes)]));
        let mut doc = document(1, "Missing dependency");
        doc.color_profile = ColorProfile::Icc(id);
        let saved = store.save(&doc, &source, 1, None).expect("save");
        store
            .connection
            .execute(
                "DELETE FROM revision_objects WHERE revision_id=?1 AND object_id=?2",
                params![saved.revision_id, id.digest().as_slice()],
            )
            .expect("remove dependency ownership fixture");
        store
            .connection
            .execute("DELETE FROM objects WHERE object_id=?1", params![id.digest().as_slice()])
            .expect("remove now-unowned dependency fixture");
        let report = store.recovery_report().expect("report classifies missing dependency");
        assert_eq!(report.confidence, RecoveryConfidence::Unrecoverable);
        assert_eq!(report.issue, Some(RecoveryIssue::MissingDependency(id)));
    }

    #[test]
    fn integrity_audit_detects_corrupted_immutable_object_bytes() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"integrity checked object".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes)]));
        let mut doc = document(1, "Audited");
        doc.color_profile = ColorProfile::Icc(id);
        store.save(&doc, &source, 1, None).expect("save");
        store.verify_integrity().expect("valid store passes audit");
        store
            .connection
            .execute(
                "UPDATE objects SET payload=?1 WHERE object_id=?2",
                params![b"tampered immutable bytes".as_slice(), id.digest().as_slice()],
            )
            .expect("tamper test fixture");
        assert!(matches!(store.verify_integrity(), Err(StorageError::DigestMismatch(found)) if found == id));
    }

    #[test]
    fn current_revision_cannot_be_deleted_and_old_objects_are_collected() {
        let mut store = SqliteDocumentStore::open_in_memory().expect("open store");
        let bytes = b"object retained only by revision one".to_vec();
        let id = ContentId::new(DigestAlgorithm::Sha256, Sha256::digest(&bytes).into());
        let source = MemoryObjects(BTreeMap::from([(*id.digest(), bytes)]));
        let mut first_document = document(1, "A");
        first_document.color_profile = ColorProfile::Icc(id);
        let first = store.save(&first_document, &source, 1, None).expect("save");
        let second = store.save(&document(2, "B"), &source, 2, None).expect("save");
        assert!(store.delete_revision(second.revision_id).is_err());
        assert_eq!(store.metrics().expect("metrics").unique_objects, 1);
        store.delete_revision(first.revision_id).expect("delete old revision");
        assert_eq!(store.revisions().expect("history").len(), 1);
        assert_eq!(store.metrics().expect("metrics").unique_objects, 0);
        store.verify_integrity().expect("verify ownership after collection");
    }
}
