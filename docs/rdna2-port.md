# RDNA 2 port: policy, audit and changelog

> Follow-up: [first-run investigation, exact module changes and retest procedure](rdna2-first-run.md).
> This document describes the original port; the cache and worker policies below
> have been updated for the first-run investigation. Hardware stability is unverified.

## Validation record

Target telemetry supplied for this work: RX 6800 XT `1002:73bf`, `gfx1030`,
16,338 MiB dedicated VRAM, 15,570 MiB budget, 7,913 MiB reserved; Wave32/64,
mesh shaders, relaxed RGB9E5 casting. CPU: 14 physical cores without SMT (14 logical processors), one complex, AVX2/BMI2,
no AVX-512; RAM 32,608 MiB. Agility SDK 621; FidelityFX SDK 2.4.0. This is a
**target baseline**, not a run of this patch.

Repository inventory covered all crates, app/launcher, build scripts, CI,
PowerShell/portable scripts, tests and tracked documentation. The source-level
inspection focused on shader lowering/optimizer/cache paths, all 33 detour
registrations, host setup, worker policy and residency. No game data or GPU
shader pack was generated or added.

Available checks in the Linux editing sandbox:

- `git diff --check`: clean.
- Syntax parsing of 21 edited/new Rust and 4 PowerShell files with tree-sitter: no syntax
  errors. This does **not** validate types, Rust target features, PowerShell
  runtime behavior or Windows APIs.
- Source audits: optimizer implementation/tests unchanged; no global
  `target-cpu=native` or unconditional AVX-512 codegen flags in Cargo configuration
  or build scripts; the 33 registered recompiled targets are accounted for below.
- Launcher/script literal-setting parity: all 103 pairs match by source extraction
  (the existing Rust regression test remains authoritative when run).
- **Blocked:** both `cargo check --workspace` and
  `cargo build --locked --release -p victory` return `cargo: command not found`
  (exit 127). `rustc`, `rustup`, Windows PowerShell and `pwsh` are also absent.
  No Rust tests, executable script tests, Windows D3D12 tests or hardware
  performance/stability tests are claimed to have passed.

Windows CI now includes the two requested Cargo checks plus the self-contained
PowerShell fixture suite. CI has not been triggered or observed from this
session. Before distribution, run CI and test the actual Windows release binary
on AVX2-only hardware and RX 6000 cards. Validate image correctness, repeatable
real frame times, VRAM pressure, transitions/loading, FG HUD separation and
long-session stability at every tier. These policies are not hardware certification.

## Architecture and wave policy

`emit/architecture.rs` separates the actual selected D3D12 adapter from a vendor-
wide AMD boolean. PCI vendor must be `0x1002`; the requested `0x73a0..=0x743f`
range classifies RDNA 2. The live probe additionally requires native wave minimum
32 and maximum 64, avoiding non-RDNA products in that broad PCI range. Known
Navi 31/32/33 IDs classify RDNA 3; unknown IDs are conservative. DXGI does not
report a `gfx` ISA string. For offline translation only, explicit
`VICTORY_GPU_ARCH=gfx1030` through `gfx1036` (or `gfx1100` through `gfx1103`)
can supply that fact. Invalid overrides disable native relaxation. Do not lie
about the target architecture or wave capabilities; ordinary users need no override.

With `VICTORY_WAVE32_RELAX=1`, RDNA 2 Wave64 compute shaders relax only if:

1. declared **guest** VGPR allocation is at least **64**;
2. there is **no LDS** before wave relabeling;
3. the existing half-local analysis proves no cross-half lane read/write,
   permutation, mask-as-data, lane-constant masks, or wave-wide branch behavior.

This is a conservative pressure proxy, not a measurement of host VGPR allocation
or a driver spill count. It has not been benchmark-tuned on RX 6800 XT. Low-
pressure Wave64 programs are explicitly pinned to Wave64 on RDNA 2, including
ALU-only shaders previously left to driver wave selection. Cross-half/LDS
programs remain Wave64. Existing native Wave32 programs remain Wave32. The
NVIDIA Wave32-only split-wave emulation remains confined to `host_max_wave()==32`.
RDNA 3 retains half-local relaxation without a VGPR threshold, but not across
LDS; no VOPD benefit is assumed for RDNA 2.

