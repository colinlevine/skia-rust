# Skia Rust Rewrite — Benchmarks & Parity Report

> **Current State:** **`phase7b-complete`** — **100.0% of Skia (`1,425 / 1,425` implementation files across `107` safe Rust crates)** ported behind unchanged Skia C++ public headers (`include/`), verified **bit-for-bit (`20,283 / 20,283` MD5 hashes)** against untouched upstream C++ Skia ([`skia-baseline/`](skia-baseline/)).
>
> Master plan: **[`PORTING.md`](PORTING.md)** | Active Phase 7 plan: **[`docs/phase7-perf.md`](docs/phase7-perf.md)** | Per-phase historical benchmarks: **[`docs/phase1-benchmarks.md`](docs/phase1-benchmarks.md)** … **[`docs/phase7-benchmarks.md`](docs/phase7-benchmarks.md)**

Every number on this page is reproducible on your own machine via our zero-dependency safe Rust harnesses:
- **Bit-exact parity & test verification:** [`tools/verify_dm/`](tools/verify_dm/)
- **Paired Baseline vs. Rust A/B benchmarks:** [`tools/bench_ab/`](tools/bench_ab/)

---

## 1. Bit-Exact Parity & Test Verification Showcase

Before measuring speed, every milestone is gated on **100% bit-exact output parity** against untouched upstream C++ Skia (`67badb8884`, `2026-11-25`) — zero pixel drift, zero PDF/SVG/SkSL byte drift, zero skipped tests.

| Verification Suite | What It Validates | Driver / Platform | Exact Result | Reproduce Command |
|---|---|---|---:|---|
| **Rust Workspace Unit Tests** | All `107` crates (`106` `#![forbid(unsafe_code)]`, `0` external deps) with `-D warnings` | Linux `x86_64` & macOS `aarch64` | **`2,590+ / 2,590+` PASS** | `RUSTFLAGS="-D warnings" cargo test --manifest-path skia-rewrite/rust/Cargo.toml --workspace` |
| **FFI Header Integrity** | All `108` auto-generated C++20 FFI headers (`6,466` `extern "C"` fns, `0` hand-written) | Cross-platform | **`108 / 108` exact** | `./tools/gen_ffi_headers/target/release/gen-ffi-headers --check` |
| **Phase 1 — CPU Raster `8888`** | 1,000 golden-master scenes (MD5 pixel hashes) + all 2,656 Skia CPU C++ unit tests | Linux CPU (AVX2) | **`1,000 / 1,000`** bit-exact + **`2,656`** tests | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml` |
| **Phase 2 — Image Codecs** | PNG, JPEG, WebP, GIF, BMP, WBMP, ICO, RAW (`image` + `colorImage`, 9,820 tasks) | Linux CPU | **`7,032 / 7,032`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase2-only` |
| **Phase 3 — SkSL Compiler** | All `962` `resources/sksl/` shaders compiled across 6 backends (GLSL, Metal, SPIR-V, WGSL, SkRP, HLSL) | Linux CPU | **`3,792 / 3,792`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase3-only` |
| **Phase 4A — Ganesh GPU** | `mock` (`1,043`), `gl` (`1,068`), `gles` (`1,067`), `vk` (`1,067`) GMs + 685 GPU unit tests | Linux Mesa software (`llvmpipe`/`swrast`)* | **`4,245 / 4,245`** bit-exact + **`685`** tests | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase4a-only` |
| **Phase 4B — Graphite GPU** | `grvk` (`1,028`) + `grdawn_vk` (`1,027`) GMs + 552 Graphite GPU unit tests | Linux Mesa `llvmpipe` + Dawn* | **`2,055 / 2,055`** bit-exact + **`552`** tests | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase4b` |
| **Phase 5 — PDF, SVG & Lottie** | `187` Lottie anims, `14` SVG DOM renders, `979` PDF byte-streams, `979` SVG XML streams | Linux CPU | **`2,159 / 2,159`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase5-only` |
| **Full Linux Combined Gate** | All Phases 1–5 + Ganesh + Graphite + protected-path guard (`skia-baseline/` untouched) | Linux `x86_64` | **`20,283 / 20,283`** bit-exact | `cargo run --release --manifest-path tools/verify_dm/Cargo.toml -- --phase6a` |
| **Apple Silicon + Live Metal CI** | Real hardware `Apple M1` (`macos-latest`, run `50245892493`): CoreText/CG/Unicode + Ganesh `mtl` (`84`) & Graphite `grmtl` (`84`) | **Real Apple M1 GPU** | **`168 / 168`** live Metal GMs + **`89`** macOS tests | GitHub Actions [`macos-verify.yml`](.github/workflows/macos-verify.yml) |

