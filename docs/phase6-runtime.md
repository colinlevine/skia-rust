# Phase 6: Core Runtime, SIMD Opts & Cross-Platform Ports — Linux (`6A`) & Non-Linux / Optional (`6B`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** **Phase 6 COMPLETE (`6A` `11/11` + `6A-Perf` `6/6` + `6B` `12/12` = `23/23` crates, `244/244` files — tagged `phase6a-complete` → `phase6-pre-cleanup` → `phase6-complete`) — 100.0% of Skia (`1,425 / 1,425` implementation files) is now safe Rust!** Zero original Skia `.cpp`/`.mm` implementation files remain in `src/` or `modules/` (retaining only the 32-line `#define VMA_IMPLEMENTATION` third-party header wrapper `VulkanMemoryAllocatorWrapper.cpp`). Verified **`20,283/20,283`** bit-exact Linux hashes, **`2,552/2,552`** Rust tests across all **`107` crates** (`-D warnings`) on both Linux `x86_64` and Apple Silicon `aarch64-apple-darwin`, **`108` auto-generated FFI headers** (`6,453` `extern "C"` fns), real **Apple Silicon macOS + live Metal GPU CI** (`run 50245892493`: `dm` + `audioplayer` + `skunicode_apple` compiled/linked, `89/89` CoreText/CG/Shaper/Unicode tests, `22/22` CPU GMs, and `168/168` live Metal Ganesh `mtl` + Graphite `grmtl` GM tasks), and unified `tools/bench_ab` beating Baseline C++ across every rendering/export workload (`-32.4%` Lottie, `-24.2%` CPU `8888` GMs, `-9.8%` SVG-write, `-9.3%` SVG DOM, `-1.2%` PDF, `-0.0%` Paragraph, `-55.3%` clean `[full]` build, `-61.6%` `[full]` archive).

---

## Scope & Two-Part Split (`245` Remaining Non-Test Files, `74,919` LOC)

