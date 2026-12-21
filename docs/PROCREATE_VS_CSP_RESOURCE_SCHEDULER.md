# Procreate vs Clip Studio Paint: resource and scheduler comparison

Comparison of two reverse-engineered targets: Procreate 5.4.8 (iOS, Swift/ObjC/Metal plus the C "Leviathan" engine) and Clip Studio Paint 5.1.4 (Android, C++ NDK "Planeswalker"). Sources: `docs/PROCREATE_RESOURCE_SCHEDULER.md` and `docs/CLIPSTUDIO_RESOURCE_SCHEDULER.md`. All claims are observed or inferred; no disassembly ran.

## Shared patterns

1. **Custom allocator.** CSP uses `PWAllocator` and `PWSTLHeapAllocator`. Procreate uses `Pro_Allocator` and `Lev_Region_Allocator` with an instrumented allocator that tracks size, alignment and owner. Both replace the default heap for hot data.
2. **Two-tier memory.** CSP moves cold buffers to `PWSwapVirtualMemoryPool` (compressed, disk-backed, memory-mapped). Procreate uses Leviathan regions that can be pinned (resident) or purgable, plus `ValkyrieHeap` ping/pong pairs sized per document. Both keep peak RAM bounded.
3. **Memory pressure response.** CSP has `PWLegacyMemoryPressureMonitorImpl` with levels and callback tasks. Procreate listens to iOS memory warnings and exposes `Hardware_Info.isLowMemory`. Both shed load under pressure.
4. **Caching of expensive resources.** CSP caches OpenGL textures and text layouts. Procreate caches fonts, ICC profiles, brush cells, layouts, warp geometry and meshes. Both reuse across frames.
5. **Task queues.** CSP splits work across `PWTaskQueue` (high and normal priority) and `BackgroundSaveTaskQueue`. Procreate uses Leviathan queues (nonblocking and io) and Valkyrie mode queues. Both separate background work from the UI path.
6. **Fallible timers.** CSP wraps `ScheduledExecutorService` with try/catch and a timed shutdown plus forced fallback. Procreate has `LevTimer` and `ResettingTimer`. Both treat timers as fallible.
7. **Allocation guards.** CSP logs `SkBitmap::tryAllocPixels failed` and `Out of memory`. Procreate guards with "Please don't make textures this big." and reports component depletion. Both fail at boundaries instead of crashing.
8. **Resource pooling.** CSP pools OpenGL textures via `PWOpenGLTextureCache`. Procreate uses `CVMetalTextureCache` and `ValkyrieMemorylessTextureCache`. Both avoid per-frame recreation.
9. **Input serialization.** CSP uses `PWDigitizerPacketQueue` and `PWGesturePacketQueue`. Procreate uses 64-byte-aligned mailboxes and single-drainer actors. Both serialize input before it reaches the engine.

## Divergent patterns

1. **Platform and language.** CSP is Android C++ with JNI bridges. Procreate is iOS Swift/ObjC/Metal with a C core. The bridge styles differ: JNI helpers vs Swift wrappers.
2. **Eviction target.** CSP spills to disk (compressed swap files). Procreate relies on OS purgeable memory and heap release. Disk swap is explicit; purgeable memory is OS-managed.
3. **Thread model.** CSP has a thread pool with parallel invokes and high/normal job threads. Procreate has component-scoped read/write permissions and task queues with deadlock detection when a task re-enters its own queue.
4. **Crash triage.** CSP reads `ApplicationExitInfo` after restart to learn why it died. No equivalent was observed in Procreate.
5. **Asset delivery.** Procreate uses Apple On-Demand Resources for brush and texture packs. CSP does not show an equivalent.
6. **Heap layout.** Procreate uses two heaps (ping and pong) sized per document. CSP uses a compressed swap pool. The shapes differ.
7. **Residency management.** Procreate has layer residency phases (ensure loaded, reload current resident, complete ensure unpersisted). CSP has resource groups and keys but no layer-level residency was observed.
8. **Instrumentation.** Procreate ships an instrumented allocator with leak and mismatch reports plus a sampler. CSP has a custom allocator but no leak reporting was observed.
9. **Metal vs OpenGL.** Procreate targets Metal with size-guarded textures. CSP targets OpenGL ES with a shared texture cache.

## What this means for HanaCreate

1. Adopt both a pressure monitor and a low-memory flag so the engine can shed load on either platform.
2. Use a two-tier model: hot allocations in a custom allocator, cold or large buffers in purgeable or swap-backed memory.
3. Add component-scoped access checks to tasks, plus deadlock detection when a task re-enters its own queue.
4. Cache fonts, profiles, brush cells, layouts and geometry, and purge them under pressure.
5. Size heaps per document and release unused ones.
6. Guard large texture and buffer allocations with a size check at the boundary.
7. Keep timers fallible with a timed shutdown and forced fallback.
8. Serialize input through queues or mailboxes before it reaches the renderer.
9. Track process death reasons on Android where the API exists.
10. Use on-demand delivery for large asset packs where the platform supports it.
11. Keep the memory and scheduling policy behind a portable trait so Android and iOS share one design.