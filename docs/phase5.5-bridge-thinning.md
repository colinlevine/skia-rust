# Phase 5.5: C++ Bridge Thinning, Rust-Owned State & Build Optimization (`src/rust_bridge/`, `skia-rs-ffi`, `BUILD.gn`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** Planned (`0/15` checkpoints — `P5.5.0`–`P5.5.14`; all-in architectural thinning pass between Phase 5 and Phase 6; milestone `phase5.5-complete`).

---

## Why Phase 5.5 Exists (Baseline Forensics at `phase5-complete` / `3d3910a`)

A full forensic audit after Phase 5 (`1,181 / 1,427` files = `82.8%` ported across `83` safe Rust crates) revealed that **our FFI glue layer is currently larger than all 83 pure-Rust logic crates combined**:

| Metric | Baseline (`phase5-complete` / `3d3910a`) | Root Cause Identified | Phase 5.5 Target |
|---|---:|---|---:|
| **`src/rust_bridge/*.cpp`** | **253 files / `293,890` LOC** (`66.7%` of replaced C++) | "Helper-call-out / `*Plan`-struct" pattern (~60–75% of fat bridges) + preserved internal C++ class hierarchies + `46K` LOC of duplicated `extern "C"` / mirror structs | **`~16–24` unity TUs / `~50K–85K` LOC** (**`-70% to -83%`**) |
| **`skia-rs-ffi`** | **87 files / `103,417` LOC** (`5,272` FFI fns; `20.8%` of all Rust) | Every internal Rust↔Rust call bounces through C++ (`397K` LOC total FFI glue vs `393K` LOC across all 83 safe crates!) | **`~25K–45K` LOC** (**`-55% to -75%`**) |
| **Bridge `.text` vs Rust `.text` in stripped `dm`** | **Bridge `6.37 MB` > Rust `5.33 MB`** | Explains 100% of stripped CPU `dm` overhead (`45.94 MB` vs `41.45 MB`, `+4.49 MB`) | **Stripped `[cpu]` `dm` `≤ 43.5 MB`** (near/below baseline) |
| **Clean `libskia.a` `[full]` compile time** | **`208.89s`** (`-43.3%` vs `368.69s` baseline) | `src/rust_bridge/` is `52.0%` of `libskia.a` C++ CPU-s (`2,395 CPU-s`); `BUILD.gn:2204` `public_deps` blocks `1,726` `.cpp` edges behind Cargo (`41.5s`); `-g -gdwarf-4` adds ~25% overhead | **`~85–115s`** (**`-70%+` vs baseline**; Rust build also drops `41.5s → ~30–37s`) |
| **`libskia.a` `[full]` archive size** | **`1,025.82 MB`** (`1,001.43` + `24.40`) | `96.8%` (`974 MB`) is `-g -gdwarf-4` DWARF debug info (`.text` is only `13.71 MB`!); `src/rust_bridge/` alone is `527 MB` (`507 MB` DWARF) | **`~150–450 MB`** (**`-55% to -85%`**) |
| **Runtime regressions (FFI marshaling)** | Paragraph `+48.8%` (`+0.08s`), Ganesh `mock` `+7.2%`, CPU tests `+6.5%` | Per-call `TArray`→`std::vector` marshaling + Rust→C++→Rust callbacks across internal boundaries | **At or faster than C++ baseline across all suites** (keeping `-15.1%` CPU `8888` GM win) |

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
| P5.5.0 | `build-hygiene-and-ffi-headers` | (1) Decouple `:skia_rs_ffi_build` from `core`'s `public_deps` in `BUILD.gn` so Cargo overlaps with all `1,726` C++ compile edges (`-20–35s` clean build); (2) apply `-g1` (`-gline-tables-only`) to `src/rust_bridge/` release compiles (`-25%` bridge compile time, `-470 MB` DWARF); (3) add deterministic FFI header generator (`tools/gen_ffi_headers/`, zero external deps) emitting per-subsystem `src/rust_bridge/gen/skia_rs_*.h` headers from `skia-rs-ffi` (eliminates `~30–35K` LOC of duplicated `extern "C"` blocks & mirror structs); (4) export `skcms_*` directly from Rust (`skcms_rust.cpp`: `321 → 0` LOC, deleted); (5) plumb GN `skia_use_*` flags into `gn/build_rust_skia.py` Cargo `--features` for optional direct-C `third_party/` calls; verify `DM: 1000/1000` + `P2: 7032/7032` + `P5: 2159/2159` | Phase 5 (`phase5-complete`) | Solo | **Pending** |

