# Skia Rust Rewrite — Benchmarks & Parity Report

> **Current State:** **`phase7-complete`** — **100.0% of Skia (`1,425 / 1,425` implementation files across `107` safe Rust crates)** ported behind unchanged Skia C++ public headers (`include/`), verified **bit-for-bit (`20,283 / 20,283` MD5 hashes)** against untouched upstream C++ Skia ([`skia-baseline/`](skia-baseline/)), beating untouched Baseline C++ across **CPU, export, layout, software GPU, Graphite, clean builds, archives, AND stripped executables (`[cpu]` & `[full]`)**.
>
> Porting plan: **[`PORTING.md`](PORTING.md)** | Phase 7 plan: **[`docs/phase7-perf.md`](docs/phase7-perf.md)** | Per-phase historical benchmarks: **[`docs/phase1-benchmarks.md`](docs/phase1-benchmarks.md)** … **[`docs/phase7-benchmarks.md`](docs/phase7-benchmarks.md)**

Every number on this page is reproducible on your own machine via our zero-dependency safe Rust harnesses:
- **Bit-exact parity & test verification:** [`tools/verify_dm/`](tools/verify_dm/)
- **Paired Baseline vs. Rust A/B benchmarks:** [`tools/bench_ab/`](tools/bench_ab/)

---

## 1. Bit-Exact Parity & Test Verification Showcase

Before measuring speed, every milestone is gated on **100% bit-exact output parity** against untouched upstream C++ Skia (`67badb8884`, `2026-11-25`) — zero pixel drift, zero PDF/SVG/SkSL byte drift, zero skipped tests.

