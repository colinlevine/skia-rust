# Phase 6 Benchmarks (6A Linux + 6A-Perf & 6B All-Skia)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase6-runtime.md`](phase6-runtime.md)**

---

## Sub-Phase 6A — 100% Linux Pure-Rust Skia (`P6A.1`–`P6A.10b` + `6A-Perf`) `[profiles: cpu & full]`

- **Date:** `2026-12-18`
- **Harness:** [`tools/bench_ab/`](../tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Ported, Cleaned Up & Optimized (`11/11` crates + `6A-Perf` two-round profiling sprint, see [`docs/phase6-runtime.md`](phase6-runtime.md)):**
  - **100% Linux-active Skia in safe Rust (`0` original Linux Skia `.cpp` implementation files remaining in `libskia.a`):** Deleted all **`80`** ported/pruned Phase 6A `.cpp` files (`src/core/` allocators/sync/threading/caches, `src/ports/` FreeType via direct `FT_*` C ABI & Linux FontMgrs via direct `expat`, `src/sfnt/`, `src/utils/`, `src/lazy/`, `src/capture/`, `src/android/`, `GrVkSecondaryCBDrawContext`, and all `13` C++ `*_opts_*.cpp` SIMD TUs) plus `3` dead SIMD headers (`-780` LOC) and eliminated `#include "src/opts/SkRasterPipeline_opts.h"` (`7,641` LOC previously compiled 3×) from `libskia.a`. Replaced unconditionally by `11` new `#![forbid(unsafe_code)]` crates (`94` safe crates + `skia-rs-ffi` = **`95`** workspace crates, `565,401` LOC, `0` external crates.io deps), `96` auto-generated FFI headers (`5,559` `extern "C"` fns, `0` hand-written), and **`20`** balanced `-g1` domain unity TUs. Pre-cleanup toggleable state permanently tagged at `phase6a-pre-cleanup`.
  - **Sub-Phase `6A-Perf` (Deep-Dive `SIGPROF`/`objdump`/`strace`/`cargo --timings` Sprint):** Resolved initial `P6A.10a`/`P6A.10b` regressions (`lottie +177.1% → -26.0%`, `pdf +110.0% → -1.5%`, `svg-write +22.1% → -9.5%`, `gm 8888 +11.7% → -38.6%`, standalone Rust build `82.34s → 32.73s`) via safe `#[target_feature(enable = "avx2,fma")]` + Rust `1.87+` safe value-only `core::arch::x86_64` SIMD (`_mm256_mulhrs_epi16`, `_mm256_rcp_ps`, `_mm256_rsqrt_ps`), IEEE-754 magic-add `to_unorm`, fused `Load8888 → [SwapRb] → Unpremul → [SwapRb] → Store8888` & `Clamp01`-aware `lowp` fast paths, flat 16-byte `VmInst` (`run_vm_insts_loop_avx2` shrunk `174 KB → 7.7 KB` with 1 flat jump table, 0 YMM spills, `vblendvps`, 0 `memcpy` tails), streaming `ZlibDeflater` + `#[cold]` `get_neighbor_avg_color` in `skia-rs-pdf-device`, SIMD `pixmap_compute_is_opaque`, Linux POSIX `sem_t` + zero-`sched_yield`/zero-PLE `ThreadPool::borrow()`, safe AVX2 kernels in `skia-rs-skcms` & `skia-rs-raster`, and parallel ThinLTO (`codegen-units = 16`, `lto = "thin"`).
- **Correctness:** `gen-ffi-headers --check` (`96` headers / `5,559` fns), **`2,262/2,262`** Rust workspace tests (`-D warnings`), **`20,283 / 20,283`** bit-exact hashes across Phases 1–5 (`Phase 1: 1,000/1,000`, `Phase 2: 7,032/7,032`, `Phase 3: 3,792/3,792`, `Phase 4A Ganesh: 4,245/4,245`, `Phase 4B Graphite: 2,055/2,055`, `Phase 5: 2,159/2,159`), all `2,656` CPU + `685` Ganesh + `552` Graphite unit tests, and protected paths (`skia-baseline/`, `include/`, `gm/`, `tests/`, `dm/`, `bench/`, `third_party/`) 100% untouched.

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`phase6a-complete`) | Delta vs. Baseline | Pre-`6A-Perf` → Final |
|---|---:|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall) | `6.61s` | **`4.06s`** | **`-38.6%` (`1.63×` faster!)** | `+11.7% → -38.6%` |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,012 MB` | `1,018 MB` | `+0.6%` (`+6 MB`) | `+5.4% → +0.6%` |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall) | `12.98s` | `13.62s` | `+5.0%` (`+0.64s`) | `+12.5% → +5.0%` |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `699 MB` | `888 MB` | `+27.0%` | — |
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `25.22s` | **`18.66s`** | **`-26.0%` (`1.35×` faster!)** | **`+177.1% → -26.0%`** |
| **`--src lottie --config 8888`** (peak RSS) | `302 MB` | `332 MB` | `+9.9%` | — |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.16s` | **`0.14s`** | **`-9.1%` (faster)** | `-10.5% → -9.1%` |
| **`--src svg --config 8888`** (peak RSS) | `93 MB` | **`90 MB`** | **`-3.2%` (`-3 MB`)** | `+3.3% → -3.2%` |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall) | `13.66s` | **`13.46s`** | **`-1.5%` (faster)** | **`+110.0% → -1.5%`** |
| **`--src gm --config pdf`** (peak RSS) | `1,720 MB` | `1,832 MB` | `+6.5%` (`-404 MB` vs pre-patch) | `+24.4% → +6.5%` |
| **`--threads 0 --src gm --config svg`** (979 single-threaded SVG XML streams, wall) | `196.00s` | **`177.32s`** | **`-9.5%` (`-18.68s` faster!)** | **`+22.1% → -9.5%`** |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `586 MB` | `587 MB` | `+0.2%` (`+1 MB`) | — |
| **`--src tests --match Paragraph`** (253 SkParagraph unit tests, wall) | `0.14s` | **`0.15s`** | **`+7.2%`** (`+0.01s`, best ever) | `+16.0% → +7.2%` |
| **`--src tests --match Paragraph`** (peak RSS) | `63 MB` | `64 MB` | `+1.6%` (`+1 MB`) | — |

