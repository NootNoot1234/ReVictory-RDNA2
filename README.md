# ReVictory-RDNA2 — Radeon RX 6000

Dedicated **AMD Radeon RX 6000 (RDNA 2, `gfx1030`–`gfx1036`)** port of
[VGLALALA/ReVictory-RDNA3](https://github.com/VGLALALA/ReVictory-RDNA3), built on
**ReVIctory v0.5.0**. Maintained in
[NootNoot1234/ReVictory-RDNA2](https://github.com/NootNoot1234/ReVictory-RDNA2).
Runs the supported Xbox Series title dump on Windows through the Rust / D3D12
compatibility layer. Supply your own legally obtained game files; none are included.

**Status:** RDNA 2 policies and safety checks are implemented, not a claim of
hardware certification or measured FPS gains. The RX 6800 XT telemetry below was
provided as a target baseline; this port has not been run on that hardware in the
editing environment. Historical RDNA 3 benchmarks are **not** RX 6000 results.

[中文概要](README.zh-CN.md) · [Engineering notes and full changelog](docs/rdna2-port.md)

## Requirements

- Windows 10/11 x64, current AMD Adrenalin driver, D3D12 Shader Model 6.6 and
  hardware mesh shaders. Use **D3D12 Agility SDK 621** (the launcher handles SDK
  setup). Do not assume the Windows 10 in-box D3D12 runtime is sufficient.
- RX 6600-class or better **8/12/16 GB** RX 6000 GPU. Wave32/64 and native FP16
  are probed from the selected device. RX 6400/6500 4 GB configurations are not
  a target of these presets. Mobile/OEM VRAM capacities may differ.
- x86-64 CPU; **AVX2 + FMA** recommended, **BMI2** useful for BCPack (`pext`).
  **AVX-512 is not required.** Runtime dispatch retains scalar fallbacks for our
  recompiled kernels; this does not promise every title works on pre-AVX2 CPUs.
- **32 GB system RAM** recommended, a system-managed page file on SSD, and room
  for game data and regenerated caches. Avoid running memory-heavy apps beside it.
- Bundled **FidelityFX SDK 2.4.0**: canonical providers are **FSR 3.1.6 upscaling
  + FSR 3.1.6 HUD-less frame generation**. Custom provider folders are advanced
  overrides; check the selected version in the log.

Target baseline: RX 6800 XT (`1002:73bf`, `gfx1030`), 16,338 MiB dedicated VRAM,
15,570 MiB current budget, 7,913 MiB reservation, Wave32/64, mesh shaders and
relaxed `R32_UINT` → `R9G9B9E5_SHAREDEXP` format casting. CPU: 14 physical cores, no SMT (14 logical processors), single complex;
AVX2/BMI2, no AVX-512; system RAM 32,608 MiB. These are observations,
**not fixed allocation sizes**. The ~51,973-entry / ~1.6 GB shader pack is not
shipped here and must be regenerated under this build's translation key.

## Setup

1. Obtain a build from this repository's
   [Releases](https://github.com/NootNoot1234/ReVictory-RDNA2/releases), **if one
   has been published**, or build on Windows as below. Do not substitute an RDNA 3
   executable and expect these defaults.
2. Keep your game dump and all derived data **outside this source repository**.
   Start `victory.exe`, locate your supported title executable, and let the
   launcher extract its bundled PC FidelityFX libraries. For source/CLI use,
   copy `victory.example.toml` to `victory.toml` and set your own paths.
3. Use the fresh RX 6000 defaults: **FSR 3.1 Balanced**, **FSR 3.1 frame generation
   on (HUD-less)**, **ray tracing off**, streaming limits/software pages on,
   **Worker threads = Auto**, **DLSS 5 Neural = Off**. Adjust output resolution
   to your GPU; the inherited output default is 4K, not a recommendation for 8 GB
   cards. Start at 1080p on 8 GB, 1440p on 12 GB, and 1440p or 4K on 16 GB.
4. Play into the world once, quit the game **and launcher**, then apply a tier:

   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\rx6000-settings.ps1 -VramTier 16
   # Omit -VramTier to identify a single known desktop RX 6000 via CIM.
   # In a release with the script beside victory.exe, use .\rx6000-settings.ps1.
   ```

   Auto-detection deliberately avoids WMI's truncated 32-bit `AdapterRAM`.
   Ambiguous/multi-GPU, generic driver names, mobile/OEM or 10 GB RX 6700 setups
   must specify a tier appropriate to their actual memory. `-DataDir` supports
   custom data directories; `-LauncherDir` selects launcher settings location.
5. Reopen the launcher. Translate shaders / warm used pipelines if desired.
   First-launch cache rebuilding after switching from RDNA 3 is expected.
   Old saved settings are otherwise respected; running the tier script resets
   the upscaler/FG/neural choices to RDNA 2 defaults without deleting saves.

Undo with the same paths and `-Undo`. First-run `.before-rx6000` backups are
retained; absent launcher files are recorded with `.absent` markers and removed
on undo. Repeated apply does not replace backups. The deprecated
`rx7000-settings.ps1` forwards to the new script; it does **not** restore old
`.before-rx7000` backups. Restore those manually if needed.

### VRAM tiers (conservative starting points, not measured optima)

| Tier | Desktop examples | XML LOD / grass | Title texture pool / streaming batches | Maximum BAR windows |
|---|---|---|---|---|
| 8 GB | RX 6600 / 6600 XT / 6650 XT | 0.30 / 0.35 | 3072 MiB / 24 | 256 MiB |
| 12 GB | RX 6700 XT / 6750 XT | 0.35 / 0.45 | 4096 MiB / 32 | 512 MiB |
| 16 GB | RX 6800 / 6800 XT / 6900 XT / 6950 XT | 0.45 / 0.50 | 5120 MiB / 32 | 1024 MiB |

All tiers use small-object cull 2.5, vehicle LOD 0.5, particle/tinted shadows off,
`VICTORY_CARD_AWAKE=0`, reduced live quality tiers, software pages,
`VICTORY_RESIDENCY_LIMITED=1`, and `VICTORY_VRAM_RESERVE=1`. The script changes
**only title XML and local launcher/overlay files**; it never changes the global
Windows environment, driver registry or power plan. It prints the exact merged
launch overrides. These overrides take precedence over launcher controls until
removed or undone. Full values are in [the engineering notes](docs/rdna2-port.md).

VRAM reservation is a WDDM working-set request capped by
`AvailableForReservation`, **not** a promise that the full card is available.
Budgets change while playing. BAR caps are upper bounds, not preallocations;
they still require GPU-upload support and admission below the residency line.
The PR #48 behavior (BAR admission below that line) and PR #41 behavior (root
reads bridge the 4 MiB boundary, default reach 1024 KiB) remain active.

## RDNA 2 shader and CPU policy

- `VICTORY_WAVE32_RELAX=1` no longer means "apply the RDNA 3 heuristic to AMD".
  On detected RDNA 2, only Wave64 compute shaders with **>=64 declared guest
  VGPRs, no LDS and no cross-half communication** may relax to Wave32.
  Low-pressure Wave64 shaders remain Wave64. Guest VGPR allocation is a pressure
  proxy, not host register allocation or a proven spill threshold. Tune by
  replaying representative scenes before claiming performance gains.
- Cross-half/LDS shaders stay native Wave64. The two-Wave32 split/LDS emulation
  path remains limited to Wave32-only hosts. No VOPD/dual-issue VALU assumption
  is applied to RDNA 2. Unknown AMD architectures do not opt into relaxation.
- Optimizer passes are preserved unchanged, including exact integer/shift/select
  rewrites and FP16 finiteness proofs. Extra GPU optimizations retain
  `VICTORY_SHADER_OPT=255`, `VICTORY_NATIVE_FP16=1`, `VICTORY_FAST_MATH=1`,
  `VICTORY_F32_DENORM=ftz`, `VICTORY_LEGACY_MUL=data`. FP16 remains capability
  gated; zero-copy format casting stays capability gated too.
- All 33 recompiled targets were source-audited. The three AVX-512 kernels are
  function-local and runtime guarded; spatial AVX-512 also requires AVX2/FMA
  for its odd tail. AVX2/FMA or scalar paths run without AVX-512. ZMM `vptestmq`
  needs AVX512F only; no unneeded BW/VL requirement is invented. BCPack's separate
  BMI2 path retains its own runtime guard. No global native/AVX-512 build flags.

### First-run crash diagnostics

The follow-up isolates packed shaders and pipeline blobs by cache ABI / architecture /
wave policy, and records per-thread PSO/root-signature BEGIN/END breadcrumbs directly
in the run/crash logs. It is not a verified RX 6800 XT crash fix yet. See the
[module-by-module report and retest procedure](docs/rdna2-first-run.md).

### Worker threads = Auto

Auto uses logical processors: list workers `clamp(n/3, 1, 8)`, helpers
`clamp(n/6, 1, 4)` (integer division). This leaves headroom for title jobs,
audio, the driver, and submission preparation; it does not equate SMT threads
with physical cores.

| Logical CPUs | List / helper workers |
|---|---|
| 6 | 2 / 1 |
| 8 | 2 / 1 |
| 12 | 4 / 2 |
| 14 | 4 / 2 |
| 16 | 5 / 2 |
| 24+ | 8 / 4 |

`VICTORY_THIN=1` is the normal fast path. Extra GPU optimizations retain
`VICTORY_SUBMIT_PREP=full` (NVIDIA compatibility overrides it to `0`). Its separate
prep pool defaults to `clamp(n/6,1,4)` (2 workers on 14 logical CPUs);
`VICTORY_SUBMIT_PREP_THREADS` overrides that count.
`VICTORY_THIN_SPLIT=0` and `VICTORY_LANE_CORE=0` stay conservative defaults
**at every core count**: splitting is still experimental, and lane-core isolation
requires actual Windows CPU-set topology and profiling, not just 14 logical CPUs.
On 12–16+ cores, try each opt-in separately with logs; do not assume more threads
or isolation helps. Launch overrides / `play.ps1 -More` can override these values.

## Upscaling and advanced neural rendering

RDNA 2 has neither RDNA 3 **WMMA** nor RDNA 4 **FP8** acceleration. FSR 4 / FSR
4 Lite remain experimental alternatives, **not RX 6000 defaults**. The canonical
SDK provider is 3.1.6; custom SDKs missing it may use another 3.1 provider with a
warning, never silently a default FSR 4 frame-generation provider.

**DLSS 5 Neural** remains available for advanced users through the existing
[RedDukeDev/dlss5-nr-amd-custom](https://github.com/RedDukeDev/dlss5-nr-amd-custom)
ZLUDA/HIP runtime bridge. It is **off by default in every fresh preset**.
`gfx103x` executes those kernels without RDNA 3 WMMA acceleration: expect
significantly higher evaluation latency than RX 7900 XTX, not an FPS estimate
or a tested RX 6000 measurement. Async inference still consumes GPU time.
Install a compatible external bridge/model/runtime per its own instructions,
select the runtime directory in the Neural tab, then opt in at a low scale.
Neural rendering is separate from NVIDIA DLSS Super Resolution / Frame Gen;
those still require supported NVIDIA hardware. The bridge is not bundled here.

## Build and verify (Windows x64)

Install Visual Studio C++ build tools + Windows SDK and the Rust toolchain pinned
in `rust-toolchain.toml`. Do not add `-C target-cpu=native` or global AVX-512
features when building distributable binaries.

```powershell
cargo check --workspace --locked
cargo build --locked --release -p victory
cargo test --workspace --locked
powershell -NoProfile -ExecutionPolicy Bypass -File tests\rx6000-settings.ps1
```

CLI launch: `scripts\play.ps1 -Exe D:\your-game\game_scarlett_master.exe` defaults
to FSR 3.1 Balanced with HUD-less FG; `-FrameGen:$false` disables FG. Portable
`victory-play.cmd` also defaults to FSR 3.1 Balanced + FG (`noframegen` disables).
The tier script configures the launcher, not these CLI wrappers; pass equivalent
`-More` overrides when launching directly.

**Verification limitation:** this editing sandbox has no Rust toolchain,
PowerShell, Windows D3D12 or RX 6000 GPU. Cargo builds, executable script tests,
and hardware stability/performance must be checked on Windows/CI; a clean static
review is not a substitute. See the engineering notes for the validation record.

## Troubleshooting

- **Slow first start / missing warm cache:** shader version 21 and architecture/
  policy cache keys intentionally invalidate RDNA 3 translations. Warm with the
  same adapter and launch settings used to play. Do not rename old cache packs
  to the new key. Persistent pipeline entries are policy-versioned as well.
- **Stutter on 12–16-core CPUs:** use Auto, not Max; remove old explicit thread
  overrides. Keep a page file and watch RAM/commit as well as VRAM. Disable FG
  to measure real frame times separately from presented FPS.
- **8 GB out-of-budget / TDR:** start at 1080p, apply the 8 GB tier, close other
  GPU apps, keep software pages/limited residency on, leave RT and neural off.
  Try `VICTORY_WINDOWS_BAR_MB=0` if the log implicates GPU-upload windows.
- **Missing car doors / black panels:** remove `VICTORY_ROOT_REACH_KB=0`; the
  default bridge reach is 1024 KiB. Do not turn off boundary safety to save VRAM.
- **Illegal instruction:** use a baseline portable build, not one built with
  global native/AVX-512 flags. Capture the fault address and CPU feature log.
  The loader also retains handling for console CLWB/CLZERO/MONITORX/MWAITX on
  hosts that lack them; do not disable that handling.
- **Wrong upscaler / neural unexpectedly on:** the tier script resets them, or
  remove old `extra` overrides in `%LOCALAPPDATA%\revictory\launcher.txt` and
  inspect `%LOCALAPPDATA%\revictory\overlay.txt`. Check selected provider logs.
- **Regression:** save logs before restarting (launcher output may be replaced),
  then disable one optimization at a time or try Safe mode. Do not publish game
  dumps, credentials, or game-derived cache data in issues.

## Attribution and license

- [VGLALALA/ReVictory-RDNA3](https://github.com/VGLALALA/ReVictory-RDNA3): RDNA 3
  fork, shader optimizations, SIMD kernels, launcher and neural integration.
- [ReTerryDavis/ReVIctory](https://github.com/ReTerryDavis/ReVIctory): ReVIctory
  v0.5.0 base; [Marvisak/VIctory](https://github.com/Marvisak/VIctory): original
  compatibility-layer work. Additional code provenance remains in source.
- AMD FidelityFX and NVIDIA redistributables retain their own licenses/notices;
  the external DLSS 5 bridge is MIT. Project code: [GPL-3.0](LICENSE).

[Upstream README](docs/README-upstream.md) and [historical tuning notes](docs/my-pc/README.md)
are retained as historical records, not present-day RX 6000 recommendations.