`TRANSLATOR_VERSION=21`; policy bytes are `RDNA`, policy version **3**,
architecture enum, threshold **64**, relaxation-enabled bit. Shared ABI is
`ReVictory-RDNA2/cache-v3`. Both online/offline keys include it. Packed files now
include the policy in the filename and validate an ABI header; host libraries,
deltas and early/slow lists include adapter identity plus translation hash. No
legacy library fallback. See the follow-up report for exact names. Existing
source/environment/FP16/fast-math/denorm/legacy and root/code/state/sampler keys
are retained. D3D12 still rejects incompatible driver libraries.

`victory-dxil/src/bitcode/opt.rs` and `opt_tests.rs` are **unchanged**: exact
Sub/Xor identities, shift-mask elimination, negated-select canonicalization,
compare collapse, FpTrunc/FpExt finiteness proofs and all other optimizer rules
are preserved. Packed `v_pk_*_f16` lowering stays capability gated by native
16-bit support. No changes to relaxed-format-casting/zero-copy resource creation.

## CPU SIMD audit — all 33 targets

| Source module | Registered target names (prefix `vic_`) | Count |
|---|---|---|
| `tables.rs` | FillGraphicsDescriptorTable, FillComputeDescriptorTable, CopySrvRecordGated, CopyCbvRecordGated, CopyUavRecordGated | 5 |
| `ring.rs` | ConstantRingBumpAllocFast, ConstantRingIncPageUsers, ConstantRingAllocGraphics, ConstantRingAllocCompute | 4 |
| `mem.rs` | AllocResourceMemoryFromHeap0or2, FreeResourceMemoryFromHeap0or2 | 2 |
| `sync.rs` | CriticalSectionLock, MpmcPriorityPop, MpmcDrainQueue, MarkStreamingBit, MarkStreamingBitRaw | 5 |
| `render.rs` | BindShaderMaterialParams, ClearBoundDescriptorSlots, BindGraphicsDescriptorTables, BindComputeDescriptorTables, BindGraphicsDescriptorTablesAlt, BindDrawVertexStreams, IndirectDrawDispatch, IndirectDrawOffset | 8 |
| `lookup.rs` | LookupShaderParamSet, OpenHashLookupU32 | 2 |
| `alloc.rs` | AllocLcmBump, AlignDownRel, AlignUpRel | 3 |
| `lod.rs` | ComputeLodScale, GetLodMultipliers | 2 |
| `spatial.rs` | SpatialRadiusCullAvx2, SpatialSegmentCullAvx2 | 2 |

Only three recompiled kernels contain AVX-512 intrinsics:

- Radius (`+0x54c03e0`) and segment (`+0x2987e60`): function-local
  `#[target_feature(enable="avx512f,avx2,fma")]`, with **all three** runtime
  checks before dispatch. The AVX2/FMA requirement explicitly covers the odd
  eight-entity tail; AVX512F alone is not used to infer those separate features.
  Otherwise AVX2+FMA, then scalar.
- Clear slots (`+0x4da9ec0`): function-local AVX512F, runtime `avx512f` check,
  otherwise AVX2, otherwise scalar. `_mm512_test_epi64_mask` is the ZMM
  **VPTESTMQ / AVX512F** form, not a BW instruction or a VL narrow-vector form.
  None of the current kernels requires AVX512BW/VL; adding such intrinsics must
  add both the corresponding local feature and runtime checks.

The other 30 targets contain no AVX-512 intrinsics. The unrelated BCPack BMI2
`pext` implementation retains its runtime check and local target-feature
annotations. Existing radius/segment tests explicitly compare AVX2 and scalar
results and exercise odd tails; clear-slot tests compare available SIMD paths
and release order. These tests were not executable here. No dispatch change
removes prologue verification before installing title detours. The loader's
console CLWB/CLZERO/MONITORX/MWAITX handling is retained unchanged.

