# skia-rust

A safe Rust (`#![forbid(unsafe_code)]`, zero external `crates.io` dependencies) rewrite of Google's [Skia](https://skia.org/) 2D graphics library — **100% of Skia's `1,425` implementation files (`515.5K` LOC)** rewritten behind Skia's unchanged C++ public headers, validated **bit-for-bit (`20,283 / 20,283` MD5 hashes)** against an untouched upstream C++ Skia baseline and its own test suite.

> [!IMPORTANT]
> This is an experimental rewrite designed to test the limits of AI coding agents and should not be used in a production environment without thorough security testing. While I was thoroughly involved in the planning process and have verified the project's functionality through upstream Skia's test suite and bit-exact parity checks, the code itself has not undergone an independent security audit and may still contain minor bugs.

---

## Codebase Makeup: Before vs. After

![Skia Rust Rewrite — Codebase Makeup: Before vs. After](docs/images/codebase-makeup.png)

Every single Skia implementation file (`src/` + `modules/` library sources) has been removed and replaced by safe Rust — leaving **`0` lines of original Skia C++ algorithms** (retaining only a 32-line `#define VMA_IMPLEMENTATION` macro wrapper for third-party VulkanMemoryAllocator):

| Codebase Layer | Before (`skia-baseline/`) | After (`skia-rewrite/`) | Role |
|---|---:|---:|---|
| **Original Skia Library C++/Obj-C++** (`src/` + `modules/` impl) | `1,425` files · **`515,541` LOC** | **`0` files · `0` LOC** *(+1 32-line VMA wrapper)* | Replaced 100% by Rust |
| **Safe Rust Core** (`106` crates, `#![forbid(unsafe_code)]`, `0` external deps) | `0` | **`948` files · `523,600` LOC** | **100% of Skia's algorithms** (`78.5%` of all Rust) |
| **Unsafe FFI Rust Gate** (`1` crate: `skia-rs-ffi`) | `0` | **`110` files · `143,064` LOC** | Only Rust crate allowed `unsafe`; `6,489` `extern "C"` fns (`21.5%` of Rust) |
| **Thin C++/Obj-C++ ABI Bridges** (`src/rust_bridge/`, `20` `-g1` unity TUs) | `0` | **`320` files · `234,631` LOC** *(+`108` auto-gen `.h`: `35.4K`)* | Pure C++ ABI glue — zero graphics/codec/shader algorithms |
| **Unchanged C++ Headers** (`include/` + internal `.h`) | `1,740` files · `254,324` LOC | `1,717` files · `250,116` LOC *(`include/`: `55.5K` identical)* | Preserves 100% drop-in C++ source compatibility |
| **Untouched Upstream Tests & GMs** (`tests/`, `gm/`, `dm/`, `bench/`, `modules/*/tests`) | `1,233` files · `409,596` LOC | `1,233` files · **`409,596` LOC** *(100% identical)* | Proves drop-in parity, bit-exactness, and fair A/B speed |

### Why Does C++ Still Exist in the Rewrite?

If you inspect GitHub's language bar or browse `skia-rewrite/`, you will still see substantial C++ code. That is **100% intentional**, and none of it is Skia's graphics implementation:

1. **Untouched upstream test suite (`409.6K` LOC — unchanged):** `tests/`, `gm/`, `dm/`, `bench/`, and `modules/*/tests/` remain byte-for-byte identical to `skia-baseline/`. Keeping Skia's own C++ test harness unmodified lets us run all `3,893` Skia C++ unit tests and `20,283` golden-master MD5 checks directly against our Rust library to prove exact parity and apples-to-apples performance.
2. **Unchanged public & internal headers (`250.1K` LOC — `include/` identical):** Existing C++ embedders and Skia's `dm`/`viewer` tools compile against the exact same `SkCanvas`, `SkPath`, `SkPaint`, `GrDirectContext`, and Graphite headers with zero API changes.
3. **Thin C++ ABI bridge shims (`234.6K` LOC across `320` files, compiled as `20` unity TUs):** Rust cannot directly implement C++ classes, templates, virtual dispatch tables, or `sk_sp<T>` smart pointers. The bridge files implement those C++ ABI surfaces, unpack arguments into plain C structs, call into Rust's `extern "C"` interface, and forward native OS/GPU C API calls (Vulkan, OpenGL/EGL, Metal, CoreText). **No graphics, codec, SkSL, PDF, SVG, or GPU algorithms live in these shims.**

