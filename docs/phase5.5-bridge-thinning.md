# Phase 5.5: C++ Bridge Thinning, Rust-Owned State & Build Optimization (`src/rust_bridge/`, `skia-rs-ffi`, `BUILD.gn`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** **Complete (`15/15` checkpoints — `P5.5.0`–`P5.5.14` done, verified `20,283/20,283`, benchmarked in [`BENCHMARKS.md`](../BENCHMARKS.md), tagged `phase5.5-complete`).**

---

## Why Phase 5.5 Exists (Baseline Forensics at `phase5-complete` / `3d3910a`)

A full forensic audit after Phase 5 (`1,181 / 1,427` files = `82.8%` ported across `83` safe Rust crates) revealed that **our FFI glue layer is currently larger than all 83 pure-Rust logic crates combined**:

| Metric | Baseline (`phase5-complete` / `3d3910a`) | Root Cause Identified | Achieved (`phase5.5-complete`) |
|---|---:|---|---:|
| **`src/rust_bridge/*_rust.cpp`** | **253 files / `293,890` LOC** (`66.7%` of replaced C++) | "Helper-call-out / `*Plan`-struct" pattern + preserved internal C++ class hierarchies + `46K` LOC of duplicated `extern "C"` / mirror structs | **`252` files (`skcms_rust.cpp` deleted) / `179,300` LOC (`-114,590` / `-39.0%`)**, `0` hand-written FFI `extern "C"` blocks, `210` core/GPU bridges amalgamated into **`18` unity TUs** + `20` dead internal `.h` pruned |
| **`skia-rs-ffi`** | **87 files / `103,417` LOC** (`5,272` FFI fns; `20.8%` of all Rust) | Every internal Rust↔Rust call bounced through C++ | **`98,092` LOC (`-5,325` LOC)** (`5,148` fns, auto-emitted to `85` C++20 headers) while absorbing direct C ABI for `skcms`, `ICU`, `HarfBuzz`, `zlib`, `expat`, `libwebp`, `wuffs`, `GL`, `Vulkan`, and `Dawn` |
| **Stripped `dm` `[cpu]`** | **`45.94 MB`** (`+10.8%` vs `41.45 MB` baseline) | Bridge `.text` + `766` private C++ test facades included by untouched `gm/`/`tests/` | **`45.73 MB`** (`+10.3%`, `-0.21 MB`); unstripped `dm` **`615.05 MB`** (**`-28.7%`** vs baseline, `-122.06 MB` vs P5) |
| **Clean `libskia.a` `[full]` compile time** | **`208.89s`** (`-43.3%` vs `368.69s` baseline) | `src/rust_bridge/` `52%` of C++ CPU-s; `public_deps` blocked `1,726` `.cpp` edges behind Cargo; `-g -gdwarf-4` overhead | **`160.46s`** (**`-55.1%` / `2.23×` faster** vs `357.01s` baseline; **`-48.43s`** vs P5; `[cpu]` **`147.05s`**, `-45.2%`) |
| **`libskia.a` `[full]` archive size** | **`1,025.82 MB`** (`1,001.43` + `24.40`, `-29.2%`) | `96.8%` DWARF debug info (`-g -gdwarf-4`) across `253` bridge TUs | **`593.11 MB`** (`568.33` + `24.78`, **`-59.0%`** vs baseline, **`-432.71 MB`** vs P5; `[cpu]` + 11 modules **`-50.3%`**) |
| **Runtime regressions (FFI marshaling)** | Paragraph `+48.8%` (`+0.08s`), CPU tests `+6.5%`, CPU 8888 `-15.1%` | Per-call `TArray`→`std::vector` marshaling + Rust→C++→Rust callbacks | **Paragraph `+19.7%` (`+0.05s`, 2.5× tighter)**, **CPU tests `+4.8%`**, **CPU 8888 `-17.7%`**, **SVG DOM `-8.6%`**, **SVG write `-3.4%`**, **Lottie `+0.3%`** |

---

## Architectural Decisions & Hard Constraints

