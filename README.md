# skia-rust

A safe Rust (`#![forbid(unsafe_code)]`, zero external `crates.io` dependencies) rewrite of Google's [Skia](https://skia.org/) 2D graphics library, validated bit-for-bit against an unmodified upstream Skia baseline and its test suite.

## Progress

```text
Phase 1 (CPU Raster 8888):     [####################]  19/19   modules (100.0%) - Complete (phase1-complete)
Phase 2 (Image Codecs):        [####################]   9/9    modules (100.0%) - Complete (phase2-complete)
Phase 3 (SkSL & Runtime):      [####################]  13/13   modules (100.0%) - Complete (phase3-complete)
Phase 4A (Ganesh GPU):         [####################]  18/18   modules (100.0%) - Complete (phase4a-complete)
Phase 4B (Graphite GPU):       [####################]  11/11   modules (100.0%) - Complete (phase4-complete)
Phase 5 (PDF/SVG/Modules):     [####################]  18/18   modules (100.0%) - Complete (phase5-complete)
Phase 5.5 (Bridge Thinning):   [####################]  15/15   tasks   (100.0%) - Complete (phase5.5-complete)
Phase 6A (Linux Runtime/Opts): [####################]  11/11   crates  (100.0%) - Complete (phase6a-complete, +6A-Perf)
Phase 6B (Cross-Platform/Opt): [####################]  12/12   crates  (100.0%) - Complete (phase6-complete, +macOS/Metal CI)
Phase 7 (Parity/Demo/Perf):    [##########----------]   2/4    stages  ( 50.0%) - 7A & 7B Complete (phase7b-complete), 7C Planned, 7D Opt
-----------------------------------------------------------------------------------------------------------
Linux-Active Skia Rewrite:     [####################] 1261/1261 files  (100.0%) - 0 original Linux Skia .cpp left!
Overall Skia Rewrite:          [####################] 1425/1425 files  (100.0%) - 107 Rust crates (627K LOC)
```