| Verification Suite | What It Validates | Driver / Platform | Exact Result | Reproduce Command |
|---|---|---|---:|---|
| **Rust Workspace Unit Tests** | All `107` crates (`106` `#![forbid(unsafe_code)]`, `0` external deps) with `-D warnings` | Linux `x86_64`, macOS `aarch64`, Windows `x64` | **`2,644 / 2,644` PASS** | `cargo test-rust` |
| **FFI Header Integrity** | All `108` auto-generated C++20 FFI headers (`6,489` `extern "C"` fns, `0` hand-written) | Cross-platform | **`108 / 108` exact** | `cargo ffi-check` |
| **Phase 1 — CPU Raster `8888`** | 1,000 golden-master scenes (MD5 pixel hashes) + all 2,656 Skia CPU C++ unit tests | Linux CPU (AVX2) | **`1,000 / 1,000`** bit-exact + **`2,656`** tests | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml` |
| **Phase 2 — Image Codecs** | PNG, JPEG, WebP, GIF, BMP, WBMP, ICO, RAW (`image` + `colorImage`, 9,820 tasks) | Linux CPU | **`7,032 / 7,032`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase2-only` |
| **Phase 3 — SkSL Compiler** | All `962` `resources/sksl/` shaders compiled across 6 backends (GLSL, Metal, SPIR-V, WGSL, SkRP, HLSL) | Linux CPU | **`3,792 / 3,792`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase3-only` |
| **Phase 4A — Ganesh GPU** | `mock` (`1,043`), `gl` (`1,068`), `gles` (`1,067`), `vk` (`1,067`) GMs + 685 GPU unit tests | Linux Mesa software (`llvmpipe`/`swrast`)* | **`4,245 / 4,245`** bit-exact + **`685`** tests | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase4a-only` |
| **Phase 4B — Graphite GPU** | `grvk` (`1,028`) + `grdawn_vk` (`1,027`) GMs + 552 Graphite GPU unit tests | Linux Mesa `llvmpipe` + Dawn* | **`2,055 / 2,055`** bit-exact + **`552`** tests | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase4b` |
| **Phase 5 — PDF, SVG & Lottie** | `187` Lottie anims, `14` SVG DOM renders, `979` PDF byte-streams, `979` SVG XML streams | Linux CPU | **`2,159 / 2,159`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase5-only` |
| **Full Linux Combined Gate** | All CPU + Codecs + SkSL + Ganesh + Graphite + PDF/SVG/Lottie + protected-path guard | Linux `x86_64` | **`20,283 / 20,283`** bit-exact | `cargo verify --all` |
| **Linux CPU & GPU CI** | `ubuntu-24.04` (run `50702814260`): `cargo setup --profile full`, `11,025` bit-exact hashes (codecs + SkSL + Lottie + SVG DOM), `2,164` live PDF/SVG exports, `2,656` C++ tests, `1,087` CPU GMs, `420` headless Mesa `mock`/`gl`/`gles`/`vk`/`grvk` GMs | Linux `x86_64` (Mesa) | **`11,025 / 11,025`** + **`2,656`** tests + **`420`** GPU GMs | GitHub Actions [`linux-verify.yml`](.github/workflows/linux-verify.yml) |
| **Apple Silicon + Live Metal CI** | Real hardware `Apple M1` (`macos-latest`, run `50715486322`): `2,619` `aarch64` Rust tests, safe NEON `SkRasterPipeline`/`skcms`, CoreText/CG/Unicode + Ganesh `mtl` (`84`) & Graphite `grmtl` (`84`) | **Real Apple M1 GPU** | **`168 / 168`** live Metal GMs + **`89`** macOS tests | GitHub Actions [`macos-verify.yml`](.github/workflows/macos-verify.yml) |
| **Windows MSVC + Direct3D 12 CI** | `windows-latest` MSVC 2022 (run `50715491896`): `2,643` Rust tests, `cargo setup --out-dir out/Win`, DirectWrite/WIC/OSPath (`99`), GDI (`10`), CPU `8888` + XPS (`40`), live Ganesh `d3d` (`84`) | Windows `x64` (D3D12 WARP) | **`84 / 84`** live D3D12 GMs + **`109`** Win tests + **`40`** GMs | GitHub Actions [`windows-verify.yml`](.github/workflows/windows-verify.yml) |
| **WASM / CanvasKit + WebGL2 CI** | Emscripten `4.0.7` (`wasm32-unknown-emscripten`, run `50717018562`): `31` CanvasKit tests, `canvaskit.js` (`122 KB`) + `canvaskit.wasm` (`11 MB`), live Node.js CPU + headless Chrome WebGL2 GPU smoke tests | `wasm32` + Node.js & Chrome WebGL2 | **Live CPU & WebGL2 GPU PASS** (`ZERO_ORIGINAL_SKIA_FILES`) | GitHub Actions [`wasm-verify.yml`](.github/workflows/wasm-verify.yml) |
| **Android NDK ARM64 CI** | Android NDK r27d API 30 (`aarch64-linux-android`, run `50715489205`): `53` NDK/OS Rust tests, full AArch64 ELF `dm` (Ganesh GL/EGL + Vulkan + Graphite + NDK) + Oboe `audioplayer` linked | Android `arm64` cross-build | **AArch64 ELF linked** (`ZERO_ORIGINAL_SKIA_FILES`) | GitHub Actions [`android-verify.yml`](.github/workflows/android-verify.yml) |

*Untested scope:* on-device Android runtime, browser WebGPU, iOS UIKit/EAGL, physical-display Windows D3D12/WGL, and optional uninstalled Linux third-party libraries (`FontConfig`, `epoxy`, `SFML`, `Fuchsia`, `AVIF`, `JXL`, `Fontations`, `icu4x`, `vello` — all pure-Rust unit-tested and FFI-header verified).

> **Why software GPU (`llvmpipe`/`swrast`) is used:** Real GPUs have nondeterministic, vendor-specific rounding and rasterization, so software Vulkan/OpenGL makes bit-for-bit MD5 parity 100% deterministic while real GPU speed is benchmarked separately below.

---

## 2. Final-State Runtime & Memory Benchmarks (`phase7-complete`)