*\*Why Linux parity tests use software GPU drivers (`llvmpipe`/`swrast`):* Real hardware GPUs have vendor-specific rasterization and floating-point rounding differences that make cross-driver MD5 hashing nondeterministic. Software Vulkan/OpenGL makes bit-for-bit parity verification 100% deterministic, while real hardware GPU performance is benchmarked separately below.

---

## 2. Final-State Runtime & Memory Benchmarks (`phase7b-complete`)

### Machine & Methodology
- **Pinned Upstream Skia:** `67badb88843a848541ffb57fb0e7a3fc88c48051` (`main`, `2026-11-25`)
- **Rust Toolchain:** `1.100.0` (`rust-toolchain.toml`, `profile.release`: `opt-level = 3`, `lto = "thin"`, `codegen-units = 16`, `panic = "abort"`)
- **Host:** `x86_64` Linux (WSL2), AVX2+FMA+F16C, 20 CPU cores, 15 GiB RAM, **NVIDIA GeForce RTX 4050 Laptop GPU** (driver `591.55`)
- **Harness:** Every row is measured via [`tools/bench_ab/`](tools/bench_ab/) (median of 3 runs, paired same-session against untouched `skia-baseline/`).

### A. CPU Rendering, Export, Layout & Unit-Test Workloads (`--profile cpu --exec --phase5-exec`)

Reproduce:
```bash
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile cpu --sizes --exec --phase5-exec --clean-libskia
```

| Benchmark | What It Measures | Baseline C++ | Rust Rewrite (`7B`) | Wall Delta | Peak RSS (Base → Rust) |
|---|---|---:|---:|---:|---:|
| **Lottie `8888`** | Renders all 187 Skottie/Lottie vector animations (JSON parse, SkSG scene graph, SkSL effects, raster) | `24.22s` | **`18.23s`** | **`-24.7%` (`1.33×` faster)** | `304 → 310 MB` (`+2.0%`) |
| **CPU `8888` GMs** | Renders all 1,000 Skia 2D graphics golden masters (paths, gradients, shaders, blends, text, blurs) | `5.67s` | **`4.99s`** | **`-12.1%` (`1.14×` faster)** | `1,024 → 995 MB` (**`-2.8%`**) |
| **SVG XML Writer** | Single-threaded (`--threads 0`) serialization of 979 GMs into SVG XML documents | `194.41s` | **`180.08s`** | **`-7.4%` (`-14.33s` faster)** | `583 → 586 MB` (`+0.5%`) |
| **Paragraph Layout** | Runs all 253 SkParagraph / HarfBuzz / ICU bidirectional rich-text layout unit tests | `0.21s` | **`0.20s`** | **`-6.5%` (faster)** | `61 → 62 MB` (`+1.6%`) |
| **PDF Document Export** | Generates all 979 multi-object compressed PDF documents (fonts, images, streams, zlib) | `16.60s` | **`15.98s`** | **`-3.7%` (faster)** | `1,795 → 1,716 MB` (**`-4.4%`**, **`-79 MB`**) |
| **CPU Unit Tests** | Runs all 2,644 Skia C++ unit tests (PathOps, SkSL, Codecs, MipMap, Region, Scan, ImageFilters, Triangulator) | `14.45s` | **`14.05s`** | **`-2.7%` (faster)** | `679 → 676 MB` (**`-0.4%`**) |
| **SVG DOM Render** | Parses and rasterizes all 14 SVG DOM test scenes via `skia-rs-svg-dom` + `skia-rs-xml-json` | `0.18s` | **`0.18s`** | **`-1.7%` (faster)** | `88 → 89 MB` (`+1.1%`) |