### Layer 1 — Self-Contained High-ROI Subsystem Collapse (`5` Subagents, max 2 Concurrent — `~73K → ~9.3K` C++ LOC!)
| # | Checkpoint | Target Bridges & Rust FFI Scope | Expected C++ Reduction | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5.1 | `thin-sksl` | All `27` `SkSL*_rust.cpp` bridges + `skia-rs-ffi/src/sksl_*.rs`: delete the 60-callback `SkiaRsParserHostVTable` and C++ `SkSL::IRNode` ping-pong; run Lexer → Parser → Rust-native IR → Analysis → Transform → Codegen (GLSL/Metal/SPIR-V/WGSL/RP) natively in Rust behind thin `SkSL::Compiler` / `Program` facades (keeping compatibility for the `45` test-included `src/sksl/*.h` headers). Verify `3,792/3,792` SkSL hashes + all SkSL/Runtime tests | `32,696 → ~2,500` LOC (`-92%`) + `~15K` Rust FFI removed | P5.5.0 | Wave A (2-way) | **Pending** |
| P5.5.2 | `thin-skottie-sksg` | `skottie_{core,layers,effects,utils}_rust.cpp`, `sksg_rust.cpp`, `jsonreader_rust.cpp`: parse JSON, build SkSG scene graph, bind animators, and seek/evaluate natively in Rust behind thin `skottie::Animation` / `sksg::RenderNode` facades (only `3` external test includes in `skottie/src/`, `0` in `sksg/src/`). Verify `187/187` Lottie + `24` Skottie tests + `skottie_tool` | `15,217 → ~1,800` LOC (`-88%`) | P5.5.0 | Wave A (2-way) | **Pending** |
| P5.5.3 | `thin-paragraph-shaper-unicode` | `skparagraph_{core,layout,utils}_rust.cpp`, `skshaper_rust.cpp`, `skunicode_{core,icu}_rust.cpp`: pass `SkICULib` C fn-ptr table once into Rust + call HarfBuzz C API (`hb_buffer_*`/`hb_shape`) directly from Rust; keep `ParagraphImpl` state in Rust behind opaque handle so `Paragraph` → `OneLineShaper` → `SkShaper` → `SkUnicode` runs natively in Rust with zero `TArray` repacking or per-codepoint callbacks (fixes `+48.8%` Paragraph test regression!). Verify `253/253` Paragraph tests + `Unicode`/`Shaper` tests + `1,000/1,000` GMs | `10,988 → ~1,800` LOC (`-84%`) | P5.5.0 | Wave B (2-way) | **Pending** |
| P5.5.4 | `thin-pdf` | `pdf_core_rust.cpp`, `pdf_device_rust.cpp`: merge PDF object graph (`SkPDFDict`/`Array`/streams/fonts/pages/device state) inside Rust and call `zlib` (`deflate*`) + `hb-subset` C APIs directly from `skia-rs-ffi` (only `14` external PDF test includes). Verify `979/979` PDF GM hashes + `29/29` PDF tests | `7,115 → ~1,200` LOC (`-83%`) | P5.5.0 | Wave B (2-way) | **Pending** |
| P5.5.5 | `thin-svg-xml` | `svg_dom_rust.cpp`, `svg_filters_rust.cpp`, `svg_writer_rust.cpp`, `xml_rust.cpp`: call `expat` C API directly from Rust; unify XML DOM + SVG attribute parsing + filter graph resolution inside Rust behind thin `SkSVGNode` public shells (`modules/svg/include/*.h`). Verify `14/14` SVG DOM + `979/979` SVG writer + `SVG*` tests + `svg_tool` | `7,228 → ~2,000` LOC (`-72%`) | P5.5.0 | Wave C (2-way w/ P5.5.6) | **Pending** |