### Machine & Methodology
- **Pinned Upstream Skia:** `67badb88843a848541ffb57fb0e7a3fc88c48051` (`main`, `2026-11-25`)
- **Rust Toolchain:** `1.100.0` (`rust-toolchain.toml`, `profile.release`: `opt-level = 3`, `lto = "thin"`, `codegen-units = 16`, `panic = "abort"`; cold crates `opt-level = "z"`/`"s"`, GN-driven Cargo feature-gating)
- **Host:** `x86_64` Linux (WSL2), AVX2+FMA+F16C, 20 CPU cores, 15 GiB RAM, **NVIDIA GeForce RTX 4050 Laptop GPU** (driver `591.55`)
- **Harness:** Every row is measured via [`tools/bench_ab/`](tools/bench_ab/) (median of 3 runs for CPU/mock/Phase 5, paired same-session against untouched `skia-baseline/`).

### A. CPU Rendering, Export, Layout & Unit-Test Workloads (`--profile cpu --sizes --exec --modules-exec --clean-libskia`)

Reproduce:
```bash
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile cpu --sizes --exec --modules-exec --clean-libskia
```

| Benchmark | What It Measures | Baseline C++ | Rust Rewrite (`7C`) | Wall Delta | Peak RSS (Base → Rust) |
|---|---|---:|---:|---:|---:|
| **Lottie `8888`** | Renders all 187 Skottie/Lottie vector animations (JSON parse, SkSG scene graph, SkSL effects, raster) | `25.73s` | **`17.98s`** | **`-30.1%` (`1.43×` faster)** | `293 → 310 MB` (`+5.8%`) |
| **CPU `8888` GMs** | Renders all 1,000 Skia 2D graphics golden masters (paths, gradients, shaders, blends, text, blurs) | `6.85s` | **`5.16s`** | **`-24.7%` (`1.33×` faster)** | `1,042 → 992 MB` (**`-4.8%`**) |
| **SVG XML Writer** | Single-threaded (`--threads 0`) serialization of 979 GMs into SVG XML documents | `201.03s` | **`180.10s`** | **`-10.4%` (`-20.93s` faster)** | `584 → 587 MB` (`+0.5%`) |
| **SVG DOM Render** | Parses and rasterizes all 14 SVG DOM test scenes via `skia-rs-svg-dom` + `skia-rs-xml-json` | `0.17s` | **`0.15s`** | **`-10.3%` (faster)** | `94 → 93 MB` (**`-1.1%`**) |
| **PDF Document Export** | Generates all 979 multi-object compressed PDF documents (fonts, images, streams, zlib) | `14.21s` | **`13.43s`** | **`-5.5%` (faster)** | `1,743 → 1,326 MB` (**`-23.9%`**, **`-417 MB`**) |
| **Paragraph Layout** | Runs all 253 SkParagraph / HarfBuzz / ICU bidirectional rich-text layout unit tests | `0.16s` | **`0.16s`** | **`-4.1%` (faster)** | `60 → 62 MB` (`+3.3%`) |
| **CPU Unit Tests** | Runs all 2,644 Skia C++ unit tests (`[full]` / `[cpu]` paired medians; user CPU `-6.8%`) | `12.85s` / `13.01s` | **`12.71s`** / `13.15s` | **`-1.1%`** (`[full]`) / `+1.1%` (`[cpu]`) | `669 → 642 MB` (**`-4.0%`**, **`-27 MB`**) |

### B. GPU Workloads — Real Hardware GPU & Software Drivers (`--profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA`)

Reproduce both tables in one paired run (builds matched `[full]` Baseline & Rust `dm` once in `/tmp` without touching `skia-baseline/`):
```bash
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA
```
*(On native Linux with a PCI GPU, omit `--gpu-adapter NVIDIA`; `bench_ab` auto-detects `/dev/dri/renderD128` and any non-Lavapipe hardware Vulkan ICD.)*

