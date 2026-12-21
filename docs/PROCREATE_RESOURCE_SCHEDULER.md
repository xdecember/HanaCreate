# Procreate iOS: resource management and scheduling

Analysis of `Procreate_5.4.8_16.3_LeTi.ipa` (Procreate 5.4.8, bundle `au.com.savageinteractive.procreate`) and its unencrypted arm64 executable `Payload/Procreate.app/Procreate` (19,145,888 bytes, SHA-256 `74a4e8aae310e6f479f52688b09a7be260677ef54648499f2acac66a3f6d5ff1`). Evidence comes from printable strings in the Mach-O binary, the evidence database, and the build paths embedded in the binary. No disassembly or decompilation of function bodies ran, so function-level logic is not claimed.

## Scope and method

- Target: `Databases/Procreate_5.4.8_16.3_LeTi.ipa` (1,015,126,720 bytes, SHA-256 `fb7dfa185a7e743c84cc2eb7d146b8779741854a9d35d96705a4453cda9dd080`), evidence DB `Databases/procreate-5.4.8-evidence.sqlite`.
- The executable is not encrypted (`cryptid 0`), so its strings are readable without decryption.
- The app is Swift, Objective-C and Metal. Its rendering and resource core is a C engine named "Leviathan" (source paths under `Shared/Leviathan/`), wrapped by Swift as `LeviathanSwift`. A second framework, "Valkyrie", provides the Metal rendering layer. A third, "ProC", provides basic primitives such as semaphores.
- Method: printable-string extraction with a minimum length of 6, plus the existing bundle and brush inventory. Observed facts are labeled observed. Inferences are labeled inferred.

## Observed subsystems

### Leviathan memory model (native C)

Strings in `lev_region_allocator.c`, `lev_heap.c`, `lev_region.c` and `lev_instrumented_allocator.c`:

- `lev_region_allocator_new`, `lev_region_allocator_stack_alloc` with "stack request capacity must be positive" and "Must specify an alignment >0".
- `lev_heap_new` with "region count is assumed to be a power of 2".
- `lev_heap_borrow_region`, `lev_heap_return_region`, with checks "We're already depleted", "We must have a region available", "Region must be unreferenced", "Returned region must be unreferenced".
- `lev_region_become_pinned` / `lev_region_become_purgable`, with "Reference count must be 0 prior to pinning attempts", "Reference count must be 0 prior to marking purgable", "Become pinned", "Become purgeable", "Destroyed region purgeable".
- `lev_heap_size_class_for_size` with "There was no size class big enough for this allocation."
- `lev_instrumented_allocator_allocate_new`, `_resize`, `_destroy`, with checks "No double free thanks", "We didn't allocate that address", "Resize size ... must match expected", "Destruction of align ... must match expected align".
- Error messages "Component %s had %lld bytes allocated when deallocated", "Instrumented allocator live set of %llu objects", "@ %p size %llu".

Inferred: memory is split into regions borrowed from a heap of power-of-two region counts. Regions can be pinned (resident) or purgable (evictable). An instrumented allocator tracks every allocation, size and alignment, and reports leaks and mismatches. This is a two-state region model similar to a purgeable-memory scheme.

### Leviathan runtime and components (native C)

Strings in `lev_runtime.c`:

- `lev_runtime_register_component`, `lev_runtime_deregister_component`, `lev_runtime_return_region`.
- "have a name", "Components can't be leaked", "Component record is resident, component record are being illegally managed", "Must be resident", "Can't deregister a component %u with commit %lld", "Freeing ram that wasn't owned (should be impossible)".
- "components %u / %u registered", "total component commit", "region heap commit %llu / %llu".
- Component names: `.viewer`, `.render`, `.compositor`, `.instrument`, `.audioPlayer`, `.timeline`, `.timelineBuild`, `.surfaceWriter`, `.pipeline`, `.count`, `.audioContinuity`.

Inferred: the engine registers named components that hold regions. Each component tracks a commit (bytes or regions). Deregistration requires the component to be resident. The runtime reports when the component list is depleted ("== Component list depleted! ==").

### Leviathan task scheduling (native C)

Strings in `lev_task.c` and `lev_metal.m`:

