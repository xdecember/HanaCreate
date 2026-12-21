# Durable painting storage and Rust ownership

## Authoritative data versus derived residency

The document owns immutable operation records and immutable payload objects. Decoded CPU tiles,
GPU buffers, previews, mip levels and compositor outputs are derived values. They can be dropped at
any time and recreated from an immutable document snapshot. Cache eviction must never delete an
operation, checkpoint or object reachable from a live document, undo state, revision, export, or
active reader.

## Current implementation

`hanacreate-storage` stores immutable payloads in SQLite's `objects` table. It verifies SHA-256
content IDs and streams large payloads through incremental BLOB I/O. `revisions` stores document
metadata, and `revision_objects` records each revision's object references. A save inserts objects,
creates a revision, and moves the current-revision pointer in one SQLite transaction. SQLite runs in
WAL mode.

The store deduplicates equal payloads, restores a revision by adding new references, and deletes an
object after no retained revision references it. The storage tests cover rollback after a malformed
stream, interrupted saves, reopen, deduplication, restore, and collection of unreferenced objects.

Storage also has an edit journal. `append_journal_with_objects` commits a transaction record,
its object references and its revision in one SQLite transaction; journal entries are ordered and
idempotent. A checkpoint records the last included sequence. `HanaCreateSession` persists accepted
native edit commands through this journal before publishing them, replays pending entries on open,
and exposes `recovery_report` for checkpoint and pending-edit state. The visible Android canvas is
still a secondary copy beside the native session: it does not commit each accepted stroke to the
native store, so a process crash can leave the native copy behind the legacy artwork. Do not treat
the current store as proof that every accepted native input sample has reached durable storage.

The current collector uses revision references as its durable roots. It does not yet model active
export leases, recovery checkpoints, journal records or a separate undo journal. In-memory `Arc`
handles protect objects held by live Rust readers. SQLite transactions protect reads that remain
inside the store.

## Application-level edit journal

The journal lives in the same SQLite database so the edit record, object references, and document
head commit in one transaction. Each record has a monotonically increasing sequence, a stable
transaction ID, the operation payload or object IDs, the parent revision, and a checksum. Retrying
a transaction ID returns the same committed result rather than applying the stroke twice. The
visible Android canvas still needs the cutover before the native session becomes its only
authoritative copy.

Batch input samples into one accepted stroke transaction. Commit the stroke's immutable operation
and its journal record together. Do not create a Version History snapshot for every sample. The
journal records edits; history revisions record user-visible restore points and reference the same
immutable objects.

Periodically create a verified checkpoint that records the last journal sequence it includes. On
recovery, load the newest valid checkpoint, replay committed records after that sequence, verify
all referenced hashes, and ignore an incomplete trailing transaction. If a committed object is
missing or has a mismatched hash, report a damaged revision. Never silently omit the stroke.

Use Rust ownership for live data. A document snapshot, an undo entry, an export, and an active
render each hold `Arc` references to the immutable objects they read. Cache entries hold their own
references and release them when evicted. Use `Weak` references for indexes that must not extend an
object's lifetime. Do not build reference cycles. Persistent references belong in SQLite, not in
process-local reference counts. The collector deletes only objects that no retained revision,
journal record, checkpoint, or active durable lease references.

In Rust, snapshots and render jobs retain `Arc` handles to immutable objects. A cache owns only its
own strong references. Evicting a cache entry drops those references; it does not mutate document
ownership or require a collector callback. Persistent reachability is tracked separately in the
storage catalog.

## Content-addressed objects

- Encode each immutable payload once and name it by a cryptographic content ID that includes the
  digest algorithm/version.
- Revisions reference object IDs; they do not copy tile bytes or full layer images.
- Equal payloads share one object across layers, undo entries and snapshots.
- SQLite stores document/revision metadata and reference edges; large payload bytes live in the
  object store and are streamed during ingest/export.
- Object writes are staged and verified before a revision is allowed to reference them.

## Target commit protocol

After the application-level journal exists, a durable edit transaction follows this order:

1. Validate the edit and assign a stable transaction ID and sequence number.
2. Encode new immutable objects and verify their content IDs.
3. Insert the objects, the journal record, the reference edges, and the new document head in one
   SQLite transaction.
4. Commit the SQLite transaction before reporting the edit as durable.

Retries with the same transaction ID return the existing committed result. A transaction that
never commits has no visible document head and is safe to discard during recovery.

## Target recovery and checkpoints

The application-level journal is append-only. Periodic checkpoints record the last journal sequence
they include. Recovery loads the latest verified checkpoint, replays committed records in order,
verifies referenced objects, and ignores incomplete trailing transactions. If a committed object is
missing or has a mismatched hash, recovery reports a damaged revision instead of silently dropping
painting data.

Version History is a lightweight root reference to an existing immutable object graph. Restoring a
snapshot creates a new head revision that references the selected graph; it does not overwrite the
old head or duplicate every tile.

## Target garbage collection

Garbage collection is a storage operation, not cache eviction. When the collector includes the
journal, checkpoints and durable leases as roots:

- Treat the current document head, retained history snapshots, undo and redo roots, exports in
  progress, recovery checkpoints, and active read leases as roots.
- Mark every object reachable from those roots.
- Sweep only unmarked objects that are older than a grace period.
- Recheck reachability before deletion. Rust `Arc` handles protect in-process readers, and durable
  leases protect work across processes and restarts.
- Record the sweep so recovery can resume it after a crash.

The current implementation only removes objects that no row in `revision_objects` references. It
has no durable export or read leases yet. A cache miss must never cause object deletion. A failed or
unavailable GPU allocation must never reject an accepted painting transaction.

## Required crash tests

Inject termination after every commit-protocol step. On restart, verify that each transaction is
present exactly once or absent entirely, that all reachable hashes verify, and that no committed
painting data is lost. Also test concurrent readers during GC, snapshot restore, deduplication,
retrying the same transaction ID, and disk-full behavior during object or journal writes.
