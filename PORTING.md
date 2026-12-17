# Skia Rust Rewrite — Porting Plan & Status

This document tracks the overall architecture, ground rules, verification methodology, and phase roadmap for rewriting Skia (everything except `third_party/`) in safe Rust behind Skia's unchanged C++ API in `include/`.

Detailed per-phase dependency graphs, module trackers, and architectural notes live in [`docs/`](docs/).

---

## Baseline & Verification Status

| Phase | Target | Baseline Coverage | Detailed Plan | Status |
|---|---|---|---|---|
| **Phase 1** | CPU raster backend (`config 8888`) — `314` files | `skia-baseline/out/dm/dm.json` (`1,000` `8888` GM MD5 hashes) + `2,644` CPU unit tests via `dm --src gm tests --nogpu --config 8888` | [`docs/phase1-cpu.md`](docs/phase1-cpu.md) | **Complete (`19/19` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), `phase1-complete`)** |
| **Phase 2** | Image codecs (`src/codec/`, `src/encode/`) — `62` files (`60` ported/pruned, `2` disabled deferred) | `baselines/phase2-codecs/` (`7,032` `image`/`colorImage` hashes across `9,820` tasks + `494` codec/encode tests) | [`docs/phase2-codecs.md`](docs/phase2-codecs.md) | **Complete (`9/9` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), `phase2-complete`)** |
| **Phase 3** | SkSL shader compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`) — `128` files (`122` ported/pruned, `6` disabled deferred) | `baselines/phase3-sksl/sksl_hashes.tsv` (`3,792` hashes across all `962` `resources/sksl/` shaders × 6 backends + mesh IR) + `~750+` SkSL/Runtime tests | [`docs/phase3-sksl.md`](docs/phase3-sksl.md) | **Complete (`13/13` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), `phase3-complete`)** |
| **Phase 4** | GPU backends (`4A` Ganesh Vk+EGL, `4B` Graphite Vk+Dawn; `src/gpu/`, `src/text/gpu/`, `SkSLGraphiteModules`) — `560` files (`463` Linux-active; `97` OS-specific/off-by-default deferred) | `baselines/phase4-gpu/` (`4,245` Ganesh GM hashes across `vk`/`gl`/`gles`/`mock` + `685` Ganesh GPU tests; `2,055` Graphite GM hashes across Lavapipe `grvk` + `grdawn_vk` + `552` Graphite GPU tests) | [`docs/phase4-gpu.md`](docs/phase4-gpu.md) | **Complete (`4A`: `18/18` + `4B`: `11/11` = `29/29` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), `phase4-complete`)** |
| **Phase 5** | PDF, SVG, XML, `skcms`, Text Shaping/Paragraph, SkSG & Skottie (`src/{pdf,svg,xml,xps}/`, `modules/`) — `247` files (`222` Linux-active/pruned, `25` Win/Mac/WASM/alt deferred) | `baselines/phase5-modules/` (`187` `lottie` animations, `14` `svg` DOM renders, `979` `pdf` GM sinks, `979` single-threaded `svg` GM sinks = `2,159` hashes + `~400+` module/PDF/SVG/XML/JSON tests + `skcms` color hashes) | [`docs/phase5-modules.md`](docs/phase5-modules.md) | **Complete (`18/18` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), `phase5-complete`)** |
| **Phase 5.5** | C++ Bridge Thinning, Rust-Owned State & Build Optimization (`src/rust_bridge/` `293.9K → 179.3K` LOC `-39.0%`, `0` hand-written FFI `extern "C"`, `18` unity TUs, direct C `third_party`/GPU fn-ptrs, `-g1` + Cargo overlap, `20` dead headers pruned) | Full Phases 1–5 regression (`20,283/20,283` bit-exact hashes + `1,957` Rust + all CPU/Ganesh/Graphite tests) + `tools/bench_ab` before/after comparison | [`docs/phase5.5-bridge-thinning.md`](docs/phase5.5-bridge-thinning.md) | **Complete (`15/15` checkpoints, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), `phase5.5-complete`)** |
| **Phase 6** | Core runtime, SIMD opts & cross-platform ports (`6A` Linux `80` files + `7.6K` L `SkRasterPipeline_opts.h` → `11` crates; `6B` Non-Linux & Optional `164` files → `12` crates; `1` VMA third_party stub retained) | `6A`: Full `20,283/20,283` bit-exact Linux regression (`0` original Linux Skia `.cpp` left) + `tools/bench_ab`; `6B`: Linux optional + Win/Android/WASM toolchains; **macOS/iOS `.mm` bridges labeled untested until macOS CI/hardware** | [`docs/phase6-runtime.md`](docs/phase6-runtime.md) | **Planned (`0/23` modules: `6A` `0/11` + `6B` `0/12` — ready to start `6A`)** |

### Reference Baseline Details (from [`UPSTREAM.toml`](UPSTREAM.toml) & [`BASELINE.toml`](BASELINE.toml))
- **Pinned Skia commit:** `67badb88843a848541ffb57fb0e7a3fc88c48051` (`main`, `2026-11-25`)
- **CPU Baseline GN args (`--profile cpu`):** `is_debug = false skia_use_fontconfig = false skia_use_system_freetype2 = false skia_use_gl = false`
- **Full Linux GPU GN args (`--profile full` / `--profile full-dawn`):** `is_debug = false skia_use_fontconfig = false skia_use_system_freetype2 = false skia_enable_ganesh = true skia_enable_graphite = true skia_use_vulkan = true skia_use_gl = true skia_use_egl = true skia_use_dawn = false|true`
- **Baseline Machine:** `x86_64, Linux, avx2` (20 cores, 15 GiB RAM)

---

## Architecture & Ground Rules

1. **Unchanged Public C++ API & Protected Paths**
   - `skia-baseline/` (renamed from `baseline/` in commit `88e8216d2ccddd50727971ac52939d5dc4feaf75`) is the untouched reference Skia checkout + reference `dm.json` (`skia-baseline/out/dm/dm.json`) and is **read-only forever**: never write anything into `skia-baseline/` (no build outputs, no scripts, no temp files).
   - `skia-rewrite/` is the working Skia copy, with external dependencies (`third_party/externals`, `buildtools`, `bin/gn`, `third_party/gn`, `third_party/ninja`) symlinked read-only to `skia-baseline/`.
   - All Rust builds live inside `skia-rewrite/out/Rust/` (and per-worktree `skia-rewrite/out/rust-<module>/`), completely separate from `skia-baseline/out/Original/`.
   - Protected invariants enforced before every commit to `main` (and by `tools/verify_dm/`):
     1. `skia-baseline/` never changes after `88e8216d2ccddd50727971ac52939d5dc4feaf75`:
        ```bash
        git diff --quiet 88e8216d2ccddd50727971ac52939d5dc4feaf75 -- skia-baseline
        git status --porcelain -- skia-baseline  # must be empty
        ```
     2. `skia-rewrite/{gm,tests,dm,bench,include}` must stay byte-for-byte identical to `skia-baseline/{gm,tests,dm,bench,include}`.
2. **Safe Rust + Minimal FFI Boundary**
   - The Rust toolchain is pinned in `rust-toolchain.toml` (`1.100.0`).
   - All Rust implementation crates live in a Cargo workspace under `skia-rewrite/rust/crates/*` and carry `#![forbid(unsafe_code)]` with zero external crates.io dependencies.
   - `unsafe` is permitted **only** at the C++/Rust FFI boundary in `skia-rewrite/rust/crates/skia-rs-ffi` (compiled as a single `staticlib` `libskia_rs_ffi.a` via `skia-rewrite/gn/build_rust_skia.py`) and thin C++ adapter shims in `skia-rewrite/src/rust_bridge/`.
3. **Per-Module GN Build Flags**
   - `skia-rewrite/gn/skia_rust.gni` defines one boolean flag per in-flight module (`skia_rust_<module>`) while a phase is active.
   - When `skia_rust_<module> = false`, GN compiles Skia's original C++ `.cpp` file(s).
   - When `skia_rust_<module> = true`, GN swaps in `skia-rewrite/src/rust_bridge/<module>_rust.cpp` and links `libskia_rs_ffi.a`. Original and Rust builds coexist side by side until phase cleanup.
4. **Parallel Fan-Out & Shared File Ownership**
   - **Layer 0 & Layer 1 (Foundations):** Single agent to establish the baseline harness, GN toggles, and foundation types cleanly.
   - **Subsequent Layers:** Max **2 concurrent subagents** per wave, each writing self-contained crates (`skia-rewrite/rust/crates/skia-rs-<mod>/`), FFI submodules (`skia-rewrite/rust/crates/skia-rs-ffi/src/<mod>.rs`), and bridge shims (`skia-rewrite/src/rust_bridge/<mod>_rust.cpp`).
   - **Shared file owner:** The coordinator owns edits to shared files (`skia-rewrite/BUILD.gn`, `skia-rewrite/gn/skia_rust.gni`, `skia-rewrite/rust/Cargo.toml`, `skia-rewrite/rust/crates/skia-rs-ffi/Cargo.toml`, `skia-rewrite/rust/crates/skia-rs-ffi/src/lib.rs`).
   - **Wire & Verify:** Wire one module at a time, run Rust unit tests (`RUSTFLAGS="-D warnings"`), rebuild `dm`, run `tools/verify_dm/` for bit-exact verification + protected-path checks, update the phase doc + `README.md` in the same commit, and push `main`.
5. **Per-Phase Performance A/B Check**
   - Once a phase is 100% ported, cleaned up, and verified, run the unified safe Rust benchmark harness (`tools/bench_ab/`) comparing untouched `skia-baseline/` against `skia-rewrite/` and record the results in [`BENCHMARKS.md`](BENCHMARKS.md):
     - **Cross-phase clean `libskia.a` build time & archive size** under fixed profiles (`--profile full` combined CPU+GPU without Dawn, and `--profile cpu`), using isolated `/tmp` symlink trees / detached worktrees so `skia-baseline/` stays strictly read-only.
     - **Execution time & peak RSS** on matching-profile `dm` binaries across CPU, GPU, and phase-specific workloads.
     - **Incremental rebuild time & binary sizes** (unstripped/stripped `dm`, `libskia.a`, `libskia_rs_ffi.a`).
   - Always use [`tools/bench_ab/`](tools/bench_ab/src/main.rs) (no ad-hoc scripts) so every phase remains strictly apples-to-apples across the entire project.
6. **Post-Phase Cleanup**
   - While a phase is actively being ported, the original C++ `.cpp` files remain in `skia-rewrite/src/` so GN can toggle individual modules between C++ and Rust for fast bisecting.
   - Once a phase is 100% ported and passes full verification:
     1. Tag the current `main` as `phase<N>-pre-cleanup` (so the toggleable C++/Rust state remains permanently addressable if ever needed for bisecting).
     2. In a dedicated cleanup commit, delete only that phase's ported `.cpp` implementation files from `skia-rewrite/src/`, remove their entries from `skia-rewrite/gn/*.gni`, and remove their `skia_rust_<module>` flags from `skia-rewrite/gn/skia_rust.gni` / `BUILD.gn` so Rust is unconditional for completed phases.
     3. Keep any private headers (`src/**/*.h`) still included by unported C++ and keep all unported C++ code/directories in place until they are rewritten. `skia-baseline/` and `skia-rewrite/{include,tests,gm,dm,bench}` stay untouched.
     4. Verify the cleanup commit with a full clean rebuild and full `tools/verify_dm/` verification + protected-path checks, and log the Phase `<N>` Performance A/B Check (Section 5) results in [`BENCHMARKS.md`](BENCHMARKS.md).
     5. Once cleanup and `BENCHMARKS.md` are committed and pushed, tag `main` as `phase<N>-complete` (and push the tag) as the permanent milestone marker for that phase.

---

## Phase Documentation

Each phase's detailed dependency graph, module-by-module tracker, deferred-file inventory, and architectural notes live in its own document under [`docs/`](docs/):

- **Phase 1 — CPU Raster Backend:** [`docs/phase1-cpu.md`](docs/phase1-cpu.md) (`19/19` modules, `314` files — Complete, `phase1-complete`)
- **Phase 2 — Image Codecs & Encoders:** [`docs/phase2-codecs.md`](docs/phase2-codecs.md) (`9/9` modules, `60/62` files — Complete, `phase2-complete`)
- **Phase 3 — SkSL Compiler & `SkRuntimeEffect`:** [`docs/phase3-sksl.md`](docs/phase3-sksl.md) (`13/13` modules, `122/128` files — Complete, `phase3-complete`)
- **Phase 4 — GPU Backends (Ganesh `4A` & Graphite `4B`):** [`docs/phase4-gpu.md`](docs/phase4-gpu.md) (`29/29` modules, `463/560` files — Complete, `phase4a-complete` / `phase4-complete`)
- **Phase 5 — PDF, SVG, XML, `skcms`, Text, SkSG & Skottie:** [`docs/phase5-modules.md`](docs/phase5-modules.md) (`18/18` modules, `222/247` files — Complete, `phase5-complete`)
- **Phase 5.5 — C++ Bridge Thinning, Rust-Owned State & Build Optimization:** [`docs/phase5.5-bridge-thinning.md`](docs/phase5.5-bridge-thinning.md) (`15/15` checkpoints, `293.9K → 179.3K` C++ bridge LOC `-39.0%`, `18` unity TUs, `-55.1%` clean `[full]` build, `-59.0%` `[full]` archive — Complete, `phase5.5-complete`)
- **Phase 6 — Core Runtime, SIMD Opts & Cross-Platform Ports:** [`docs/phase6-runtime.md`](docs/phase6-runtime.md) (`23` modules: `6A` `11` Linux crates [`80` files + `SkRasterPipeline_opts.h`] + `6B` `12` Cross-Platform/Optional crates [`164` files] — Planned)

---

## Phase Roadmap & Status

- **Phase 1 — CPU Raster Backend (`config 8888`, `314` files) — Complete (`phase1-complete`)** ([`docs/phase1-cpu.md`](docs/phase1-cpu.md)): `19/19` modules (`314` active files ported to `18` `#![forbid(unsafe_code)]` Rust crates). Verified against `1,000/1,000` `8888` GMs + `2,644/2,644` CPU tests + `427/427` Rust tests, cleaned up, and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md).
- **Phase 2 — Image Codecs & Encoders (`src/codec/`, `src/encode/`, `62` files) — Complete (`phase2-complete`)** ([`docs/phase2-codecs.md`](docs/phase2-codecs.md)): `9/9` modules (`50` active files ported to `8` safe Rust crates + `10` stub/superseded files pruned; `2` disabled AVIF/JXL files deferred). Verified against `7,032/7,032` `image`/`colorImage` hashes across `9,820` tasks + Phase 1 + `541/541` Rust tests, cleaned up, and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md).
- **Phase 3 — SkSL & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`, `128` files) — Complete (`phase3-complete`)** ([`docs/phase3-sksl.md`](docs/phase3-sksl.md)): `13/13` modules (`117` active files ported to `12` pure `#![forbid(unsafe_code)]` Rust crates with zero `third_party/` dependencies + `5` offline `sksllex` files pruned; `6` disabled/alternate files deferred, with `SkSLGraphiteModules.cpp` subsequently ported in Phase 4B). Verified against `3,792/3,792` SkSL shader hashes across all `962` `resources/sksl/` shaders × 6 backends + Phases 1–2 + `703/703` Rust tests, cleaned up, and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md).
- **Phase 4 — GPU Backends (`4A` Ganesh Vk+EGL + `4B` Graphite Vk+Dawn; `src/gpu/`, `src/text/gpu/`, `SkSLGraphiteModules`, `560` files) — Complete (`phase4-complete`)** ([`docs/phase4-gpu.md`](docs/phase4-gpu.md)): `29/29` modules (`463` Linux-active files ported to `27` safe Rust crates: `314` Ganesh files in `4A` + `149` Graphite files in `4B`; `97` OS-specific/off-by-default files deferred to Phase 6). Verified on a clean unconditional build (`1,545/1,545` Rust tests, `1,000/1,000` CPU GMs, `2,656/2,656` CPU tests, `7,032/7,032` image hashes, `3,792/3,792` SkSL hashes, `4,245/4,245` Ganesh GMs + `685/685` Ganesh GPU tests, `2,055/2,055` Graphite GMs + `552/552` Graphite GPU tests) and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md) (`-41.0%` clean combined `libskia.a` `[full]`, `-28.3%` archive size).
- **Phase 5 — PDF, SVG, XML, `skcms`, Text Shaping/Paragraph, SkSG & Skottie (`src/{pdf,svg,xml,xps}/`, `modules/`, `247` files) — Complete (`phase5-complete`)** ([`docs/phase5-modules.md`](docs/phase5-modules.md)): `18/18` modules (`221` Linux-active files ported to `18` `#![forbid(unsafe_code)]` Rust crates + `1` stub `SkDocument_PDF_None.cpp` pruned = `222` removed; `25` platform/WASM/alt files deferred to Phase 6; zero `third_party/` libs replaced [`expat`, `icu`, `harfbuzz`, `zlib` kept untouched behind FFI]). Verified on a clean unconditional build (`1,950/1,950` Rust tests, `20,283/20,283` bit-exact hashes across Phases 1–5 including `2,159/2,159` Phase 5 hashes and Ganesh/Graphite GPU regression, `2,656` CPU + `685` Ganesh + `552` Graphite tests) and benchmarked via `tools/bench_ab` in [`BENCHMARKS.md`](BENCHMARKS.md) (`-43.3%` clean `[full]` `libskia.a`, `-29.2%` core archive size, `-27.2%` Phase 5 module archives, `-15.1%` CPU 8888 GMs, `-5.9%` SVG DOM, `-1.9%` SVG XML writer, `+0.8%` Lottie parity).
- **Phase 5.5 — C++ Bridge Thinning, Rust-Owned State & Build Optimization (`src/rust_bridge/`, `skia-rs-ffi`, `BUILD.gn`) — Complete (`phase5.5-complete`)** ([`docs/phase5.5-bridge-thinning.md`](docs/phase5.5-bridge-thinning.md)): Completed all `15/15` checkpoints (`P5.5.0`–`P5.5.14`) keeping `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench,third_party}` 100% untouched. Decoupled Cargo from C++ compile edges via `data_deps` (`0` edges blocked), applied `-g1` to bridge release compiles, added zero-dep `tools/gen_ffi_headers/` emitting `85` C++20-clean FFI headers (`0` hand-written FFI `extern "C"` blocks remaining), eliminated `skcms_rust.cpp` completely (all `38` symbols exported directly from Rust), moved `SkICULib`, `HarfBuzz`, `zlib`, `expat`, `libwebp`, `wuffs`, `GrGLInterface`, `VulkanInterface`, and Dawn `webgpu.h` dispatch directly into `skia-rs-ffi`, cut `src/rust_bridge/*_rust.cpp` from `293,890 → 179,300` LOC (`-114,590` LOC, `-39.0%`), amalgamated `210` core/GPU bridges into `18` domain unity TUs, and pruned `20` dead internal `.h` files (`-2,664` LOC). Verified on full Phases 1–5 regression (`20,283/20,283` bit-exact hashes + `1,957` Rust + all CPU/Ganesh/Graphite tests) and benchmarked via `tools/bench_ab` in [`BENCHMARKS.md`](BENCHMARKS.md) (`-55.1%` clean `[full]` `libskia.a` [`160.46s` vs `357.01s`, `2.23×` faster], `-45.2%` `[cpu]`, `-59.0%` `[full]` archive size [`593.11 MB`], `-50.3%` combined `[cpu]` + 11 Phase 5 modules, `-17.7%` CPU 8888 GMs, `-8.6%` SVG DOM, `-3.4%` SVG writer, `+0.3%` Lottie, Paragraph `+48.8% → +19.7%`).
- **Phase 6 — Core Runtime, SIMD Opts & Cross-Platform Ports (`6A` Linux `80` files + `SkRasterPipeline_opts.h` & `6B` Cross-Platform/Optional `164` files) — Planned** ([`docs/phase6-runtime.md`](docs/phase6-runtime.md)): Split into two milestones in one plan following the Phase 4 (`4A`/`4B`) pattern, the Phase 5.5 thin-bridge standard from day 1, and DAG-maximized parallel subagent waves (`5` waves total with isolated per-crate `--target-dir` checks and pipelined coordinator wiring/verification). **Sub-Phase 6A (`11` safe Rust crates, 3 waves `5 → 4 → 2`):** ports all `80` remaining Linux-active Skia `.cpp` files (`src/core/` allocators/sync/threading/caches, `src/ports/` FreeType via direct `FT_*` C ABI & Linux FontMgrs, `src/sfnt/`, `src/utils/`, `src/lazy/`, `src/capture/`, `src/android/`, `GrVkSecondaryCBDrawContext`) plus replaces `src/opts/SkRasterPipeline_opts.h` (`7,641` LOC compiled 3×) with safe auto-vectorized Rust `lowp`/`highp`/SkRP stages and prunes all `13` C++ `*_opts_*.cpp` TUs → **0 original Linux Skia `.cpp` files remaining** (`phase6a-pre-cleanup` → `phase6a-complete` + `BENCHMARKS.md`). **Sub-Phase 6B (`12` safe Rust crates, 2 waves `8 → 4`):** ports all `164` optional Linux/experimental (`35`) and non-Linux platform files (`45` Windows D3D12/DirectWrite/GDI/XPS/WIC/WGL, `16` Android NDK/AHardwareBuffer, `13` WASM/CanvasKit, `55` Apple Metal/CoreText/CoreGraphics). Pure-Rust crates are 100% unit-tested on Linux; Windows/Android/WASM bridges verify with target toolchains, while **Apple `.mm`/CoreText/CoreGraphics bridges remain explicitly labeled untested on macOS until `macos-14` CI or Mac hardware** (`phase6-pre-cleanup` → `phase6-complete`).