1. **Zero Public Header (`include/`) Changes — NO Header-Only `include/` Wrappers:**
   - `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench,resources/sksl}` remain **100% byte-for-byte untouched**.
   - Live profiling proved putting `inline` `extern "C"` wrappers in `include/` would **increase** `dm` compile time (`+15–40s`) across `982` `gm/`/`tests/` TUs, leak `skia_rs_*` into the public ABI, yield ~0% runtime speedup (hot getters are already inline in `include/`; GCC 11.4.0 vs Rust LLVM 23.1.5 cannot cross-LTO), and leave >80% of stateful bridge bloat untouched.
   - Instead, we use **auto-generated shared internal FFI headers** (`src/rust_bridge/gen/skia_rs_*.h`, deleting `~30–35K` LOC of duplicated `extern "C"` declarations & mirror structs) + **opaque Rust handles (`pImpl`) inside private `src/**/*.h` / `modules/*/src/*.h` impls**.
2. **Zero `third_party/` Rewrites — Direct C ABI & C Function-Pointer Invocation From Rust:**
   - All `third_party/` libraries stay 100% untouched.
   - **C function-pointer tables (zero extra link deps):** `Vulkan` (`VulkanInterface::fFunctions`), `GL/EGL` (`GrGLInterface::fFunctions`), `ICU` (`SkICULib`), and `Dawn` (`webgpu.h` C API + `.Get()` handles) are passed once at init so Rust invokes `vkCmd*`, `glDraw*`, `ubidi_*`, and `wgpu*` directly — eliminating `*Plan`-struct C++ bridges.
   - **Pure C linkable libraries:** `zlib`, `expat`, `libwebp`, `harfbuzz` (`hb.h`/`hb-subset.h`), `wuffs` (and `freetype` in Phase 6) are called directly via `extern "C"` inside `skia-rs-ffi`, Cargo feature-gated from `gn/build_rust_skia.py` to match GN `skia_use_*` flags.
   - **`setjmp`/`longjmp` & C++-only safety:** `libpng` and `libjpeg-turbo` retain tiny ~30–40L C `setjmp` error wrappers (since `longjmp` across Rust stack frames is UB); `dng_sdk`/`piex` (`try/catch dng_exception`) and header-only C++ `vma` stay behind thin C++ facades.
3. **Strict Safety Boundary & Private Header Compatibility:**
   - All 83+ logic crates keep `#![forbid(unsafe_code)]` and zero external crates.io dependencies. All raw `extern "C"` `third_party` calls and FFI pointer conversions stay strictly inside `skia-rs-ffi`.
   - Of `1,255` private `.h` files, `766` (`61%`) are directly or transitively included by upstream `tests/`/`gm/`/`dm/`/`bench/`/`tools/` and retain thin C++ test-compatible facades; the `489` (`39%`) strictly internal headers can be collapsed or deleted freely once no remaining C++ file includes them.
4. **Verification Gate on Every Checkpoint:**
   - Every checkpoint must pass `RUSTFLAGS="-D warnings" cargo test --workspace`, relevant `tools/verify_dm` suites (bit-exact parity against untouched `skia-baseline`), and protected-path integrity checks before landing on `main`.

---

## Dependency Graph