### B. GPU Workloads — Real Hardware GPU & Software Drivers (`--profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA`)

Reproduce both tables in one paired run (builds matched `[full]` Baseline & Rust `dm` once in `/tmp` without touching `skia-baseline/`):
```bash
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA
```
*(On native Linux with a PCI GPU, omit `--gpu-adapter NVIDIA`; `bench_ab` auto-detects `/dev/dri/renderD128` and any non-Lavapipe hardware Vulkan ICD.)*

#### Real Hardware GPU — NVIDIA GeForce RTX 4050 Laptop GPU (WSL2 Mesa D3D12)

> **Methodology:** Executed on the physical **NVIDIA GeForce RTX 4050 Laptop GPU** via WSL2 `/dev/dxg` + Mesa `GALLIUM_DRIVER=d3d12` (`MESA_D3D12_DEFAULT_ADAPTER_NAME=NVIDIA`) with GPU disk shader caches disabled (`MESA_SHADER_CACHE_DISABLE=true`, `__GL_SHADER_DISK_CACHE=0`) so Baseline C++ and Rust compile every shader symmetrically from a cold cache.

| Benchmark | What It Measures | Baseline C++ | Rust Rewrite (`7B`) | Wall Delta | Peak RSS (Base → Rust) |
|---|---|---:|---:|---:|---:|
| **Ganesh OpenGL (`gl`) [HW GPU]** | Renders all 1,068 Ganesh OpenGL GPU golden masters on the RTX 4050 (cold shader cache, 1 run) | `322.63s` | **`321.79s`** | **`-0.3%` (faster)** | `597 → 601 MB` (`+0.7%`) |
| **Ganesh OpenGL ES (`gles`) [HW GPU]** | Renders all 1,067 Ganesh OpenGL ES GPU golden masters on the RTX 4050 (cold shader cache, 1 run) | `304.92s` | **`300.89s`** | **`-1.3%` (`-4.03s` faster)** | `597 → 601 MB` (`+0.7%`) |

> **Hardware Vulkan & Metal notes:**
> - **Vulkan on WSL2:** Ubuntu 22.04's Mesa packages do not ship the Dozen (`dzn_icd*.json`) Vulkan-over-D3D12 ICD, so hardware `vk`/`grvk` is skipped on WSL2 and runs automatically via `bench_ab --hw-gpu` on native Linux hosts with a hardware Vulkan ICD.
> - **Apple Silicon Metal:** Live hardware Metal (`mtl` + `grmtl`, `168/168` GMs + `89` macOS tests) is verified on real **Apple M1** hardware via GitHub Actions ([`macos-verify.yml`](.github/workflows/macos-verify.yml)).

#### Software GPU Drivers — WSL2 Mesa `llvmpipe` / `swrast` (CPU-Emulated GPU)

> **Methodology:** Executed via `bench_ab --profile full --exec` under headless Mesa software drivers (`LP_NUM_THREADS=1`, Lavapipe `lvp_icd`, `LIBGL_ALWAYS_SOFTWARE=1`, `EGL_PLATFORM=surfaceless`). Ganesh `mock` isolates pure Skia CPU-side GPU command recording with zero driver/rasterizer overhead.

