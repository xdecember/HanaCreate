# Clip Studio Paint Android: resource management and scheduling

Analysis of `base.apk` (CSP 5.1.4, package `jp.co.celsys.clipstudiopaint.galaxystore`) and its native engine `lib/arm64-v8a/libClipStudioPaint.so` (195,388,760 bytes, ARM64, C++ NDK). Evidence comes from the evidence database, extracted RTTI type names and strings in the ELF, and decompiled JNI helper classes. No disassembly ran, so function-level logic is not claimed.

## Scope and method

- Target: `Databases/base.apk` (SHA-256 `7f8b872aca9bde259dfe7f11b382512fa8d8dab7064a8982a41be08731c87858`), evidence DB `Databases/clipstudio-5.1.4-evidence.sqlite`.
- Engine namespace is `Planeswalker`. The native library is a single large shared object with boost, libc++, and the Android NDK. It exports JNI helpers under `com.celsys.pwlegacyandroidhelpers.*`.
- Method: ELF section/RTTI name extraction, printable-string extraction, and jadx decompilation of the DEX frontend. Observed facts are labeled observed. Inferences are labeled inferred.

## Observed subsystems

### Memory management (native)

RTTI type names observed in `libClipStudioPaint.so`:

- `PWResourceManager`, `PWResource`, `PWResourceGroup`, `PWResourceIDTable`, `PWResourceKey`
- `PWAllocator`, `PWSTLHeapAllocator` (custom STL allocator used across containers)
- `PWSwapVirtualMemoryPool`, `PWSwapMemoryBlock`, `PWSwapMemoryBlockCollector`, `PWSwapAllocator`, `PWSwapCompressedMemoryAllocator`, `PWSwapCompressedMemoryBlock`, `PWSwapMemoryMappedFileHandle`, `PWShareMemory`, `PWSwapCompressedMemoryAllocator::ThreadResource`
- `PWCompressedMemoryStream`
- `PWOpenGLSharedResource`, `PWOpenGLTextureCache`

Inferred: a two-tier memory model. Hot data lives in RAM through a custom allocator. Large, cold, or pressure-evicted buffers move to a compressed swap pool backed by memory-mapped files on disk. OpenGL resources are pooled and shared rather than recreated.

### Memory pressure monitoring (Android bridge)

Observed JNI helpers:

- `PWLegacyJniActivityManagerAndroid`: wraps `ActivityManager`, `ActivityManager.MemoryInfo`, `RunningAppProcessInfo`, and `ApplicationExitInfo`. Exposes `getMemoryInfo`, `getMyMemoryState`, `getLastApplicationExitInfo`.
- `PWLegacyJniApplicationExitInfoAndroid`: reads exit reason and importance.
- Native class `PWLegacyMemoryPressureMonitorImpl` with `EMemoryPressureLevel` and `InternalAddCallbackTask`.

Inferred: the native engine registers callbacks at several memory-pressure levels. When Android reports low memory, the monitor runs callback tasks that shed load (evict caches, spill buffers to swap, drop non-essential resources). `ApplicationExitInfo` is read after restarts to record whether the previous death was an OOM or crash, feeding telemetry.

### Scheduling and task queues (native)

Observed RTTI names:

- `PWTaskQueue`, `PWTaskQueueAsync`
- `PWTimeLapseTaskQueue`, `PWTimeLapseTaskQueueSync`, `PWTimeLapseTaskQueueAsync`
- `PWEventPool`
- `PWMainThread`, `PWThread`, `PWLegacyNativeAppMainThreadAndroid`, `PWLegacyNativeSubThreadAndroid`, `PWLegacyThreadPoolAndroid` (with `SParallelInvokeParam`)
- `PWJob`, `PWJobInfo`, `PWJobThread`, `PWJobManagementController/Model/View`, `PWJobManagementBaseController/Model/View`
- `PWNetworkJobBase`, `PWNetworkJobThread` with `PWHighPriorityJobThread` and `PWNormalPriorityJobThread`
- `PWMaterialJobInfo`, `PWMaterialJobProgressInfoClient/Server/Standalone/Interface`
- `PWPacketQueue`, `PWDigitizerPacketQueue`, `PWGesturePacketQueue`
- `PWClipProjectDocument::BackgroundSaveTaskQueue`
- `PWClipProjectPool`
- `PWClipTelemetryQueueMessage`