- `lev_executor_enqueue_task`, `lev_executor_task_generic_finished`, `lev_executor_signal`, `lev_executor_lock`, `lev_executor_unlock`.
- "Task can't have been enqueued yet", "Serial offset must be valid", "Task :: failed to push to %s due to fullness", "pushing to queue %s while running as it. This is a Deadlock!", "pushing from %s".
- "Invalid task successor relationship", "lev_task_generic_add_finalization", "Finalization support must be added prior".
- Policy checks: "Policy violation, task %s is not on required queue %s we are instead on %s", "Policy violation, task %s cannot read components %u", "Policy violation, task %s cannot write components %u".
- Queues named in fullness messages: nonblocking, io.
- `lev_policy_serial_queue_push` with "Sync depth too deep".
- `lev_executor_create_worker_thread` with "Unable to set thread stack size".
- `lev_task_precedes`, `lev_task_generic_precedes`, `lev_task_signal_precedes` for task ordering.

Inferred: work runs as tasks on queues (at least nonblocking and io). Tasks declare which components they read and write. The executor detects deadlock when a task pushes to its own queue. Policy violations are logged. Task finalization supports successor dependencies.

### Leviathan actors and mailboxes (native C)

Strings in `lev_actor.c` and `lev_mailbox.c`:

- `lev_actor_pop` with "Only one can drain at a time, drainers was %llu", "Block Actor", "Block based actor", "Block actor drain".
- `lev_mailbox_new` with "Mailbox must be aligned to 64", `lev_mailbox_try_push`, `lev_mailbox_try_pop`, with "Mailbox read buffer entry size is %llu, mailbox has size %u".
- `lev_block_actor_drain` with "Don't shutdown a thing".

Inferred: actors are single-drainer units. Mailboxes are fixed-size, 64-byte-aligned ring buffers used to pass work between actors without locks.

### Leviathan instrumentation (native C)

Strings in `lev_instrument.c` and `lev_instrumented_allocator.c`:

- "Profiling update preferences", "Instrument Sampler", "_lev_instrument_sampler_start", "Must start empty", "Aggregator ingest observations".
- "Instrumented allocator live set of %llu objects", "@ %p size %llu", "Component %s had %lld bytes allocated when deallocated".
- `lev_instrument_flush_tag` with "We need a slot".

Inferred: the engine ships an instrumented allocator and sampler for profiling. Allocation sites are tracked and can be flushed by tag.

### Leviathan Metal bridge (native C / Objective-C)

Strings in `lev_metal.m` and `lev_metal.h`:

- `lev_metal_pixel_format`, `lev_texture_buffer_new_from_device` with "Please don't make textures this big.", "texture must be valid".
- `lev_executor_create_worker_thread` (thread stack size).
- Tail strings: `metallib`, `sampling`, `frame_timings`, `memory`, `sampling_frequency`, `sampling_grouping`, `sampling_coloration`.

Inferred: Metal textures are allocated through the engine with a size guard. Frame timings and memory are sampled for profiling.

### Valkyrie rendering and heaps (Objective-C / Swift)

Strings and class names:

- `ValkyrieAllocator`, `ValkyrieHeap`, `ValkyrieArgumentsSuballocator`, `ValkyrieArgumentsSuballocation`, `ValkyrieColorProfilePool`, `ValkyrieMemorylessTextureCache`, `ValkyrieCachedMemorylessTexture`, `ValkyrieWarpGeometryCache`.
- `ValkyrieModeQueue`, `ValkyrieModeGlobalQueue`, `ValkyrieModeGlobalResourcesQueue`, `ValkyrieModeQueueResources`, `ValkyrieModeQueueTick`, `ValkyrieModeQueueTickState`, `ValkyrieScheduler`.
- `ValkyrieObjectCache`, `ValkyrieCachedMesh`, `ValkyrieCachedMeshBuffer`, `ValkyrieCachedMeshObject`.
- `releaseHeaps`, `releaseUnusedHeaps`, `newHeapWithDescriptor`, `usingHeap`, `usingPingHeap`.
- `pingHeap`, `pongHeap`, `pingHeapRequiredLengthForDocumentSize`, `pongHeapRequiredLengthForDocumentSize`, `maximumPingHeapRequiredLengthForDocumentSize`, `maximumPongHeapRequiredLengthForDocumentSize`, `maximumSingleChannelPingHeapRequiredLengthForDocumentSize`, `maximumSingleChannelPongHeapRequiredLengthForDocumentSize`.