| Benchmark | What It Measures | Baseline C++ | Rust Rewrite (`7B`) | Wall Delta | Peak RSS (Base → Rust) |
|---|---|---:|---:|---:|---:|
| **Ganesh Mock (`mock`)** | Pure CPU-side Ganesh command/op recording across 1,043 GMs (zero GPU driver work, median of 3) | `6.71s` | **`5.19s`** | **`-22.6%` (`1.29×` faster)** | `157 → 163 MB` (`+3.8%`) |
| **Ganesh OpenGL (`gl`) [SW]** | Renders all 1,068 Ganesh OpenGL GMs via Mesa `swrast` (1 run) | `59.67s` | **`55.50s`** | **`-7.0%` (faster)** | `553 → 555 MB` (`+0.4%`) |
| **Ganesh Vulkan (`vk`) [SW]** | Renders all 1,067 Ganesh Vulkan GMs via Mesa Lavapipe `llvmpipe` (1 run) | `190.48s` | **`185.43s`** | **`-2.7%` (faster)** | `866 → 897 MB` (`+3.6%`) |
| **Ganesh OpenGL ES (`gles`) [SW]** | Renders all 1,067 Ganesh OpenGL ES GMs via Mesa `swrast` (1 run) | `65.81s` | **`64.44s`** | **`-2.1%` (faster)** | `559 → 556 MB` (**`-0.5%`**) |
| **Graphite Vulkan (`grvk`) [SW]** | Renders all 1,028 Graphite Vulkan GMs across 6 shards via Lavapipe (`sum`: `2,306.68s → 2,329.80s`) | `394.86s` | `398.42s` | `+0.9%` | `1,175 → 1,162 MB` (**`-1.1%`**) |
| **Graphite GPU Tests [SW]** | Runs all 552 Graphite GPU unit tests across 4 shards via Lavapipe (`sum`: `222.92s → 234.33s`) | `66.93s` | `71.98s` | `+7.6%` *(targeted in `7C`)* | `767 → 764 MB` (**`-0.4%`**) |

---

## 3. Build Time & Binary / Archive Size (`phase7b-complete`)

Reproduce:
```bash
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile full --clean-libskia --incr
```

| Metric | What It Measures | Baseline C++ | Rust Rewrite (`7B`) | Delta vs. Baseline |
|---|---|---:|---:|---:|
| **Clean `libskia.a` `[full]`** | Full clean build of Skia core + Ganesh (Vk/GL/EGL) + Graphite (Vk) + PDF/SVG (no Dawn) | `424.30s` | **`160.58s`** | **`-62.2%` (`2.64×` faster)** |
| **Clean `libskia.a` `[cpu]`** | Clean build of CPU-only Skia core (`skia_use_gl=false`) | `296.61s` | **`185.96s`** | **`-37.3%` (`1.59×` faster)** |
| **Standalone Clean Rust** | Clean `cargo build --release -p skia-rs-ffi` (Linux features, 107-crate workspace) | N/A | **`28.99s`** | — |
| **Incremental `dm` (`.cpp` bridge)** | Touch 1 bridge `.cpp` + rebuild/link `dm` (`ld.gold --threads --icf=safe`) | — | **`16.22s`** | `3.68×` faster vs `6B` (`59.72s`) |
| **Incremental `dm` (leaf / root `.rs`)** | Touch leaf or root Rust crate + ThinLTO + link `dm` | — | **`32.37s` / `39.59s`** | `-29.2%` / `-24.7%` vs `6B` |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | Combined static library archive size on disk (`521.77` + `32.70 MB`) | `1,448.11 MB` | **`554.47 MB`** | **`-61.7%` (`-893.64 MB`)** |
| **`libskia.a` + 11 Modules `[full]`** | Full core + all 11 Phase 5 module archives (`libskottie`, `libsvg`, `libskparagraph`, etc.) | `2,765.05 MB` | **`1,175.63 MB`** | **`-57.5%` (`-1,589.42 MB`)** |
| **`dm` (unstripped) `[full]` / `[cpu]`** | Full test binary with debug symbols | `1,004.25` / `862.45 MB` | **`666.62` / `598.20 MB`** | **`-33.6%` / `-30.6%`** |
| **`dm` (stripped) `[full]` / `[cpu]`** | Production-stripped test executable (`gn/skia_rs_ffi.ver` + `.eh_frame` strip + ICF) | `45.91` / `41.45 MB` | **`47.69` / `43.15 MB`** | **`+3.9%` / `+4.1%`** *(GPU crates gated in `7C.9`)* |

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
| **`phase7b-complete`** *(Zero Regressions)*\* | **`1,425`** | **`160.58s`** | **`-62.2%`** | **`554.47 MB`** | **`-61.7%`** | [Plan](docs/phase7-perf.md) · [Benchmarks](docs/phase7-benchmarks.md) |

*\*Rows marked with `*` were measured with paired back-to-back same-session `Baseline C++` runs via `tools/bench_ab`; deltas are strictly apples-to-apples regardless of host thermal state.*
