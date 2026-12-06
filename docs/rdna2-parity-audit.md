# RDNA 2 parity, cache integrity and streaming safety audit

> Follow-up: the new, not yet build-validated performance work is documented
> in [rdna2-performance.md](rdna2-performance.md). It changes the RDNA2 wave
> policy revision to 4. Cache policy bytes and green-CI evidence below describe
> the preceding parity/cache work, not validation of that performance patch.

## PR #7: Windows CI diagnosis and remaining hardware checks

PR: https://github.com/NootNoot1234/ReVictory-RDNA2/pull/7

The cache refresh and its regression tests are committed and pushed on the
existing working branch. CI now runs the shader-cache suite explicitly before
the complete default workspace suite. `.github/scripts/cargo-ci.ps1` preserves
Cargo's arguments/output and propagates its exit code; on failure it publishes
bounded excerpts as check annotations. This was needed because Actions log
archives redirect outside this sandbox's network allowlist. No tests, lint
levels or required jobs were disabled. Annotations are chunked below GitHub's
4096-character per-message limit.

### Complete Windows CI confirmation

Run [47590441730](https://github.com/NootNoot1234/ReVictory-RDNA2/actions/runs/47590441730),
source commit `e2597f4363497486d1cc57795088be7824169245`, completed **success**:

- Default parallel workspace suite and the preceding explicit shader-cache suite
  (job `145895318847`). Check annotations explicitly confirm both
  `external_pack_append_is_a_hit_without_a_local_write` and
  `lookup_imports_complete_records_but_does_not_truncate_a_partial_tail` passed,
  in both targeted and full-workspace invocations.
- All-features serial workspace suite (`145895318698`).
- Default and all-features Clippy with `-D warnings` (`145895318852`).
- Settings PowerShell tests, locked workspace check and locked release
  `victory` build (`145895318836`).
- Required four-job aggregate gate (`145898878684`).

These are Windows CI results, not local Rust execution or RX 6800 XT gameplay
validation. The earlier partial/failed runs below document the investigation,
not the final status. The documentation-only commit recording this result
triggers its own CI; this source-run result does not predict that run.

### Failures reproduced and fixed, without raising MSRV or weakening tests

1. **Clippy incompatible MSRV** (`shader_cache.rs::PackLock::new` / `Drop`).
   The pinned compiler is newer, but workspace `rust-version` is 1.88;
   `std::fs::File::lock/unlock` requires 1.89. Replaced those calls with
   synchronous Win32 `LockFileEx/UnlockFileEx` over the same full-file range.
   `crates/victory-gpu/Cargo.toml` explicitly enables FileSystem and System_IO
   bindings. The workspace MSRV and strict `-D warnings` remain unchanged.
   Both Clippy configurations passed in run `47576453484` (`e844d8e`).
2. **Windows torn-tail repair access failure** (`ShaderPack::open`,
   `append_pack_record`). The writer was append-only; opening a separate
   write-capable flush handle did not grant `SetEndOfFile` access to the
   handle actually used by `set_len`. The existing
   `torn_pack_tail_is_repaired_before_future_appends` test failed with OS
   error 5 (Access is denied), in both targeted and all-features runs.
   Use a non-truncating read/write writer, then explicitly seek to the
   validated append point under the same mutex/OS lock. Header checking,
   mapped-tail unmapping, repair failures' loose-cache fallback, and the
   failing regression's assertions remain intact.

Run `47576453484` already passed both new refresh tests and 11/12 targeted
shader-cache tests. Its all-features GPU suite reported 784 passed, one failed,
45 ignored; the failure was the same unmodified torn-tail test. Workspace
check, release binary build and settings tests passed. Commit `58e34e0` fixes
the repair access failure; the PR's subsequent CI result must confirm the
complete workspace suites, rather than treating the earlier partial pass as
an all-green result. Historical run `47573172720` diagnostics could not be
downloaded; these findings come from reproducing its source failures in the
PR, not from pretending the old logs were available.

3. **WARP versus the deliberately emulated RDNA min/max shortcut**
   (`victory-shader/src/emit/isa_tests.rs::run/warp_hardware_only`). After the
   pack repair passed, run `47577347560` exposed five signed-zero mismatches
   in `v_min3_f16`/`v_max3_f16`, exclusively with `rdna::MAX_MIN` enabled.
   `lower/operands.rs::max_min/max_min_f16` intentionally omit signed-zero
   fixups for that hardware-only shortcut; WARP FMin/FMax is allowed either
   zero sign. Make this classification depend on the tested RDNA bits:
   skip only those two operations' RDNA shortcut execution on WARP, still
   decode/lower every case, and retain exact-bit execution of the portable
   `rdna=0` path. Physical-adapter execution and expected bits/tolerances are
   unchanged. The classifier regression explicitly requires portable f16
   min3/max3 and integer min3/max3 cases to remain executable. This is not
   a translator-output change and does not invalidate valid cache-v3 entries.

4. **Parallel native barrier-test stall:** the default suite's diagnostic
   run identified `list::groups::gpu::a_planned_global_barrier_orders_compute_passes`
   as exceeding 60 seconds while the all-features serial suite passed. A
   subsequent investigation run also stalled and was canceled, so this does
   not establish the exact blocked native call or a production barrier bug.
   Both native barrier fixtures now execute their unchanged test bodies in
   private test processes, avoiding interference from unrelated device/runtime
   setup in the parallel suite. The parent selects the exact named test and
   requires both a successful exit and one passed test, preventing a renamed
   or empty child selection from silently succeeding. All compute passes,
   barrier combinations and physical-GPU assertions remain unchanged; the
   workspace suite itself still uses its original parallelism. Temporary
   60-second fail-fast diagnostics and phase annotations were removed before
   final validation. This is test-fixture isolation, not a claim that the
   compiler guard provides production process isolation.

5. **Stack-dump fixture versus concurrent loader tests:** retained timeout
   diagnostics from run `47583932253` showed the default suite had advanced
   through GPU/HLE into `victory-loader`, then stopped before the stack-dump
   fixture completed. `stacks.rs::tests::another_threads_stack_unwinds_to_its_start`
   calls `dump_stacks`, suspending unrelated test workers while native
   unwinding can consult loader/unwind locks; the same parallel suite loads
   and unloads a prepared DLL. This is a source-level lock-order hazard, though
   no native thread dump established the precise blocked lock. Extract
   `dump_thread_stacks(ids)` without changing the production all-thread dump;
   the fixture verifies enumeration finds its live worker and exercises the
   same complete formatting/unwind path only on that worker, whose lifetime
   it controls. Retain its handshake and frame/start-address assertions. No
   test is ignored and no expected frames are relaxed. Initial child-process
   isolation alone was not a sufficient deterministic fixture: even a small
   process can have unrelated system/loader threads. The original 60-minute
   CI job timeout remains; a 15-minute test-step bound leaves time for the
   failure-only report step to annotate retained output when a fixture stalls.
   A timeout is a failure, never a pass or a skipped test.
   Production `stacks.rs::frames_of/dump_stacks` are unchanged: arbitrary
   suspended-thread unwinding can still encounter native locks. A safe
   capture/resume/snapshot unwinder needs separate design and validation;
   do not treat optional diagnostic stack dumps as guaranteed nonblocking.

   Run `47588736482` confirmed the parallel suite still stopped in loader
   tests, even with the stack fixture restricted to its owned worker; the
   prepared static-TLS DLL fixture again had not completed. Isolate
   `prepare::tests::windows_assigns_static_tls_to_a_prepared_dll` in its own
   exact-name child too. Its `LoadLibraryExW` adds a TLS block to every live
   process thread; unrelated fixture thread creation/suspension/generated
   code need not share that process-wide operation. Keep every original
   prepare/load/index/unload assertion, and require one passed child test.
   The serial suite passes, but no captured native stack establishes the
   exact loader wait; this remains fixture interference containment, not a
   production loader-lock fix.

6. **Scheduler-dependent resource-table test:** run `47587517060` passed
   Clippy, diagnostics and settings/build, but default GPU tests failed in
   `resource_tests.rs::those_that_wait_have_the_table_between_the_parts`:
   the alleged whole-walk wait was only 44 ms versus a 60 ms minimum. The
   waiter could start timing late; neither that minimum nor the 30 ms
   partitioned maximum is an ordering proof on a shared runner. Replace
   sleeps/busy-work/timing minima with eight barrier-started waiters, confirm
   all have registered contention while the first callback owns the table,
   and record the visit count at acquisition. Whole walks must exclude all
   waiters until all 2,000 visits finish; partitioned walks must admit every
   waiter before the last visit. Production table-locking/1-ms bounded
   handoff policy is unchanged; this does not promise a real-time OS latency.

### Additional source review and hardware test notes

- **Coherency/barriers:** `emit/lower/memory.rs::find_coherent` still marks
  selected GLC buffer-load UAVs; it is not a complete image/GLC/SLC/DLC
  coherency proof. `emit/lower/mod.rs` emits `s_barrier` with mode `0xB`
  (group sync, global UAV fence, group-shared fence) for UAV-writing shaders,
  otherwise `0x9`; existing divergent-path/group-sync policy can omit the
  rendezvous bit to avoid a hang. No speculative all-resource fence or
  cache-flag reinterpretation is added. Needed on Navi 21: cross-workgroup
  producer/poller UAV litmus tests and image visibility tests, plus
  cross-dispatch resource/UAV barrier traces. Do not run a potentially
  unbounded polling shader without a bounded timeout.
- **Pressure/spilling:** `emit/architecture.rs::relax_wave32` and
  `emit/lower/mod.rs::Lower::new` retain the >=64-VGPR/no-LDS/no-cross-half
  gates; the boundary/safety unit test remains enabled. `spill.rs` concerns
  guest user-data tables, not measured driver VGPR spill traffic. Validate
  actual Navi 21 generated ISA, scratch usage and occupancy for representative
  63/64/128/256 guest-VGPR programs in both safe and cross-half/LDS cases.
  Do not lower thresholds based on guest counts alone.
- **Streaming:** `xmem.rs::section_lengths/make_sections` preserve reserved
  Windows backing, existing 64-MiB splitting and allocation exceptions;
  `xmem/soft.rs::ahead_pages/touched/beside` retain checked sequential page
  selection, hole/busy/mapped stops and queue deduplication. No concrete
  additional fault/remap corruption was established from this source review,
  so no arbitrary queue cap, section-size or protection change is introduced.
  Compare explicit read-ahead 0 and 8 over repeated multi-terrain transitions
  with identical cache/settings; track p95/p99 frame time, fault-handler CPU
  time, peak commit/working set, view count and mapping queue high-water marks.
  Then test clean window close with work in flight and verify the exact PID
  exits and final cache/breadcrumb records survive. CI/WARP is not a sustained
  RX 6800 XT terrain-streaming or fragmentation test.

## Follow-up: build verification and external cache visibility (2026-12-05)

### Blocking build error: already fixed and verified on Windows CI

`apps/victory/Cargo.toml` now declares `victory-gpu.workspace = true`, and
`Cargo.lock` lists `victory-gpu` in the `victory` package dependencies (commit
`95b6a6e`, merged through PR #6 as `ba20bc2`). The functions called by
`apps/victory/src/run.rs::finish_runtime` are public in
`crates/victory-gpu/src/pipeline.rs`: `shutdown_workers` and
`save_pipeline_cache`. `victory-pipeline` is the offline conversion/cache crate;
changing these call sites to that crate would be incorrect. A transitive
`victory-hle` dependency does not make a crate directly usable by the app.

GitHub Actions run [47573172720](https://github.com/NootNoot1234/ReVictory-RDNA2/actions/runs/47573172720),
commit `ba20bc21b101225857c152dcce732e6dce772c5a`, Windows job
[145840439859](https://github.com/NootNoot1234/ReVictory-RDNA2/actions/runs/47573172720/job/145840439859),
reports successful steps for:

- `tests/rx6000-settings.ps1`
- `cargo check --workspace --locked`
- **`cargo build --locked --release -p victory`**

This verifies the already merged dependency fix, not the new source change
below. The overall run failed: the separate Clippy, default-test and
diagnostics-test jobs failed. Their annotations only report exit code 1;
full log download is blocked in this sandbox, so their root causes are not
established here. Do not interpret the successful release job as all CI green.

Both requested local commands, `cargo build --release -p victory` and
`cargo build --locked --release -p victory`, were attempted again; both returned
`cargo: command not found`. No local Rust/Windows/GPU execution is claimed.

### New confirmed hit-rate defect and fix

Path: `crates/victory-gpu/src/shader_cache.rs`.
Functions: `ShaderPack::get_decoded`, new `ShaderPack::refresh_index`.

A process's pack index was initialized at startup and imported another writer's
records only during `put`. If an offline warmer completed an unseen shader
while a game was already running, the game's next lookup missed the existing
record and translated it again before its own append finally imported it.
This is an index-visibility defect, not a GFX11 opcode/key mismatch.

On an absent-key lookup, refresh the index from the last complete record under
the existing writer mutex and OS file lock, then retry lookup. Cached indexed
hits retain the existing fast path. The refresh does not append or truncate;
incomplete tails stay at the last complete boundary for later retry or writer
repair. The index read lock is released before acquiring the writer mutex,
maintaining the existing writer-to-index lock order. External records beyond
the startup mapping use the existing locked positional-read path.

Added regression tests (not executed locally):

- `external_pack_append_is_a_hit_without_a_local_write`: two independent pack
  handles, writer completion followed by reader lookup, panic if translation
  occurs, and no file-size change from lookup.
- `lookup_imports_complete_records_but_does_not_truncate_a_partial_tail`:
  import a complete record before a partial header/payload, leave the file
  intact, and see the second record once its remaining bytes arrive.

Local validation for this follow-up: TOML/dependency/lockfile ownership checks,
Rust syntax/UTF-8 parsing, whitespace checks and reverse patch applicability
passed. An independent on-disk model imported complete external entries,
left partial headers/payloads untouched and saw later completion. That model
is not execution of the Rust code or its regression tests.

The new change leaves the cache-v3 ABI, translation key bytes, wave policy,
optimizer flags and descriptor/barrier semantics unchanged. It cannot prevent
simultaneous cold translation in separate workers/processes before either has
published its result; no same-key single-flight guarantee is claimed. It also
does not refresh an already indexed older same-key record from another writer.
No zero-stutter or sustained-memory-safety claim follows from this fix.

Ready-to-apply source diff against local commit `95b6a6e`:
`docs/rdna2-pack-refresh.patch`. The source is already modified locally; do not
apply the patch again on this working tree. Historical patches below have
already been merged and should not be reapplied to current main.

## Original audit: status and scope

The successful RX 6800 XT run and the manual exit during `cd5aaf9ca7c2d8ee` translation are user-verified observations. An unfinished `PSO BEGIN` at that exit is **not evidence of a crash**.

This is a repository-wide source scan with focused audits of the guest decoder/lowering, host pipeline creation, cache keys/storage, compiler guard, descriptor mutation, streamed-memory mappings and exit paths. It is not an exhaustive proof of all guest instructions or a hardware/long-duration validation. No local Rust, PowerShell, Windows or D3D12 runtime is available.

Two patch files accompany this report:

- `rdna2-parity-incremental.patch`: only this turn's nine source-file changes, against the working tree left by the previous runtime-fix turn.
- `rdna2-parity-combined.patch`: all fifteen source-file changes against main at `b6a600762d60e5ce88824990f48d247d08e6f918`, including the earlier unpushed runtime fixes. Use this on an otherwise clean matching main checkout.

These are alternatives; do not apply both. The source changes are already applied locally. No new commit or push was made.

## Confirmed defects fixed in this turn

| Path / function | Root cause | Change |
|---|---|---|
| `crates/victory-shader/src/emit/architecture.rs`: `host_architecture`, new `architecture_for` | `VICTORY_GPU_ARCH` was documented as an offline hint but took precedence over a successfully detected adapter. A stale `gfx1100` value on Navi 21 selected RDNA3's permissive low-VGPR relaxation and its cache namespace. | Detected architecture wins. The hint applies only while architecture is unknown. Unit tests cover conflicting hints and preserve the exact RDNA2 policy bytes. |
| `crates/victory-gpu/src/shader_cache.rs`: `ShaderPack::open` | Startup stopped indexing at an incomplete final record but appended subsequent records after the damaged tail. On later launches, scanning stopped at the same point, making the new translations unreachable. | Validate/repair the tail under an OS file lock before appending. Drop this process's startup mapping before truncation. If Windows refuses repair because another process still maps the file, fail closed to the keyed loose cache. |
| Same file: `ShaderPack::put`, new `PackLock`, `scan_pack_tail`, `append_pack_record` | A process-local mutex did not serialize EOF queries and appends against another game/warmer. A record could be indexed at the wrong offset. | Hold an OS lock across EOF inspection, tail validation and append. Import complete records another writer added since the local cursor. File-backed reads beyond the startup mapping also serialize against writers to avoid Windows lock violations. Mapped hits retain their fast path. |
| Same file: `cached_with_pack`; `crates/victory-pipeline/src/cache.rs`: new `Cache::store` | Pack write errors were ignored; a successfully translated shader could remain only in memory and need translation again next run. | Report append errors and atomically store the already encoded translation in the loose cache, without rerunning the converter. Existing loose-hit promotion failures retain the original loose copy. |
| `crates/victory-gpu/src/descriptor/host.rs`: `writable` | A TLS-cached writable virtual-memory range had no lifetime or protection epoch. Driver-owned indirect descriptor memory could later be freed or made read-only while the old answer remained trusted. | Requery `VirtualQuery` for indirect descriptor mutations. This removes stale-cache authorization, not all possible driver-memory lifetime races. |
| Same file: `descriptor_at`, `move_by_layout`, `move_raw` | Unchecked pointer/GPU-address addition and a missing 48-bit upper-bound check in the known-layout fast path. | Checked addition, rejection of shifts crossing 48 address bits, and preservation of descriptor flag bits and size-unit alignment rules. |
| `crates/victory-core/src/last_words.rs`: `init`, `record`, new `flush` | Flush-only handles were opened only with `VICTORY_COMPILE_SYNC=1`; normal exit had no explicit operation to synchronize the direct breadcrumb/crash-log handles. | Always preopen separate GENERIC_WRITE flush-only handles. Keep per-record flushing opt-in. Expose an allocation-free, tracing-lock-free final flush. |
| `crates/victory-gpu/src/pipeline.rs`: `save_pipeline_cache`; `apps/victory/src/run.rs`: `finish_runtime`; `crates/victory-hle/src/modules/lifecycle.rs`: `end` | Final cache/log cleanup did not explicitly synchronize an already opened shader pack and the final direct shutdown breadcrumb. | Flush the initialized pack during final cache saving and flush `last_words` after the last shutdown record. The pack uses a separate write-capable sync handle; append-only handles are never used to overwrite file positions. |

## 1. ISA/backend parity audit

### Guest instructions versus host code generation

- `crates/victory-shader/src/gfx10/mod.rs`, `opcodes.rs`, `fields.rs`: guest decoding is GFX10, including VOP3/VOP3P, DPP/SDWA forms, buffer/image fields and GLC/SLC/DLC decoding.
- `native.rs`, `ir.rs`, `structure.rs`, `resource.rs`, `emit/lower/*`: decoded guest programs are raised/tracked/lowered to DXIL.
- `emit/shader.rs`: the emitted container contains DXIL and associated metadata. Native AMD host instruction selection is the D3D12 driver's job.
- A repository scan found no VOPD or WMMA opcode emission in the guest decoder or lowering. RDNA3 names remain in architecture detection/policy, historical comments, tests and experimental-upscaler help; these are not themselves GFX11 instructions.
- There is no independent Vulkan/SPIR-V backend in this checkout to patch. References to vkd3d concern external D3D12 compatibility; Vulkan driver behavior beneath vkd3d is outside this source audit.

**Conclusion:** no confirmed GFX11-only native instruction emitter was found. The concrete RDNA3 policy leak was the environment-override precedence above, now fixed. This is not a claim that every guest opcode or driver compilation succeeds.

### Registers, waves and LDS

Relevant paths/functions:

- `native.rs`: native-program parsing, CS metadata and `lds_bytes`; guest VGPR count uses the guest's wave-dependent allocation granules.
- `spill.rs`: `build`/`user_data` rewrite the guest's spilled user-data table. This is not a measurement or implementation of the host driver's physical register spilling.
- `emit/lower/mod.rs`: `Lower::new` wave selection. On native Wave64 hardware, `GpuArchitecture::relax_wave32` gates relaxation; cross-half operations, mask-as-data and LDS requirements prevent the unsafe relaxation path.
- `emit/architecture.rs`: RDNA2 remains `VGPR >= 64`, LDS zero, no cross-half dependence. RDNA3's more permissive case is kept isolated.
- `emit/shader.rs`: LDS is emitted as DXIL group-shared memory; the driver allocates native registers/scratch.

The patch does not lower the 64-VGPR threshold, add split-wave LDS exchanges to AMD native Wave64, globally enable native CPU tuning/AVX512, or claim a spill/occupancy improvement. Guest register counts are only a pressure proxy. Measuring real Navi 21 occupancy, scratch traffic and spills requires generated ISA/profiling on the device.

### Barriers and cache coherency

Relevant paths:

- `gfx10/fields.rs`: guest cache-bit decoding; these are not GFX11 flag words passed through to the host driver.
- `emit/lower/memory.rs`: `find_coherent`, raw memory handles, atomic-return semantics.
- `emit/lower/image_buf.rs`: buffer/image lowering, GLC-dependent atomic result behavior and coherent UAV handles.
- `emit/lower/mod.rs`: `s_barrier` lowering to DXIL barrier modes and existing control-flow/convergence handling.
- `victory-gpu/src/list.rs`: `host_barrier`, `barrier`, `barrier_groups`; `host.rs`: resource/UAV synchronization.

There is **not** a literal one-to-one mapping of every GLC/SLC/DLC bit to a host hardware bit. In particular, some guest cache-maintenance operations are modeled as scheduling/cache operations rather than distinct emitted hardware instructions, and the coherent-resource detection is selective. The source audit alone cannot certify every image, polling loop, cache-invalidation or cross-dispatch visibility case in the title. No blanket extra barrier or fast-math/volatile change was introduced to disguise that uncertainty. These remain targeted conformance-test/hardware-trace questions, not established GFX11 leftovers.

### Raw buffer descriptors across stages

`victory-gpu/src/descriptor/host.rs` is a common descriptor path, not a pixel-only workaround. `RawLayout` is discovered and copy-tested against the current driver's descriptor representation instead of assuming an RX 7900 layout. Unknown/ambiguous layouts fail the probe; indirect descriptor support retains its existing stricter trial checks.

The new safety tests cover high flag-bit preservation, dword-sized length units, rejection of misaligned/empty/stale/overflowing shifts, pointer overflow, and protection changes after an initial successful writable query. The known-layout path still allows representable sub-dword shifts; no unconditional four-byte shift requirement was added there.

### Compiler guard boundaries

`pipeline/make.rs`: `guard_start`, `compiler_crashed`, `lost` protect registered compiler workers for low-address access violations. The handler does not allocate or log; the watcher quarantines the keyed pipeline and replaces the worker. The lifetime slot bound remains enforced.

This is not process isolation. It does not recover arbitrary faults on driver-internal threads, all exception types, or a driver lock retained by a parked worker. The guard was not broadened in response to the manual exit.

## 2. Cache hit rate and live translation

`shader_cache.rs::build` includes the translator version/format, loop/group behavior, relevant environment switches, optimizer flags, effective device capabilities, host settings, `CACHE_ABI`, and `wave_policy_key`. Per-container keys then include the container bytes; masked variants add their own policy identity.

`pipeline/library.rs::active_names`, `namespace_names`, `name` isolate the pipeline library by adapter and translation fingerprint and key PSOs by root blob, shader bytes and graphics state. `pipeline/host.rs::GraphicsState::describe` serializes semantic input names/fields rather than their pointer addresses. No arbitrary sampler limit or weakening of root-key hashing was added.

The default key policy remains:

- ABI: `ReVictory-RDNA2/cache-v3`
- policy: `52 44 4e 41 03 02 40 01`
- translator version: 21

The persistence/descriptor fixes do not change translated shader output. No global version/policy bump was made that would discard existing valid translations. With a conflicting offline architecture hint, the corrected runtime now uses the detected adapter's existing namespace; incorrectly hinted old entries are not relabeled as safe RDNA2 entries.

One remaining source of **overpartitioning**, not a proven collision, is that several legacy environment switches are keyed by their raw text, so unset versus explicitly spelling an equivalent default can select different keys. This patch does not silently canonicalize them or mix their existing caches: doing that safely needs a compatibility/migration strategy. Use identical translation settings for offline warming and play and compare the existing translation fingerprint logs.

The earlier unpushed runtime changes are preserved in the combined patch:

- `pipeline/make.rs::early`: queue compute at pipeline creation, including cold runs.
- `ready`/`wait`: use guarded workers, promote requested work, and share the bounded critical-pass budget with compute rather than assigning ten seconds to each of dozens of new PSOs.
- Per-key completion, pending/failure and recovery logging distinguishes a genuine miss from a refused PSO.

This cannot eliminate compilation for a shader container never seen by the offline corpus/cache, nor replay a one-off command already dropped after a timeout. The specific `cd5aaf9ca7c2d8ee` container and complete runtime trace were not provided. No claim is made that every terrain shader has been precompiled or that all live stutter is gone.

## 3. Terrain streaming and process safety

`modules/xmem.rs::XMemVirtualAlloc`, `make_sections`, `section_lengths`, `section_pages_most`, mapping/free paths:

- Protection `0x4` is PAGE_READWRITE, not evidence of a failed GPU capability or a GFX11 cache flag.
- Reservations/placeholders, physical backing and commitment are distinct. The section path reserves backing and commits on demand; section sizing defaults to 64 MiB where the existing allocation policy splits large requests.
- Placeholder coalescing is already implemented in `show`/free paths. No new arbitrary section split or eager multi-GiB commitment was introduced based only on `.ttpf` names.

`modules/xmem/soft.rs`: the existing busy/mapping/remap notification discipline remains. The carried-forward changes set sequential read-ahead to eight 64-KiB pages by default, stop at holes/busy/mapped entries, deduplicate queued maps and continue across consumed windows. Explicit `VICTORY_SOFT_AHEAD=0` remains supported. These changes need sustained working-set, commit, VAD/placeholder and frame-time measurements; fewer faults alone do not prove lower total CPU time or absence of fragmentation.

`pipeline/known.rs::others_of_this_executable` counts by executable filename. It does not prove that the other process is a zombie or even uses D3D12. No process is killed by name, and AMD's driver-cache policy is not overridden. The new pack locks protect concurrent writers; they do not prevent driver-cache eviction or merge all concurrent PSO-library saves. Avoid overlapping warm/game sessions when measuring hit rate.

The carried-forward close fix handles SC_CLOSE/WM_CLOSE/tracked game-window destruction, requests bounded compiler/mapping worker cleanup, seals complete tracing events, and has an independent five-second hard-exit deadline. This turn additionally flushes the actual direct `last_words` handles after the final breadcrumb. A stuck driver/I/O call may still require forced process termination; this is not a promise that arbitrary title/driver threads are cooperatively joinable or that power-loss durability can be guaranteed after a failed flush.

## Validation

Added Rust regression coverage:

1. Conflicting offline architecture hints and exact RDNA2 policy bytes.
2. Torn pack header/payload tails, repair, append and reopen visibility.
3. Independent pack handles appending concurrently, with all keys readable after reopen.
4. Injected pack-write failure persisting loose data without translating twice.
5. Raw descriptor shift/flag/overflow cases and writability after protection changes.

Local checks:

- Syntax/UTF-8 parsing of the changed Rust sources and whitespace checks.
- Independent file-format/process-lock model reproduced the old hidden-record failure, indexed 128 records from two locked processes correctly, and repaired incomplete header/payload tails. This model is **not execution of the Rust implementation**.
- The pack uses Win32 file locks rather than `File::lock` (which would exceed the workspace's Rust 1.88 MSRV).

Not run **locally**: Rust type checking, Clippy, repository tests or PowerShell tests; `cargo`, `rustc` and `pwsh` are unavailable. Windows CI has separately passed both Clippy configurations, both full workspace suites, settings PowerShell tests, workspace check and release build (run `47590441730`, source commit `e2597f4`; exact jobs above). Windows hook installation, RX 6800 XT ISA/occupancy profiling and sustained terrain-streaming validation remain hardware work.

Required Windows checks:

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked -- --test-threads=1
```

For the next controlled play session: keep optimizer/wave/upscaler settings fixed; compare the translation fingerprint used for warming and play; correlate each reported shader key's miss/completion/recovery; compare read-ahead 0 versus 8; track fault CPU time, commit, working set and mapping queues over repeated terrain transitions; test each close route and verify the exact game PID exits. A deliberately interrupted compilation should be classified by the close/exit records, not treated as an unexplained crash.