## Workers and residency

The shared `victory-core::workers` policy uses **logical** processor count:
thin `clamp(n/3,1,8)`, wide `clamp(n/6,1,4)`. Fallback when count is unavailable:
4 processors → 1/1 workers. Runtime defaults, launcher Auto, PowerShell wrapper
and portable wrapper use the same bounded policy. Explicit Low/Medium/High/Max
profiles and environment overrides remain available.

`VICTORY_THIN=1` remains the normal non-Safe path. Extra GPU optimization's
`VICTORY_SUBMIT_PREP=full` remains active at all counts (NVIDIA compatibility
sets `0`). Its **separate** existing preparation pool now scales as
`clamp(n/6,1,4)` instead of always starting four workers: 6/8/14/16 logical
processors get 1/1/2/2 prep workers. `VICTORY_SUBMIT_PREP_THREADS` still overrides
this (1–8). List, helper and prep pools are demand-driven, not a promise of no
oversubscription with the title's own threads.
`VICTORY_THIN_SPLIT=0` and `VICTORY_LANE_CORE=0` are explicit launcher/script
baseline values at **all** counts. The split UI itself still calls splitting
experimental; a larger CPU alone is not evidence it is production-safe. Core
isolation uses Windows CPU sets/topology and should be profiled separately;
The target has 14 physical cores, no SMT and one complex; no second CCD is inferred. Opt in via Launch
overrides or `play.ps1 -More` and compare one switch at a time.

Preserved PR behavior (verified by source paths and existing regression tests,
not by claiming a new GitHub PR merge):

- **#48:** `shadow::window_mapped_share` uses `mapped_share_for(vram::target_percent())`
  (normally five percentage points below the residency line; 85 → 80%).
  Live VRAM admission is retained in `window_mapped_for`. Added dedicated-VRAM
  caps of 256/512/1024 MiB for <=8/12/16 GiB non-NVIDIA cards, including the
  16,338 MiB target. Unknown capacity caps at 256 MiB; NVIDIA's stricter 8 GB
  disable/12 GB 512 MiB behavior is unchanged. Caps are not allocations.
- **#41:** `shadow::find_root` / `ask_window` keep a bridge over the 4 MiB root-
  view boundary, default `VICTORY_ROOT_REACH_KB=1024`, at most 4096. Existing
  boundary tests remain. No global window-grid size was changed.
- `VICTORY_VRAM_RESERVE=1` asks WDDM only for `AvailableForReservation` and updates
  on budget changes; never hardcodes the supplied 7913 MiB reservation.
- `VICTORY_RESIDENCY_LIMITED` sizes **host RAM caches**, not the card's capacity.
  Unset detects <=32 GiB; `1`/`true` forces limited and `0`/`false` disables it.
  Boolean spellings are now consistent with the supplied telemetry.

## Exact settings

Unchanged Extra GPU compiler settings:

```text
VICTORY_SHADER_OPT=255
VICTORY_NATIVE_FP16=1
VICTORY_FAST_MATH=1
VICTORY_F32_DENORM=ftz
VICTORY_LEGACY_MUL=data
VICTORY_WAVE32_RELAX=1
```

New/common launcher baseline settings:

```text
VICTORY_CARD_AWAKE=0
VICTORY_DLSS5=0
VICTORY_VRAM_RESERVE=1
VICTORY_ROOT_REACH_KB=1024
VICTORY_FRAMEGEN_HUDLESS=1
VICTORY_THIN_SPLIT=0
VICTORY_LANE_CORE=0
```