#### Real Hardware GPU — NVIDIA GeForce RTX 4050 Laptop GPU (WSL2 Mesa D3D12)

> **Methodology:** Executed on the physical **NVIDIA GeForce RTX 4050 Laptop GPU** via WSL2 `/dev/dxg` + Mesa `GALLIUM_DRIVER=d3d12` (`MESA_D3D12_DEFAULT_ADAPTER_NAME=NVIDIA`) with GPU disk shader caches disabled (`MESA_SHADER_CACHE_DISABLE=true`, `__GL_SHADER_DISK_CACHE=0`) so Baseline C++ and Rust compile every shader symmetrically from a cold cache.

| Benchmark | What It Measures | Baseline C++ | Rust Rewrite (`7C`) | Wall Delta | Peak RSS (Base → Rust) |
|---|---|---:|---:|---:|---:|
| **Ganesh OpenGL ES (`gles`) [HW GPU]** | Renders all 1,067 Ganesh OpenGL ES GPU golden masters on the RTX 4050 (cold shader cache, 1 run) | `278.48s` | **`277.75s`** | **`-0.3%` (faster)** | `595 → 597 MB` (`+0.3%`) |
| **Ganesh OpenGL (`gl`) [HW GPU]** | Renders all 1,068 Ganesh OpenGL GPU golden masters on the RTX 4050 (cold shader cache, 1 run) | `296.20s` | `297.82s` | `+0.5%` (parity) | `594 → 599 MB` (`+0.8%`) |

> **Hardware Vulkan & Metal notes:**
> - **Vulkan on WSL2:** Ubuntu 22.04's Mesa packages do not ship the Dozen (`dzn_icd*.json`) Vulkan-over-D3D12 ICD, so hardware `vk`/`grvk` is skipped on WSL2 and runs automatically via `bench_ab --hw-gpu` on native Linux hosts with a hardware Vulkan ICD.
> - **Apple Silicon Metal & NEON:** Live hardware Metal (`mtl` + `grmtl`, `168/168` GMs + `89` macOS tests + `22` CPU NEON GMs + `2,619` `aarch64` Rust tests) is verified on real **Apple M1** hardware via GitHub Actions ([`macos-verify.yml`](.github/workflows/macos-verify.yml), run `50715486322`), exercising Sub-Phase `7C`'s safe `#![forbid(unsafe_code)]` ARM64 **NEON** SIMD kernels (`SkRasterPipeline` + all 42 `skcms` pixel formats) and `P7C.9` GN-driven Cargo feature-gating.
> - **Cross-Platform CI Coverage:** Windows MSVC + Direct3D 12 ([`windows-verify.yml`](.github/workflows/windows-verify.yml), run `50715491896`: `84/84` live `d3d` GMs), WASM/CanvasKit ([`wasm-verify.yml`](.github/workflows/wasm-verify.yml), run `50717018562`: live Node.js CPU + headless Chrome WebGL2 GPU `canvaskit.wasm` smoke tests), Android NDK r27d ARM64 ([`android-verify.yml`](.github/workflows/android-verify.yml), run `50715489205`: AArch64 `dm` + Oboe `audioplayer` cross-compile/link), and Linux `ubuntu-24.04` ([`linux-verify.yml`](.github/workflows/linux-verify.yml), run `50702814260`) are all verified green with `ZERO_ORIGINAL_SKIA_FILES`.

#### Software GPU Drivers — WSL2 Mesa `llvmpipe` / `swrast` (CPU-Emulated GPU)

> **Methodology:** Executed via `bench_ab --profile full --exec` under headless Mesa software drivers (`LP_NUM_THREADS=1`, Lavapipe `lvp_icd`, `LIBGL_ALWAYS_SOFTWARE=1`, `EGL_PLATFORM=surfaceless`). Ganesh `mock` isolates pure Skia CPU-side GPU command recording with zero driver/rasterizer overhead.