> **Current Milestone:** **Sub-Phase 7B Complete (`phase7b-complete`) — 100.0% of Skia (`1,425 / 1,425` implementation files) in safe Rust, 1:1 upstream `.gni` embedder parity, live `viewer` GUI verified, and ZERO execution regressions vs. untouched Baseline C++!**
>
> Zero original Skia `.cpp` or `.mm` implementation files remain anywhere in `src/` or `modules/` (retaining only the 32-line `#define VMA_IMPLEMENTATION` third-party header wrapper `VulkanMemoryAllocatorWrapper.cpp`), backed by **`106` `#![forbid(unsafe_code)]` crates** + feature-gated `skia-rs-ffi` (**`107` crates**, `626,796` LOC, `2,552/2,552` Rust tests `-D warnings`, `0` external deps), **`108` auto-generated FFI headers** (`6,453` `extern "C"` fns, `0` hand-written), and `20` `-g1` unity bridge TUs.
> - **Linux bit-exact parity:** **`20,283 / 20,283`** bit-exact hashes across Phases 1–5 + all `2,656` CPU, `685` Ganesh, and `552` Graphite tests + GN compile checks on available Linux optional bridges.
> - **Apple Silicon macOS & Metal CI (verified live on GitHub Actions `macos-latest`, run `50245892493`):** `2,552/2,552` Rust tests on `aarch64-apple-darwin`, full macOS + Metal + CoreText + Graphite build (`dm`, `audioplayer`, `skunicode_apple`, `AppleExecPath_rust.cpp`, `0` original Skia files in `libskia.a`), `89/89` CoreText/CG/Shaper/Unicode tests, `22/22` CPU GMs, and **`168/168` live Metal GPU GM tasks** (`84` Ganesh `mtl` + `84` Graphite `grmtl`). *(Windows, WASM/CanvasKit, and Android NDK logic crates are 100% unit-tested in safe Rust; their platform-SDK C++ bridges remain compile/runtime-unverified without those SDKs — see [Honest Verification Tiers](docs/phase6-runtime.md#verification-tiers--actual-final-results-strict-honesty-policy).)*
> - **Faster than untouched upstream C++ across ALL 7 measured execution workloads** (`tools/bench_ab`, `phase7b-complete`):
>   - **Lottie `8888` (187 animations):** **`-24.7%`** (`18.23s` vs `24.22s`, `1.33×` faster; peak RSS `+2.0%`, down from `+12.2%`)
>   - **CPU `8888` GMs (1,000 GMs):** **`-12.1%`** (`4.99s` vs `5.67s`, **`-2.8%`** peak RSS) | **CPU `tests` (2,644 tests):** **`-2.7%`** wall (`14.05s` vs `14.45s`), **`-0.4%`** peak RSS (`676` vs `679 MB`, down from `+38.7%`!)
>   - **SVG XML Writer (979 GMs):** **`-7.4%`** (`180.08s` vs `194.41s`) | **Paragraph:** **`-6.5%`** | **PDF (979 GMs):** **`-3.7%`** wall & **`-4.4%`** peak RSS (`-79 MB`) | **SVG DOM:** **`-1.7%`**
>   - **Clean `libskia.a` `[full]` build:** **`-62.2%`** (`160.58s` vs `424.30s`, `2.64×` faster; standalone Rust **`28.99s`**) | **`[full]` archive:** **`-61.7%`** (`554.47 MB`) | **Stripped `dm` `[cpu]`:** `43.15 MB` (`+4.1%`, `-3.95 MB` cut in `7B`) | **Incremental `.cpp` `dm` rebuild:** **`16.22s`** (`3.68×` faster via `ld.gold --threads --icf=safe`)
>
> Next: **Sub-Phase `7C`** (Planned — `11` tasks, `9 -> 2` DAG ambitious Rust-native perf wins & Cargo feature-gating) → **Sub-Phase `7D`** (Optional Chromium demo — see [`docs/phase7-perf.md`](docs/phase7-perf.md)).
>
> Master plan & roadmap: **[`PORTING.md`](PORTING.md)** | Phase 6 & `6A-Perf` log: **[`docs/phase6-runtime.md`](docs/phase6-runtime.md)** | Performance A/B report: **[`BENCHMARKS.md`](BENCHMARKS.md)**

| Phase | Scope | Files Ported | Share of Skia | Status |
|---|---|---|---|---|
| **Phase 1** | CPU raster backend (`config 8888`) | `314 / 314` (`19/19` modules) | `22.0%` | **Complete** (`DM: 1,000/1,000`, `phase1-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 2** | Image codecs (`src/codec/`, `src/encode/`) | `60 / 62` (`9/9` modules; 50 ported + 10 pruned, 2 deferred to 6B) | `4.2%` | **Complete** (`7,032/7,032` image hashes, `phase2-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 3** | SkSL shader compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`) | `122 / 128` (`13/13` modules; 117 ported + 5 `sksllex` pruned, 6 deferred) | `8.6%` | **Complete** (`3,792/3,792` SkSL hashes, `phase3-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 4** | GPU backends (`4A` Ganesh Vk+EGL + `4B` Graphite Vk+Dawn; `src/gpu/`, `src/text/gpu/`) | `463 / 560` (`463` Linux-active, `97` OS/disabled deferred to 6B) | `32.5%` | **Complete** (`4A`: `4,245/4,245` + `685` tests; `4B`: `2,055/2,055` + `552` tests, `phase4-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 5** | PDF, SVG, XML, `skcms`, Text, SkSG & Skottie (`src/{pdf,svg,xml,xps}/`, `modules/`) | `222 / 247` (`18/18` modules; `221` ported + `1` pruned, `25` deferred to 6B) | `15.6%` | **Complete** (`2,159/2,159` P5 hashes, `phase5-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 5.5** | C++ Bridge Thinning, Rust-Owned State & Build Optimization (`src/rust_bridge/`, `skia-rs-ffi`, `BUILD.gn`) | `15 / 15` checkpoints (`293.9K → 179.3K` LOC, `18` unity TUs) | — | **Complete** (`20,283/20,283`, `-55.1%` build, `-59.0%` archive, `phase5.5-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 6A** | 100% Linux Core Runtime, FreeType, Utils & `SkRasterPipeline_opts` SIMD (`6A` + `6A-Perf`) | `80 / 80` files + `7.6K` L `SkRasterPipeline_opts.h` (`11/11` crates) | `5.6%` | **Complete** (`0` Linux Skia `.cpp` left, `-38.6%` GMs, `-26.0%` Lottie, `-56.0%` build, `phase6a-complete`, [`docs/phase6-runtime.md`](docs/phase6-runtime.md)) |
| **Phase 6B** | Cross-platform (Win/Android/WASM/Apple) & optional/alt Linux backends *(incl. deferred files; retains 1 32-line VMA wrapper)* | `164 / 164` (`12/12` crates) | `11.5%` | **Complete** (`0` original Skia files left, macOS/Metal CI green [`168/168` live Metal GMs], `phase6-complete`, [`docs/phase6-runtime.md`](docs/phase6-runtime.md)) |
| **Phase 7** | Embedder `.gni` parity & `viewer` GUI demo (`7A`), zero regressions (`7B`), ambitious wins (`7C`), optional Chromium demo (`7D`) | `2 / 4` sub-phases (`7A` & `7B` complete; `7C` `11` planned) | — | **`7A` & `7B` Complete (`phase7b-complete`) / `7C` Planned / `7D` Opt** ([`docs/phase7-perf.md`](docs/phase7-perf.md)) |

## How It's Being Ported

For the full step-by-step porting process, architecture rules, dependency graphs, per-module checklists, performance A/B methodology, and post-phase cleanup workflow, see **[`PORTING.md`](PORTING.md)**.

At a high level, every module follows the same loop:

1. **Unchanged C++ API & untouched baseline:** `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench,resources/sksl,third_party}` stay untouched so upstream Skia's own test suite and golden masters validate every change.
2. **Safe Rust crates + thin auto-generated FFI boundary:** Each Skia subsystem is rewritten in a `#![forbid(unsafe_code)]` Rust crate under `skia-rewrite/rust/crates/` (zero external crates.io deps), wired behind `skia-rs-ffi` (`libskia_rs_ffi.a`), auto-generated FFI headers (`tools/gen_ffi_headers/`), thin `-g1` unity C++ shims (`skia-rewrite/src/rust_bridge/`), and a per-module GN toggle (`skia_rust_<module>`) while a phase is in flight.
3. **Bit-exact verification on every commit:** Every module must pass all Rust workspace unit tests (`RUSTFLAGS="-D warnings"`), all `2,656` Skia CPU unit tests (plus `685` Ganesh & `552` Graphite GPU tests on GPU/full gates), and bit-exact MD5 hash parity (`20,283/20,283` across Phases 1–5) via [`tools/verify_dm/`](tools/verify_dm/).
4. **Post-phase cleanup, profiling & A/B benchmarking:** Once a phase reaches 100%, we tag `phase<N>-pre-cleanup`, delete that phase's replaced `.cpp` files and GN toggles so Rust is unconditional, amalgamate thin bridges into `-g1` unity TUs, verify a clean build, log reproducible baseline-vs-Rust A/B results (runtime, peak RSS, clean/incremental compile time, binary/archive sizes) via [`tools/bench_ab/`](tools/bench_ab/) in [`BENCHMARKS.md`](BENCHMARKS.md), and tag `phase<N>-complete`.

## Repository Layout

- [`UPSTREAM.toml`](UPSTREAM.toml) — Pinned upstream Skia repository, branch, commit SHA (`67badb8884`), and date.
- [`BASELINE.toml`](BASELINE.toml) — Exact GN build flags, `dm` flags, generation date, and machine specs for baseline verification.
- [`rust-toolchain.toml`](rust-toolchain.toml) — Pinned Rust toolchain (`1.100.0`).
- [`PORTING.md`](PORTING.md) — Master porting plan, architecture ground rules, verification/cleanup workflow, and overall phase roadmap.
- [`BENCHMARKS.md`](BENCHMARKS.md) — Unified per-phase baseline-vs-Rust performance A/B results (`[full]`, `[cpu]`, `[ganesh]`, runtime, peak RSS, clean & incremental builds, binary/archive sizes).
- [`docs/`](docs/) — Detailed per-phase dependency graphs, module trackers, and design/maintenance notes:
  - [`phase1-cpu.md`](docs/phase1-cpu.md), [`phase2-codecs.md`](docs/phase2-codecs.md), [`phase3-sksl.md`](docs/phase3-sksl.md), [`phase4-gpu.md`](docs/phase4-gpu.md), [`phase5-modules.md`](docs/phase5-modules.md), [`phase5.5-bridge-thinning.md`](docs/phase5.5-bridge-thinning.md), [`phase6-runtime.md`](docs/phase6-runtime.md)
  - [`phase7-perf.md`](docs/phase7-perf.md) *(`7A` Upstream `.gni` embedder parity & Skia `viewer` GUI demo; `7B`/`7C` profiling & optimization; `7D` optional Chromium demo)*
  - [`upstream-rolls.md`](docs/upstream-rolls.md) *(Hypothetical Proposition — periodic upstream Skia batch-roll workflow)*
- [`baselines/`](baselines/) — Checked-in reference hash manifests generated from untouched `skia-baseline/` for Phases 2–5 (`phase2-dm/`, `phase3-sksl/`, `phase4-gpu/`, `phase5-modules/`).
- [`tools/`](tools/) — Zero-dependency safe Rust verification, header generation, and benchmarking harnesses:
  - [`tools/verify_dm/`](tools/verify_dm/) — Bit-exact verification harness comparing `skia-rewrite/out/Rust/dm` against baseline hashes (`--phase2`..`--phase6a`) and enforcing protected-path invariants.
  - [`tools/verify_sksl/`](tools/verify_sksl/) — SkSL shader compiler hash verification tool across all `962` `resources/sksl/` shaders × 6 backends.
  - [`tools/bench_ab/`](tools/bench_ab/) — Unified A/B benchmark harness (`--profile cpu|ganesh|full|full-dawn`) using isolated `/tmp` symlink trees / detached git worktrees so `skia-baseline/` stays strictly read-only.
  - [`tools/gen_ffi_headers/`](tools/gen_ffi_headers/) — Generates and verifies (`--check`) all `108` C++20-clean FFI headers (`6,453` fns) in `skia-rewrite/src/rust_bridge/gen/` directly from `skia-rs-ffi/src/*.rs`.
- [`.github/workflows/macos-verify.yml`](.github/workflows/macos-verify.yml) — Manual `workflow_dispatch` GitHub Actions job on standard free `macos-latest` (Apple Silicon) verifying Rust tests, macOS CoreText/CoreGraphics/Metal build, and live Metal GPU tests.
- [`skia-baseline/`](skia-baseline/) — Untouched pinned upstream C++ Skia checkout (read-only forever). Reference build (`out/Original/`) and CPU hashes (`out/dm/dm.json`) live here and are git-ignored.
- [`skia-rewrite/`](skia-rewrite/) — Working Skia tree containing the 107-crate Rust workspace (`rust/crates/`), thin C++/Obj-C++ bridges (`src/rust_bridge/`, including `unity/` amalgamated TUs and `gen/` auto-generated headers), and Rust builds (`out/Rust/`). Its `include/`, `gm/`, `tests/`, `dm/`, `bench/`, `resources/sksl/`, and `third_party/` remain identical to `skia-baseline/`.

## Building and Running the Baseline

From `skia-baseline/`:

```bash
cd skia-baseline
GIT_SYNC_DEPS_SKIP_EMSDK=1 python3 tools/git-sync-deps --deep
python3 bin/fetch-ninja
./bin/gn gen out/Original --args='is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_use_gl=false'
./third_party/ninja/ninja -C out/Original dm
./out/Original/dm --src gm tests --nogpu --config 8888 --writePath out/dm
```

## Building and Verifying the Rust Rewrite

### Linux Host Prerequisites (Full CPU + GPU + Dawn)
- **Vulkan (Lavapipe software Vulkan 1.3):** Uses bundled `third_party/externals/{vulkan-headers,vulkanmemoryallocator}` and system `libvulkan1` + `mesa-vulkan-drivers` (`lvp_icd.x86_64.json`).
- **OpenGL / EGL (Ganesh):** `sudo apt install libegl-dev libgles-dev` (provides `<EGL/egl.h>`, `libEGL.so`, and `<GLES2/gl2.h>` for headless Mesa EGL `gl`/`gles`).
- **WebGPU / Dawn (Graphite):** `sudo apt install cmake libx11-xcb-dev` (required for `third_party/dawn/build_dawn.py` and Dawn's Linux X11/XCB headers) plus Ninja ≥ 1.11 on `PATH` (prepend `third_party/ninja` — Skia's fetched `1.12.1` — to `PATH`).

From `skia-rewrite/`:

```bash
cd skia-rewrite
./bin/gn gen out/Rust --args='is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true skia_use_dawn=true skia_use_gl=true skia_use_egl=true'
PATH="$PWD/third_party/ninja:$PATH" ./third_party/ninja/ninja -C out/Rust dm
cd ..
./tools/gen_ffi_headers/target/release/gen-ffi-headers --check
RUSTFLAGS="-D warnings" cargo test --workspace --manifest-path skia-rewrite/rust/Cargo.toml
cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase6a
```