---

## Architecture: Safe Rust vs. `unsafe` FFI & Thin C++ Bridges

![How a C++ call reaches safe Rust](docs/images/architecture.png)

The workspace enforces a strict three-tier boundary so compiler-checked memory safety covers every algorithm in Skia:

- **106 Safe Rust Crates (`523,600` LOC — `#![forbid(unsafe_code)]`, `0` external deps):** Every Skia subsystem (CPU raster & safe AVX2/AVX-512/NEON SIMD, codecs, 6-backend SkSL compiler, Ganesh & Graphite GPU backends, PDF, SVG, SkParagraph, SkSG, Skottie/Lottie, core runtime) is compiled with `#![forbid(unsafe_code)]`. No `unsafe` block can exist anywhere in these `106` crates, and pure-Rust callers using them directly need zero lines of C++ or `unsafe`.
- **1 Narrow `unsafe` FFI Crate (`skia-rs-ffi`, `143,064` LOC):** The *only* Rust crate in the repository permitted to contain `unsafe`. Its sole job is converting raw C pointers, lengths, and opaque handles from `6,489` `extern "C"` functions into safe Rust slices, references, and typed handles before calling into the `106` safe crates.
- **Auto-Generated FFI Headers (`tools/gen_ffi_headers/`):** All `108` C++20 FFI headers (`35,427` LOC in `skia-rewrite/src/rust_bridge/gen/`) are machine-generated directly from `skia-rs-ffi/src/*.rs` and verified via `--check` (`0` hand-written FFI declarations).

---

## Parity & Benchmark Highlights (`phase7-complete`)

Every benchmark below is measured programmatically via [`tools/bench_ab/`](tools/bench_ab/) against untouched `skia-baseline/` (`67badb8884`). See **[`BENCHMARKS.md`](BENCHMARKS.md)** for complete tables, peak RSS, and exact reproduce commands.

| Category / Workload | Baseline C++ | Rust Rewrite (`7C`) | Delta vs. Baseline |
|---|---:|---:|---:|
| **Upstream Skia GMs & Tests (Linux Full Gate)** | `20,283 / 20,283` GMs + `3,893` tests | **`20,283 / 20,283`** exact + **`3,893`** tests | **`100.0%` bit-exact** |
| **Clean `libskia.a` Build `[full]` / `[cpu]`** | `326.04s` / `282.67s` | **`138.18s` / `134.00s`** | **`-57.6%` / `-52.6%` (`2.36×` / `2.11×`)** |
| **Static Archive Size `[full]`** (`libskia.a` + `libskia_rs_ffi.a`) | `1,448.11 MB` | **`538.19 MB`** (`503.23` + `34.96 MB`) | **`-62.8%` (`-909.92 MB`)** |
| **Stripped `dm` Executable `[full]` / `[cpu]`** | `45.91` / `41.45 MB` | **`45.00` / `41.31 MB`** | **`-2.0%` / `-0.3%` (smaller than C++!)** |
| **Lottie `8888`** (187 animations, CPU) | `25.73s` | **`17.98s`** | **`-30.1%` (`1.43×` faster)** |
| **CPU `8888` GMs** (1,000 golden masters) | `6.85s` | **`5.16s`** (`-4.8%` RSS) | **`-24.7%` (`1.33×` faster)** |
| **Ganesh Mock (`mock`)** (1,043 GMs, pure CPU GPU-recording) | `7.18s` | **`5.82s`** | **`-18.9%` (`1.23×` faster)** |
| **SVG XML Writer** (979 GMs, `--threads 0`) | `201.03s` | **`180.10s`** | **`-10.4%` (`-20.93s` faster)** |
| **SVG DOM Render** (14 SVG scenes) | `0.17s` | **`0.15s`** (`-1.1%` RSS) | **`-10.3%` (faster)** |
| **PDF Document Export** (979 PDFs) | `14.21s` | **`13.43s`** (**`-23.9%` / `-417 MB` RSS**) | **`-5.5%` (faster)** |
| **Graphite GPU Unit Tests [SW Lavapipe]** (552 tests) | `160.95s` | **`153.65s`** | **`-4.5%` (faster)** |
| **Paragraph Layout** (253 rich-text tests) | `0.16s` | **`0.16s`** | **`-4.1%` (faster)** |
| **Ganesh GLES / Vk / GL [SW]** (1,067–1,068 GMs) | `67.97s` / `220.89s` / `61.45s` | **`65.84s` / `216.03s` / `60.20s`** | **`-3.1%` / `-2.2%` / `-2.0%`** |
| **Graphite Vulkan (`grvk`) [SW Lavapipe]** (1,028 GMs) | `1,094.76s` | **`1,086.65s`** | **`-0.7%` (faster)** |
| **Ganesh GLES / GL [Real HW: RTX 4050]** (1,067–1,068 GMs) | `278.48s` / `296.20s` | **`277.75s`** / `297.82s` *(cold shader cache)* | **`-0.3%` / `+0.5%` (parity)** |