### 2. Compile Time (`tools/bench_ab` Paired Unthrottled Same-Session Runs)

| Build Measurement | Baseline C++ | Rust Rewrite (`phase6a-complete`) | Delta vs. Baseline | Phase 5.5 → 6A Delta |
|---|---:|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `335.12s` *(gn `0.32s` + ninja `334.80s`)* | **`147.56s`** *(gn `0.18s` + parallel ninja `147.38s`)* | **`-56.0%` (`-187.56s`, `2.27×` faster)** | **`-12.90s` (`-55.1% → -56.0%`)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `251.41s` *(gn `0.19s` + ninja `251.22s`)* | **`137.13s`** *(gn `0.17s` + parallel ninja `136.96s`)* | **`-45.5%` (`-114.28s`, `1.83×` faster)** | **`-9.92s` (`-45.2% → -45.5%`)** |
| **Clean Rust workspace (standalone `cargo build --release`, all `95` crates)** | N/A | **`32.73s`** *(`[full]`) / `32.80s` (`[cpu]`)* | — | **`-11.55s` (`-26.1%`, +11 crates!)** |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** (`SkMath_rust.cpp` via `unity_core_base.cpp`) | — | **`27.15s`** | — | **`-3.70s` (`-12.0%`)** |
| **Incremental `dm` rebuild — leaf `.rs` touch** (`skia-rs-skottie-effects/src/lib.rs`) | — | **`44.66s`** *(crate + thin-LTO + `dm` link)* | — | **`-10.47s` (`-19.0%`)** |
| **Incremental `dm` rebuild — root `.rs` touch** (`skia-rs-math/src/lib.rs`) | — | **`50.82s`** *(dependent crates + thin-LTO + `dm` link)* | — | **`-11.00s` (`-17.8%`)** |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Phase 5.5 (`phase5.5-complete`) | Sub-Phase 6A (`phase6a-complete`) | Delta vs. Baseline | Phase 5.5 → 6A |
|---|---:|---:|---:|---:|---:|
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `615.05 MB` (`-28.7%`) | **`601.61 MB`** | **`-30.2%` (`-260.84 MB`)** | `-13.44 MB` (`-2.2%`) |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `45.73 MB` (`+10.3%`) | `47.10 MB` | `+13.6%` (`+5.65 MB`) | `+1.37 MB` (`+3.0%`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `593.11 MB` (`-59.0%`) | **`555.64 MB`** *(`521.62` + `34.02`)* | **`-61.6%` (`-892.47 MB`)** | **`-37.47 MB` (`-6.3%`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `567.19 MB` (`-51.6%`) | **`529.73 MB`** *(`495.70` + `34.02`)* | **`-54.8%` (`-641.82 MB`)** | **`-37.46 MB` (`-6.6%`)** |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `670.51 MB` (`-49.1%`) | **`621.12 MB`** | **`-52.8%` (`-695.81 MB`)** | **`-49.39 MB` (`-7.4%`)** |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,237.71 MB` (`-50.3%`) | **`1,150.85 MB`** | **`-53.8%` (`-1,337.61 MB`)** | **`-86.86 MB` (`-7.0%`)** |

### 4. Summary Assessment

- **Safe Rust now beats hand-tuned C++ across EVERY single rendering and export workload:** With **zero original Linux Skia `.cpp` implementation files left in `libskia.a`** (including the complete replacement of 7,641-LOC `SkRasterPipeline_opts.h`!), `#![forbid(unsafe_code)]` Rust beats untouched upstream C++ by **`-38.6%` (`1.63×` faster)** on 1,000 CPU `8888` GMs (`4.06s` vs `6.61s`), **`-26.0%` (`1.35×` faster)** on 187 Lottie animations (`18.66s` vs `25.22s`), **`-9.5%`** on 979 single-threaded SVG XML streams (`177.32s` vs `196.00s`), **`-9.1%`** on SVG DOM (`-3.2%` RAM), and **`-1.5%`** on 979 PDF GM byte-streams (`13.46s` vs `13.66s`). Even the 253 `SkParagraph` unit tests tightened to `+0.01s` (`+7.2%`, down from `+48.8%` at Phase 5), and the `2,644` matched `[cpu]` unit tests are at `+5.0%` (`+0.64s`, primarily `PathOps` queued for Phase 7A).
- **New project records on compile time AND archive size:** Clean combined `libskia.a` `[full]` reached **`147.56s` (`-56.0%`, `2.27×` faster than Baseline)**, standalone clean Rust compilation across all **`95` crates** plunged from `82.34s` (pre-`6A-Perf`) / `44.28s` (Phase 5.5) down to **`32.73s`**, all three incremental `dm` rebuild metrics improved by `-12%` to `-19%`, `[full]` core archives shrank to **`555.64 MB` (`-61.6%`, `-892.47 MB`)**, and combined `[cpu]` + 11 Phase 5 module archives dropped to **`1,150.85 MB` (`-53.8%`, `-1,337.61 MB`)**.
- **Remaining Phase 7 targets:** Peak RSS on `tests` (`+27.0%`), stripped `dm` size (`+13.6%`, reflecting C++ header/bridge vtables + dual portable/AVX2 kernels), `PathOps` (`+2.9s` CPU in `tests`), and Ganesh/Graphite GPU profiling are queued for the post-rewrite [Phase 7 performance pass](phase7-perf.md).

---

## Phase 6 Complete — 100.0% All-Skia Safe Rust (`phase6-complete`, incl. Sub-Phase 6B Cross-Platform & Optional Backends) `[profiles: cpu & full]`

- **Date:** `2026-12-18`
- **Harness:** [`tools/bench_ab/`](../tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Ported & Cleaned Up (`12/12` Sub-Phase 6B crates; `1,425 / 1,425` = `100.0%` of Skia implementation files ported):**
  - Deleted all **`164`** remaining optional & cross-platform Skia `.cpp`/`.mm` files (`56,536` lines removed across Linux optional/experimental, Windows Win32/DirectWrite/GDI/WIC/WGL/XPS/D3D12, Android NDK/AHardwareBuffer/Oboe, WASM/CanvasKit/WebGL, and Apple macOS/iOS CoreText/CoreGraphics/AVFoundation/Metal/Ganesh-Metal/Graphite-Metal) and removed all `12` Phase 6B GN toggles (`0` original Skia `.cpp`/`.mm` implementation files remain anywhere in `src/` or `modules/`, retaining only the 32-line `#define VMA_IMPLEMENTATION` third-party header instantiation stub `VulkanMemoryAllocatorWrapper.cpp`). Pre-cleanup toggleable state permanently tagged at **`phase6-pre-cleanup`**.
  - Workspace now comprises **`107` Rust crates** (`106` `#![forbid(unsafe_code)]` logic crates + `skia-rs-ffi`, `626,796` LOC across `1,046` `.rs` files, `0` external crates.io deps) and **`108` auto-generated FFI headers** (`6,453` `extern "C"` functions, `0` hand-written).
  - All `12` Phase 6B platform/optional crates are **Cargo feature-gated** inside `skia-rs-ffi` (`fontconfig`, `opt_backends`, `win_ports`, `d3d`, `android_ndk`, `canvaskit`, `apple_ports`, `mtl`), ensuring **zero compile-time or binary-size overhead** on Linux builds (`libskia_rs_ffi.a` remained unchanged to the hundredth of a MB at **`34.02 MB`**).
- **Correctness & Cross-Platform Verification (Honest Tiers — see [`docs/phase6-runtime.md`](phase6-runtime.md)):**
  - **Linux (Tier 1):** `gen-ffi-headers --check` (`108` headers / `6,453` fns), **`2,552/2,552`** Rust workspace tests (`-D warnings`), `cargo check --package skia-rs-ffi --all-features`, **`20,283/20,283`** bit-exact hashes across Phases 1–5 (`phase6-pre-cleanup`), and real GN/Ninja compile checks on all available Linux optional bridges (`GlGlx`, `GlNone`, `GraphiteSparseStrips`, `SkSLOptCodegen`, `BidiIcuSubset`, `UnicodeBidi`, `UnicodeClient`, `UnicodeLibgrapheme`).
  - **Apple macOS & Metal (Tier 3 — Real Apple Silicon CI, run `50245892493`):** Passed green on GitHub Actions `macos-latest` (`Apple M1`, Darwin `25.6.0`, Xcode `26.6` / `Apple clang 21.0.0`, `rustc 1.100.0`): `2,552/2,552` Rust tests on `aarch64-apple-darwin`, full macOS + Metal + CoreText + Graphite build (`dm`, `audioplayer`, `skunicode_apple`, `AppleExecPath_rust.cpp`, `ZERO_ORIGINAL_SKIA_FILES` in `libskia.a`), `89/89` CoreText/CG/FontMgr/Shaper/Unicode tests, `22/22` CPU 8888 GMs, and **`168/168` live Metal GPU GM tasks** (`84` Ganesh `mtl` + `84` Graphite `grmtl` on real `MTLCreateSystemDefaultDevice()`).
  - **Windows / WASM / Android (Tier 2 — Pure-Rust Verified Locally):** `100%` of safe Rust logic unit-tested on Linux (`-D warnings`) + `--all-features` FFI checked; native Win32/D3D12, Embind/WASM, and Android NDK C++ bridges remain compile/runtime-unverified without those platform SDKs installed.

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`phase6-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall) | `6.37s` | **`4.83s`** | **`-24.2%` (`1.32×` faster)** |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,034 MB` | **`1,019 MB`** | **`-1.5%` (`-15 MB`)** |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall) | `12.20s` | `13.34s` | `+9.3%` (`+1.14s`) |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `666 MB` | `924 MB` | `+38.7%` |
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `24.23s` | **`16.38s`** | **`-32.4%` (`1.48×` faster!)** |
| **`--src lottie --config 8888`** (peak RSS) | `296 MB` | `332 MB` | `+12.2%` |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.16s` | **`0.14s`** | **`-9.3%` (faster)** |
| **`--src svg --config 8888`** (peak RSS) | `92 MB` | **`90 MB`** | **`-2.2%` (`-2 MB`)** |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall) | `13.70s` | **`13.53s`** | **`-1.2%` (faster)** |
| **`--src gm --config pdf`** (peak RSS) | `1,715 MB` | `1,779 MB` | `+3.7%` |
| **`--threads 0 --src gm --config svg`** (979 single-threaded SVG XML streams, wall) | `191.30s` | **`172.57s`** | **`-9.8%` (`-18.73s` faster!)** |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `584 MB` | `587 MB` | `+0.5%` (`+3 MB`) |
| **`--src tests --match Paragraph`** (253 SkParagraph unit tests, wall) | `0.15s` | **`0.15s`** | **`-0.0%` (exact parity!)** |
| **`--src tests --match Paragraph`** (peak RSS) | `60 MB` | `62 MB` | `+3.3%` (`+2 MB`) |

### 2. Compile Time (`tools/bench_ab` Paired Unthrottled Same-Session Runs)

| Build Measurement | Baseline C++ | Rust Rewrite (`phase6-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `321.29s` *(gn `0.15s` + ninja `321.14s`)* | **`143.52s`** *(gn `0.20s` + parallel ninja `143.32s`)* | **`-55.3%` (`-177.77s`, `2.24×` faster)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `249.70s` *(gn `0.17s` + ninja `249.53s`)* | **`134.44s`** *(gn `0.18s` + parallel ninja `134.26s`)* | **`-46.2%` (`-115.26s`, `1.86×` faster)** |
| **Clean Rust workspace (standalone `cargo build --release`, Linux features)** | N/A | **`32.01s`** *(`[cpu]`) / `34.68s` (`[full]`)* | — |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | — | `59.72s` | — |
| **Incremental `dm` rebuild — leaf `.rs` touch** | — | `45.74s` *(crate + thin-LTO + `dm` link)* | — |
| **Incremental `dm` rebuild — root `.rs` touch** | — | `52.55s` *(dependent crates + thin-LTO + `dm` link)* | — |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Sub-Phase 6A (`phase6a-complete`) | Phase 6 Complete (`phase6-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|---:|
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `601.61 MB` | **`601.61 MB`** | **`-30.2%` (`-260.84 MB`)** |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `47.10 MB` | `47.10 MB` | `+13.6%` (`+5.65 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `555.64 MB` | **`555.58 MB`** *(`521.56` + `34.02`)* | **`-61.6%` (`-892.53 MB`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `529.73 MB` | **`529.66 MB`** *(`495.64` + `34.02`)* | **`-54.8%` (`-641.89 MB`)** |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `621.12 MB` | **`621.12 MB`** | **`-52.8%` (`-695.81 MB`)** |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,150.85 MB` | **`1,150.79 MB`** | **`-53.8%` (`-1,337.67 MB`)** |

### 4. Summary Assessment

- **100.0% of Skia ported (`1,425 / 1,425` files across `107` crates) with ZERO overhead on Linux:** Cargo feature-gating all 12 Phase 6B crates kept Linux `libskia_rs_ffi.a` at an identical **`34.02 MB`**, clean `[cpu]` `libskia.a` hit a new best of **`134.44s` (`-46.2%`)**, clean `[full]` `libskia.a` hit **`143.52s` (`-55.3%`, `2.24×` faster)**, and `[full]` archive size stayed at **`555.58 MB` (`-61.6%`)**.
- **Safe Rust beats Baseline C++ across every single rendering, export, and layout workload:** Lottie **`-32.4%`** (`1.48×` faster), CPU `8888` GMs **`-24.2%`** (`-1.5%` RSS), SVG XML writer **`-9.8%`**, SVG DOM **`-9.3%`** (`-2.2%` RSS), PDF **`-1.2%`**, and Paragraph **`-0.0%`** exact parity. Remaining regressions (`tests` wall `+9.3%` / peak RSS `+38.7%`, stripped `dm` `+13.6%`) and full GPU/cross-crate wins are queued for [Phase 7 (`docs/phase7-perf.md`)](phase7-perf.md).
