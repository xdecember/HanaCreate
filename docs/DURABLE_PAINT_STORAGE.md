# Durable painting storage and Rust ownership

## Authoritative data versus derived residency

The document owns immutable operation records and immutable payload objects. Decoded CPU tiles,
GPU buffers, previews, mip levels and compositor outputs are derived values. They can be dropped at
any time and recreated from an immutable document snapshot. Cache eviction must never delete an
operation, checkpoint or object reachable from a live document, undo state, revision, export, or
active reader.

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

## Commit protocol

A durable editing transaction follows this order:

1. Validate the transaction and assign a stable transaction ID and next revision number.
2. Write new immutable objects to temporary files, flush them, verify their content IDs, then
   atomically publish the object names.
3. Append the transaction record and its object-reference delta to the journal; flush the journal.
4. Publish the new document root/revision pointer atomically.
5. Return success only after the commit record and root pointer are durable.

Retries with the same transaction ID converge to the same committed revision. An incomplete
transaction has no published root pointer and is safe to discard during recovery.

## Recovery and checkpoints

The journal is append-only. Periodic checkpoints compact the replay starting point but do not
replace the object graph. Recovery loads the latest verified checkpoint, replays complete committed
records in order, verifies referenced objects, and ignores incomplete trailing records. If a
committed object is missing or has a mismatched hash, recovery reports a damaged revision instead
of silently dropping painting data.

Version History is a lightweight root reference to an existing immutable object graph. Restoring a
snapshot creates a new head revision that references the selected graph; it does not overwrite the
old head or duplicate every tile.

## Safe garbage collection

Garbage collection is a storage operation, not cache eviction:

- Roots include the current document head, retained history snapshots, undo/redo roots, exports in
  progress, recovery checkpoints, and active read leases.
- Mark all reachable object IDs from those roots.
- Sweep only objects that are unmarked and older than a grace period.
- Recheck reachability immediately before unlinking; active Rust `Arc` leases protect in-process
  readers, while durable leases protect work across processes/restarts.
- Journal the sweep so a crash can resume safely.

A cache miss must never cause object deletion. A failed or unavailable GPU allocation must never
reject an accepted painting transaction.

## Required crash tests

Inject termination after every commit-protocol step. On restart, verify that each transaction is
present exactly once or absent entirely, that all reachable hashes verify, and that no committed
painting data is lost. Also test concurrent readers during GC, snapshot restore, deduplication,
retrying the same transaction ID, and disk-full behavior during object or journal writes.