Inferred: Valkyrie uses two heaps (ping and pong) sized per document, plus a pool of color profiles and caches for meshes and warp geometry. Heaps can be released when unused. A scheduler drives mode queues and their resource queues.

### Memory warnings and low memory (iOS bridge)

Observed strings:

- `* Received Memory Warning *` (banner in logs).
- `applicationDidReceiveMemoryWarning:`.
- `_UIApplicationDidReceiveMemoryWarningNotification`.
- `Hardware_InfoV14LeviathanSwiftE11isLowMemorySbv` (Swift property `isLowMemory` on `Hardware_Info`).
- `-[ValkyrieDocument ensureAllResidentLayersLoaded]`, `-[ValkyrieDocument finishLayerManagement...]`, `_residentLayers`, `allResidentLayers`.

Inferred: the app listens for iOS memory warnings and exposes a low-memory flag to Swift. On warning it can load or evict resident layers. Layer management has phases (start, reload current resident, complete ensure unpersisted) that suggest incremental residency.

### Layer residency and purge (Objective-C)

Observed strings:

- `releaseUnusedHeaps`, `purgeCachedTextures`, `purgeContents`, `purgeDerivedState`, `Asked to purge :D I have`.
- `PurgeActions`, `dontPurge`, `purgeSbyF`.
- `_residentLayers`, `allResidentLayers`, `ensureAllResidentLayersLoaded`.
- `ValkyrieModeQueue releaseHeaps`.

Inferred: under pressure the engine purges caches and releases unused heaps. Layers can be non-resident and loaded on demand. The "Asked to purge" message suggests a purge request handler with a count of freed items.

### On-demand resources (Swift / Objective-C)

Observed classes and strings:

- `OnDemandResourcesManager`, `OnDemandResourcesManagerState`, `OnDemandResourcesManagerProgressOperation`, `OnDemandResourcesManagerDelegate`.
- `displayOnDemandResourcesManagerErrorWithTitle:message:`.

Inferred: Apple's On-Demand Resources are used to fetch brush and texture assets on demand, with a manager that tracks state and progress.

### Queues and deadlock handling (Swift / C)

Observed strings:

- `pushing to queue %s while running as it. This is a Deadlock!`.
- Many dispatch queues: `GlobalResourcesQueue`, `ModeGlobalQueue`, `ModeQueue`, `scanningQueue`, `sessionQueue`, `exportQueueTag`, `completionQueue`, `controlQueue`, `coordinatorQueue`, `generationQueue`, `importQueue`, `nameAndCopyQueue`, `Font Provider Cache queue`, `Font Directory Scanning Queue`.
- `NSOperationQueue`, `OS_dispatch_queue`, `_dispatch_queue_create`, `_dispatch_queue_attr_make_with_qos_class`.

Inferred: work is split across many named serial and concurrent queues. The engine detects self-deadlock when a task re-enters its own queue.

### Caches (Objective-C / Swift)

Observed caches:

- `NSCache`, `LRUCache`, `FontCache`, `ICCCatalogueCache`, `ICCCatalogueCacheIndex`, `BrushesCellCaches`, `BrushesGlueProviderCache`, `BrushesStorageBrushCache`, `LayoutCache`, `SizeThatFitsCache`, `TouchableBoundsCache`, `WarpGeometryCache`, `ValkyrieObjectCache`, `ValkyrieMemorylessTextureCache`.

Inferred: expensive objects (fonts, ICC profiles, brush cells, layouts, warp geometry, meshes) are cached and reused across frames.

### Timers and semaphores (ProC / Swift)

Observed:

- `LevTimer` (Swift), `ResettingTimer`, `dragHoldTimer`, `timer33_...`.
- `BasicSemaphore`, `CountingSemaphore`, `Pro_Reverse_Semaphore`, `Pro_Semaphore`, `Pro_Cond`, `Pro_Mutex`.
- `exportingFrameSemaphore`, `waiting on semaphore.`
- `clearTemporaryDirectory` with "clearTemporaryDirectory REMOVING:" and "clearTemporaryDirectory ERROR:".

