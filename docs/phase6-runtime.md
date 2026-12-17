# Phase 6: Core Runtime, SIMD Opts & Cross-Platform Ports — Linux (`6A`) & Non-Linux / Optional (`6B`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** In Progress — Sub-Phase `6A`: `11/11` Linux-active crates verified bit-exact (`DM 1000/1000`, `P2 7032/7032`, `P3 3792/3792`, `P5 2159/2159`, `2656/2656` CPU tests; `0` original Linux Skia `.cpp` files left in `libskia.a`) — running `phase6a-pre-cleanup` → cleanup → full `20,283/20,283` verify → `BENCHMARKS.md` → `phase6a-complete`; Sub-Phase `6B`: `0/12` pending.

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

    %% Sub-Phase 6A Convergence
    P6A_4 --> P6A_DONE["Checkpoint 6A Cleanup (phase6a-pre-cleanup -> delete 80 .cpp -> 0 Linux Skia C++ -> BENCHMARKS.md -> phase6a-complete)"]
    P6A_6 --> P6A_DONE
    P6A_7 --> P6A_DONE
    P6A_9 --> P6A_DONE
    P6A_10B --> P6A_DONE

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

### Sub-Phase 6A Cleanup & Milestone Gate (Coordinator)
- Tag **`phase6a-pre-cleanup`**, delete all **`80`** ported/pruned Phase 6A `.cpp` files & `11` GN toggles, amalgamate Phase 6A thin bridges into **`2` new `-g1` unity TUs** (`unity_runtime_utils.cpp`, `unity_ports_freetype.cpp`), prune newly dead private `.h` files, verify **`ninja -t inputs libskia.a` has `0` original Skia C++ `.cpp` implementation files** (only `VulkanMemoryAllocatorWrapper.cpp` for header-only C++ VMA), pass **`20,283/20,283`** bit-exact hashes + all unit tests, run unified `tools/bench_ab` into [`BENCHMARKS.md`](../BENCHMARKS.md), and tag **`phase6a-complete`**.

---

## Sub-Phase 6B: Cross-Platform & Optional / Alternate Backends *(12 unique `rust-porter-p6b` subagents + 1 coordinator, 2 DAG-maximized waves: `8 → 4`)*

### Verification Tiers (Strict Honesty Policy)
| Tier | Scope | Verification Standard |
|---|---|---|
| **Tier 1 — Linux Optional/Alt** | `P6B.1`, `P6B.2` (`35` files, `10,172` LOC) | `cargo test --workspace` (`-D warnings`) + Linux GN optional-flag compile/link checks where system headers exist (`libfontconfig-dev`, `libx11-dev`/GLX, etc.) |
| **Tier 2 — Windows / Android / WASM** | `P6B.3`–`P6B.8` (`74` files, `28,943` LOC) | `100%` pure-Rust crate logic compiled & unit-tested on Linux (`cargo test`); C++ platform bridges verified `$0` locally (WSL2/Windows host MSVC, Android NDK, `emsdk`) — never spend CI minutes here |
| **Tier 3 — Apple (macOS / iOS)** | `P6B.9`–`P6B.12` (`55` files, `16,802` LOC) | `100%` pure-Rust crate logic compiled & unit-tested on Linux (`cargo test`); at the very end of `6B`, **prompt the user first** before adding/triggering a single manual `workflow_dispatch` GitHub Actions `macos-14` (free public-repo) verification job for the Objective-C++ `.mm`/CoreText/CoreGraphics/Metal bridges |

### Layer 0B — Cross-Platform Scaffolding (Coordinator)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.0 | `phase6b-scaffolding` | `skia_rust_*` (12 flags) | Add `12` Phase 6B GN toggles to `gn/skia_rust.gni` + Cargo feature gates (`fontconfig`, `d3d`, `mtl`, `android_ndk`, `canvaskit`, `opt_backends`) so default Linux builds never pull unused OS code; document exact toolchain install/CI steps for Tier 1–3 verification | `phase6a-complete` | Solo | Pending |