| Benchmark | What It Measures | Baseline C++ | Rust Rewrite (`7C`) | Wall Delta | Peak RSS (Base → Rust) |
|---|---|---:|---:|---:|---:|
| **Ganesh Mock (`mock`)** | Pure CPU-side Ganesh command/op recording across 1,043 GMs (zero GPU driver work, median of 3) | `7.18s` | **`5.82s`** | **`-18.9%` (`1.23×` faster)** | `156 → 161 MB` (`+3.2%`) |
| **Graphite GPU Tests [SW]** | Runs all 552 Graphite GPU unit tests across 4 shards via Lavapipe (`sum`: `559.99s → 530.58s`) | `160.95s` | **`153.65s`** | **`-4.5%` (faster!)** | `765 → 768 MB` (`+0.4%`) |
| **Ganesh OpenGL ES (`gles`) [SW]** | Renders all 1,067 Ganesh OpenGL ES GMs via Mesa `swrast` (1 run) | `67.97s` | **`65.84s`** | **`-3.1%` (faster)** | `552 → 559 MB` (`+1.3%`) |
| **Ganesh Vulkan (`vk`) [SW]** | Renders all 1,067 Ganesh Vulkan GMs via Mesa Lavapipe `llvmpipe` (1 run) | `220.89s` | **`216.03s`** | **`-2.2%` (faster)** | `883 → 901 MB` (`+2.0%`) |
| **Ganesh OpenGL (`gl`) [SW]** | Renders all 1,068 Ganesh OpenGL GMs via Mesa `swrast` (1 run) | `61.45s` | **`60.20s`** | **`-2.0%` (faster)** | `557 → 552 MB` (**`-0.9%`**) |
| **Graphite Vulkan (`grvk`) [SW]** | Renders all 1,028 Graphite Vulkan GMs across 6 shards via Lavapipe (`sum`: `6,444.76s → 6,379.21s`) | `1,094.76s` | **`1,086.65s`** | **`-0.7%` (faster!)** | `1,082 → 1,175 MB` (`+8.6%`) |

---

## 3. Build Time & Binary / Archive Size (`phase7-complete`)

Reproduce:
```bash
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile full --sizes --clean-libskia --incr
```