Inferred: work is split across a main thread, a thread pool for parallel invokes, and dedicated sub-threads. Task queues separate high and normal priority. Background document save runs on its own queue so persistence does not block the UI thread. Packet queues serialize input events before they reach the engine.

### Timer (Android bridge)

Observed in `PWLegacyJniScheduledTimerAndroid`:

- Single-thread `ScheduledExecutorService`.
- `scheduleAtFixedRate` with a try/catch that logs and returns false on failure.
- `cancel` guards against done/cancelled futures.
- `shutdown` calls `cancel`, then `shutdown`, waits 10 seconds, falls back to `shutdownNow`, waits another 10 seconds, and logs if still stuck. InterruptedException triggers `shutdownNow`.
- All entry points catch exceptions and return status booleans.

Inferred: timers are treated as fallible resources. Shutdown always converges, even under exceptions, to avoid leaking executor threads.

### Resource lifecycle and caches

Observed RTTI names:

- `PWOpenGLTextureCache`, `PWOpenGLSharedResource`
- `PWTextLayoutCache`
- `PWRenderingRectsManager`
- `PWImportResourceStream`
- `PWExtensionServiceBitmap`

Inferred: expensive resources (textures, text layouts, render rects) are cached and reused across frames. Imports stream through `PWImportResourceStream` rather than loading whole files at once.

### Stability and crash triage

Observed:

- `PWLegacyJniActivityManagerAndroid.getLastApplicationExitInfo` reads `ApplicationExitInfo` (reason and importance) for the process.
- `PWLegacyJniApplicationExitInfoAndroid` exposes reason/importance to native.
- Strings in the ELF include `"SkBitmap::tryAllocPixels failed ..."` and `"Out of memory"` messages, showing allocation failures are caught and logged rather than crashing.
- `PWLegacyJniLogAndroid` wraps calls with try/catch and logs with caller name.

Inferred: the app records why it died (OOM, crash, ANR) and reads that record on next launch for telemetry. Allocation failures are logged and handled at the boundary instead of propagating as fatal errors.

## What this does not establish

- No disassembly or decompilation of the native engine ran. Function bodies, call graphs, exact pressure thresholds, pool sizes, eviction policies, and task queue depths are unknown.
- The RTTI names show that classes exist, not how they interact at runtime.
- Only one APK version (5.1.4) was examined.
- Whether the memory-pressure monitor triggers cache eviction, buffer spill, or full document unload is inferred from names only.

## Observed patterns worth considering for HanaCreate

1. Track process death reasons with `ApplicationExitInfo` and surface them in crash triage.
2. Query `ActivityManager.MemoryInfo` and `RunningAppProcessInfo` before large allocations; gate work on the reported level.
3. Keep a compressed, disk-backed swap pool for large offscreen buffers so peak memory stays bounded.
4. Use a custom allocator for hot containers instead of the default heap.
5. Split job threads by priority (high vs normal) and keep background save on its own queue.
6. Make timers fallible and ensure executors always shut down with a timeout plus forced fallback.
7. Catch allocation failures at boundaries, log with caller context, and degrade gracefully.
8. Pool OpenGL textures and text layouts instead of recreating them per frame.
9. Serialize input events through queues before they reach the render engine.

## Function-level evidence (partial)

Ghidra auto-analysis did not complete within the time budget on this machine, so most internal functions remain unobserved. The following JNI entry points were recovered from the dynamic symbol table with nm -D and are the only function addresses confirmed so far:

- 0x07abf868 Java_com_celsys_pwlegacyandroidhelpers_PWLegacyJniCustomComponentCallbacksBridgeAndroid_onNdkTrimMemory (memory trim callback from Android).
- 0x07abdd48 Java_com_celsys_pwlegacyandroidhelpers_PWLegacyJniScheduledTimerAndroid_onNdkScheduledTimerPeriodicEvent (periodic timer callback).

No internal PW* allocator, heap, task queue or pressure-monitor function is exported, so their addresses and bodies are still unknown.

## Evidence references

- `Databases/clipstudio-5.1.4-evidence.sqlite` (tables: meta, artifacts, app, members, native_libs, dex, asset_bundles, markers, findings).
- `docs/CLIPSTUDIO_ANDROID_EVIDENCE.md`.
- RTTI names and strings extracted from `/tmp/csp-extract/lib/arm64-v8a/libClipStudioPaint.so`.
- Decompiled JNI classes: `PWLegacyJniScheduledTimerAndroid`, `PWLegacyJniActivityManagerAndroid`, `PWLegacyJniApplicationExitInfoAndroid`.