```mermaid
flowchart TD
    P55_0["P5.5.0 Build Hygiene (Cargo Overlap, -g1, FFI Header Gen, Zero-C++ skcms)"]

    %% Layer 1: Self-Contained High-ROI Subsystem Collapse (Max 2 concurrent)
    P55_0 --> P55_1["P5.5.1 Thin SkSL (32.7K -> ~2.5K L: Native Rust IR & Codegen)"]
    P55_0 --> P55_2["P5.5.2 Thin Skottie + SkSG + JSON (15.2K -> ~1.8K L)"]
    P55_0 --> P55_3["P5.5.3 Thin Paragraph + Shaper + Unicode (11.0K -> ~1.8K L: Direct ICU/HB)"]
    P55_0 --> P55_4["P5.5.4 Thin PDF Core + Device (7.1K -> ~1.2K L: Direct zlib/hb-subset)"]
    P55_0 --> P55_5["P5.5.5 Thin SVG DOM/Filters/Writer + XML (7.2K -> ~2.0K L: Direct expat)"]

    %% Layer 2: Direct-C Codecs & Core Opaque Backing (Max 2 concurrent)
    P55_0 --> P55_6["P5.5.6 Thin Codecs (14.4K -> ~3.0K L: Direct webp/wuffs, tiny png/jpeg setjmp)"]
    P55_0 --> P55_7["P5.5.7 Thin Core Data, Path, Shaders, Effects & Picture (~38K -> ~10K L)"]
    P55_7 --> P55_8["P5.5.8 Thin Core Canvas, Raster & Text (~21K -> ~8K L)"]

    %% Layer 3: Direct GPU C Function-Pointer Invocation (Max 2 concurrent)
    P55_1 --> P55_9["P5.5.9 Thin Ganesh GL Direct (GrGLInterface fn-ptrs, 14K -> ~3K L)"]
    P55_1 --> P55_10["P5.5.10 Thin Ganesh Vulkan Direct (VulkanInterface fn-ptrs, 14K -> ~3K L)"]
    P55_7 --> P55_11["P5.5.11 Thin Ganesh Core, Ops & SurfaceContext (68K -> ~12K L)"]
    P55_9 --> P55_11
    P55_10 --> P55_11
    P55_1 --> P55_12["P5.5.12 Thin Graphite Vulkan & Dawn Direct (PFN_vk + webgpu.h, 18K -> ~4K L)"]
    P55_7 --> P55_13["P5.5.13 Thin Graphite Core, Device, Tasks & Precompile (30K -> ~6K L)"]
    P55_12 --> P55_13

    %% Layer 4: Unity Bridge Amalgamation, Dead-Header Pruning & Final Benchmarks
    P55_2 --> P55_14["P5.5.14 Unity Bridges (~20 TUs), Dead Header Cleanup, Full Verify & BENCHMARKS.md -> phase5.5-complete"]
    P55_3 --> P55_14
    P55_4 --> P55_14
    P55_5 --> P55_14
    P55_6 --> P55_14
    P55_8 --> P55_14
    P55_11 --> P55_14
    P55_13 --> P55_14
```

---

## Module Thinning Order & Status Tracker *(14 unique `rust-thinner-p55` subagents + 1 coordinator = 15 checkpoints, max 2 concurrent)*

### Layer 0 — Build Hygiene, Shared FFI Headers & Zero-C++ `skcms` (Coordinator, 0 Subagents)
| # | Checkpoint | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|
| P5.5.0 | `build-hygiene-and-ffi-headers` | (1) Decouple `:skia_rs_ffi_build` from `core`'s `public_deps` in `BUILD.gn` (`data_deps`, `0` C++ compile edges blocked); (2) apply `-g1` (`-gline-tables-only`) to `src/rust_bridge/` release compiles (`libskia.a` `1,001 → 562 MB` `-44%`); (3) add deterministic `#![forbid(unsafe_code)]` FFI header generator (`tools/gen_ffi_headers/`, zero deps) emitting `85` `src/rust_bridge/gen/skia_rs_*.h` headers (`5,234` fns, `0` C++20 warnings/errors both individually and combined); (4) export all 38 `skcms_*`/`powf_` + `skcms_252_random_bytes` directly from Rust (`skcms_rust.cpp`: `321 → 0` LOC, deleted); (5) plumb GN `skia_use_*` flags into `gn/build_rust_skia.py` Cargo `--features`; verified `DM: 1000/1000` + `P2: 7032/7032` + `P3: 3792/3792` + `P5: 2159/2159` | Phase 5 (`phase5-complete`) | Solo | **Done** |

