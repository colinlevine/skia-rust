# skia-rust

A safe Rust rewrite of Google's [Skia](https://skia.org/) 2D graphics library, validated against an unmodified upstream Skia baseline and its test suite.

## Progress

```text
Phase 1 (CPU Raster 8888):  [####################]  19/19   modules (100.0%) - Complete (tagged phase1-complete)
Phase 2 (Image Codecs):     [####################]   9/9    modules (100.0%) - Complete (tagged phase2-complete)
Phase 3 (SkSL & Runtime):   [####################]  13/13   modules (100.0%) - Complete (tagged phase3-complete)
Phase 4A (Ganesh GPU):      [####################]  18/18   modules (100.0%) - Complete (tagged phase4a-complete)
Phase 4B (Graphite GPU):    [####################]  11/11   modules (100.0%) - Complete (tagged phase4-complete)
Phase 5 (PDF/SVG/Modules):  [####################]  18/18   modules (100.0%) - Complete (tagged phase5-complete)
Phase 5.5 (Bridge Thinning):[####################]  15/15   tasks   (100.0%) - Complete (tagged phase5.5-complete)
Overall Skia Rewrite:       [#################---] 1181/1427 files  ( 82.8%) - Phases completed: 5/6
```

> **Current Step:** **Phase 5.5 Complete (`15/15` checkpoints — tagged `phase5.5-complete`)** — C++ bridge LOC reduced **`293,890 → 179,300` (`-114,590` LOC, `-39.0%`)** with `0` hand-written FFI `extern "C"` blocks, `18` domain unity TUs, `20` dead internal headers pruned, direct Rust C ABI / fn-ptr dispatch across `skcms`, `SkICULib`, `HarfBuzz`, `zlib`, `expat`, `libwebp`, `wuffs`, `GrGLInterface`, `VulkanInterface`, and Dawn `webgpu.h`, **`20,283/20,283`** bit-exact parity across Phases 1–5 (`1,957/1,957` Rust tests + all CPU/Ganesh/Graphite tests), **`-55.1%`** clean `[full]` `libskia.a` compile time (`2.23×` faster than baseline), **`-59.0%`** `[full]` archive size (`593.11 MB`), and **`-17.7%`** CPU `8888` GMs. Next: **Phase 6** (Core runtime, SIMD opts & cross-platform ports).
>
> Full dependency graph & module status: **[`PORTING.md`](PORTING.md)** | Phase 5.5 report: **[`docs/phase5.5-bridge-thinning.md`](docs/phase5.5-bridge-thinning.md)** | Performance A/B report: **[`BENCHMARKS.md`](BENCHMARKS.md)**