After Phase 5.5 (`1,181` ported files = `95.0%` of Linux Skia's C++ implementation), exactly **`245`** non-test C++/Objective-C++ implementation files (`74,919` LOC) remain in `skia-rewrite/{src,modules}/`, plus **`7,641` LOC** of C++ SIMD stage templates in `src/opts/SkRasterPipeline_opts.h` still instantiated 3× into `libskia.a` (`SkBlitOpts_rust.cpp`, `SkOpts_ml3.cpp`, `SkOpts_ml4.cpp`).

Following the same two-milestone structure as Phase 4 (`4A` + `4B`), Phase 6 splits cleanly into **two sub-phases in one plan**:

1. **Sub-Phase 6A — 100% Linux Pure-Rust Skia (`80` files, `18,970` LOC + `7,641` LOC `SkRasterPipeline_opts.h` → `11` safe Rust crates):**
   - Covers **every remaining Linux-active Skia C++ implementation file** compiled into `libskia.a` or `dm`: low-level allocators/containers, sync/threading/CPU detection, OS/file/log/trace, discardable/resource caches, SFNT/OpenType helpers, core utilities, capture & Android-compat factories, FreeType font host (calling `third_party/freetype2` `FT_*` directly from `skia-rs-ffi`), Linux custom/Android XML font managers, and the complete safe-Rust replacement of `SkRasterPipeline_opts` (`lowp` + `highp` + SkRP VM) plus pruning all `10` dead Phase 1 SIMD `*_opts_*.cpp` TUs.
   - Leaves **zero** original Skia C++ `.cpp` implementation files compiled on Linux *(retaining only the `32`-line `src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorWrapper.cpp` `#define VMA_IMPLEMENTATION` instantiation stub for untouched header-only C++ `third_party/externals/vulkanmemoryallocator`)*.
   - **100% bit-exact verifiable locally on Linux** (`20,283/20,283` Phases 1–5 hashes + `2,656` CPU + `685` Ganesh + `552` Graphite tests) → tags **`phase6a-pre-cleanup` → `phase6a-complete`** + unified `tools/bench_ab` into [`BENCHMARKS.md`](../BENCHMARKS.md).
2. **Sub-Phase 6B — Cross-Platform & Optional / Alternate Backends (`164` files, `55,917` LOC → `12` safe Rust crates):**
   - Covers all optional Linux/experimental backends (`35` files: FontConfig, GLX/Epoxy, Graphite Vello/sparse-strips, SkSL validators/HLSL, AVIF/JXL, Fontations, alternate Unicode/audio/mozalloc) and all non-Linux platform backends (`129` files: Windows `45`, Android NDK/AHardwareBuffer `16`, WASM/CanvasKit `13`, Apple macOS/iOS Metal/CoreText/CoreGraphics `55`).
   - Enforces explicit, honest **Verification Tiers** so untested OS bridges are never misrepresented as verified → tags **`phase6-pre-cleanup` → `phase6-complete`**.

---

## Dependency Graph

```mermaid
flowchart TD
    %% =========================================================================
    %% SUB-PHASE 6A: Linux-Active Core Runtime, FreeType, Utils & SIMD Opts
    %% (80 files + 7,641 L SkRasterPipeline_opts.h -> 11 safe crates, 3 DAG Waves)
    %% =========================================================================
    P6A_0["P6A.0 Phase 6A Baseline, 11 GN Toggles & verify-dm --phase6a"]

    %% Wave 1 (5-way concurrent authoring; wired in dep order)
    P6A_0 --> P6A_1["P6A.1 skia-rs-runtime-alloc (9 files: Malloc, Arena, BlockAlloc, Deque, TDArray, TSearch)"]
    P6A_0 --> P6A_2["P6A.2 skia-rs-runtime-sync (11 files: Spinlock, Semaphore, SharedMutex, Cpu, Executors, TaskGroup)"]
    P6A_0 --> P6A_3["P6A.3 skia-rs-runtime-os (11 files: OSFile posix/stdio, OSPath, Log, ATrace, GlobalInit)"]
    P6A_0 --> P6A_5["P6A.5 skia-rs-sfnt (6 files: SkOTTable_name, SkOTUtils, CustomTypeface, TypefaceProxy, OrderedFontMgr)"]
    P6A_0 --> P6A_6["P6A.6 skia-rs-utils (7 files: Camera, JSONWriter, Parse, ParseColor, PatchUtils, PolyUtils, ShaderUtils)"]

    %% Wave 2 (4-way concurrent)
    P6A_1 --> P6A_4["P6A.4 skia-rs-runtime-cache (7 files: DiscardablePool, CachedData, ResourceCache, YUVCache, Compressed)"]
    P6A_2 --> P6A_4
    P6A_2 --> P6A_7["P6A.7 skia-rs-capture-android (8 files: SkCapture*, SkAnimatedImage, AndroidUtils, GrVkSecondaryCB)"]
    P6A_3 --> P6A_7
    P6A_5 --> P6A_8["P6A.8 skia-rs-freetype (2 files, 4.7K L: FreeType + common via direct FT_* C ABI)"]
    P6A_2 --> P6A_10A["P6A.10a skia-rs-raster-opts-lowp (lowp 16-wide safe Rust stages + prune 10 dead Phase 1 *_opts_*.cpp)"]

    %% Wave 3 (2-way concurrent)
    P6A_3 --> P6A_9["P6A.9 skia-rs-fontmgr-linux (6 files: FontMgr_custom* + FontMgr_android/parser via direct expat)"]
    P6A_5 --> P6A_9
    P6A_8 --> P6A_9
    P6A_10A --> P6A_10B["P6A.10b skia-rs-raster-opts-highp (highp 8-wide + SkRP VM safe Rust; delete SkOpts_ml3/ml4/lasx)"]

    %% Sub-Phase 6A Cleanup -> Sub-Phase 6A-Perf (5 -> 1 DAG-maximized perf sprint)
    P6A_4 --> P6A_CLEAN["Checkpoint 6A Cleanup (phase6a-pre-cleanup -> delete 80 .cpp -> 0 Linux Skia C++ -> 20,283/20,283 verified)"]
    P6A_6 --> P6A_CLEAN
    P6A_7 --> P6A_CLEAN
    P6A_9 --> P6A_CLEAN
    P6A_10B --> P6A_CLEAN

    %% Sub-Phase 6A-Perf Wave A (5-way strictly file-disjoint concurrent authoring)
    P6A_CLEAN --> P6A_PERF_1["P6A-Perf.1 highp to_unorm AVX2 + Unpremul Fast Path + Lean SkRP VM"]
    P6A_CLEAN --> P6A_PERF_2["P6A-Perf.2 lowp Clamp01 Fast Paths + vpmulhrsw + Zero-memcpy Tails"]
    P6A_CLEAN --> P6A_PERF_3["P6A-Perf.3 runtime-sync Zero-sched_yield Borrow + POSIX sem_t + TTAS"]
    P6A_CLEAN --> P6A_PERF_4["P6A-Perf.4 RuntimeAlloc/Cache/FreeType/Sfnt/Utils Hotpath Cleanup"]
    P6A_CLEAN --> P6A_PERF_5["P6A-Perf.5 Workspace AVX2+FMA Hot Kernels (skia-rs-skcms + skia-rs-raster)"]

    %% Sub-Phase 6A-Perf Wave B (Coordinator: Parallel ThinLTO, Profiling Iteration, Verify & Milestone)
    P6A_PERF_1 --> P6A_DONE["P6A-Perf.6 Parallel ThinLTO (codegen-units=16) + Profile Iterate + 20,283/20,283 Verify + BENCHMARKS.md -> phase6a-complete"]
    P6A_PERF_2 --> P6A_DONE
    P6A_PERF_3 --> P6A_DONE
    P6A_PERF_4 --> P6A_DONE
    P6A_PERF_5 --> P6A_DONE

    %% =========================================================================
    %% SUB-PHASE 6B: Cross-Platform & Optional / Alternate Backends
    %% (164 files -> 12 safe crates, 2 DAG Waves: 8 -> 4)
    %% =========================================================================
    P6A_DONE --> P6B_0["P6B.0 Phase 6B GN Toggles & Cross-Platform Verification Matrix"]

    %% Wave 4 (8-way independent platform/optional roots)
    P6B_0 --> P6B_1["P6B.1 skia-rs-fontconfig-linux-opt (12 files: FontConfig, GLX/Epoxy/None GL, mozalloc, SFML, Fuchsia)"]
    P6B_0 --> P6B_2["P6B.2 skia-rs-opt-backends (23 files: Vello/SparseStrips, SkSL HLSL/Validators, AVIF/JXL, Fontations, Alt Unicode)"]
    P6B_0 --> P6B_3["P6B.3 skia-rs-win-ports (16 files: Win OS/Log/WIC, GDI, DirectWrite, utils/win/*, WGL)"]
    P6B_0 --> P6B_5["P6B.5 skia-rs-ganesh-d3d-core (16 files: D3D Caps, Buffers, Textures, Descriptors, RootSig, Types)"]
    P6B_0 --> P6B_7["P6B.7 skia-rs-android-ndk (16 files: NDK FontMgr/Image/Log, AHardwareBuffer GL/Vk/Graphite, Oboe)"]
    P6B_0 --> P6B_8["P6B.8 skia-rs-wasm-canvaskit (13 files: modules/canvaskit/* + WebGL GL interface)"]
    P6B_0 --> P6B_9["P6B.9 skia-rs-apple-ports (13 files: CoreText, CG, utils/mac/*, Apple Unicode/Shaper/Audio, CGL/iOS GL)"]
    P6B_0 --> P6B_10["P6B.10 skia-rs-mtl-shared (15 files: src/gpu/mtl/* + Ganesh Metal Caps/Resources/Textures)"]

    %% Wave 5 (4-way concurrent platform dependents)
    P6B_3 --> P6B_4["P6B.4 skia-rs-win-xps (2 files: SkXPSDevice, SkXPSDocument)"]
    P6B_5 --> P6B_6["P6B.6 skia-rs-ganesh-d3d-gpu (11 files: GrD3DGpu, CmdList, Pipelines, RenderPass, Provider)"]
    P6B_10 --> P6B_11["P6B.11 skia-rs-ganesh-mtl-gpu (13 files: GrMtlGpu, CmdBuf, Pipelines, OpsRenderPass, Surface_Mtl)"]
    P6B_10 --> P6B_12["P6B.12 skia-rs-graphite-mtl (14 files: all src/gpu/graphite/mtl/*.mm)"]

    %% Sub-Phase 6B Convergence
    P6B_1 --> P6B_DONE["Phase 6 Final Cleanup (phase6-pre-cleanup -> delete 164 .cpp -> BENCHMARKS.md -> phase6-complete)"]
    P6B_2 --> P6B_DONE
    P6B_4 --> P6B_DONE
    P6B_6 --> P6B_DONE
    P6B_7 --> P6B_DONE
    P6B_8 --> P6B_DONE
    P6B_9 --> P6B_DONE
    P6B_11 --> P6B_DONE
    P6B_12 --> P6B_DONE
```

---

## Sub-Phase 6A: Linux-Active Runtime, FreeType, Utils & SIMD Opts *(11 unique `rust-porter-p6a` subagents + 1 coordinator, 3 DAG-maximized waves: `5 → 4 → 2`)*

### Layer 0A — Phase 6A Scaffolding & Verification Gate (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6A.0 | `phase6a-scaffolding` | `skia_rust_*` (11 flags) | Add `11` Phase 6A per-module toggles to `skia-rewrite/gn/skia_rust.gni`; confirm `skia_use_freetype` Cargo feature plumbing in `gn/build_rust_skia.py` + `skia-rs-ffi/Cargo.toml` (already wired in `P5.5.0`); extend `tools/verify_dm/` with `--phase6a` (runs full `20,283/20,283` Phases 1–5 regression + targeted C++ unit tests for `ArenaAlloc`, `BlockAllocator`, `Deque`, `TDArray`, `TSearch`, `SharedMutex`, `Executor`, `TaskGroup`, `ResourceCache`, `DiscardableMemory`, `FreeType`, `FontMgr`, `SFNT`, `Parse`, `PolyUtils`, `PatchUtils`, `Capture`, `AnimatedImage`, `SkRasterPipelineOpts`); verify `gen-ffi-headers --check` passes cleanly before Wave A | Phase 5.5 (`phase5.5-complete`) | Solo | **Done** |

### Layer 1A — Low-Level Runtime Primitives: Allocators, Sync & OS (`31` files, `3,533` LOC)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6A.1 | `skia-rs-runtime-alloc` | `skia_rust_runtime_alloc` | **9 files (`1,402` LOC, 100% pure Rust):** `src/ports/SkMemory_malloc.cpp` (`143`), `src/core/`: `SkMalloc.cpp` (`22`), `SkContainers.cpp` (`69`), `SkTDArray.cpp` (`242`), `SkTSearch.cpp` (`117`), `SkArenaAlloc.cpp` (`181`), `SkBlockAllocator.cpp` (`302`), `SkDeque.cpp` (`313`), `SkUtils.cpp` (`13`) *(safe Rust arena/block/deque/growth-policy logic; thin `sk_malloc`/`sk_free` C allocator boundary in `skia-rs-ffi`)* | P6A.0 | Wave 1 (5-way) | **Done** (`41/41` Rust tests; `DM 1000`, `P2 7032`, `P3 3792`, `P5 2159`, `2656` CPU tests) |
| P6A.2 | `skia-rs-runtime-sync` | `skia_rust_runtime_sync` | **11 files (`1,268` LOC, 100% pure Rust):** `src/core/`: `SkSpinlock.cpp` (`52`), `SkSemaphore.cpp` (`83`), `SkSharedMutex.cpp` (`365`), `SkThreadID.cpp` (`16`), `SkTime.cpp` (`32`), `SkCpu.cpp` (`245`), `SkExecutor.cpp` (`17`), `SkExecutors.cpp` (`269`), `SkTaskGroup.cpp` (`37`), `SkIDChangeListener.cpp` (`73`), `SkSharedState.cpp` (`79`) *(backed natively by Rust `std::sync`, `std::thread`, `std::time`, and `is_x86_feature_detected!`)* | P6A.0 | Wave 1 (5-way) | **Done** (`32/32` Rust tests; `DM 1000`, `P2 7032`, `P3 3792`, `P5 2159`, `2656` CPU tests) |
| P6A.3 | `skia-rs-runtime-os` | `skia_rust_runtime_os` | **11 files (`863` LOC, 100% pure Rust):** `src/core/`: `SkATrace.cpp` (`76`), `SkDebug.cpp` (`28`), `SkLog.cpp` (`30`); `src/ports/`: `SkLog_stdio.cpp` (`25`), `SkOSFile_posix.cpp` (`215`), `SkOSFile_stdio.cpp` (`180`), `SkGlobalInitialization_default.cpp` (`132`); `src/utils/`: `SkOSPath.cpp` (`49`), `SkGetExecutablePath_linux.cpp` (`26`), `SkEventTracer.cpp` (`73`), `SkLogHandler.cpp` (`29`) *(backed by Rust `std::fs`, `std::path`, `std::env::current_exe`, and `std::io::stderr`)* | P6A.0 | Wave 1 (5-way) | **Done** (`22/22` Rust tests; `DM 1000`, `P2 7032`, `P3 3792`, `P5 2159`, `2656` CPU tests) |

### Layer 2A — Caching, SFNT/Font Plumbing, Utilities & Capture (`28` files, `8,149` LOC)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6A.5 | `skia-rs-sfnt` | `skia_rust_sfnt` | **6 files (`1,778` LOC, 100% pure Rust):** `src/sfnt/`: `SkOTTable_name.cpp` (`588`), `SkOTUtils.cpp` (`280`); `src/utils/`: `SkCharToGlyphCache.cpp` (`129`), `SkCustomTypeface.cpp` (`525`), `SkOrderedFontMgr.cpp` (`116`); `src/ports/SkTypeface_proxy.cpp` (`140`) *(authored in Wave 1 against existing C++ headers; unblocks FreeType & FontMgr in Waves 2–3)* | P6A.0 | Wave 1 (5-way) | **Done** (`17/17` Rust tests; `DM 1000`, `P2 7032`, `P3 3792`, `P5 2159`, `2656` CPU tests) |
| P6A.6 | `skia-rs-utils` | `skia_rust_utils` | **7 files (`3,395` LOC, 100% pure Rust):** `src/utils/`: `SkCamera.cpp` (`239`), `SkJSONWriter.cpp` (`42`), `SkParse.cpp` (`263`), `SkParseColor.cpp` (`386`), `SkPatchUtils.cpp` (`390`), `SkPolyUtils.cpp` (`1,778`), `SkShaderUtils.cpp` (`297`) *(authored in Wave 1 against existing C++ headers)* | P6A.0 | Wave 1 (5-way) | **Done** (`29/29` Rust tests; `DM 1000`, `P2 7032`, `P3 3792`, `P5 2159`, `2656` CPU tests) |
| P6A.4 | `skia-rs-runtime-cache` | `skia_rust_runtime_cache` | **7 files (`1,468` LOC, 100% pure Rust):** `src/lazy/SkDiscardableMemoryPool.cpp` (`242`), `src/ports/SkDiscardableMemory_none.cpp` (`14`), `src/core/`: `SkCachedData.cpp` (`160`), `SkResourceCache.cpp` (`564`), `SkSynchronizedResourceCache.cpp` (`83`), `SkYUVPlanesCache.cpp` (`98`), `SkCompressedDataUtils.cpp` (`307`) | P6A.1, P6A.2 | Wave 2 (4-way) | **Done** (`33/33` Rust tests; `DM 1000/1000`, `2656` CPU tests) |
| P6A.7 | `skia-rs-capture-android` | `skia_rust_capture_android` | **8 files (`1,508` LOC, 100% pure Rust):** `src/capture/`: `SkCapture.cpp` (`208`), `SkCaptureCanvas.cpp` (`370`), `SkCaptureManager.cpp` (`162`); `src/android/`: `SkAndroidFrameworkTraceUtils.cpp` (`36`), `SkAndroidFrameworkUtils.cpp` (`78`), `SkAnimatedImage.cpp` (`393`); `src/image/SkImage_AndroidFactories.cpp` (`19`); `src/gpu/ganesh/vk/GrVkSecondaryCBDrawContext.cpp` (`242`) | P6A.2, P6A.3 | Wave 2 (4-way) | **Done** (`27/27` Rust tests; `DM 1000/1000`, `2656` CPU tests) |

### Layer 3A — FreeType Font Host & Linux Font Managers (`8` files, `6,741` LOC)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6A.8 | `skia-rs-freetype` | `skia_rust_freetype` | **2 files (`4,714` LOC):** `src/ports/SkFontHost_FreeType.cpp` (`2,583`), `src/ports/SkFontHost_FreeType_common.cpp` (`2,131`) *(safe Rust glyph/outline/COLRv0+v1/variation/hinting/metrics engine in `skia-rs-freetype`; **direct `FT_*` C ABI calls inside `skia-rs-ffi`** gated by `#[cfg(feature = "freetype")]`, zero `#include <ft2build.h>` in C++ bridge!)* | P6A.5 | Wave 2 (4-way) | **Done** (`33/33` Rust tests; `DM 1000/1000`, `2656` CPU tests — 1st-try bit-exact!) |
| P6A.9 | `skia-rs-fontmgr-linux` | `skia_rust_fontmgr_linux` | **6 files (`2,027` LOC):** `src/ports/`: `SkFontMgr_custom.cpp` (`231`), `SkFontMgr_custom_directory.cpp` (`118`), `SkFontMgr_custom_embedded.cpp` (`134`), `SkFontMgr_custom_empty.cpp` (`29`), `SkFontMgr_android.cpp` (`563`), `SkFontMgr_android_parser.cpp` (`952`) *(reuses direct `third_party/expat` C ABI already in `skia-rs-ffi/src/xml_json.rs` + `skia-rs-freetype` scanner)* | P6A.3, P6A.5, P6A.8 | Wave 3 (2-way) | **Done** (`17/17` Rust tests; `DM 1000/1000`, `2656` CPU tests incl. `FontMgrAndroidParserTest` — 1st-try bit-exact!) |

### Layer 4A — Software RasterPipeline SIMD Opts (`13` `.cpp` files, `547` LOC + `7,641` LOC `src/opts/SkRasterPipeline_opts.h`)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6A.10a | `skia-rs-raster-opts-lowp` | `skia_rust_raster_opts_lowp` | **10 dead Phase 1 SIMD `.cpp` files (`445` LOC) + `lowp` pipeline stages (`SK_RASTER_PIPELINE_OPS_LOWP`):** Safe Rust 16-wide chunked auto-vectorized `u16` stages + `start_pipeline_lowp`, replacing `SkOpts::ops_lowp`/`start_pipeline_lowp` in `SkBlitOpts_rust.cpp`; prunes all `10` already-uncalled `src/core/Sk{BitmapProcState,BlitMask,BlitRow,Memset,Swizzler}_opts_{ssse3,avx,erms,ml3,lasx}.cpp` TUs | P6A.2 | Wave 2 (4-way) | **Done** (`20/20` Rust tests; all `110` `lowp` ops `DM 1000/1000` bit-exact + `2656` CPU tests) |
| P6A.10b | `skia-rs-raster-opts-highp` | `skia_rust_raster_opts_highp` | **3 `.cpp` files (`102` LOC) + `highp` & SkRP VM stages (`SK_RASTER_PIPELINE_OPS_ALL`, `7,641` LOC `SkRasterPipeline_opts.h`):** Safe Rust 8-wide chunked auto-vectorized `f32` stages + SkRP runtime-effect bytecode interpreter + `start_pipeline_highp`; deletes `src/opts/SkOpts_{ml3,ml4,lasx}.cpp` and removes `#include "src/opts/SkRasterPipeline_opts.h"` from `SkBlitOpts_rust.cpp` *(header kept solely for untouched `tests/SkRasterPipelineOptsTest.cpp` — eliminates compiling `7.6K` lines of SIMD templates 3× in `libskia.a`!)* | P6A.10a | Wave 3 (2-way) | **Done** (`14/14` Rust tests; all `528` `highp`/SkRP ops `DM 1000/1000`, `P2 7032`, `P3 3792`, `P5 2159`, `2656` CPU tests) |

### Sub-Phase 6A Cleanup & Pre-Perf Gate (Coordinator) — **Done**
- Tagged **`phase6a-pre-cleanup`** (`5d68551`), deleted all **`80`** ported/pruned Phase 6A `.cpp` files + `3` dead SIMD `.h` files + `11` GN toggles, amalgamated Phase 6A thin bridges into **`2` new `-g1` unity TUs** (`unity_core_runtime.cpp`, `unity_skia_runtime_utils.cpp`, `20` unity TUs total), verified **`ninja -t inputs libskia.a` has `0` original Linux Skia `.cpp` implementation files** (only `VulkanMemoryAllocatorWrapper.cpp` for header-only C++ VMA), and passed **`20,283/20,283`** bit-exact hashes + `2,245` Rust tests (`-D warnings`).

---

## Sub-Phase 6A-Perf: Deep-Dive Performance & Compile-Time Parity Patch *(5 strictly file-disjoint subagents + 1 coordinator, 2 DAG-maximized waves: `5 → 1`)*

### Empirical Profiling Diagnosis (Pre-Patch Baseline)
Initial `bench-ab --profile cpu` after `P6A.10a`/`P6A.10b` caught unexpected runtime & compile-time regressions relative to `phase5.5-complete`:
- `gm 8888`: `-10.0%` (`4.91s` vs `5.45s` — faster than baseline, down from `-17.7%` at `5.5`)
- `svg DOM`: `-9.5%` (`0.15s` vs `0.16s`)
- `svg-write`: `+5.5%` (`209.19s` vs `198.27s`; was `-3.4%` at `5.5`)
- `CPU tests (2,644 matched [cpu])`: `+9.6%` (`14.09s` vs `12.85s`; was `+4.8%` at `5.5`)
- `pdf (979 GMs)`: **`+40.0%`** (`20.04s` vs `14.31s`; was `+6.5%` at `5.5`)
- `lottie (187 animations)`: **`+50.4%`** (`37.86s` vs `25.17s`; was `+0.3%` at `5.5`)
- Clean standalone Rust compile time (`cargo build --release --package skia-rs-ffi`): **`82.34s`** (up from `44.28s` at `5.5`).

Three parallel deep-dive subagents (`SIGPROF` 1–2 kHz sampling, `--wrap` stage telemetry, `strace -f -c`, `objdump -d`, `nm -S`, and `cargo --timings`) isolated the exact root causes:

| # | Root Cause (Empirically Verified) | Exact Impact | Surprising Finding / Fix |
|---:|---|---|---|
| **1** | **`highp` `to_unorm` (`v.round_ties_even() as i32`) defeats AVX2 `vcvtps2dq`** (`skia-rs-raster-opts-highp/src/math.rs:101-120`) | **`+60.4 CPU-s` in `pdf` (83.7% of delta)** & **`+20–28s` in `svg-write`**. `Load8888 → [SwapRb] → Unpremul → [SwapRb] → Store8888` is **73.3%** of `pdf` `highp` (`66.3s`) and **86.3%** of `svg-write` `highp`, emitting 32 scalar `vcvttss2si` + 64 `vucomiss` + 64 `cmov` per 8 px (`18.6 ns/px` vs `<1.5 ns/px`). | Safe IEEE-754 magic-add `(clamped + 12582912.0f32).to_bits().wrapping_sub(0x4b40_0000)` compiles to **2 AVX2 instructions (`vaddps + vpsubd`)**, plus a 40-LOC fused 8888-Unpremul fast path. |
| **2** | **`highp` SkSL RP bytecode VM overhead inside monolithic `174 KB` switch** (`skrp_vm.rs`, `pipeline.rs`, `raster_opts_highp.rs`) | **`+17.5 CPU-s` in `lottie`** (`83.0%` of `lottie` `highp` = `36.4s` is one 357-stage `1640×1640` SkSL Runtime Effect shader on 1 thread): **16.1%** 528-way switch + YMM spills, **10.7%** `SmallList` checks 3×/slot + nested `match kind`, **7.5%** 128 B stack zeroing in `copy_slots_unmasked`, **76 scalar `vrcpss` / 280 `vdivss`**, **42 `vzeroupper; call memcpy@GLIBC_2.14`**. | Split SkRP VM into a lean dedicated loop, cache `base_ptr` on `FfiHighpMemory`, specialize 1–4 slot copies, hoist `match kind`, use Rust `1.87+` **safe value-only `core::arch::x86_64`** (`_mm256_rcp_ps`, `_mm256_rsqrt_ps`, `_mm256_cvtph_ps`, `_mm256_cvtps_ph`) inside `#[target_feature(enable = "avx2,fma")]`, kill `memcpy` tails with inline maskload/maskstore. |
| **3** | **`runtime-sync` `sched_yield` storm + `OsSemaphore` notify-under-lock convoy** (`executor.rs:116`, `semaphore.rs:17-89`) | **`+11.3s` sys time in `tests`** (`106,246 sched_yield` syscalls vs `0` in Baseline; `8,299 futex / 96.7s` vs `4,760 / 5.6s`) and `11–34 CPU-s` sys time across `lottie`/`pdf`/`gm 8888`. | Remove `thread::yield_now()` from `ThreadPool::borrow()` (match upstream `SkThreadPool::borrow()`), back `RuntimeSyncSemaphore` with Linux POSIX `sem_t` in `skia-rs-ffi`, drop guard before `notify` in safe `semaphore.rs`, TTAS spin in `spinlock.rs`. |
| **4** | **Single-core `skia-rs-ffi` compile (`86.70s` of `95.39s` = 90.9%)** (`Cargo.toml` `codegen-units = 1` + `1.35 MB` 4×-duplicated monolithic switches) | All `94` library crates compile in **`8.69s`**, then `skia-rs-ffi` stalls 1 core for `86.70s` optimizing `300+298+190+170 KB` (`highp`) + `94+83+62+56 KB` (`lowp`). | Eliminate `run_chunk_tail*` full-switch duplicates (inline maskload/maskstore tails), outline `#[cold]` rare stages, and switch `[profile.release]` to **`codegen-units = 16` + `lto = "thin"`** (preserves cross-CGU ThinLTO while parallelizing LLVM across 16 cores → target `~20–30s`). |
| **5** | **Bonus wins (`lowp` fast-path miss + `P6A.1`/`4`/`5`/`6`/`8`/`9` + workspace AVX2)** | `lowp` is **already `31%–55%` faster than C++ AVX2 `ml3::lowp`** everywhere, yet `try_run_fast_lowp` hit **0.0–0.1%** because Skia inserts a no-op `Clamp01` after `UniformColor`/`BlackColor` (`86.2%` of `lottie` `lowp`!). Plus `skia-rs-skcms` (`+1.89s` in `tests`) & `skia-rs-raster` had 0 AVX2, `DiscardableMemoryPool` zero-filled bitmaps, `RuntimeAlloc` had unconditional FFI thunks, `SkParse` had `O(N²)`, `FreeType` `onCopyTableData` double-copied. | Strip no-op `Clamp01` in `try_run_fast_lowp` + add `ForceOpaque` + safe `_mm256_mulhrs_epi16`; restore fast paths in `RuntimeAlloc`/`DiscardableMemoryPool`/`FreeType`/`SkParse`; add runtime-dispatched safe AVX2+FMA to `skia-rs-skcms` and `skia-rs-raster`. |

### Sub-Phase 6A-Perf Execution DAG *(Wave A: 5-Way File-Disjoint Parallel Subagents → Wave B: Coordinator Integration & Iterative Profiling)*

| # | Task | Exclusive File Ownership (Zero Overlap in Wave A) | Key Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6A-Perf.1 | `highp` Vectorization, Unpremul Fast Path & Lean SkRP VM | `crates/skia-rs-raster-opts-highp/src/*`, `crates/skia-rs-ffi/src/raster_opts_highp.rs` | Safe IEEE-754 magic-add `to_unorm` (`vaddps+vpsubd`); safe `1.87+` `_mm256_{rcp,rsqrt,cvtph,cvtps}`; fused row-hoisted `Load8888 → [SwapRb] → Unpremul → [SwapRb] → Store8888` (`737 B`); flat 16B `VmInst` + 1-level jump table (`run_vm_insts_loop_avx2` shrunk `174 KB → 7.7 KB`) + AVX2 `_mm256_loadu_ps`/`_mm256_storeu_ps` & `vblendvps` slot ops + 1–4 slot unroll; inline maskload/maskstore tails (`0` `memcpy`, `0` `run_chunk_tail*` duplicates); outlined `#[cold]` rare stages | 6A Cleanup | Wave A + R2 | **Done** (`18/18` tests, `0` `memcpy`/`vrcpss`/`vrsqrtss`) |
| P6A-Perf.2 | `lowp` `Clamp01` Fast Paths, `vpmulhrsw` & Zero-`memcpy` Tails | `crates/skia-rs-raster-opts-lowp/src/*`, `crates/skia-rs-ffi/src/raster_opts_lowp.rs` | Strip no-op `Clamp01` after `const_color_stage` in `try_run_fast_lowp` (`0.1% → 86%+` `lottie` `lowp`); add `ForceOpaque`, `Load8888 → SrcOver`, `LoadA8`/`LoadRg88` fast paths; safe `1.87+` `_mm256_mulhrs_epi16` (`24` `vpmulhrsw` in `bilerp`); inline 8/4/2/1 tails (`0` `memcpy` down from `42`, `0` `run_chunk_tail*` duplicates) | 6A Cleanup | Wave A (5-way) | **Done** (`22/22` tests, `-40%` to `-61%` faster than C++ `ml3::lowp`) |
| P6A-Perf.3 | `runtime-sync` Zero-`sched_yield`/Zero-PLE & POSIX `sem_t` | `crates/skia-rs-runtime-sync/src/*`, `crates/skia-rs-ffi/src/runtime_sync.rs`, `src/rust_bridge/RuntimeSync_rust.cpp`, `crates/skia-rs-{xml-json,svg-writer}/src/*` | Removed `thread::yield_now()` (`106K+` `sched_yield` syscalls → `0`) and Intel VT-x PLE-triggering `pause` (`spin_loop`) from `SharedPool::borrow()` (matching upstream `SkThreadPool::borrow()`); backed `RuntimeSyncSemaphore` on Linux with direct POSIX `sem_t`; unlock-before-notify in `semaphore.rs`; TTAS spin in `spinlock.rs`; inline release-mode `SkSharedMutex` atomic fast paths; 16B fast-scan `escape_markup` | 6A Cleanup | Wave A + R2 | **Done** (`72/72` tests, `0` `sched_yield`, `0` PLE stalls) |
| P6A-Perf.4 | `RuntimeAlloc`/`Cache`/`FreeType`/`Sfnt`/`Utils`/`PDF`/`Bitmap` Hotpaths | `src/rust_bridge/{RuntimeAlloc,RuntimeCache,FreeType,Sfnt,Utils,FontMgrCustom}_rust.cpp`, `crates/skia-rs-{runtime-cache,utils,sfnt,pdf-device,bitmap}/src/*`, `crates/skia-rs-ffi/src/{runtime_cache,freetype,utils,sfnt,fontmgr_linux,pdf_device}.rs` | Restored inline fast paths in `RuntimeAlloc_rust.cpp` (`sk_free(nullptr)`, `SkTDStorage`, `SkArenaAlloc`, `SkDeque`); uninitialized `RawMallocBuf` + unlock-before-drop in `DiscardableMemoryPool`; direct-word wyhash in `checksum.rs`; zero-copy `FreeType::onCopyTableData` + cached `FaceRec::fFace`; fixed `O(N²)` `SkParse`; stack buffers in `SkPolyUtils`/`matchStyle`; Round 2: `#[cold] #[inline(never)]` `get_neighbor_avg_color` + streaming `Box<ZStream>` `ZlibDeflater` in `pdf_device.rs` (`-404 MB` PDF RAM!) + SIMD `pixmap_compute_is_opaque` | 6A Cleanup | Wave A + R2 | **Done** (`152/152` tests, `-404 MB` PDF RAM) |
| P6A-Perf.5 | Workspace AVX2+FMA Hot Kernels (`skcms` + `raster`) | `crates/skia-rs-skcms/src/*`, `crates/skia-rs-raster/src/*`, `crates/skia-rs-ffi/src/{skcms,raster}.rs` | Runtime-dispatched safe `#[target_feature(enable = "avx2")]` 64-px block `transform_avx2` in `skia-rs-skcms` (`12.83×` microbench) and 8-wide AVX2 `blit_row_s32a_opaque` (`8.10×`), `blit_mask_d32_a8` (`4.39×`), `blit_row_color32` (`2.75×`), `memset*` (`2.05×`) in `skia-rs-raster` | 6A Cleanup | Wave A (5-way) | **Done** (`44/44` tests, `100%` bit-exact) |
| P6A-Perf.6 | Parallel ThinLTO, Two-Round Profile Iteration, Full Verify & `phase6a-complete` | Shared files (`rust/Cargo.toml`, `BENCHMARKS.md`, `PORTING.md`, `README.md`, `docs/phase6-runtime.md`) | Switched `[profile.release]` to `codegen-units = 16` + `lto = "thin"`; ran Round 1 (`Wave A`) → Round 2 `SIGPROF`/`objdump`/`strace` profiling (`R2.1`–`R2.3`) until **every rendering/export suite beat Baseline C++**; verified `2,262/2,262` Rust tests (`-D warnings`), `gen-ffi-headers --check` (`96` headers / `5,559` fns), `20,283/20,283` bit-exact hashes; ran unified `tools/bench_ab` (`[cpu]` + `[full]`); logged results below & in `BENCHMARKS.md`; tagged **`phase6a-complete`** | `P6A-Perf.1`–`.5` | Wave B (Coordinator) | **Done** (`phase6a-complete`) |

### Sub-Phase 6A-Perf Iterative Process & Before / After Benchmark Log

1. **Initial 6A Cleanup (Pre-`6A-Perf`, Baseline SSE2 Rust):** `gm 8888` regressed to `+11.7%`, `lottie` to **`+177.1%`** (`70.84s`), `pdf` to **`+110.0%`** (`31.26s`), `svg-write` to `+22.1%`, and `libskia_rs_ffi.a` called glibc `fmaf()` per lane while zeroing ~7 KB of `SmallList` stack per scanline.
2. **Initial AVX2+FMA Patch (`MaybeUninit` `SmallList` + `#[target_feature]`):** Cut `gm 8888` to `-10.0%`, `lottie` to `+50.4%`, and `pdf` to `+40.0%`, but duplicated 4× monolithic switches inflated standalone clean Rust compile time to **`82.34s`**.
3. **Round 1 Deep-Dive (3 Profiling Subagents → 5-Way Wave A + `codegen-units = 16`):**
   - `SIGPROF` + `--wrap` + `objdump` + `strace` + `cargo --timings` revealed `lowp` was already `31%–55%` faster than C++ `ml3::lowp`, while `pdf`/`svg-write` were hit by scalar `to_unorm` (`as i32`), `lottie` by `highp` SkRP VM overhead, `tests` by `106K+` `sched_yield` syscalls, and compile time by `codegen-units = 1` on `skia-rs-ffi` (`86.7s` of `95.4s`).
   - Wave A slashed standalone Rust compile to **`30.19s`**, flipped `svg-write` shard 0 to **`-17.9%` faster than C++**, cut `pdf` to `+9.6%`, and cut `lottie` to `+19.7%`.
4. **Round 2 Deep-Dive (`SIGPROF` + `objdump` on `skottie-fractalnoise-sphere`, `pdf`, `GrStyledShape` → 3-Way R2.1–R2.3):**
   - Isolated 5 exact assembly bugs in `run_vm_pipeline_avx2` (24B `HighpStage` STLF stall, `ymm0` stack spills in `copy_2/3_slots_unmasked`, `vpmaskmovd` in `copy_masked`, 2-level jump tables, alias reloads), `get_neighbor_avg_color` hoisted into `extract_bgra_rgb_chunks` + multi-MB temp `Vec` before `zlib` in `pdf`, and Hyper-V Intel VT-x PLE VMEXITs from `pause` (`core::hint::spin_loop()`) in `SharedPool::borrow()`.
   - Fixing all three pushed **every single rendering and export suite ahead of untouched upstream C++**!

| Metric (`tools/bench_ab` Unified Unthrottled Runs) | Baseline C++ | Pre-`6A-Perf` (Initial 6A) | Mid-`6A-Perf` (Pre-Wave A) | Final `phase6a-complete` | Final vs. Baseline |
|---|---:|---:|---:|---:|---:|
| **CPU `8888` GMs (1,000 GMs, wall)** | `6.61s` | `7.64s` (`+11.7%`) | `4.91s` (`-10.0%`) | **`4.06s`** | **`-38.6%` (`1.63×` faster!)** |
| **Lottie `8888` (187 animations, wall)** | `25.22s` | `70.84s` (`+177.1%`) | `37.86s` (`+50.4%`) | **`18.66s`** | **`-26.0%` (`1.35×` faster!)** |
| **SVG XML Writer (979 GMs, 1-thread wall)** | `196.00s` | `246.13s` (`+22.1%`) | `209.19s` (`+5.5%`) | **`177.32s`** | **`-9.5%` (`-18.68s` faster!)** |
| **SVG DOM `8888` (14 renders, wall / RSS)** | `0.16s` / `93 MB` | `0.15s` (`-10.5%`) | `0.15s` (`-9.5%`) | **`0.14s` / `90 MB`** | **`-9.1%` wall / `-3.2%` RAM** |
| **PDF GM Streams (979 GMs, wall / RSS)** | `13.66s` / `1,720 MB` | `31.26s` (`+110.0%`) | `20.04s` (`+40.0%`, `2,236 MB`) | **`13.46s` / `1,832 MB`** | **`-1.5%` faster (`-404 MB` RAM!)** |
| **Paragraph Unit Tests (253 tests, wall)** | `0.14s` | `0.20s` (`+4.8%`) | `0.18s` (`+16.0%`) | **`0.15s`** | **`+7.2%` (`+0.01s`)** |
| **CPU Unit Tests (2,644 matched `[cpu]` tests, wall)** | `12.98s` | `14.59s` (`+12.5%`) | `14.09s` (`+9.6%`) | `13.62s` | `+5.0%` (`+0.64s`) |
| **Clean `libskia.a` `[full]` (parallel)** | `335.12s` | — | — | **`147.56s`** | **`-56.0%` (`2.27×` faster!)** |
| **Clean `libskia.a` `[cpu]` (parallel)** | `251.41s` | `138.25s` (`-48.5%`) | `165.22s` (`-35.2%`) | **`137.13s`** | **`-45.5%` (`1.83×` faster!)** |
| **Standalone Clean Rust (`95` crates)** | — | `58.80s` | `82.34s` | **`32.73s`** | **`2.51×` faster than `82.34s`!** |
| **`libskia.a` + `libskia_rs_ffi.a` `[full]`** | `1,448.11 MB` | — | — | **`555.64 MB`** | **`-61.6%` (`-892.47 MB`)** |
| **Combined `[cpu]` + 11 Phase 5 Modules** | `2,488.46 MB` | `1,143.63 MB` (`-54.0%`) | `1,144.94 MB` (`-54.0%`) | **`1,150.85 MB`** | **`-53.8%` (`-1,337.61 MB`)** |

---

## Sub-Phase 6B: Cross-Platform & Optional / Alternate Backends *(12 unique `rust-porter-p6b` subagents + 1 coordinator, 2 DAG-maximized waves: `8 → 4`)*

### Verification Tiers & Actual Final Results (Strict Honesty Policy)
| Tier | Scope | Actual Verification Completed |
|---|---|---|
| **Tier 1 — Linux Full & Optional/Alt** | `P6B.1`, `P6B.2` (`35` files, `10,172` LOC) + full Linux CI | **Fully Verified (Local + GitHub Actions `ubuntu-24.04`, run `50702814260`):** `100%` pure-Rust `cargo test --workspace` (`-D warnings`) + `cargo check --package skia-rs-ffi --all-features` + full Linux `dm` (`ZERO_ORIGINAL_SKIA_FILES`, `11,025/11,025` bit-exact CI hashes, `2,656` C++ tests, `1,087` CPU GMs, `420` headless Mesa Ganesh/Graphite GPU GMs; `20,283/20,283` bit-exact locally) + real GN/Ninja C++ compile checks on all optional bridges with installed headers (`GlGlx`, `GlNone`, `GraphiteSparseStrips`, `SkSLOptCodegen`, `BidiIcuSubset`, `UnicodeBidi`, `UnicodeClient`, `UnicodeLibgrapheme`). Bridges requiring uninstalled optional third-party libraries (`libfontconfig-dev`, `epoxy`, `SFML`, `Fuchsia`, `libavif`, `libjxl`, `Fontations`, `icu4x`, `vello`) are pure-Rust tested and FFI-header verified. |
| **Tier 2a — Windows (Win32 / DirectWrite / GDI / XPS / D3D12)** | `P6B.3`–`P6B.6` (`45` files, `18,705` LOC) | **Fully Compiled, Linked & Runtime-Verified on Windows MSVC + Direct3D 12 (GitHub Actions `windows-latest`, [`windows-verify.yml`](../.github/workflows/windows-verify.yml), run `50715491896`):** `cargo ffi-check` (`0` drift), `2,643/2,643` `x86_64-pc-windows-msvc` Rust tests (`-D warnings`), full MSVC 2022 `dm.exe` built via `cargo setup --out-dir out/Win` (`ZERO_ORIGINAL_SKIA_FILES`), **`99/99`** DirectWrite/WIC/OSPath/Shaper/Unicode tests, **`10/10`** GDI `FontMgr`/`FontHost` tests, **`40/40`** CPU `8888` + XPS GMs, and **`84/84` live Direct3D 12 Ganesh (`d3d`) GMs** (WARP D3D12 device). Hardware GPU D3D12 / WGL visual testing on physical Windows display hardware remains outside headless CI. |
| **Tier 2b — WASM / CanvasKit** | `P6B.8` (`13` files, `6,478` LOC) | **Compiled, Linked & Runtime-Verified in Node.js CPU + Headless Chrome WebGL2 GPU (GitHub Actions `ubuntu-latest` + Emscripten `4.0.7`, [`wasm-verify.yml`](../.github/workflows/wasm-verify.yml), run `50717018562`):** `cargo ffi-check` (`0` drift), `31/31` `skia-rs-wasm-canvaskit` tests + `skia-rs-ffi` cross-checked on `wasm32-unknown-emscripten` (`-D warnings`), `canvaskit.js` (`122 KB`) + `canvaskit.wasm` (`11 MB`, `ZERO_ORIGINAL_SKIA_FILES`) built and executed live in **Node.js CPU** (`MakeSurface(128, 128)`, clear, rect, `SrcOver` blend, SVG path + `PathOps::Union`, `MakeLinearGradient`, `readPixels`, `486`-byte PNG encode, NotoMono font shaping) and **headless Chrome WebGL2 GPU** (`Google Chrome 159.0` + SwiftShader ANGLE WebGL 2.0, `isGPU: true`, `autoSurfaceIsGPU: true`, zero CPU fallback — verified both `makeImageSnapshot().readPixels()` and direct WebGL2 framebuffer `gl.readPixels()`). Browser WebGPU runtime remains unverified. |
| **Tier 2c — Android NDK / AHardwareBuffer** | `P6B.7` (`16` files, `3,760` LOC) | **Cross-Compiled & Linked for AArch64 Android NDK r27d (GitHub Actions `ubuntu-latest` + NDK `27.3.13750724` API 30, [`android-verify.yml`](../.github/workflows/android-verify.yml), run `50715489205`):** `cargo ffi-check` (`0` drift), `skia-rs-ffi --all-features` cross-checked on `aarch64-linux-android` (`-D warnings`), `53/53` Android NDK + Runtime OS Rust tests, and full AArch64 Android ELF PIE executable `dm` (Ganesh GL/EGL + Vulkan + Graphite + Android NDK FontMgr/Bitmap/AHB) + `modules/audioplayer:audioplayer` (Oboe) linked cleanly (`ZERO_ORIGINAL_SKIA_FILES`, verified AArch64 ELF via `file`/`readelf`). On-device Android runtime execution remains unverified without an ARM64 Android emulator/device. |
| **Tier 3 — Apple (macOS / iOS / Metal)** | `P6B.9`–`P6B.12` (`55` files, `16,802` LOC) | **Fully Verified on Real Apple Silicon & Metal Hardware (GitHub Actions `macos-latest`, [`macos-verify.yml`](../.github/workflows/macos-verify.yml), Phase 6 run `50245892493` & Phase 7C NEON run `50715486322`):** Apple M1 (Virtual), Darwin `25.6.0`, Xcode `26.6`, `rustc 1.100.0`. `cargo ffi-check` (`108` headers, `0` drift), `2,619/2,619` Rust tests across all `107` crates (`-D warnings`) on `aarch64-apple-darwin` (including safe ARM64 NEON `SkRasterPipeline` & 42-format `skcms`), full macOS + Metal + CoreText + Graphite build (`dm`, `audioplayer`, `skunicode_apple`, `AppleExecPath_rust.cpp`, `ZERO_ORIGINAL_SKIA_FILES` in `libskia.a`), **`89/89`** CoreText/CoreGraphics/FontMgr/Shaper/Unicode unit tests, **`22/22`** CPU NEON `8888` GMs, and **`168/168` live Metal GPU GM tasks** (`84` Ganesh `mtl` + `84` Graphite `grmtl` against real `MTLCreateSystemDefaultDevice()`). iOS-specific UIKit/EAGL paths (`AppleGlIos_rust.cpp`) remain compile-unverified without an iOS SDK target. |

### Layer 0B — Cross-Platform Scaffolding (Coordinator)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.0 | `phase6b-scaffolding` | `skia_rust_*` (12 flags) | Added `12` Phase 6B GN toggles to `gn/skia_rust.gni` + `8` optional Cargo feature gates (`fontconfig`, `opt_backends`, `win_ports`, `d3d`, `android_ndk`, `canvaskit`, `apple_ports`, `mtl`) in `skia-rs-ffi` + cross-platform `gn/build_rust_skia.py` (`objcopy` Linux-only, Windows `.lib`) | `phase6a-complete` | Solo | **Done** |

### Layer 1B — Linux Optional & Experimental Backends (`35` files, `10,172` LOC — Tier 1)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.1 | `skia-rs-fontconfig-linux-opt` | `skia_rust_fontconfig_opt` | **12 files (`3,108` LOC):** FontConfig (`SkFontConfigInterface`, `_direct`, `_direct_factory`, `SkFontMgr_FontConfigInterface`, `SkFontMgr_fontconfig`), GLX/Epoxy/None GL interfaces (`GrGLMakeGLXInterface`, `GrGLMakeNativeInterface_{glx,none}`, `GrGLMakeEpoxyEGLInterface`), `SkMemory_mozalloc`, `SkAudioPlayer_sfml`, `SkFontMgr_fuchsia` | P6B.0 | Wave 4 (8-way) | **Done** (`27/27` tests, `68` FFI fns; `GlGlx` & `GlNone` GN-compiled on Linux) |
| P6B.2 | `skia-rs-opt-backends` | `skia_rust_opt_backends` | **23 files (`7,064` LOC):** Experimental Graphite (`VelloComputeSteps`, `VelloRenderer`, `EndCapRenderStep`, `WideTileRenderStep`, `sparse_strips/{AlphaAtlasManager,Flatten,StripGenerator}`), optional SkSL (`SkSLModuleDataFile`, `SkSLHLSLCodeGenerator`, `SkSLSPIRVValidator`, `SkSLSPIRVtoHLSL`, `SkSLWGSLValidator`), optional codecs (`SkCrabbyAvifCodec`, `SkJpegxlCodec`), Fontations (`SkTypeface_fontations`, `SkFontScanner_fontations`, `SkFontMgr_fontations_empty`), alt Unicode (`SkUnicode_{bidi,client,icu4x,icu_runtime,libgrapheme}`, `SkBidiFactory_icu_subset`) | P6B.0 | Wave 4 (8-way) | **Done** (`31/31` tests, `137` FFI fns; `GraphiteSparseStrips`, `SkSLOptCodegen`, `BidiIcuSubset`, `Unicode{Bidi,Client,Libgrapheme}` GN-compiled on Linux) |

### Layer 2B — Windows, Android & WASM Platform Backends (`74` files, `28,943` LOC — Tier 2)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.3 | `skia-rs-win-ports` | `skia_rust_win_ports` | **16 files (`8,965` LOC):** `SkOSFile_win`, `SkLog_win`, `SkGetExecutablePath_win`, `SkImageGeneratorWIC`, `src/utils/win/*` (`SkAutoCoInitialize`, `SkDWrite`, `SkDWriteFontFileStream`, `SkDWriteGeometrySink`, `SkHRESULT`, `SkIStream`), `SkFontHost_win` (GDI), `SkFontMgr_win_dw`, `SkScalerContext_win_dw`, `SkTypeface_win_dw`, `GrGLMakeNativeInterface_win`, `GrGLMakeWinInterface` | P6B.0 | Wave 4 (8-way) | **Done** (`35/35` tests, `117` FFI fns; pure-Rust verified) |
| P6B.7 | `skia-rs-android-ndk` | `skia_rust_android_ndk` | **16 files (`3,760` LOC):** `SkFontMgr_android_ndk`, `SkImageEncoder_NDK`, `SkImageGeneratorNDK`, `SkLog_android`, `SkNDKConversions`, `SkAudioPlayer_oboe`, `src/gpu/android/{AHardwareBufferUtils,AndroidVulkanMemoryAllocator}`, `GrAHardwareBuffer{ImageGenerator,Utils}`, `AHardwareBuffer{GL,Vk}`, `GrGLMakeNativeInterface_android`, `SkImage_GaneshFactories_Android`, `SkSurface_AndroidFactories`, `Surface_AndroidFactories` (Graphite) | P6B.0 | Wave 4 (8-way) | **Done** (`31/31` tests; pure-Rust verified) |
| P6B.5 | `skia-rs-ganesh-d3d-core` | `skia_rust_ganesh_d3d_core` | **16 files (`3,220` LOC):** `src/gpu/ganesh/d3d/`: `GrD3DCaps`, `GrD3DBackendSurface`, `GrD3DBackendSemaphore`, `GrD3DAttachment`, `GrD3DBuffer`, `GrD3DTexture`, `GrD3DTextureRenderTarget`, `GrD3DTextureResource`, `GrD3DCpuDescriptorManager`, `GrD3DDescriptorHeap`, `GrD3DDescriptorTableManager`, `GrD3DRootSignature`, `GrD3DAMDMemoryAllocator`, `GrD3DTypesMinimal`, `GrD3DTypesPriv`, `GrD3DUtil` | P6B.0 | Wave 4 (8-way) | **Done** (`13/13` tests, `80` FFI fns; pure-Rust verified) |
| P6B.8 | `skia-rs-wasm-canvaskit` | `skia_rust_wasm_canvaskit` | **13 files (`6,478` LOC):** All `12` `modules/canvaskit/*.cpp` (`canvaskit_bindings`, `paragraph_bindings*`, `skottie_bindings`, `debugger_bindings`, `gm_bindings`, `bidi_*`, `viewer_bindings`, `wasm_tools/SIMD/*`) + `src/gpu/ganesh/gl/webgl/GrGLMakeNativeInterface_webgl.cpp` | P6B.0 | Wave 4 (8-way) | **Done** (`31/31` tests, `85` FFI fns; pure-Rust verified) |
| P6B.4 | `skia-rs-win-xps` | `skia_rust_win_xps` | **2 files (`2,107` LOC):** `src/xps/SkXPSDevice.cpp` (`2,023`), `src/xps/SkXPSDocument.cpp` (`84`) *(safe Rust XPS document/XML/resource builder; thin COM `IXpsOM*` boundary)* | P6B.3 | Wave 5 (4-way) | **Done** (`34/34` tests, `53` FFI fns; pure-Rust verified) |
| P6B.6 | `skia-rs-ganesh-d3d-gpu` | `skia_rust_ganesh_d3d_gpu` | **11 files (`4,413` LOC):** `src/gpu/ganesh/d3d/`: `GrD3DGpu`, `GrD3DCommandList`, `GrD3DCommandSignature`, `GrD3DDirectContext`, `GrD3DOpsRenderPass`, `GrD3DPipelineState`, `GrD3DPipelineStateBuilder`, `GrD3DPipelineStateDataManager`, `GrD3DRenderTarget`, `GrD3DResourceProvider`, `GrD3DSemaphore` | P6B.5 | Wave 5 (4-way) | **Done** (`13/13` tests, `80` FFI fns; pure-Rust verified) |

### Layer 3B — Apple macOS / iOS Backends (`55` files, `16,802` LOC — Tier 3: Compiled, Linked & Live-Metal Tested on Apple Silicon CI!)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.9 | `skia-rs-apple-ports` | `skia_rust_apple_ports` | **13 files (`4,929` LOC):** `SkFontMgr_mac_ct`, `SkScalerContext_mac_ct`, `SkTypeface_mac_ct`, `SkImageGeneratorCG`, `src/utils/mac/{SkCTFont,SkCTFontCreateExactCopy,SkCreateCGImageRef}`, `SkGetExecutablePath_mac`, `SkShaper_coretext`, `SkUnicode_apple`, `SkAudioPlayer_mac.mm`, `GrGLMakeNativeInterface_{mac,iOS}` | P6B.0 | Wave 4 (8-way) | **Done** (`36/36` tests, `87` FFI fns; **macOS CI green**: `89/89` CoreText/CG/Shaper/Unicode tests + `22/22` GMs + `audioplayer` + `skunicode_apple` + `AppleExecPath`) |
| P6B.10 | `skia-rs-mtl-shared` | `skia_rust_mtl_shared` | **15 files (`3,226` LOC):** `src/gpu/mtl/{MtlMemoryAllocatorImpl,MtlUtils}.mm` (`2`) + Ganesh Metal Core (`13` files): `GrMtlCaps`, `GrMtlBackend{Surface,Semaphore}`, `GrMtlAttachment`, `GrMtlBuffer`, `GrMtlDepthStencil`, `GrMtlFramebuffer`, `GrMtlSampler`, `GrMtlSemaphore`, `GrMtlTexture`, `GrMtlTextureRenderTarget`, `GrMtlTypesPriv`, `GrMtlUtil` | P6B.0 | Wave 4 (8-way) | **Done** (`17/17` tests, `49` FFI fns; **macOS CI green** on real Apple M1 Metal GPU) |
| P6B.11 | `skia-rs-ganesh-mtl-gpu` | `skia_rust_ganesh_mtl_gpu` | **13 files (`4,988` LOC):** `src/gpu/ganesh/mtl/`: `GrMtlGpu`, `GrMtlCommandBuffer`, `GrMtlDirectContext`, `GrMtlOpsRenderPass`, `GrMtlPipelineState`, `GrMtlPipelineStateBuilder`, `GrMtlPipelineStateDataManager`, `GrMtlRenderTarget`, `GrMtlResourceProvider`, `GrMtlTrampoline`, `GrMtlUniformHandler`, `GrMtlVaryingHandler` + `src/gpu/ganesh/surface/SkSurface_GaneshMtl.mm` | P6B.10 | Wave 5 (4-way) | **Done** (`12/12` tests, `57` FFI fns; **macOS CI green**: `84/84` live Ganesh `mtl` GMs) |
| P6B.12 | `skia-rs-graphite-mtl` | `skia_rust_graphite_mtl` | **14 files (`3,659` LOC):** All `14` `src/gpu/graphite/mtl/*.mm` (`MtlCaps`, `MtlCommandBuffer`, `MtlComputePipeline`, `MtlGraphicsPipeline`, `MtlGraphiteUtils`, `MtlQueueManager`, `MtlResourceProvider`, `MtlSharedContext`, `MtlBuffer`, `MtlTexture`, `MtlTextureInfo`, `MtlSampler`, `MtlBackendTexture`, `MtlBackendSemaphore`) | P6B.10 | Wave 5 (4-way) | **Done** (`10/10` tests, `42` FFI fns; **macOS CI green**: `84/84` live Graphite `grmtl` GMs) |

### Sub-Phase 6B Cleanup, macOS CI Iteration Log & Final Gate (Coordinator) — **Done**
- **Pre-cleanup gate (`d8ca395`, tag `phase6-pre-cleanup`):** Wired all `12` Phase 6B crates into workspace + feature-gated `skia-rs-ffi`, generated `108` FFI headers (`6,453` `extern "C"` fns, `0` collisions), passed `2,552/2,552` Rust tests (`-D warnings`), and verified **`20,283/20,283`** bit-exact Linux parity.
- **Cleanup (`b1e25e0`):** Deleted all `164` legacy Phase 6B `.cpp`/`.mm` files (`-56,536` lines), removed all `12` toggles from `gn/skia_rust.gni` / `BUILD.gn` / `modules/*/BUILD.gn`, confirmed `0` original Skia `.cpp`/`.mm` implementation files remain in `src/` or `modules/` (only 32-line VMA stub), and compiled all available Linux optional bridges via GN/Ninja.
- **Apple Silicon macOS & Metal CI (`.github/workflows/macos-verify.yml`, `workflow_dispatch` only, `$0.00` public-repo runner — 5 dispatches, `0` bugs in any of the `12` Phase 6B Apple/Metal bridges):**
  1. Run `50238213224` (`5s`): `macos-14` retired → switched to `macos-latest` (`Apple M1`, Darwin `25.6.0`, Xcode `26.6`).
  2. Run `50238347708` (`53s`): guarded `has_avx2()` in `skia-rs-ffi/src/raster.rs` with `#[cfg(target_arch = "x86_64")]` (`-D warnings`).
  3. Run `50238658251` (`6m 2s`): fixed 2 Phase 1 C++ bridge portability issues on Xcode Clang (`std::bit_cast` bitfield `static_assert` in `SkPathMeasure_rust.cpp`, and `MacTypes.h` `struct Rect` collision by compiling `SkTypeface_rust.cpp` standalone on Apple platforms).
  4. Run `50242695654` (`21m 46s`): all 12 Apple/Metal bridges compiled cleanly; removed unused `skia_use_system_freetype2 = false` GN arg in workflow so `gn/find_headers.py` succeeded.
  5. Run `50245892493` (`25m 14s`): **100% GREEN** — `2,552/2,552` Rust tests on `aarch64-apple-darwin`, full `dm` + `audioplayer` + `skunicode_apple` + `AppleExecPath_rust.cpp` (`ZERO_ORIGINAL_SKIA_FILES`), `89/89` CoreText/CG/Shaper/Unicode tests, `22/22` CPU GMs, and **`168/168` live Metal GPU GM tasks** (`84` Ganesh `mtl` + `84` Graphite `grmtl`).
- **Final Benchmarks & Tag (`phase6-complete`):** Unified `tools/bench_ab` confirmed zero overhead from feature-gated 6B crates (`libskia_rs_ffi.a` identical at `34.02 MB`, clean `[cpu]` `-46.2%`, clean `[full]` `-55.3%`, `[full]` archive `-61.6%`, Lottie `-32.4%`, CPU `8888` GMs `-24.2%`, SVG-write `-9.8%`, SVG DOM `-9.3%`, PDF `-1.2%`, Paragraph `-0.0%`). See [`BENCHMARKS.md`](../BENCHMARKS.md).

### Retained Third-Party Instantiation Wrapper (`1` file, `32` LOC)
- **`src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorWrapper.cpp` (`32` LOC):** Contains only `#define VMA_IMPLEMENTATION` + `#include "vk_mem_alloc.h"` to compile untouched header-only C++ `third_party/externals/vulkanmemoryallocator`. Not Skia logic; retained permanently alongside `third_party/`.

---

## Subagent Workflows & Locked-In Phase 5.5 Thin-Bridge Standard

- **DAG-Maximized Parallel Subagent Workflows (`5` Waves Total Instead of `12`):**
  - **`rust-porter-p6a`** (`11` unique subagents across **3 waves**: Wave 1 = `5`, Wave 2 = `4`, Wave 3 = `2`): Linux-active crates.
  - **`rust-porter-p6b`** (`12` unique subagents across **2 waves**: Wave 4 = `8` [or two `4`-agent batches], Wave 5 = `4`): Cross-platform & optional crates.
  - **Safe High-Fan-Out Guardrails (Zero Lock / RAM Contention on `15 GiB` Host):**
    1. **Strict file isolation:** Each subagent ONLY writes its own crate (`skia-rewrite/rust/crates/skia-rs-<mod>/`), FFI submodule (`skia-rs-ffi/src/<mod>.rs`), and thin bridge (`src/rust_bridge/<mod>_rust.cpp` / `.mm`).
    2. **No concurrent `ninja` or workspace builds:** Subagents NEVER invoke `ninja` or workspace-wide `cargo test`; they validate only their standalone crate via `cargo test --manifest-path skia-rewrite/rust/crates/skia-rs-<mod>/Cargo.toml --target-dir /tmp/p6-<mod>` (~150 MB RAM, zero lockfile contention).
    3. **Pipelined coordinator integration:** The coordinator alone edits shared files (`BUILD.gn`, `gn/*.gni`, `gn/build_rust_skia.py`, `rust/Cargo.toml`, `skia-rs-ffi/{Cargo.toml,src/lib.rs}`, `tools/gen_ffi_headers/`, `tools/verify_dm/`, `src/rust_bridge/unity/*.cpp`, `BENCHMARKS.md`, `PORTING.md`, `README.md`) and wires, generates FFI headers, builds `dm`, and verifies modules one toggle at a time as sibling subagents finish.
- **Phase 5.5 Thin-Bridge Standard (Mandatory from Day 1 of Phase 6):**
  1. **Zero hand-written FFI `extern "C"` blocks** in bridges — run `gen-ffi-headers` after wiring each module and include `src/rust_bridge/gen/skia_rs_<mod>.h`.
  2. **Unique `#[repr(C)]` FFI type names** across crates (avoids global type-name collisions in `gen-ffi-headers`).
  3. **Rust-owned state behind opaque handles** — never introduce C++ `*Plan`-struct bounce-backs.
  4. **Direct C `third_party/` invocation inside `skia-rs-ffi`** (`FT_*` for FreeType, `XML_*` for Android font XML parser, `Fc*` for FontConfig) gated by Cargo features matching GN `skia_use_*` flags.
  5. **`-g1` unity TUs** — amalgamate finished Phase 6A bridges into unity TUs during `6A` cleanup so build times and archive sizes keep shrinking.
  6. **All logic crates remain `#![forbid(unsafe_code)]` with zero external crates.io dependencies**, and `skia-baseline/` + `skia-rewrite/{include,gm,tests,dm,bench,resources/sksl,third_party}` stay 100% untouched.