### Layer 1B — Linux Optional & Experimental Backends (`35` files, `10,172` LOC — Tier 1)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.1 | `skia-rs-fontconfig-linux-opt` | `skia_rust_fontconfig_opt` | **12 files (`3,108` LOC):** FontConfig (`SkFontConfigInterface`, `_direct`, `_direct_factory`, `SkFontMgr_FontConfigInterface`, `SkFontMgr_fontconfig` — direct `libfontconfig` C ABI in `skia-rs-ffi`), GLX/Epoxy/None GL interfaces (`GrGLMakeGLXInterface`, `GrGLMakeNativeInterface_{glx,none}`, `GrGLMakeEpoxyEGLInterface`), `SkMemory_mozalloc`, `SkAudioPlayer_sfml`, `SkFontMgr_fuchsia` | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.2 | `skia-rs-opt-backends` | `skia_rust_opt_backends` | **23 files (`7,064` LOC):** Experimental Graphite (`VelloComputeSteps`, `VelloRenderer`, `EndCapRenderStep`, `WideTileRenderStep`, `sparse_strips/{AlphaAtlasManager,Flatten,StripGenerator}`), optional SkSL (`SkSLModuleDataFile`, `SkSLHLSLCodeGenerator`, `SkSLSPIRVValidator`, `SkSLSPIRVtoHLSL`, `SkSLWGSLValidator`), optional codecs (`SkCrabbyAvifCodec`, `SkJpegxlCodec`), Fontations (`SkTypeface_fontations`, `SkFontScanner_fontations`, `SkFontMgr_fontations_empty`), alt Unicode (`SkUnicode_{bidi,client,icu4x,icu_runtime,libgrapheme}`, `SkBidiFactory_icu_subset`) | P6B.0 | Wave 4 (8-way) | Pending |

### Layer 2B — Windows, Android & WASM Platform Backends (`74` files, `28,943` LOC — Tier 2)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.3 | `skia-rs-win-ports` | `skia_rust_win_ports` | **16 files (`8,965` LOC):** `SkOSFile_win`, `SkLog_win`, `SkGetExecutablePath_win`, `SkImageGeneratorWIC`, `src/utils/win/*` (`SkAutoCoInitialize`, `SkDWrite`, `SkDWriteFontFileStream`, `SkDWriteGeometrySink`, `SkHRESULT`, `SkIStream`), `SkFontHost_win` (GDI), `SkFontMgr_win_dw`, `SkScalerContext_win_dw`, `SkTypeface_win_dw`, `GrGLMakeNativeInterface_win`, `GrGLMakeWinInterface` | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.7 | `skia-rs-android-ndk` | `skia_rust_android_ndk` | **16 files (`3,760` LOC):** `SkFontMgr_android_ndk`, `SkImageEncoder_NDK`, `SkImageGeneratorNDK`, `SkLog_android`, `SkNDKConversions`, `SkAudioPlayer_oboe`, `src/gpu/android/{AHardwareBufferUtils,AndroidVulkanMemoryAllocator}`, `GrAHardwareBuffer{ImageGenerator,Utils}`, `AHardwareBuffer{GL,Vk}`, `GrGLMakeNativeInterface_android`, `SkImage_GaneshFactories_Android`, `SkSurface_AndroidFactories`, `Surface_AndroidFactories` (Graphite) | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.5 | `skia-rs-ganesh-d3d-core` | `skia_rust_ganesh_d3d_core` | **16 files (`3,220` LOC):** `src/gpu/ganesh/d3d/`: `GrD3DCaps`, `GrD3DBackendSurface`, `GrD3DBackendSemaphore`, `GrD3DAttachment`, `GrD3DBuffer`, `GrD3DTexture`, `GrD3DTextureRenderTarget`, `GrD3DTextureResource`, `GrD3DCpuDescriptorManager`, `GrD3DDescriptorHeap`, `GrD3DDescriptorTableManager`, `GrD3DRootSignature`, `GrD3DAMDMemoryAllocator`, `GrD3DTypesMinimal`, `GrD3DTypesPriv`, `GrD3DUtil` | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.8 | `skia-rs-wasm-canvaskit` | `skia_rust_wasm_canvaskit` | **13 files (`6,478` LOC):** All `12` `modules/canvaskit/*.cpp` (`canvaskit_bindings`, `paragraph_bindings*`, `skottie_bindings`, `debugger_bindings`, `gm_bindings`, `bidi_*`, `viewer_bindings`, `wasm_tools/SIMD/*`) + `src/gpu/ganesh/gl/webgl/GrGLMakeNativeInterface_webgl.cpp` | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.4 | `skia-rs-win-xps` | `skia_rust_win_xps` | **2 files (`2,107` LOC):** `src/xps/SkXPSDevice.cpp` (`2,023`), `src/xps/SkXPSDocument.cpp` (`84`) *(safe Rust XPS document/XML/resource builder; thin COM `IXpsOM*` boundary)* | P6B.3 | Wave 5 (4-way) | Pending |
| P6B.6 | `skia-rs-ganesh-d3d-gpu` | `skia_rust_ganesh_d3d_gpu` | **11 files (`4,413` LOC):** `src/gpu/ganesh/d3d/`: `GrD3DGpu`, `GrD3DCommandList`, `GrD3DCommandSignature`, `GrD3DDirectContext`, `GrD3DOpsRenderPass`, `GrD3DPipelineState`, `GrD3DPipelineStateBuilder`, `GrD3DPipelineStateDataManager`, `GrD3DRenderTarget`, `GrD3DResourceProvider`, `GrD3DSemaphore` | P6B.5 | Wave 5 (4-way) | Pending |