### Layer 2 — Direct-C Codecs & Core Opaque Backing (`3` Subagents, max 2 Concurrent — `~73.5K → ~21K` C++ LOC!)
| # | Checkpoint | Target Bridges & Rust FFI Scope | Expected C++ Reduction | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5.6 | `thin-codecs-direct-c` | All `20` Phase 2 codec/encode bridges: call `libwebp` & `wuffs` C APIs directly from Rust (`skia-rs-ffi`); replace heavy `libpng`/`libjpeg-turbo` bridges with ~30–40L C `setjmp`/`longjmp` error shims + direct Rust calls; keep thin C++ `try/catch` boundary for `dng_sdk`/`piex` (`SkRawCodec_rust.cpp`). Verify `7,032/7,032` Phase 2 image/codec hashes + `494` codec tests | `14,410 → ~3,000` LOC (`-79%`) | P5.5.0 | Wave C (2-way w/ P5.5.5) | **Pending** |
| P5.5.7 | `thin-core-data-path-paint` | Phase 1 geometry, path, pathops, color, shaders, colorfilters, effects, imagefilters, bitmap, image, picture bridges (`~55` files): back private `src/core/SkPathData.h`, `SkShaderBase.h`, `SkColorFilterBase.h`, `SkImage_Base.h`, `SkPictureData.h` with opaque Rust handles + zero-copy `#[repr(C)]` views (`SkPoint`/`SkRect`/`SkMatrix`/`SkColor4f`); remove per-op `SkPathBuilder` buffer copy-out/copy-in. Verify `1,000/1,000` CPU GMs + `2,656/2,656` CPU tests | `~38,000 → ~10,000` LOC (`-74%`) | P5.5.0 | Wave D (2-way) | **Pending** |
| P5.5.8 | `thin-core-canvas-raster-text` | Phase 1 `SkCanvas_rust.cpp`, `SkDevice`/`SkBitmapDevice`, `SkDraw`, `SkScan`, `SkRaster`, `SkText`/`SkStrike` bridges (`~25` files): move `SkCanvas` layer/MCRec/device orchestration and text-strike loops into Rust behind thin C++ facades (eliminates remaining `+6.5%` CPU test FFI churn). Verify `1,000/1,000` CPU GMs + `2,656/2,656` CPU tests | `~21,100 → ~8,000` LOC (`-62%`) | P5.5.7 | Wave D (2-way) | **Pending** |

### Layer 3 — Direct GPU C Function-Pointer Invocation: Ganesh & Graphite (`5` Subagents, max 2 Concurrent — `~144K → ~28K` C++ LOC!)
| # | Checkpoint | Target Bridges & Rust FFI Scope | Expected C++ Reduction | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5.9 | `thin-ganesh-gl-direct` | `GaneshGlGpu_rust.cpp` (`5,324 L`) + `GaneshGl*` bridges: pass `GrGLInterface::fFunctions` C fn-ptr table directly into `skia-rs-ganesh-gl-gpu`; execute GL state, binds, uploads, and draws directly from Rust instead of returning 25+ `*Plan` structs to C++. Verify `gl` (`1,068/1,068`) + `gles` (`1,067/1,067`) + Ganesh GL tests | `~14,000 → ~3,000` LOC (`-79%`) | P5.5.1 | Wave E (2-way) | **Pending** |
| P5.5.10 | `thin-ganesh-vk-direct` | `GaneshVkGpu_rust.cpp` (`3,375 L`), `GaneshVkCmdPass_rust.cpp` (`2,094 L`) + `GaneshVk*` bridges: pass `VulkanInterface::fFunctions` C fn-ptr table directly into `skia-rs-ganesh-vk-gpu`; execute `vkCmd*`/`vkCreate*` directly from Rust (keeping thin VMA C++ facade `GpuVkVma_rust.cpp`). Verify `vk` (`1,067/1,067`) + Ganesh Vk tests | `~14,000 → ~3,000` LOC (`-79%`) | P5.5.1 | Wave E (2-way) | **Pending** |
| P5.5.11 | `thin-ganesh-core-ops` | Remaining Ganesh core, resources, processors, GLSL, atlas-text, ops-draw, ops-path, tasks, clip/blur, surface-context bridges (`~45` files): move op recording, batching, clip/blur, and surface-context orchestration into Rust (keeping white-box test facades for the `223` test-included Ganesh headers; eliminates `+7.2%` Ganesh `mock` overhead). Verify `4,245/4,245` Ganesh GMs + `685/685` Ganesh GPU tests | `~68,000 → ~12,000` LOC (`-82%`) | P5.5.7, P5.5.9, P5.5.10 | Wave F (2-way) | **Pending** |
| P5.5.12 | `thin-graphite-backends-direct` | `GraphiteVk*_rust.cpp` + `GraphiteDawn*_rust.cpp`: pass Vulkan `PFN_vk*` table and Dawn `WGPUDevice`/`WGPUQueue` + `webgpu.h` C API procs directly into `skia-rs-graphite-vk-exec` & `skia-rs-graphite-dawn`; eliminate `*Plan`-struct command encoding bounces. Verify `grvk` (`1,028/1,028`) + `grdawn_vk` (`1,027/1,027`) + Graphite backend tests | `~18,000 → ~4,000` LOC (`-78%`) | P5.5.1 | Wave F (2-way) | **Pending** |
| P5.5.13 | `thin-graphite-core-precompile` | Remaining Graphite geom, core, shaders, render, precompile, tasks, device, context/recorder bridges: move `Recorder`/`Device`/`DrawPass`/Precompile state ownership into Rust (keeping test facades for the `117` test-included Graphite headers). Verify `2,055/2,055` Graphite GMs + `552/552` Graphite GPU tests | `~30,000 → ~6,000` LOC (`-80%`) | P5.5.7, P5.5.12 | Wave G (Solo) | **Pending** |