Inferred: timers drive periodic work. Semaphores and conditions synchronize producers and consumers. Temporary files are cleaned on a schedule.

### Textures and Metal (Metal)

Observed:

- `CVMetalTextureCacheCreate`, `CVMetalTextureCacheCreateTextureFromImage`, `purgeCachedTextures`, `popCachedTexture`, `ValkyrieCachedMemorylessTexture`, `ValkyrieMemorylessTextureCache`.
- `Please don't make textures this big.` (size guard).
- `newHeapWithDescriptor`, `releaseHeaps`.

Inferred: Metal textures are cached and can be purged. Large texture allocations are guarded by a size check. Heaps are created per descriptor and released.

## Function-level evidence (partial)

No function addresses were recovered: the Mach-O binary could not be parsed by the available binutils, and Ghidra auto-analysis did not complete within the time budget on this machine. The following method and property names were observed as strings and are the only function-level hints available:

- `applicationDidReceiveMemoryWarning:` and `_UIApplicationDidReceiveMemoryWarningNotification` (memory warning path).
- `Hardware_Info.isLowMemory` (Swift property exposing low memory).
- `-[ValkyrieDocument ensureAllResidentLayersLoaded]`, `finishLayerManagement`, `finishLayerManagementAllowAsync:` (layer residency phases).
- `releaseUnusedHeaps`, `releaseHeaps`, `purgeCachedTextures`, `purgeContents`, `purgeDerivedState` (purge path).
- `OnDemandResourcesManager` (asset delivery).

Their addresses and bodies remain unknown.

## What this does not establish

- No disassembly or decompilation of function bodies ran. Function call graphs, exact thresholds, pool sizes, queue depths, heap sizes and eviction policies are unknown.
- The strings show that classes and messages exist, not how they interact at runtime.
- Only one version (5.4.8) was examined.
- Whether memory warnings trigger cache eviction, heap release, layer unload or full document unload is inferred from names only.
- Swift metadata and Objective-C class hierarchies were not parsed, so ownership and inheritance are unknown.

## Observed patterns worth considering for HanaCreate

1. Track iOS memory warnings and expose a low-memory flag to the render engine.
2. Use a region-based memory model with pinned and purgable states for large buffers.
3. Instrument allocations with size, alignment and owner, and report leaks on dealloc.
4. Track component commits and report when the component list is depleted.
5. Run work as tasks on named queues with declared read/write components.
6. Detect self-deadlock when a task re-enters its own queue.
7. Cache fonts, color profiles, brush cells, layouts and warp geometry, and purge under pressure.
8. Use two heaps (ping/pong) sized per document, and release unused heaps.
9. Guard large texture allocations with a size check.
10. Load layers on demand and manage residency in phases.
11. Use on-demand resources for large asset packs.
12. Clean temporary files on a timer.

## Evidence references

- `Databases/procreate-5.4.8-evidence.sqlite` (tables: meta, artifacts, app, members, inventory, extensions, bundles, binaries, dylibs, plists, asset_catalogs, localizations, markers, brushes, brush_classes, brush_schema, textures, findings).
- `HanaCreate/docs/PROCREATE_548_EVIDENCE.md` (generated evidence note).
- Strings extracted from `extracts/ipa-out/Payload/Procreate.app/Procreate` into `/tmp/scratchpad/procreate_strings.txt` (78,232 lines).
- Build paths embedded in the binary: `Shared/Leviathan/`, `Shared/ProC/`.
## Recheck of inferred claims

Each inferred claim was checked against the extracted strings. The following claims are not directly supported by a string and should be treated as speculation until a function body is read:

- Mailboxes pass work "without locks": the strings show 64-byte alignment and try-push/try-pop, but no lock-free claim.
- Memory warnings trigger loading or eviction of resident layers: the strings show both the warning banner and the residency methods, but no causal link.
- "Asked to purge :D I have " includes a count of freed items: a number may follow in the format string, but it is not confirmed here.
- Timers "drive periodic work": LevTimer exists, but its role is not stated.
- Temporary files are cleaned "on a schedule": clearTemporaryDirectory exists, but no timer link is shown.
- Layers are "loaded on demand": resident and non-resident states are implied by names, but on-demand loading is not stated.

All other inferred claims in this note are supported by at least one extracted string.