| Phase | Scope | Files Ported | Share of Skia | Status |
|---|---|---|---|---|
| **Phase 1** | CPU raster backend (`config 8888`) | `314 / 314` (`19/19` modules) | `22.0%` | **Complete** (`DM: 1000/1000`, `phase1-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 2** | Image codecs (`src/codec/`, `src/encode/`) | `60 / 62` (`9/9` modules; 50 ported + 10 pruned, 2 disabled deferred) | `4.3%` | **Complete** (`7032/7032` image hashes, `phase2-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 3** | SkSL shader compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`) | `122 / 128` (`13/13` modules; 117 ported + 5 `sksllex` pruned, 6 disabled deferred) | `9.0%` | **Complete** (`3792/3792` SkSL hashes, `phase3-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 4** | GPU backends (`4A` Ganesh Vk+EGL + `4B` Graphite Vk+Dawn; `src/gpu/`, `src/text/gpu/`) | `463 / 559` (`463` Linux-active, `97` OS/disabled deferred) | `39.2%` | **Complete** (`4A`: `4245/4245` + `685` tests; `4B`: `2055/2055` + `552` tests, `phase4-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 5** | PDF, SVG, XML, `skcms`, Text, SkSG & Skottie (`src/{pdf,svg,xml,xps}/`, `modules/`) | `222 / 247` (`18/18` modules; `221` ported + `1` pruned, `25` deferred) | `17.3%` | **Complete** (`2159/2159` P5 hashes, `phase5-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 5.5** | C++ Bridge Thinning, Rust-Owned State & Build Optimization (`src/rust_bridge/`, `skia-rs-ffi`, `BUILD.gn`) | `15 / 15` checkpoints (`293.9K → 179.3K` LOC, `18` unity TUs) | — | **Complete** (`20,283/20,283`, `-55.1%` build, `-59.0%` archive, `phase5.5-complete`, [`BENCHMARKS.md`](BENCHMARKS.md)) |
| **Phase 6** | Core runtime, SIMD opts & platform ports (`6A` Linux `80` files + `SkRasterPipeline_opts`; `6B` Non-Linux/Opt `164` files) | `0 / 244` (`0/23` modules) | `17.1%` | **Planned** ([`docs/phase6-runtime.md`](docs/phase6-runtime.md)) |

## How It's Being Ported

For the full step-by-step porting process, architecture rules, dependency graph, per-module checklist, performance A/B methodology, and post-phase cleanup workflow, see **[`PORTING.md`](PORTING.md)**.

At a high level, every module follows the same loop:

1. **Unchanged C++ API & untouched baseline:** `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench}` stay untouched so upstream Skia's own test suite and golden masters validate every change.
2. **Safe Rust crates + thin FFI boundary:** Each Skia subsystem is rewritten in a `#![forbid(unsafe_code)]` Rust crate under `skia-rewrite/rust/crates/`, wired behind a thin C++/Rust FFI layer (`skia-rs-ffi` + `src/rust_bridge/`) and a per-module GN toggle (`skia_rust_<module>`).
3. **Bit-exact verification on every commit:** Before landing on `main`, each module must pass all Rust unit tests, all `2644` Skia CPU unit tests, and a `1000/1000` bit-exact GM hash match against `skia-baseline/out/dm/dm.json` via [`tools/verify_dm/`](tools/verify_dm/).
4. **End-of-phase performance A/B check & cleanup:** Once a phase reaches 100%, we tag `phase<N>-pre-cleanup`, remove that phase's replaced `.cpp` files and toggles so Rust is unconditional, verify a clean build, log a baseline-vs-Rust performance comparison (runtime, compile time, binary size) in [`BENCHMARKS.md`](BENCHMARKS.md), and tag `phase<N>-complete`.

## Repository Layout

- [`UPSTREAM.toml`](UPSTREAM.toml) — Exact pinned upstream Skia repository, branch, commit SHA, and commit date.
- [`BASELINE.toml`](BASELINE.toml) — Exact GN build flags, `dm` flags, generation date, and machine specs used for the baseline verification.
- [`PORTING.md`](PORTING.md) — Step-by-step porting process, architecture ground rules, phase dependency graph, performance/cleanup workflow, and live module status.
- [`BENCHMARKS.md`](BENCHMARKS.md) — Per-phase baseline-vs-Rust performance A/B results (execution time, peak RSS, compile time, and binary size).
- [`rust-toolchain.toml`](rust-toolchain.toml) — Pinned Rust toolchain version (`1.100.0`).
- [`tools/verify_dm/`](tools/verify_dm/) — Safe Rust verification harness comparing `skia-rewrite/out/Rust/dm` against `skia-baseline/out/dm/dm.json` and checking protected paths.
- [`tools/bench_ab/`](tools/bench_ab/) — Safe Rust A/B benchmark harness comparing `skia-baseline/` vs `skia-rewrite/` (execution time, peak RSS, clean & incremental compile time, binary size).
- [`skia-baseline/`](skia-baseline/) — Untouched pinned upstream C++ Skia checkout (read-only forever). Build artifacts (`skia-baseline/out/Original/`) and reference hashes (`skia-baseline/out/dm/dm.json`) live here and are git-ignored.
- [`skia-rewrite/`](skia-rewrite/) — Working copy of Skia containing the safe Rust crates (`skia-rewrite/rust/`), C++/Rust FFI bridges (`skia-rewrite/src/rust_bridge/`), and Rust builds (`skia-rewrite/out/Rust/`). Its `gm/`, `tests/`, `dm/`, `bench/`, and `include/` directories remain identical to `skia-baseline/`.
- **Post-phase cleanup:** Original C++ files remain in `skia-rewrite/` until their phase is ported and verified (allowing incremental builds and C++/Rust bisect toggles), and each phase's replaced C++ files are cleaned up once that phase is complete.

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

### Linux Host Prerequisites (Phase 4 GPU)
- **Vulkan (Lavapipe software Vulkan 1.3):** Uses bundled `third_party/externals/{vulkan-headers,vulkanmemoryallocator}` and system `libvulkan1` + `mesa-vulkan-drivers` (`lvp_icd.x86_64.json`).
- **OpenGL / EGL (`Phase 4A`):** `sudo apt install libegl-dev libgles-dev` (provides `<EGL/egl.h>`, `libEGL.so`, and `<GLES2/gl2.h>` for headless Mesa EGL `gl`/`gles`).
- **WebGPU / Dawn (`Phase 4B`):** `sudo apt install cmake libx11-xcb-dev` (required for `third_party/dawn/build_dawn.py` and Dawn's Linux X11/XCB headers) plus Ninja ≥ 1.11 on `PATH` (Ubuntu 22.04's `ninja-build` is `1.10.1` and lacks `-t inputs`; prepend `third_party/ninja` — Skia's fetched `1.12.1` — to `PATH`).

From `skia-rewrite/`:

```bash
cd skia-rewrite
./bin/gn gen out/Rust --args='is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true skia_use_dawn=true skia_use_gl=true skia_use_egl=true'
PATH="$PWD/third_party/ninja:$PATH" ./third_party/ninja/ninja -C out/Rust dm
cd ..
cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase4
```