### Layer 4 — Unity Bridge Amalgamation, Dead-Header Pruning, Full Verification & Benchmarks (`1` Subagent + Coordinator)
| # | Checkpoint | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|
| P5.5.14 | `unity-bridges-verify-and-bench` | (1) Group remaining thin `src/rust_bridge/*.cpp` files into **~16–24 clean domain unity TUs** (preserving 20-core parallelism; eliminates remaining header re-parse & DWARF duplication); (2) prune strictly unused private `.h` files among the `489` zero-external-consumer headers that have zero remaining C++ includers; (3) run full clean from-scratch rebuild + full Phases 1–5 verification (`20,283/20,283` bit-exact hashes + `100%` Rust/CPU/Ganesh/Graphite tests + protected-path check); (4) run unified `tools/bench_ab` (`--profile full`, `--profile cpu`, `--phase5-exec`, `--sizes`, `--incr`), record Phase 5.5 before-vs-after numbers in [`BENCHMARKS.md`](../BENCHMARKS.md), and tag **`phase5.5-complete`** | P5.5.2, P5.5.3, P5.5.4, P5.5.5, P5.5.6, P5.5.8, P5.5.11, P5.5.13 | Solo | **Pending** |

---

## Subagent Ownership & Phase 6 Carry-Forward Rules

- **Dedicated `rust-thinner-p55` Subagent Type (max 2 concurrent per wave):**
  - Each subagent refactors ONLY its assigned subsystem's Rust crates, `skia-rs-ffi/src/<mod>.rs`, `src/rust_bridge/<mod>_rust.cpp`, and private `src/` headers exclusively owned by that subsystem.
  - The **coordinator alone** owns shared files (`BUILD.gn`, `gn/build_rust_skia.py`, `rust/Cargo.toml`, `skia-rs-ffi/Cargo.toml`, `skia-rs-ffi/src/lib.rs`, `modules/*/BUILD.gn`, `tools/gen_ffi_headers/`), wires and verifies one checkpoint at a time, updates this doc + `README.md`, and commits/pushes.
- **New Thin-Bridge Standard Locked In for Phase 6:**
  - Every Phase 6 module (`src/ports/FreeType` calling `FT_*` directly, `src/core` runtime/allocators/sync, `src/utils/`, `src/sfnt/`, `src/opts/`, etc.) will be written from day 1 using: (1) Rust-owned state behind opaque handles, (2) direct C `third_party/` invocation inside `skia-rs-ffi`, (3) auto-generated shared FFI headers (`src/rust_bridge/gen/skia_rs_*.h`), and (4) `-g1` unity bridge TUs — ensuring zero new fat bridges are ever introduced.