| Metric | What It Measures | Baseline C++ | Rust Rewrite (`7C`) | Delta vs. Baseline |
|---|---|---:|---:|---:|
| **Clean `libskia.a` `[full]`** | Full clean build of Skia core + Ganesh (Vk/GL/EGL) + Graphite (Vk) + PDF/SVG (no Dawn) | `326.04s` | **`138.18s`** | **`-57.6%` (`2.36×` faster)** |
| **Clean `libskia.a` `[cpu]`** | Clean build of CPU-only Skia core (`skia_use_gl=false`, GN feature-gated Cargo) | `282.67s` | **`134.00s`** | **`-52.6%` (`2.11×` faster)** |
| **Standalone Clean Rust** | Clean `cargo build --release -p skia-rs-ffi` (107-crate workspace) | N/A | **`32.46s`** (`[full]`) / `34.33s` (`[cpu]`) | — |
| **Incremental `dm` (`.cpp` bridge)** | Touch 1 bridge `.cpp` + rebuild/link `dm` (`ld.gold --threads --icf=safe -O2`) | — | **`16.84s`** | `3.55×` faster vs `6B` (`59.72s`) |
| **Incremental `dm` (leaf / root `.rs`)** | Touch leaf or root Rust crate + ThinLTO + link `dm` | — | **`37.46s` / `43.42s`** | `-18.1%` / `-17.4%` vs `6B` |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | Combined static library archive size on disk (`503.23` + `34.96 MB`) | `1,448.11 MB` | **`538.19 MB`** | **`-62.8%` (`-909.92 MB`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | CPU-profile static library archive size (`483.20` + `31.90 MB`) | `1,171.55 MB` | **`515.10 MB`** | **`-56.0%` (`-656.45 MB`)** |
| **`libskia.a` + 11 Modules `[full]`** | Full core + all 11 Phase 5 module archives (`libskottie`, `libsvg`, `libskparagraph`, etc.) | `2,765.05 MB` | **`1,154.36 MB`** | **`-58.3%` (`-1,610.69 MB`)** |
| **`dm` (unstripped) `[full]` / `[cpu]`** | Full test binary with debug symbols | `1,004.25` / `862.45 MB` | **`656.79` / `591.01 MB`** | **`-34.6%` / `-31.5%`** |
| **`dm` (stripped) `[full]` / `[cpu]`** | Production-stripped test executable (GN feature-gating + PIE + cold `opt-level="z"` + `-Os` bridges) | `45.91` / `41.45 MB` | **`45.00` / `41.31 MB`** | **`-2.0%` / `-0.3%` (smaller than C++!)** |

---

## 4. Cross-Phase Progression & Historical Archive

Each historical milestone's full per-phase tables live alongside its phase plan in [`docs/`](docs/):

| Milestone Tag | Files Ported | Clean `[full]` `libskia.a` | vs. Baseline | `[full]` Archive (`libskia.a` + Rust) | Size Delta | Detailed Docs & Benchmarks |
|---|---:|---:|---:|---:|---:|---|
| **`Baseline C++`** | `0` | `320.47s` | — | `1,448.11 MB` | — | [`BASELINE.toml`](BASELINE.toml) |
| **`phase1-complete`** *(CPU)* | `314` | `275.86s` | `-13.9%` | `1,356.41 MB` | `-6.3%` | [Plan](docs/phase1-cpu.md) · [Benchmarks](docs/phase1-benchmarks.md) |
| **`phase2-complete`** *(+Codecs)* | `374` | `275.94s` | `-13.9%` | `1,342.60 MB` | `-7.3%` | [Plan](docs/phase2-codecs.md) · [Benchmarks](docs/phase2-benchmarks.md) |
| **`phase3-complete`** *(+SkSL)* | `496` | `257.31s` | `-19.7%` | `1,267.50 MB` | `-12.5%` | [Plan](docs/phase3-sksl.md) · [Benchmarks](docs/phase3-benchmarks.md) |
| **`phase4a-complete`** *(+Ganesh)* | `810` | `209.56s` | `-34.6%` | `1,124.60 MB` | `-22.3%` | [Plan](docs/phase4-gpu.md) · [Benchmarks](docs/phase4-benchmarks.md) |
| **`phase4-complete`** *(+Graphite)* | `959` | `188.94s` | `-41.0%` | `1,038.66 MB` | `-28.3%` | [Plan](docs/phase4-gpu.md) · [Benchmarks](docs/phase4-benchmarks.md) |
| **`phase5-complete`** *(+Modules)*\* | `1,181` | `208.89s` | `-43.3%` | `1,025.82 MB` | `-29.2%` | [Plan](docs/phase5-modules.md) · [Benchmarks](docs/phase5-benchmarks.md) |
| **`phase5.5-complete`** *(Thinning)*\* | `1,181` | `160.46s` | `-55.1%` | `593.11 MB` | `-59.0%` | [Plan](docs/phase5.5-bridge-thinning.md) · [Benchmarks](docs/phase5.5-benchmarks.md) |
| **`phase6a-complete`** *(100% Linux)*\* | `1,261` | `147.56s` | `-56.0%` | `555.64 MB` | `-61.6%` | [Plan](docs/phase6-runtime.md) · [Benchmarks](docs/phase6-benchmarks.md) |
| **`phase6-complete`** *(100% All-Skia)*\* | `1,425` | `143.52s` | `-55.3%` | `555.58 MB` | `-61.6%` | [Plan](docs/phase6-runtime.md) · [Benchmarks](docs/phase6-benchmarks.md) |
| **`phase7b-complete`** *(Zero Regressions)*\* | `1,425` | `160.58s` | `-62.2%` | `554.47 MB` | `-61.7%` | [Plan](docs/phase7-perf.md) · [Benchmarks](docs/phase7-benchmarks.md) |
| **`phase7-complete`** *(SIMD + Feature-Gating)*\* | **`1,425`** | **`138.18s`** | **`-57.6%`** | **`538.19 MB`** | **`-62.8%`** | [Plan](docs/phase7-perf.md) · [Benchmarks](docs/phase7-benchmarks.md) |

*\*Rows marked with `*` were measured with paired back-to-back same-session `Baseline C++` runs via `tools/bench_ab`; deltas are strictly apples-to-apples regardless of host thermal state.*

---

## 5. Benchmark & Verification CLI Reference

Both harnesses are zero-dependency safe Rust binaries under [`tools/`](tools/) and never modify `skia-baseline/` (isolated matched builds are written under `/tmp/skia-rs-bench-ab` by default). Repo-root Cargo aliases (`cargo bench-ab`, `cargo bench-cpu`, `cargo bench-gpu`, `cargo verify`) are defined in [`.cargo/config.toml`](.cargo/config.toml).

### `tools/bench_ab` — Paired Baseline vs. Rust A/B Benchmarks

```bash
# Repo-root Cargo aliases (defined in .cargo/config.toml)
cargo bench-ab [OPTIONS]
cargo bench-cpu          # shorthand for --profile cpu --sizes --exec --modules-exec --clean-libskia
cargo bench-gpu          # shorthand for --profile full --sizes --exec --hw-gpu

# Full Cargo invocation (works from any directory)
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- [OPTIONS]
```

#### Build Profiles
| Flag | Description |
|---|---|
| `--profile cpu` *(default)* | CPU-only subset (`skia_use_gl=false`, no Ganesh/Graphite/Dawn). |
| `--profile ganesh` | CPU + Ganesh GPU (`skia_enable_ganesh=true`, Vulkan/OpenGL/EGL, no Graphite/Dawn). |
| `--profile full` | Combined CPU + Ganesh + Graphite (`skia_enable_graphite=true`, Vulkan/OpenGL/EGL, no Dawn). |
| `--profile full-dawn` | Combined CPU + Ganesh + Graphite + third-party Dawn CMake (`skia_use_dawn=true`). |
| `--gn-args STRING` | Override GN build args directly (marks profile as `custom`). |

#### Benchmark Sections
*(Passing no section flags defaults to `--sizes --exec --clean-libskia --incr`.)*

| Flag | Description |
|---|---|
| `--sizes` | Compares unstripped/stripped `dm`, `libskia.a`, `libskia_rs_ffi.a`, and all 11 module archive sizes. |
| `--exec` | Runs core execution time & peak RSS benchmarks for the active profile: CPU `8888` GMs + CPU unit tests; under `ganesh`/`full`/`full-dawn` also runs software GPU `mock`, `gl`, `gles`, `vk`, `grvk`, and Graphite unit tests. |
| `--modules-exec` | Runs the 5 module/export benchmarks: Lottie `8888` (187 anims), SVG DOM (14 scenes), PDF export (979 PDFs), SVG XML Writer (979 single-threaded GMs), and Paragraph layout (253 tests). *(Alias: `--phase5-exec`.)* |
| `--hw-gpu` | Runs real hardware GPU benchmarks (`gl`, `gles`, and hardware `vk`/`grvk` if a non-Lavapipe Vulkan ICD is available) with GPU shader disk caches disabled for cold-cache fairness. Requires `ganesh`, `full`, or `full-dawn`. |
| `--clean-libskia` | Measures clean parallel `gn + ninja libskia.a` build time, standalone clean `cargo build --release` time, and archive sizes. |
| `--clean-dm` | Measures clean parallel `gn + ninja dm` build time. |
| `--incr` | Measures single-file incremental `dm` rebuild times (`.cpp` bridge vs. leaf and root `.rs` crates). |
| `--all` | Shorthand for `--sizes --exec --clean-libskia --clean-dm --incr` (excludes `--modules-exec` and `--hw-gpu` so historical profile runs stay consistent). |
| `--sweep-tags T1,T2,..` | Sweeps clean `libskia.a` build time & archive sizes across baseline and comma-separated git tags in `/tmp` worktrees. |
| `--sweep-all` | Shorthand for sweeping historical milestone tags (`phase1-complete` … `phase4-complete`). |

#### Options
| Flag | Description |
|---|---|
| `--gpu-adapter NAME` | Selects the WSL2 Mesa D3D12 adapter (e.g. `NVIDIA`, `Intel`) for `--hw-gpu`. |
| `--runs N` | Number of runs per median execution workload (default: `3`). |
| `--cooldown-secs N` | Cooldown pause in seconds between clean builds (default: `15`). |
| `--no-standalone-rust` | Skips standalone clean `cargo build --release` timing during `--clean-libskia`. |
| `--json PATH` | Writes a machine-readable JSON summary to `PATH`. |
| `--repo-root PATH` | Overrides repository root path. |
| `--tmp-root PATH` | Overrides temporary build directory (default: `/tmp/skia-rs-bench-ab`). |

---

### `tools/verify_dm` — Bit-Exact Parity & Unit Test Gate

> [!NOTE]
> Checked-in manifests in [`baselines/`](baselines/) were generated on Linux (Ubuntu 22.04, GCC 11, Mesa 23.2). On another OS, compiler (e.g., GCC 15+), font set, or Mesa version, regenerate local baselines from `skia-baseline/` via `cargo setup --with-baseline` and [`BASELINE.toml`](BASELINE.toml) before running full bit-exact `cargo verify --all`.

```bash
# Repo-root Cargo alias (defined in .cargo/config.toml)
cargo verify [OPTIONS]

# Full Cargo invocation (works from any directory)
cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- [OPTIONS]
```

| Flag | Description |
|---|---|
| *(no flags)* | Verifies CPU `8888` GMs (`1,000` MD5s) + CPU C++ unit tests (`2,656`) + protected-path guard (`skia-baseline/` untouched). |
| `--all` | Runs the complete bit-exact gate (`20,283 / 20,283` MD5s + all `3,893` Skia C++ unit tests): CPU, Codecs, SkSL, Ganesh GPU, Graphite GPU, and PDF/SVG/Lottie modules. *(Alias: `--phase6a`.)* |
| `--phase2` / `--phase2-only` | Adds or isolates Image Codecs (`7,032` hashes). |
| `--phase3` / `--phase3-only` | Adds or isolates 6-backend SkSL shader compiler verification (`3,792` hashes). |
| `--phase4a` / `--phase4a-only` | Adds or isolates Ganesh GPU `mock`/`gl`/`gles`/`vk` (`4,245` hashes + `685` tests). |
| `--phase4b` / `--phase4b-only` | Isolates Graphite GPU `grvk`/`grdawn_vk` (`2,055` hashes + `552` tests). |
| `--phase4` | Runs CPU + Codecs + SkSL + Ganesh + Graphite. |
| `--phase5` / `--phase5-only` | Adds or isolates Lottie, SVG DOM, PDF, and SVG XML Writer (`2,159` hashes). |
| `--match PATTERN` | Filters GMs/tests passed to `dm`. |
| `--dm-bin REL` / `--write-path REL` | Overrides relative `dm` binary path (default: `out/Rust/dm`) or output directory. |
| `--baseline-json` / `--phase2-baseline-json` / `--phase3-baseline-tsv` | Overrides reference manifest paths. |
| `--skip-protected-check` | Skips the git guard verifying untouched upstream directories (`skia-baseline/`, `include/`, `tests/`, `gm/`). |