### Layer 1 — Self-Contained High-ROI Subsystem Collapse (`5` Subagents, max 2 Concurrent — `~73K → ~9.3K` C++ LOC!)
| # | Checkpoint | Target Bridges & Rust FFI Scope | Expected C++ Reduction | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5.1 | `thin-sksl` | Unified all 5 GPU codegen bridges (`GLSL`/`PipelineStage`/`Metal`/`SPIRV`/`WGSL`: `7,182 → 578` LOC `-92%`) via shared `CodegenProgram` IR + `SkSLBridgeCommon.h`; pruned dead C++ parser methods (`SkSLParser_rust.cpp`: `3,202 → 599` LOC `-81%`); replaced duplicated `extern "C"` blocks across all 27 bridges with `gen/skia_rs_{sksl_*,runtime_effect}.h`; verified `3,792/3,792` SkSL hashes + all SkSL/Runtime tests | `32,742 → 19,523` LOC (`-13,219` / `-40.4%`) + `-535` Rust FFI | P5.5.0 | Wave A (2-way) | **Done** |
| P5.5.2 | `thin-skottie-sksg` | Moved `KeyframeTrack` into safe Rust behind opaque handles, collapsed 31 effect adapters + 12 layer/shape adapters into templates, zero-copy batched text modulators + SkSG stops, 3-fn arena JSON parser, and `gen/skia_rs_*.h` headers; verified `187/187` Lottie + `31/31` Skottie/SG/JSON tests + `skottie_tool` | `15,287 → 7,066` LOC (`-8,221` / `-53.8%`) + `-881` Rust FFI | P5.5.0 | Wave A (2-way) | **Done** |
| P5.5.3 | `thin-paragraph-shaper-unicode` | Direct `SkICULib` C fn-ptr table in `unicode.rs`, direct `#[cfg(feature = "harfbuzz")]` HarfBuzz C ABI in `shaper.rs` (`#include <hb.h>` removed from C++), persistent Rust `ParagraphState` (`state.rs`) eliminating O(N²) per-call repacking, grouped `{{libs}}` in `gn/toolchain/BUILD.gn`, and `gen/skia_rs_*.h` headers; verified `253/253` Paragraph + `47/47` Shaper + `18/18` Unicode tests + `1,000/1,000` GMs | `10,988 → 5,427` LOC (`-5,561` / `-50.6%`) | P5.5.0 | Wave B (2-way) | **Done** |
| P5.5.4 | `thin-pdf` | Direct `#[cfg(feature = "zlib")]` `Cr_z_deflate*` + `#[cfg(feature = "harfbuzz")]` `hb_subset_*` C ABI from Rust (`<zlib.h>`/`hb*.h` removed from C++), Rust-owned `PdfDocumentState`, `SkPDFStructTree`, `SkPDFGraphicStackState`, gradient pipeline & `PdfDict`/`PdfArray` object graph, and `gen/skia_rs_pdf_*.h` headers; verified `979/979` PDF GM hashes + `29/29` PDF tests | `7,115 → 2,360` LOC (`-4,755` / `-66.8%`) + `-1,445` Rust FFI | P5.5.0 | Wave B (2-way) | **Done** |
| P5.5.5 | `thin-svg-xml` | Direct `#[cfg(feature = "expat")]` `libexpat` C ABI in `xml_json.rs` (`#include <expat.h>` removed from `xml_rust.cpp`, zero C++ virtual callback bounces in `SkDOM::build`), unified SVG DOM/filter typed parsers + `gen/skia_rs_{xml_json,svg_*}.h`; verified `14/14` SVG DOM + `979/979` SVG writer + `SVG*`/`XML*` tests + `svg_tool` | `7,228 → 3,539` LOC (`-3,689` / `-51.0%`) + `-1,280` Rust FFI | P5.5.0 | Wave C (2-way w/ P5.5.6) | **Done** |