Fresh AMD defaults also emit `VICTORY_FSR_4K=balanced`, `VICTORY_FSR_VERSION=3`,
`VICTORY_FSR_FRAMEGEN=1`, `VICTORY_FRAMEGEN_VERSION=3`. SDK selection **prefers
3.1.6 even if another 3.1 patch is advertised**. Custom SDKs lacking 3.1.6 retain
3.1 compatibility fallback with a warning. Frame generation no longer silently
uses an unspecified provider when no 3.1 is offered. FSR 4 selection still
requires explicit opt-in. Existing saved choices/extra overrides are respected;
the tier script is the explicit migration/reset path.

`rx6000-settings.ps1` applies these local **launcher overrides** in every tier:

```text
VICTORY_CARD_AWAKE=0
VICTORY_TITLE_QUALITY=directionalShadowQuality=1,localShadowQuality=1,volumetricsQuality=2,volumetricsRaymarchQuality=0,waterQuality=2,decalQuality=1,computeScratchQuality=1
VICTORY_SMALL_CULL=2.5
VICTORY_TITLE_TEX_JOB_CAPS=2
VICTORY_SOFT_PAGES=1
VICTORY_RESIDENCY_LIMITED=1
VICTORY_VRAM_RESERVE=1
VICTORY_ROOT_REACH_KB=1024
VICTORY_FSR_VERSION=3
VICTORY_FRAMEGEN_VERSION=3
VICTORY_FRAMEGEN_HUDLESS=1
VICTORY_FSR_4K=balanced
VICTORY_FSR_FRAMEGEN=1
VICTORY_DLSS5=0
VICTORY_DLSS=0
VICTORY_DLSS_FRAMEGEN=0
```

| Tier | `VICTORY_LOD_SCALE` | `VICTORY_TITLE_STREAM_RING` | `VICTORY_TITLE_TEX_POOL_MB` | `VICTORY_WINDOWS_BAR_MB` |
|---|---|---|---|---|
| 8 | 0.300000 | 24 | 3072 | 256 |
| 12 | 0.350000 | 32 | 4096 | 512 |
| 16 | 0.450000 | 32 | 5120 | 1024 |

XML: `lodScale` as above; `grassLod` 0.35/0.45/0.50; `smallCullThreshold=2.5`,
`vehicleLodBias=0.5`, `shadowParticleShadows=false`,
`shadowAlphaTintedShadows=false`. Missing/unknown XML layouts abort before writes.
Launcher keys: `threads=auto`, `framegen_3=1`, `stream=1`, `soft=1`, plus merged
`extra`. Overlay keys: `fsr_profile=balanced`, `fsr_version=3`, `fsr_framegen=1`,
`dlss5_scale=0`. No user-wide or machine-wide environment settings are installed.
Unrelated overrides remain; original files/absence are backed up once and
restored by `-Undo`. Custom `-DataDir` and `-LauncherDir` must also be used on undo.
These local launch overrides supersede UI controls until removed or undone.

## Remaining RDNA 3 references

A workspace-wide search includes ignored-but-tracked docs. Remaining RDNA 3 /
RX 7000 names have intentional roles, not current branding:

- upstream attribution and repository links;
- architecture detection/tests and WMMA/latency comparisons in UI/docs;
- deprecated script filename, warning and old-backup migration instructions;
- historical hardware measurements and fault reports in `emit/shader.rs`,
  `emit/mod.rs`, `victory-dxil/bitcode/opt.rs`, `victory-loader/title_watchdog.rs`,
  `victory-gpu/{pool,book,dlssg}.rs`, and `descriptor/host.rs`;
- archived `docs/my-pc/` logs and upstream README. Measurements are not relabeled
  as if they came from RX 6000. The Chinese README is replaced, not left with
  RDNA 3 recommendations.

## File-by-file changelog

