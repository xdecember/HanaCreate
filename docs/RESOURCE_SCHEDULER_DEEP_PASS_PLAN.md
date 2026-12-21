# Plan: observed function-level pass on Leviathan and Planeswalker

Goal: replace inferred claims in `docs/PROCREATE_RESOURCE_SCHEDULER.md` and `docs/CLIPSTUDIO_RESOURCE_SCHEDULER.md` with evidence from real function bodies, while keeping each claim labeled observed, inferred or unknown.

## Scope

In scope: memory allocators, heap regions, task queues and executors, memory pressure callbacks, caches, timers, and input queues. Out of scope: rendering math, brush stroke logic, UI, and file formats.

## Targets

- Procreate: `extracts/ipa-out/Payload/Procreate.app/Procreate`, Mach-O arm64, 19,145,888 bytes, SHA-256 `74a4e8aa...`. Contains C (Leviathan, ProC), Objective-C and Swift. Symbols present (2,778 in the main binary per evidence DB; more in the dylib set).
- CSP: `extracts/.../lib/arm64-v8a/libClipStudioPaint.so` (or the APK copy), ELF arm64, 195,388,760 bytes. C++. RTTI names already extracted.

## Access needed

- A Mac or iOS device for Procreate runtime tracing. A rooted Android device or emulator for CSP runtime tracing. Static analysis needs only the files, which are already on disk.
- Ghidra through REA with a longer startup timeout and, for the Mach-O, the Objective-C analyzer disabled to avoid the earlier timeout.

## Phase 1: static pass with Ghidra (no device needed)

1. Open each binary with REA `open_binary`, using a checkpoint directory (`REA_GHIDRA_CHECKPOINT_DIR`) so the import is not repeated.
2. Set `REA_GHIDRA_STARTUP_TIMEOUT_MS` above 1,800,000 ms. For the Mach-O, disable the Objective-C type metadata analyzer to avoid the earlier timeout; accept reduced type info.
3. Seed from strings already extracted: search for the known function names (`lev_heap_borrow_region`, `lev_executor_enqueue_task`, `PWLegacyMemoryPressureMonitorImpl`, etc.) and decompile the functions that contain them.
4. For each subsystem, record: function address, callers, callees, arguments, return values, and the constants used (thresholds, sizes, depths).
5. Export pseudocode and the call graph to the evidence folder.

## Phase 2: dynamic pass with Frida (device needed)

1. Install Frida on a test device or emulator and confirm the target launches.
2. Write small hook scripts that log entry and exit of the functions named in phase 1, with arguments and return values.
3. For Procreate: hook `applicationDidReceiveMemoryWarning:`, the low-memory flag, heap borrow/return, task enqueue, and purge. For CSP: hook the memory pressure monitor callbacks, allocator allocate/free, and task queue enqueue.
4. Run scripted workloads (open a large canvas, draw, undo, save, background the app) and collect logs.
5. Derive thresholds and policies from the logs, not from names.

## Phase 3: update the notes

1. For each inferred claim, either replace it with an observed function-level statement that cites the address and the evidence file, or mark it still inferred with the reason.
2. Add a "Function-level evidence" section to each note with a table: subsystem, function, address, observed behavior.
3. Keep the "What this does not establish" section and move only what phase 1 and 2 actually prove.

## Risks

- Ghidra may time out again on the Mach-O even with the analyzer disabled. Mitigation: analyze the Leviathan C subset by following strings rather than full auto-analysis.
- Symbols may be stripped in a release build. The Procreate binary still exposes Objective-C selectors and Swift symbols; CSP has RTTI. Use those as anchors.
- No device access blocks phase 2. Phase 1 still delivers static evidence.
- Dynamic hooking can crash the app. Use read-only logging hooks first.

## Deliverables

- `docs/PROCREATE_RESOURCE_SCHEDULER.md` updated with observed function-level evidence.
- `docs/CLIPSTUDIO_RESOURCE_SCHEDULER.md` updated with observed function-level evidence.
- `docs/RESOURCE_SCHEDULER_FUNCTION_EVIDENCE.md` with the address tables and hook logs.
- Updated follow-up lists in both notes.

## Status

Phase 1 (seed-based) attempted and did not complete. Ghidra auto-analysis timed out on both binaries. The seed-based decompilation pass failed because PyGhidra requires a supported Python version that is not available, and analyzeHeadless does not run Python scripts without PyGhidra. Two CSP JNI entry point addresses were recovered with nm -D (0x07abf868 trim memory, 0x07abdd48 scheduled timer). Procreate yielded string-observed method names only. Phase 2 (Frida) is now the recommended next step and needs a device or emulator.