### Layer 3B — Apple macOS / iOS Backends (`55` files, `16,802` LOC — Tier 3: Pure-Rust Unit-Tested on Linux; `.mm` Untested on macOS)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P6B.9 | `skia-rs-apple-ports` | `skia_rust_apple_ports` | **13 files (`4,929` LOC):** `SkFontMgr_mac_ct`, `SkScalerContext_mac_ct`, `SkTypeface_mac_ct`, `SkImageGeneratorCG`, `src/utils/mac/{SkCTFont,SkCTFontCreateExactCopy,SkCreateCGImageRef}`, `SkGetExecutablePath_mac`, `SkShaper_coretext`, `SkUnicode_apple`, `SkAudioPlayer_mac.mm`, `GrGLMakeNativeInterface_{mac,iOS}` | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.10 | `skia-rs-mtl-shared` | `skia_rust_mtl_shared` | **15 files (`3,226` LOC):** `src/gpu/mtl/{MtlMemoryAllocatorImpl,MtlUtils}.mm` (`2`) + Ganesh Metal Core (`13` files): `GrMtlCaps`, `GrMtlBackend{Surface,Semaphore}`, `GrMtlAttachment`, `GrMtlBuffer`, `GrMtlDepthStencil`, `GrMtlFramebuffer`, `GrMtlSampler`, `GrMtlSemaphore`, `GrMtlTexture`, `GrMtlTextureRenderTarget`, `GrMtlTypesPriv`, `GrMtlUtil` | P6B.0 | Wave 4 (8-way) | Pending |
| P6B.11 | `skia-rs-ganesh-mtl-gpu` | `skia_rust_ganesh_mtl_gpu` | **13 files (`4,988` LOC):** `src/gpu/ganesh/mtl/`: `GrMtlGpu`, `GrMtlCommandBuffer`, `GrMtlDirectContext`, `GrMtlOpsRenderPass`, `GrMtlPipelineState`, `GrMtlPipelineStateBuilder`, `GrMtlPipelineStateDataManager`, `GrMtlRenderTarget`, `GrMtlResourceProvider`, `GrMtlTrampoline`, `GrMtlUniformHandler`, `GrMtlVaryingHandler` + `src/gpu/ganesh/surface/SkSurface_GaneshMtl.mm` | P6B.10 | Wave 5 (4-way) | Pending |
| P6B.12 | `skia-rs-graphite-mtl` | `skia_rust_graphite_mtl` | **14 files (`3,659` LOC):** All `14` `src/gpu/graphite/mtl/*.mm` (`MtlCaps`, `MtlCommandBuffer`, `MtlComputePipeline`, `MtlGraphicsPipeline`, `MtlGraphiteUtils`, `MtlQueueManager`, `MtlResourceProvider`, `MtlSharedContext`, `MtlBuffer`, `MtlTexture`, `MtlTextureInfo`, `MtlSampler`, `MtlBackendTexture`, `MtlBackendSemaphore`) | P6B.10 | Wave 5 (4-way) | Pending |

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