### Layer 2 — Direct-C Codecs & Core Opaque Backing (`3` Subagents, max 2 Concurrent — `~73.5K → ~21K` C++ LOC!)
| # | Checkpoint | Target Bridges & Rust FFI Scope | Expected C++ Reduction | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5.6 | `thin-codecs-direct-c` | All `19` Phase 2 codec/encode bridges switched to `gen/skia_rs_codec_*.h`; direct `#[cfg(feature = "libwebp")]` `libwebp` C ABI (`SkWebpCodec`/`Encoder` `-57%`) & direct `#[cfg(feature = "wuffs")]` `wuffs` C ABI (`SkWuffsCodec` `1,220 → 349` L `-71.4%`, `#include "wuffs-v0.3.c"` removed); safe C++ `setjmp`/`longjmp` & `try/catch` error boundaries retained for `libpng`/`libjpeg`/`dng_sdk`; verified `7,032/7,032` Phase 2 image/codec hashes + `494` codec tests | `14,258 → 8,889` LOC (`-5,369` / `-37.7%`) | P5.5.0 | Wave C (2-way w/ P5.5.5) | **Done** |
| P5.5.7 | `thin-core-data-path-paint` | All `58` Phase 1 Core data/path/color/shader/effect/imagefilter/bitmap/image/picture bridges switched to `gen/skia_rs_*.h` (`0` hand-written `extern "C"` blocks); zero-copy `#[repr(C)]` POD casts (`SkiaRsPoint`, `Intersections`, `Rect`/`Matrix`/`Color4f`/`RRect`); consolidated `path.rs` (`-841` L); verified `1,000/1,000` CPU GMs + `2,656/2,656` CPU tests | `38,530 → 30,740` LOC (`-7,790` / `-20.2%`) + `-1,047` Rust FFI | P5.5.0 | Wave D (2-way) | **Done** |
| P5.5.8 | `thin-core-canvas-raster-text` | All `24` Phase 1 Canvas/Device/Draw/Clip/Scan/Blitter/RasterPipeline/Text bridges switched to `gen/skia_rs_*.h` (`0` hand-written `extern "C"` blocks); zero-copy POD views, by-value FFI plan structs, and batched per-glyph text quantization & rect scaling (`1` FFI call/run instead of N); verified `1,000/1,000` CPU GMs + `2,656/2,656` CPU tests | `20,916 → 13,725` LOC (`-7,191` / `-34.4%`) + `-254` Rust FFI | P5.5.7 | Wave D (2-way) | **Done** |

### Layer 3 — Direct GPU C Function-Pointer Invocation: Ganesh & Graphite (`5` Subagents, max 2 Concurrent — `~144K → ~28K` C++ LOC!)
| # | Checkpoint | Target Bridges & Rust FFI Scope | Expected C++ Reduction | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5.9 | `thin-ganesh-gl-direct` | Passed `GrGLInterface::fFunctions` C fn-ptr table (`166-proc` `SkiaRsGlProcs`) into Rust-owned `GlGpuExecutor` (`skia-rs-ganesh-gl-gpu/src/executor.rs`), cutting `GaneshGlGpu_rust.cpp` (`5,324 → 2,424` L `-54.5%`) + `GrGLGpu.h` (`-206` L) and all `7` GL bridges to `gen/skia_rs_ganesh_gl_*.h`; verified `gl` (`1,068/1,068`), `gles` (`1,067/1,067`), `mock` (`1,043/1,043`) + `685/685` Ganesh GPU tests | `11,417 → 6,094` LOC (`-5,323` / `-46.6%`) | P5.5.1 | Wave E (2-way) | **Done** |
| P5.5.10 | `thin-ganesh-vk-direct` | Zero-copy `VulkanInterface::fFunctions` (`PFN_vk*`) direct dispatch from `skia-rs-ffi` (`SkiaRsVkDeviceCtx` + `vk_abi`), eliminating ALL `GR_VK_CALL`/`VULKAN_CALL` macros across all `9` Vulkan bridges (keeping thin `218` L VMA facade) + `gen/skia_rs_*vk*.h`; verified `vk` (`1,067/1,067`) + `685/685` Ganesh GPU tests | `14,857 → 7,418` LOC (`-7,439` / `-50.1%`) | P5.5.1 | Wave E (2-way) | **Done** |
| P5.5.11 | `thin-ganesh-core-ops` | All `42` Ganesh Core/Ops/Shared/Text bridges migrated to `gen/skia_rs_*.h` (`0` hand-written `extern "C"` blocks); zero-copy `#[repr(C, align(16))]` `Quad`/`DrawQuad`/`TessellationHelper`, `AutoSTArray` stack buffers & zero-copy `GrRenderTask` deps eliminating Ganesh `mock`/op-recording heap churn; verified `4,245/4,245` Ganesh GMs + `685/685` Ganesh GPU tests | `69,579 → 44,306` LOC (`-25,273` / `-36.3%`) + `-10,505` Rust FFI | P5.5.7, P5.5.9, P5.5.10 | Wave F (2-way) | **Done** |
| P5.5.12 | `thin-graphite-backends-direct` | All `11` Graphite Vulkan & Dawn bridges migrated to `gen/skia_rs_graphite_*.h` (`0` hand-written `extern "C"` blocks); direct Vulkan `PFN_vk*` dispatch (reusing `gpu_vk_shared::vk_abi`) & direct `#[cfg(feature = "dawn")]` Dawn `webgpu.h` (`wgpu*`) C ABI dispatch (48 compile-time struct size assertions); verified `grvk` (`1,028/1,028`) + `grdawn_vk` (`1,027/1,027`) + `552/552` Graphite GPU tests | `14,115 → 7,497` LOC (`-6,618` / `-46.9%`) | P5.5.1 | Wave F (2-way) | **Done** |
| P5.5.13 | `thin-graphite-core-precompile` | All `27` Graphite Geom/Core/Shaders/Render/Precompile/Tasks/Device/Recorder bridges migrated to `gen/skia_rs_graphite_*.h` (`0` hand-written `extern "C"` blocks); by-value `#[repr(C)]` FFI return structs, collapsed precompile/shader/renderstep boilerplate & `AutoSTArray` stack buffers; verified `2,055/2,055` Graphite GMs + `552/552` Graphite GPU tests | `34,070 → 19,645` LOC (`-14,425` / `-42.3%`) + `-3,051` Rust FFI | P5.5.7, P5.5.12 | Wave G (Solo) | **Done** |