> **Honest Cross-Platform Scope:** All five major platforms are now CI-verified on GitHub Actions with `ZERO_ORIGINAL_SKIA_FILES` in `libskia`: **Linux x86_64** ([`linux-verify.yml`](.github/workflows/linux-verify.yml), run `50702814260`: `11,025` bit-exact CI hashes + `2,656` C++ tests + `1,087` CPU GMs + `420` headless Mesa Ganesh/Graphite GPU GMs, and `20,283/20,283` bit-exact locally), **macOS Apple Silicon** ([`macos-verify.yml`](.github/workflows/macos-verify.yml), run `50633899744`: safe NEON + `89` macOS tests + `168/168` live Apple M1 Metal GMs), **Windows x64 MSVC** ([`windows-verify.yml`](.github/workflows/windows-verify.yml), run `50681183443`: `99` DirectWrite + `10` GDI tests + `40` CPU/XPS GMs + `84/84` live Direct3D 12 GMs), **WASM / CanvasKit** ([`wasm-verify.yml`](.github/workflows/wasm-verify.yml), run `50689081554`: Emscripten 4.0.7 `canvaskit.wasm` + live Node.js rendering/PathOps/gradient/PNG/font smoke test), and **Android NDK r27d ARM64** ([`android-verify.yml`](.github/workflows/android-verify.yml), run `50685301390`: full AArch64 `dm` [Ganesh GL/EGL + Vulkan + Graphite + NDK] + Oboe `audioplayer` cross-compiled & linked). On-device Android runtime, browser WebGL/WebGPU runtime, and iOS UIKit paths remain unverified without those runtimes (see [Verification Tiers](docs/phase6-runtime.md#verification-tiers--actual-final-results-strict-honesty-policy)).

---

## How It Was Ported

For the full porting methodology, architecture rules, and phase-by-phase roadmap, see **[`PORTING.md`](PORTING.md)**. Every subsystem followed the same loop:

1. **Unchanged C++ API & untouched baseline:** `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench,resources/sksl,third_party}` stay untouched so upstream Skia's own test suite validates every change.
2. **Safe Rust crates + auto-generated FFI boundary:** Each subsystem was rewritten in `#![forbid(unsafe_code)]` Rust with zero external `crates.io` dependencies, wired through `skia-rs-ffi` and thin C++ ABI shims.
3. **Bit-exact gate on every commit:** Every change must pass all `2,644` Rust unit tests (`-D warnings`), all `3,893` Skia C++ unit tests, and `20,283 / 20,283` bit-exact MD5 hashes via [`tools/verify_dm/`](tools/verify_dm/).
4. **Cleanup & paired A/B benchmarking:** Replaced `.cpp` files were deleted once verified, bridges were amalgamated into `-g1` unity TUs, and every phase was benchmarked against untouched `skia-baseline/` via [`tools/bench_ab/`](tools/bench_ab/).

---

## Repository Layout

- [`UPSTREAM.toml`](UPSTREAM.toml) — Pinned upstream Skia repo, branch, commit SHA (`67badb8884`), and date.
- [`BASELINE.toml`](BASELINE.toml) — Exact GN flags, `dm` flags, and host specs for baseline verification.
- [`rust-toolchain.toml`](rust-toolchain.toml) — Pinned Rust toolchain (`1.100.0`).
- [`.cargo/config.toml`](.cargo/config.toml) — Repo-root Cargo command aliases (`cargo setup`, `cargo verify`, `cargo bench-cpu`, `cargo bench-gpu`, `cargo bench-ab`, `cargo ffi-check`, `cargo test-rust`).
- [`PORTING.md`](PORTING.md) — Porting plan, architecture rules, and roadmap across all phases.
- [`BENCHMARKS.md`](BENCHMARKS.md) — Final-state benchmark & parity report (CPU, real hardware GPU, software GPU, build/size, verification commands).
- [`docs/`](docs/) — Per-phase plans (`phase1-cpu.md` … `phase7-perf.md`), paired historical benchmarks (`phase1-benchmarks.md` … `phase7-benchmarks.md`), diagrams (`docs/images/`), and [`upstream-rolls.md`](docs/upstream-rolls.md).
- [`baselines/`](baselines/) — Checked-in reference MD5 hash manifests generated from untouched `skia-baseline/` (codecs, SkSL, Ganesh/Graphite GPU, PDF/SVG/Lottie).
- [`tools/`](tools/) — Zero-dependency safe Rust tooling (+ C++ SkSL differential driver):
  - [`tools/build/`](tools/build/) — Idempotent fresh-clone bootstrap & build driver (`--with-baseline`, `--profile cpu|ganesh|full|full-dawn|macos|windows`, `--dry-run`).
  - [`tools/verify_dm/`](tools/verify_dm/) — Bit-exact parity & unit-test harness (`--all`) plus protected-path guardrails.
  - [`tools/verify_sksl/`](tools/verify_sksl/) — C++ differential SkSL shader compiler driver (`sksl_dump.cpp`, invoked by `verify_dm` across `962` shaders × 6 backends).
  - [`tools/bench_ab/`](tools/bench_ab/) — Paired Baseline vs. Rust A/B benchmark harness (`--profile cpu|ganesh|full|full-dawn`, `--exec`, `--modules-exec`, `--hw-gpu`, `--clean-libskia`, `--sizes`).
  - [`tools/gen_ffi_headers/`](tools/gen_ffi_headers/) — Generates and verifies (`--check`) all `108` C++20 FFI headers (`6,489` `extern "C"` fns).
- [`.github/workflows/`](.github/workflows/) — Manual-dispatch (`workflow_dispatch`) verification workflows across all 5 platforms: [`linux-verify.yml`](.github/workflows/linux-verify.yml), [`macos-verify.yml`](.github/workflows/macos-verify.yml), [`windows-verify.yml`](.github/workflows/windows-verify.yml), [`android-verify.yml`](.github/workflows/android-verify.yml), and [`wasm-verify.yml`](.github/workflows/wasm-verify.yml).
- [`skia-baseline/`](skia-baseline/) — Untouched pinned upstream C++ Skia checkout (strictly read-only).
- [`skia-rewrite/`](skia-rewrite/) — Active tree containing the 107-crate Rust workspace (`rust/crates/`), thin C++/Obj-C++ bridges (`src/rust_bridge/`), and unchanged upstream headers/tests.

---

## Building, Verifying & Benchmarking

> [!NOTE]
> Checked-in MD5 manifests in [`baselines/`](baselines/) were generated on Linux (Ubuntu 22.04, GCC 11, Mesa 23.2). Building and running tests (`cargo setup`, `cargo test-rust`, `dm`) works on any supported OS, and host-independent suites (image codecs, Lottie, SVG DOM) match [`baselines/`](baselines/) across Linux distros; for full bit-exact `cargo verify --all` on another OS, compiler (e.g., GCC 15+), font set, or Mesa version, regenerate local baselines from `skia-baseline/` via `cargo setup --with-baseline` and [`BASELINE.toml`](BASELINE.toml).

### Prerequisites (Linux Full CPU + GPU + Dawn)
- **Toolchain:** Rust (pinned automatically via [`rust-toolchain.toml`](rust-toolchain.toml), `1.100.0`), `clang`, `python3`, `git`.
- **OpenGL / EGL (Ganesh):** `sudo apt install libegl-dev libgles-dev`
- **Vulkan (Lavapipe software Vulkan 1.3):** `sudo apt install libvulkan1 mesa-vulkan-drivers` (bundled Vulkan headers & VMA live in `third_party/externals/`).
- **WebGPU / Dawn (optional, Graphite Dawn):** `sudo apt install cmake libx11-xcb-dev` (omit `skia_use_dawn=true` if you don't need Dawn).

### 1. Build
*(All `cargo setup` / `verify` / `bench-*` / `ffi-*` / `test-rust` aliases are defined in [`.cargo/config.toml`](.cargo/config.toml) and run from the repository root.)*

```bash
# One-command fresh-clone setup: bootstraps & builds both skia-baseline/ (CPU + dm.json)
# and skia-rewrite/ (full-dawn on Linux; Metal + Graphite on macOS)
cargo setup --with-baseline

# Build only the Rust rewrite (CPU + Ganesh + Graphite, zero CMake/Dawn required)
cargo setup --profile full

# Fast CPU-only Rust rewrite build
cargo setup --profile cpu
```
*(Pass `--dry-run` to preview every command without executing, `--target viewer` to build other targets, or `--help` for all options.)*

<details>
<summary>Manual GN / Ninja commands</summary>

**Untouched Baseline (one-time setup):**
```bash
cd skia-baseline
GIT_SYNC_DEPS_SKIP_EMSDK=1 python3 tools/git-sync-deps --deep
python3 bin/fetch-gn
python3 bin/fetch-ninja
./bin/gn gen out/Original --args='is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_use_gl=false'
./third_party/ninja/ninja -C out/Original dm
./out/Original/dm --src gm tests --nogpu --config 8888 --writePath out/dm
cd ..
```

**Rust Rewrite (`skia-rewrite/`):**
```bash
cd skia-rewrite
GIT_SYNC_DEPS_SKIP_EMSDK=1 python3 tools/git-sync-deps --deep
python3 bin/fetch-gn
python3 bin/fetch-ninja
./bin/gn gen out/Rust --args='is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true skia_use_dawn=true skia_use_gl=true skia_use_egl=true'
PATH="$PWD/third_party/ninja:$PATH" ./third_party/ninja/ninja -C out/Rust dm
cd ..
```

</details>

### 2. Verify Bit-Exact Parity & All Tests (`20,283 / 20,283`)
```bash
# Check auto-generated FFI headers (108 headers / 6,489 extern "C" fns)
cargo ffi-check

# Run all 2,644 Rust unit tests across all 107 crates with warnings denied
RUSTFLAGS="-D warnings" cargo test-rust

# Run the full bit-exact parity + Skia C++ unit-test gate (20,283 GMs + 3,893 tests)
cargo verify --all
```

### 3. Reproduce A/B Benchmarks (CPU, Software GPU & Real Hardware GPU)
```bash
# CPU rendering, PDF, SVG, Lottie, Paragraph, sizes & clean build
cargo bench-cpu

# Software GPU (vk, gl, gles, mock, grvk, Graphite tests) + Real Hardware GPU (add --gpu-adapter NVIDIA on WSL2)
cargo bench-gpu
```
*For the full list of profiles, flags, and options in `tools/bench_ab` and `tools/verify_dm`, see [`BENCHMARKS.md` §5 — CLI Reference](BENCHMARKS.md#5-benchmark--verification-cli-reference).*

> **Why software GPU (`llvmpipe`/`swrast`) is used:** Real GPUs have nondeterministic, vendor-specific rounding and rasterization, so software drivers make bit-for-bit MD5 parity checks 100% deterministic while real GPU speed is benchmarked separately on an RTX 4050 and Apple M1.

---

## License

This repository is licensed under the **BSD-3-Clause** license — see [`LICENSE`](LICENSE). Untouched upstream Google Skia sources (`skia-baseline/`, and headers, tests, GMs, benchmarks, and resources in `skia-rewrite/`) remain under Google's BSD-3-Clause license ([`skia-baseline/LICENSE`](skia-baseline/LICENSE), [`skia-rewrite/LICENSE`](skia-rewrite/LICENSE), and `modules/skcms/LICENSE`), and third-party dependencies under `third_party/` are governed by their own respective licenses (see `skia-baseline/third_party/README`).