| File(s) | Change |
|---|---|
| `.github/workflows/ci.yml` | Add Windows settings fixture/check/release-build job; aggregate its status. |
| `.gitignore` | Permit this new tracked engineering note while retaining local-doc exclusions. |
| `README.md`, `README.zh-CN.md` | RX 6000 branding, requirements, setup/undo, tiers, caveats, troubleshooting and attribution. |
| `docs/my-pc/README.md` | Mark inherited benchmarks as historical, not RDNA 2 validation. |
| `docs/rdna2-port.md` | This audit, exact settings, validation limitations and per-file changelog. |
| `apps/victory/src/launcher/choices.rs` | FSR 3.1/FG defaults, DLSS 5 off, baseline safety values, shared Auto worker policy and regression assertions. |
| `apps/victory/src/launcher/window.rs` | RDNA 2 title/credit, FSR/WMMA/FP8 and neural latency tooltips; remove near-zero-cost inference claims. |
| `crates/victory-core/src/lib.rs`, `src/workers.rs` | Export shared bounded worker defaults and core-count tests. |
| `crates/victory-shader/src/emit/architecture.rs` | PCI/ISA architecture detection, pressure gate, cache policy bytes and unit tests. |
| `crates/victory-shader/src/emit/host.rs` | Selected-device architecture probe with native wave capability checks; offline setup. |
| `crates/victory-shader/src/emit/lower/mod.rs` | RDNA 2 Wave64/32 policy without entering Wave32-only LDS emulation. |
| `crates/victory-shader/src/emit/mod.rs` | Export architecture helpers; include policy in offline translation fingerprint. |
| `crates/victory-shader/src/lib.rs` | Translator cache version 19 → 20. |
| `crates/victory-gpu/src/host.rs` | Set/log architecture before shader/cache use. |
| `crates/victory-gpu/src/shader_cache.rs` | Add effective architecture/wave policy to online shader build keys. |
| `crates/victory-gpu/src/pipeline/library.rs` | RDNA 2 version/policy in persistent PSO entry names. |
| `crates/victory-gpu/src/host/prep.rs` | Scale the separate prep pool down on smaller CPUs, cap default at four; retain explicit override. |
| `crates/victory-gpu/src/list/thin.rs` | Use bounded Auto worker count when no explicit override. |
| `crates/victory-gpu/src/shadow.rs` | Shared helper defaults, VRAM-tier BAR caps, tests; preserve residency/root bridge behavior. |
| `crates/victory-gpu/src/residency.rs` | Accept `true`/`false` spellings; test supplied RAM size and boolean overrides. |
| `crates/victory-gpu/src/framegen.rs` | Default 3.1, prefer 3.1.6, warn on external fallback, reject unspecified provider; preference tests. |
| `crates/victory-gpu/src/overlay/ui.rs` | RDNA 2 FSR note and realistic neural mode/preset warnings. |
| `crates/victory-hle/src/modules/fidelityfx.rs` | Prefer upscaler 3.1.6; warn for custom SDK fallback and test preference. |
| `crates/victory-recomp/src/spatial.rs` | Explicit AVX2/FMA features and runtime guards for AVX-512 odd tails. |
| `crates/victory-recomp/src/render.rs` | Document VPTESTMQ's exact AVX512F requirement (existing guard retained). |
| `scripts/rx6000-settings.ps1` | New tiered, CIM-aware, validated/backed-up local settings migration and undo. |
| `scripts/rx7000-settings.ps1` | Deprecated forwarding entry; no RX 7000 presets or misleading old-backup undo. |
| `scripts/play.ps1` | Default FSR 3.1 Balanced + HUD-less FG, explicit off switch, CPU-scaled workers and baseline safety values. |
| `scripts/portable/victory-settings.cmd`, `victory-play.cmd` | Bounded runtime worker defaults, FSR 3.1 Balanced/FG, neural off, `noframegen` option. |
| `tests/rx6000-settings.ps1` | Fixture coverage: tiers, CIM auto selection, preserving unrelated values, repeated apply, undo of existing/absent files, invalid XML. |
| `victory.example.toml` | Canonical FSR 3.1.6/FG documentation. |

The shader optimizer source, DXIL passes, D3D12 format-casting implementation,
Agility version, bundled SDK binaries, runtime neural bridge and game data were
not replaced. No commit or push is required to preserve these workspace changes.