### Layer 4 — Unity Bridge Amalgamation, Dead-Header Pruning, Full Verification & Benchmarks (`1` Subagent + Coordinator)
| # | Checkpoint | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|
| P5.5.14 | `unity-bridges-verify-and-bench` | Migrated final 7 small bridges to `gen/skia_rs_*.h` (`0` hand-written FFI `extern "C"` blocks across all `252` bridges; total `293,890 → 179,300` LOC `-39.0%`); amalgamated `210` heavy `BUILD.gn` bridge entries into **`18` domain unity TUs** under `src/rust_bridge/unity/` (+ `2` conditional VMA/EGL shims), verified on both `[full]` and `[cpu]`; pruned **`20` dead internal `.h` files (`-2,664` LOC)**; passed full clean verification (`gen-ffi-headers --check`, `1,957/1,957` Rust tests `-D warnings`, **`20,283/20,283`** bit-exact hashes across Phases 1–5 + all CPU/Ganesh/Graphite tests); benchmarked via unified `tools/bench_ab` in [`BENCHMARKS.md`](../BENCHMARKS.md) (`-55.1%` `[full]` / `-45.2%` `[cpu]` clean build, `-59.0%` `[full]` / `-50.3%` combined `[cpu]` archive size, `-17.7%` CPU GMs, Paragraph `+48.8% → +19.7%`) and tagged **`phase5.5-complete`** | P5.5.2, P5.5.3, P5.5.4, P5.5.5, P5.5.6, P5.5.8, P5.5.11, P5.5.13 | Solo | **Done** |

---

## Subagent Ownership & Phase 6 Carry-Forward Rules

- **Dedicated `rust-thinner-p55` Subagent Type (max 2 concurrent per wave):**
  - Each subagent refactors ONLY its assigned subsystem's Rust crates, `skia-rs-ffi/src/<mod>.rs`, `src/rust_bridge/<mod>_rust.cpp`, and private `src/` headers exclusively owned by that subsystem.
  - The **coordinator alone** owns shared files (`BUILD.gn`, `gn/build_rust_skia.py`, `rust/Cargo.toml`, `skia-rs-ffi/Cargo.toml`, `skia-rs-ffi/src/lib.rs`, `modules/*/BUILD.gn`, `tools/gen_ffi_headers/`), wires and verifies one checkpoint at a time, updates this doc + `README.md`, and commits/pushes.
- **New Thin-Bridge Standard Locked In for Phase 6:**
  - Every Phase 6 module (`src/ports/FreeType` calling `FT_*` directly, `src/core` runtime/allocators/sync, `src/utils/`, `src/sfnt/`, `src/opts/`, etc.) will be written from day 1 using: (1) Rust-owned state behind opaque handles, (2) direct C `third_party/` invocation inside `skia-rs-ffi`, (3) auto-generated shared FFI headers (`src/rust_bridge/gen/skia_rs_*.h`), and (4) `-g1` unity bridge TUs — ensuring zero new fat bridges are ever introduced.
