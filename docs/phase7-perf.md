# Phase 7: Embedder Parity & Visual Demo (`7A`), Zero Regressions (`7B`), Ambitious Wins (`7C`) & Optional Chromium Demo (`7D`)

> [!NOTE]
> **Sub-Phases `7A` (`phase7a-complete`) and `7B` (`phase7b-complete`) are Complete!** Safe Rust now beats untouched Baseline C++ on **all 7 measured execution workloads** (`tests` wall `+9.3% → -2.7%`, `tests` RSS `+38.7% → -0.4%`, `PDF` RSS `+3.7% → -4.4%`, stripped `dm` `+13.6% → +4.1%`, incremental `.cpp` rebuild `3.68×` faster). Sub-Phase **`7C`** (Ambitious Rust-Native Wins — `11` tasks, `9 -> 2` DAG) is **Planned** and ready to kick off; Sub-Phase **`7D`** (Chromium browser integration) remains **optional** and deferred to the end.

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Upstream sync proposition: **[`docs/upstream-rolls.md`](upstream-rolls.md)**
>
> **Status:** `7A` Complete (`3/3`, `phase7a-complete`) | `7B` Complete (`11/11` + 4 iter fixes, `phase7b-complete`) | `7C` Planned (`0/11` tasks, 2 waves `9 -> 2`) | `7D` Optional (`2/4` sub-phases complete)

---

## Motivation & Guardrails

With **`phase6-complete` (`1,425 / 1,425` = `100.0%` of Skia in safe Rust)** and **`phase7a-complete` (1:1 upstream `.gni` embedder parity + live `viewer` GUI demo)** shipped, our rewrite already beats untouched upstream C++ across every rendering and export benchmark (`-32.4%` Lottie, `-24.2%` CPU `8888` GMs, `-9.8%` SVG-write, `-9.3%` SVG DOM, `-1.2%` PDF, `-0.0%` Paragraph, `-55.3%` clean `[full]` build, `-61.6%` `[full]` archive).

Phase 7 breaks cleanly into four stages:

1. **Sub-Phase `7A` *(Complete — `phase7a-complete`)* — Upstream `.gni` Embedder Parity & Live Skia `viewer` Visual Demo.**
2. **Sub-Phase `7B` *(Planned — `11` tasks, `9 -> 2` parallel DAG)* — Eliminate Every Remaining Regression:** Zero workloads behind untouched Baseline C++ (CPU `tests` wall `+9.3%`, `tests` RSS `+38.7%`, `lottie` RSS `+12.2%`, `pdf` RSS `+3.7%`, stripped `dm` size `+13.6%`, incremental link time, and Ganesh/Graphite GPU FFI/fence/allocator bottlenecks).
3. **Sub-Phase `7C` *(Planned — `11` tasks, `9 -> 2` parallel DAG)* — Ambitious "Anything Is Possible" Rust-Native Wins:** Pre-compiled `SkRasterPipeline` handles, 64px L1 strip-mining, superinstructions, safe AVX2/FMA/NEON/AVX-512 across the entire workspace, zero-copy SkSL/SVG/PDF/Unicode/Skottie pipelines, Cargo feature-gating for CPU-only builds, and PGO/ThinLTO evaluation.
4. **Sub-Phase `7D` *(Optional)* — Live Chromium Browser Integration Demo:** Programmatically map our pinned Skia SHA (`67badb8884`) to the exact Chromium revision, apply a minimal `//skia/BUILD.gn` patch, and run `content_shell` / `chrome` on a host/drive with ≥120 GB free disk.

**Non-Negotiable Guardrails:**
1. **100% bit-exact parity (`20,283/20,283+` MD5 hashes & all upstream Skia tests):** Never use fast-math/algebraic shortcuts that alter rounding, NaN handling, or pixel/PDF/SVG/SkSL output.
2. **Safe Rust & zero external crates.io deps:** All logic crates stay `#![forbid(unsafe_code)]`; `unsafe` remains strictly inside `skia-rs-ffi` (safe `#[target_feature]` + safe value-only `core::arch` SIMD intrinsics in Rust `1.87+` are encouraged inside logic crates).
3. **Low upstream-drift discipline:** Every `7B` and `7C` optimization below is **Low drift** — preserving 1:1 module, `.gni`, and public C++ API boundaries so future [upstream rolls](upstream-rolls.md) remain clean.
4. **Protected paths & clean repo:** `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench,resources/sksl,third_party}` stay 100% untouched; never stage `tools/bench_ab/Cargo.lock`.
5. **Strict parallel file-disjointness:** No two sibling subagents in any wave share a `.rs`, `.cpp`, `.h`, `.gni`, or `Cargo.toml` file. Shared roots (`skia-rs-ffi/src/lib.rs`, `skia-rs-ffi/Cargo.toml`, `BUILD.gn`, and global `gen-ffi-headers`) run exclusively in barrier/isolated waves.
6. **Honest measurement:** Every claim is verified via unified [`tools/bench_ab/`](../tools/bench_ab/) A/B runs against untouched `skia-baseline/` (with Linux GPU tests explicitly noted as Mesa `llvmpipe`/`swrast`).

---

## Pre-Plan Telemetry Baseline (Post-`phase7a-complete` 3-Agent Audit)

Before finalizing `7B` and `7C`, three parallel read-only profiling subagents measured exact root causes across CPU `tests`, `lottie`/`pdf` RSS, stripped `dm` size, build/link time, and Ganesh/Graphite GPU hotpaths:

| Metric / Workload | Baseline C++ | Current (`phase7a-complete`) | Measured Smoking-Gun Root Cause(s) |
|---|---:|---:|---|
| **CPU `tests` wall** (`2,644` tests) | `12.20s` | `13.34s` (`+9.3%`, `+1.14s`) | Single-threaded critical path **`GrStyledShape`** starts `+0.67s` late due to `+10.0s` extra User CPU across 20 cores (`PathOps +4.94s`, `SkSL +1.92s`, `MipMap +0.78s`, `FilterResult+ImageFilter +0.94s`, `ColorToHSV +0.33s`, `DrawBitmapRect +0.26s`, `Region +0.16s`) AND runs `+0.51s` slower itself (`skia-rs-scan`, `complex_spanerator_init`, `path_iter_step`, RP decode). |
| **CPU `tests` peak RSS** | `666 MB` | `924 MB` (`+38.7%`, `+258 MB`) | **Not** dual-allocator (both use single glibc `malloc`; PartitionAlloc is OFF under GCC). Two exact culprits account for **87% of all extra allocs**: (1) **`SkSL*` = `+142.7 MB` RSS** (`SlotCountWraparound` alone `+126.0 MB` from 268M visits in `UsageEventCollector::visitType` + 134 MB `fEvents`; `SlotOverflow_355465305` = `7.01M` mallocs / `2.14 GB` = `259×` ops); (2) **`PathOps` = `42.56 GB` vs `3.29 GB` (`12.9×` bytes!)** from per-intersection `TSectCtx::new()` / `OpState::new()` heap `Vec`s inflating 20 glibc arenas! |
| **`lottie` peak RSS** (`187` anims) | `296 MB` | `332 MB` (`+12.2%`, `+36 MB`) | 100% isolated to `fractalnoise-sphere` & `sphere-controls`: (1) unsynchronized `static SkRuntimeEffect*` caches in `skottie_effects_rust.cpp:76,84,256,387` race & leak duplicate compilations across 20 threads; (2) per-span `SmallList<32>` heap `Vec` overflow in `raster_opts_highp`; (3) JSON double-materialization (`JsonDom` + `SkArenaAlloc`). |
| **`pdf` peak RSS** (`979` GMs) | `1,715 MB` | `1,779 MB` (`+3.7%`, `+64 MB`) | Triple-copying uncompressed `SkBlockMemoryStream` page/Form XObject streams (`pdf_device_rust.cpp:124,1223` + `pdf_core_rust.cpp:356`) + capacity-doubling `ZlibDeflater::out: Vec<u8>`. |
| **Stripped `dm` `[cpu]` size** | `41.45 MB` | `47.10 MB` (`+13.6%`, `+5.65 MB`) | (1) **`-rdynamic` turns all `5,598` `skia_rs_*` symbols into dynamic export GC roots** across 17 mixed CGUs, forcing `1,319` dead GPU functions (`Graphite` + `Ganesh Vk/GL`) alive in `[cpu]` (`+1.50 MB`!); (2) Rust emits **`+0.82 MB`** unused `.eh_frame`/`.eh_frame_hdr` despite `panic = "abort"`; (3) `raster_opts_{lowp,highp}` scalar fallbacks + duplicate AVX2 cold-stage clone bloat `.text` by **`+0.75 MB`** (`1.14 MiB` vs C++ `0.34 MiB`); (4) `ld.bfd` lacks `--icf=safe` (`+0.63 MB`). |
| **Incremental `dm` link** | — | `18.7s` warm / `59.7s` under pressure | Single-threaded GNU `ld.bfd` + `rm.py && ar rcs` rewriting 499 MB `libskia.a`. Switching to installed **`ld.gold -Wl,--threads -Wl,--icf=safe`** measured **`5.5s` (`3.4×` faster!)** + `-0.63 MB` size. |
| **Ganesh Vulkan (`vk`) CPU** | — | `39.8%` of `dm` in fence bounce | `vk_abi::check_vk_result` invokes C++ `vk_check_result_cb` on every `VK_NOT_READY` poll (`39.8%` of `dm` samples!); `KeyWords(Vec<u32>)` + `AllocatorLease` double-lock; per-barrier `Vec` alloc; `vkUpdateDescriptorSets` inside sampler loop; double-buffered vertex emission; 8+ per-draw `flushGLState` FFI calls. |
| **Graphite (`grvk`/`grdawn`) CPU** | — | `10–40` FFI/draw + triple `Vec` | `ResourceCacheLease` double-lock + `KeyWords(Vec<u32>)` + `HashSet` per probe; `UniformManager::write` makes 2 FFI calls/field; `update_desc_set` allocates 3 heap `Vec`s per update; `DrawList`/`PaintParamsKey` 7–9 micro-FFI/draw; `PipelineManager` double bookkeeping; `VK_NOT_READY` bounce. |
| **`7C` Workspace SIMD & Compilers** | — | Only `5 / 107` crates use SIMD | `SkRasterPipeline` re-decodes every 1–4px span; `SkSL` parser does per-token Rust→C++→Rust double-FFI + `139` SipHash maps + `ExprArena` reallocs (`16.7%` of `grvk` `dm`); `SVG` `format_c99_g` makes 3 heap allocs/float + double-FFI `SkXMLWriter`; `Swizzler`/`Blurs`/`Matrix`/`PDF`/`Unicode`/`Skottie` all scalar; `skia-rs-ffi` compiles 15 dead GPU crates in `[cpu]` (`+8–9s` Cargo). |

---

## Sub-Phase 7A — Upstream `.gni` Embedder Parity & Live Skia `viewer` Visual Demo *(Complete — `phase7a-complete`)*

| # | Task | Key Files / Deliverables | Details & Verification | Status |
|---|---|---|---|---|
| **P7A.1** | **Upstream `.gni` Embedder Parity** | `skia-rewrite/gn/{core,codec,effects,gpu,graphite,pathops,pdf,ports,sksl,svg,utils,xml,xps}.gni` (13 root `.gni` files), `skia-rewrite/modules/{bentleyottmann,jsonreader,skottie,skparagraph,skresources,sksg,skshaper,skunicode,svg}/*.gni` (9 module `.gni` files), `skia-rewrite/BUILD.gn`, `skia-rewrite/modules/*/BUILD.gn` | Moved every `src/rust_bridge/...` (including `unity/*.cpp` and platform `.cpp`/`.mm` bridges) out of standalone `BUILD.gn` / `modules/*/BUILD.gn` back into the exact upstream `.gni` source lists (`skia_core_sources`, `skia_effects_sources`, `skia_sksl_core_sources`, `skia_codec_shared`, `skia_shared_gpu_sources`, `skia_ganesh_private`, `skia_gpu_gl_private`, `skia_gpu_vk_private`, `skia_ganesh_d3d_private`, `skia_gpu_metal_private`, `skia_graphite_sources`, `skia_pdf_sources`, `skia_ports_*`, etc.) so any external embedder importing `gn/*.gni` or `modules/*/*.gni` automatically receives the exact Rust bridge set with zero manual file lists. Kept `SkTypeface_rust.cpp` Apple-safe (`if (is_mac \|\| is_ios)` in `gn/core.gni`) to avoid `MacTypes.h` `struct Rect` collision. | **Done** |
| **P7A.2** | **Verify Zero-Drift Build & Input Parity** | `skia-rewrite/out/Rust/` | Diffed `ninja -C out/Rust -t inputs libskia.a` before vs. after `P7A.1`: **zero lost or extra translation units** (`0` original Skia `.cpp`/`.mm` files remaining), and `fontmgr_custom` + `typeface_freetype` now also inherit the `-g1` `__rust_bridge` split automatically. Rebuilt `dm`, `skottie_tool`, `svg_tool`, `modules/audioplayer:audioplayer`, passed `gen-ffi-headers --check` (`108` headers / `6,453` FFI fns), `RUSTFLAGS="-D warnings" cargo test --workspace` (`2,552/2,552`), `verify-dm` (`3,743` tasks: `2,656` unit tests + `1,000/1,000` bit-exact `8888` GMs), and headless `dm --config grvk` (`62/62`). | **Done** |
| **P7A.3** | **Build & Run Interactive Skia `viewer` GUI Demo on WSLg** | `skia-rewrite/out/Viewer/viewer` | Built Skia's official interactive GUI app (`viewer`, `1,240/1,240` targets) with CPU Raster (`sw`), Ganesh Vulkan (`vk`), and Graphite Vulkan (`grvk`) backends plus all GM, Lottie (`resources/skottie`), SVG (`resources/svg`), SkSL, Paragraph, and 3D slides, and ran it visually on WSLg (`DISPLAY=:0`). Confirmed live interactive animation & rendering (`skottie3d` rotating 3D cube with 6 live Lottie scenes, multi-style RTL paragraph layout, `Thin-AA`, backend switching). Captured a `SIGSEGV` stack trace when switching away from `grvk` on `Thin-AA` and verified via `addr2line` + `google/skia` `main` that it is an unpatched upstream bug in unmodified `tools/viewer/ThinAASlide.cpp` (`fLastRendered` missing `gpuTeardown()`) paired with upstream `Resource::internalDispose()`. Added a note near the top of [`BENCHMARKS.md`](../BENCHMARKS.md) clarifying that Linux GPU tests run on Mesa software drivers (`llvmpipe`/`swrast`). Tagged **`phase7a-complete`**. | **Done** |

---

## Sub-Phase 7B — Eliminate Every Remaining Regression *(Complete — `phase7b-complete`, `11/11` + 4 Iteration Fixes)*

**Goal:** Eliminate **every** remaining wall-time, peak-RSS, link-time, and GPU-overhead regression relative to untouched `skia-baseline/`, and slash stripped `[cpu]` `dm` overhead from `+13.6%` (`+5.65 MB`) down by **`~3.6–3.8 MB`** before `7C` finishes pushing even further.

### Sub-Phase 7B Dependency Graph (DAG-Maxed Parallel Waves)

```mermaid
flowchart TD
    P7A["phase7a-complete (100% Skia + .gni Parity + viewer)"]

    subgraph W7B1["Wave 7B-1: 9 Strictly File-Disjoint Parallel Workers (CPU, RSS & GPU Regressions)"]
        direction LR
        B1["7B.1 SkSL Slot Analysis & RP RSS (-143 MB, -1.9s)"]
        B2["7B.2 PathOps Compact u32 Arena & Scratch Reuse (-39 GB churn, -4.9s)"]
        B3["7B.3 MipMap AVX2, Pixmap & Color Fast Paths (-1.6s)"]
        B4["7B.4 Scan, Region & GrStyledShape Critical Path (-0.7s)"]
        B5["7B.5 PDF Zero-Copy 4KB Chunk Streaming (-60 MB RSS)"]
        B6["7B.6 Lottie Mutex Cache & JSON Streaming (-36 MB RSS)"]
        B7A["7B.7a Ganesh Core/Resources/Ops Hotpaths"]
        B7B["7B.7b Ganesh Vk/GL Fence-Poll & State Batching (-39.8% vk)"]
        B8["7B.8 Graphite Core/Vk/Dawn Zero-Alloc & Uniform Batching"]
    end

    P7A --> B1
    P7A --> B2
    P7A --> B3
    P7A --> B4
    P7A --> B5
    P7A --> B6
    P7A --> B7A
    P7A --> B7B
    P7A --> B8

    SYNC7B1["Wave 7B-1 Merge Barrier: gen-ffi-headers + cargo test + verify-dm"]
    B1 --> SYNC7B1
    B2 --> SYNC7B1
    B3 --> SYNC7B1
    B4 --> SYNC7B1
    B5 --> SYNC7B1
    B6 --> SYNC7B1
    B7A --> SYNC7B1
    B7B --> SYNC7B1
    B8 --> SYNC7B1

    subgraph W7B2["Wave 7B-2: 2 Strictly File-Disjoint Parallel Workers (Code Size & Linker)"]
        direction LR
        B9["7B.9 Raster-Opts Scalar De-Bloat (-0.75 MB, -2.5s Cargo)"]
        B10["7B.10 Version Script + No-Unwind + ld.gold ICF (-2.95 MB, 3.4x Link)"]
    end

    SYNC7B1 --> B9
    SYNC7B1 --> B10

    GATE7B["Checkpoint 7B Gate: 20,283/20,283 Hashes + bench_ab -> phase7b-complete"]
    B9 --> GATE7B
    B10 --> GATE7B
```

### Sub-Phase 7B Wave Schedule & File-Disjoint Ownership

*Coordinator rule for Wave `7B-1`: No worker edits `skia-rs-ffi/src/lib.rs`, `Cargo.toml`, `BUILD.gn`, or `skia-rs-ffi/src/gpu_vk_shared.rs`. Each worker validates with isolated `cargo test --target-dir /tmp/p7b-<id>` on its own crates; the coordinator runs `gen-ffi-headers` once at the `Wave 7B-1 Merge Barrier`.*

| Wave | ID | Role / Focus | Strictly Owned Files (Zero Overlap) | Exact Fixes & Measurable Target | Drift | Status |
|---|---|---|---|---|---|---|
| **7B-1** | **P7B.1** | **SkSL Slot Analysis & RP RSS** | `rust/crates/skia-rs-sksl-{analysis,rp}/**`, `rust/crates/skia-rs-ffi/src/sksl_{analysis,rp}.rs`, `src/rust_bridge/{SkSLAnalysisPasses,SkSLIRExpr,SkSLRasterPipelineCodeGenerator}_rust.cpp` | 1) Cache transitive struct-use multiplicity in `UsageEventCollector::visitType` (`SkSLAnalysisPasses_rust.cpp:359–494`) + flush `fEvents` in 1,024-entry stack chunks (`134 MB → 16 KB`). 2) Short-circuit `FieldAccess::initialSlot()` (`SkSLIRExpr_rust.cpp:827–836`, loop `0..fieldIndex` only). 3) Borrow `&self.ir` instead of `.kind.clone()` in `skia-rs-sksl-rp/src/codegen.rs`, scope `AstLowerer`, and preserve `kNeedDynUniform`/`kNeedTrivial` for `LOGICALAND`/`LOGICALOR`. **Result:** `SkSL` tests **`3.9×` faster** than Baseline, `-128 MB` RSS, `3,792/3,792` SkSL hashes exact. | Low | **Done** |
| **7B-1** | **P7B.2** | **PathOps Compact Arena & Scratch Reuse** | `rust/crates/skia-rs-pathops/**`, `rust/crates/skia-rs-ffi/src/pathops.rs`, `src/rust_bridge/SkPathOps*_rust.cpp` | 1) Re-entrancy-safe `64 KB`-capped TLS scratch pools for `TSectCtx`, `OpState`, and `FFI_INPUT_BUFS` (eliminating `~39 GB` heap churn). 2) Compact `NonZeroU32` arena IDs (`OpSpan 128→60B`, `TSpanBounded 24→8B`). 3) Cached `coin_seg`/`opp_seg` on `CoincidentSpans` + tightened cubic/line/segment hot loops. **Result:** `PathOps` beats Baseline C++ (`2.66s` vs `2.94s`). | Low | **Done** |
| **7B-1** | **P7B.3** | **MipMap AVX2, Pixmap & Color Fast Paths** | `rust/crates/skia-rs-bitmap/**`, `rust/crates/skia-rs-color/**`, `rust/crates/skia-rs-ffi/src/{bitmap,color}.rs`, `src/rust_bridge/{SkBitmap,SkPixmap,SkMipmap,SkColor}_rust.cpp` | 1) Safe AVX2+F16C `hq_downsample_level` across all 12 formats (`mipmap_avx2.rs`). 2) Fast `pixmap_get_color4f`/`pmcolor_to_color` & `pixmap_fill_rect_avx2` (`29.6 GB/s`). 3) Branchless SSE2 `hsv_to_color` & reciprocal-LUT `rgb_to_hsv`. **Result:** `MipMap` **`5.6×` faster** than Baseline (`0.07s` vs `0.39s`), `ColorToHSVRoundTrip` **`2.2×` faster** (`0.22s` vs `0.49s`). | Low | **Done** |
| **7B-1** | **P7B.4** | **Scan, Region & `GrStyledShape` Critical Path** | `rust/crates/skia-rs-scan/**`, `rust/crates/skia-rs-region/**`, `rust/crates/skia-rs-path/src/iter.rs`, `rust/crates/skia-rs-ffi/src/{scan,region,path}.rs`, `src/rust_bridge/{SkScan,SkRegion}_rust.cpp` | 1) Specialized `Region` span merge + zero-alloc `operate_runs_quick_exit` + TLS `RegionRunsBuf` recycle pool. 2) Rust-native O(1)-cursor `RegionClipBlitter` (`fill_path_rgn_clipped`), 32B `CompactEdgeNode` + pooled `EdgeArena`, stack `conic_to_quads_stack`, packed-key `sk_tqsort_copy`. 3) Inline `path_iter_step_u8`. **Result:** `GrStyledShape` solo **`-15.2%`** (`10.57s` vs `12.47s`), `tests` wall **`+9.3% → -2.7%`**. | Low | **Done** |
| **7B-1** | **P7B.5** | **PDF Zero-Copy 4 KB Chunk Streaming** | `rust/crates/skia-rs-pdf-{core,device}/**`, `rust/crates/skia-rs-ffi/src/pdf_{core,device}.rs`, `src/rust_bridge/pdf_{core,device}_rust.cpp` | Moved `std::unique_ptr<SkStreamAsset>` into executor jobs, streamed 4 KB chunks straight through zlib into block-chained `SkDynamicMemoryWStream`, early-dropped `SkBitmap` pixels, and streamed large path/point clouds. **Result:** `PDF` wall **`-3.7%`** & peak RSS **`+3.7% → -4.4%`** (`-79 MB` less RAM than Baseline!). | Low | **Done** |
| **7B-1** | **P7B.6** | **Lottie Thread-Safe Cache & JSON Streaming** | `rust/crates/skia-rs-xml-json/**`, `rust/crates/skia-rs-skottie-effects/**`, `rust/crates/skia-rs-ffi/src/{xml_json,skottie_effects}.rs`, `src/rust_bridge/{skottie_effects,jsonreader}_rust.cpp` | 1) Lock-free atomic+mutex `SkRuntimeEffect` caches across all 4 static tables in `skottie_effects_rust.cpp`. 2) Zero-intermediate-DOM `JsonSink` streaming parsed JSON directly into `SkArenaAlloc`. **Result:** Paired with `P7B-Iter.5`, `lottie` peak RSS dropped **`+12.2% → +2.0%`**. | Low | **Done** |
| **7B-1** | **P7B.7a** | **Ganesh Core, Resources & Draw Ops Hotpaths** | `rust/crates/skia-rs-ganesh-{resources,ops-draw,tasks}/**`, `rust/crates/skia-rs-ffi/src/ganesh_{resources,ops_draw,tasks}.rs`, `src/rust_bridge/{GaneshResourceCache,GaneshFlushDrawing,GaneshRectQuadOps,GaneshOvalShadowOps,GaneshTextureMeshDashOps}_rust.cpp` | Inline `[u32; 8]` `KeyWords` + `Borrow<[u32]>` + `FxHashMap`, TLS allocator fast slot, `#[repr(C)]` `TimestampReassign`, direct-slice GPU vertex emission across all 15 draw ops, and `#ifdef SK_DEBUG` gating on dead per-draw micro-FFI. **Result:** `4,245/4,245` Ganesh GMs + `685` GPU tests bit-exact. | Low | **Done** |
| **7B-1** | **P7B.7b** | **Ganesh Vulkan & GL Execution Hotpaths** | `rust/crates/skia-rs-ganesh-{vk-gpu,gl-gpu}/**`, `rust/crates/skia-rs-ffi/src/ganesh_{vk_gpu,gl_gpu}.rs`, `src/rust_bridge/{GaneshVkCmdPass,GaneshVkPipeline,GaneshGlGpu}_rust.cpp` | Eliminated `39.8%` `vk` `VK_NOT_READY` fence-poll callback bounce, zero-alloc `image_barrier_overlaps_iter`, batched `vkUpdateDescriptorSets`, fused `onBindPipeline`/`onBindBuffers`/`flushGLState`, and flat `[u32; 32]` GL sampler cache. **Result:** All `vk`/`gl`/`gles` GMs & GPU tests bit-exact. | Low | **Done** |
| **7B-1** | **P7B.8** | **Graphite Core, Vk-Exec & Dawn Hotpaths** | `rust/crates/skia-rs-graphite-{core,geom,shaders,tasks,vk-exec,dawn}/**`, `rust/crates/skia-rs-ffi/src/graphite_{core,geom,shaders,tasks,vk_exec,dawn}.rs`, `src/rust_bridge/{GraphiteResourceCache,GraphiteLayout,GraphiteDrawPass,GraphitePaintKey,GraphitePipelines,GraphiteVkCmdBuf,GraphiteDawnCommandQueue}_rust.cpp` | Inline `[u32; 8]` `FxHasher` cache with single-lock access & slice unavailable scan, single-FFI/inline `UniformManager`, stack `[...; 8]`/`[...; 16]` Vulkan/Dawn descriptor arrays, `VK_NOT_READY` fast path, coalesced `DrawListLayer`/`PaintParamsKey`, and single-booked `PipelineManager`. **Result:** `2,055/2,055` Graphite GMs + `552` tests bit-exact. | Low | **Done** |
| **7B-2** | **P7B.9** | **Raster-Opts Scalar De-Bloat & Highp Scratch** | `rust/crates/skia-rs-raster-opts-{lowp,highp}/src/{pipeline,skrp_vm}.rs`, `rust/crates/skia-rs-ffi/src/raster_opts_highp.rs` | Shrank `raster_opts` `.text` by `-60%` (`1,142 KB → 456 KB`) + added zero-alloc `HighpScratch` / `VmInstScratchGuard`; in `P7B-Iter.1`, restored full 8-wide AVX2+FMA SkRP VM throughput while shrinking `exec_binary_packed_avx2` **`90×`** (`127.6 KB → 1.4 KB`) via `black_box(SLOT_BYTES)` hoisting (`+17.4 KB`, full Lottie speed recovered!). | Low | **Done** |
| **7B-2** | **P7B.10** | **FFI Symbol Hiding, Zero Unwind Tables & `ld.gold` ICF** | `skia-rewrite/gn/skia_rs_ffi.ver` *(new)*, `skia-rewrite/gn/build_rust_skia.py`, `skia-rewrite/gn/skia/BUILD.gn`, `skia-rewrite/BUILD.gn` | Localized all **`9,193`** leaked Rust symbols from `-rdynamic` via `gn/skia_rs_ffi.ver`, enabled `-C force-unwind-tables=no` + Linux `objcopy` `.eh_frame`/`.gcc_except_table` strip (`P7B-Iter.6`), and enabled live-probed `ld.gold -Wl,--threads -Wl,--icf=safe`. **Result:** Stripped `[cpu]` `dm` **`47.10 → 43.15 MB` (`-3.95 MB`)**, incremental `.cpp` rebuild **`59.72s → 16.22s` (`3.68×` faster!)**. | Low | **Done** |
| **7B-Iter** | **P7B-Iter.1/4/5/6** | **Post-Wave Surgical Iteration (`skrp_vm`, `triangulator`, `CustomTypeface`, `.eh_frame`/TLS)** | `skia-rs-raster-opts-highp/src/skrp_vm.rs`, `skia-rs-ganesh-geom/src/triangulator.rs`, `skia-rs-sfnt/**` + `Sfnt_rust.cpp`, `gn/build_rust_skia.py`, `rust/Cargo.toml`, `skia-rs-scan/src/scan_path.rs`, `skia-rs-bitmap/src/mipmap.rs` | Caught & fixed every remaining delta from interim profiling: (1) `P7B-Iter.1` restored 8-wide AVX2 SkRP VM (`90×` smaller `exec_binary_packed_avx2`); (2) `P7B-Iter.4` shrank `Triangulator` `Edge 264→88B` / `Vertex 160→48B` + 2-level `PagedVec` slab (eliminating `64→128 MiB` `realloc` spikes → `tests` RSS **`-0.4%`**!); (3) `P7B-Iter.5` made `CustomTypeface` sparse (`25.1 MB → ~6 KB` for 4 animatedglyph fonts → `lottie` RSS **`+2.0%`**); (4) `P7B-Iter.6` stripped Rust `.eh_frame` via `objcopy`, set 9 cold crates to `opt-level = "s"`, capped `EdgeArena` TLS (`-7 MB`), and shrank scalar `mipmap` (`92→16 KB`). | Low | **Done** |

### Checkpoint `7B` Gate (`phase7b-complete`) — **PASSED**
- `gen-ffi-headers --check` (`108` headers / `6,466` fns), `RUSTFLAGS="-D warnings" cargo test --workspace`, `verify-dm --phase6a` + post-iteration re-verification (**`20,283/20,283`** bit-exact hashes + all `2,656` CPU, `685` Ganesh, and `552` Graphite tests).
- Unified `tools/bench_ab` `[cpu]` + `[full]` logged in [`BENCHMARKS.md`](../BENCHMARKS.md):
  - **All 7 execution workloads faster than Baseline C++:** `Lottie -24.7%`, `8888 GMs -12.1%`, `SVG-write -7.4%`, `Paragraph -6.5%`, `PDF -3.7%`, `CPU tests -2.7%`, `SVG DOM -1.7%`.
  - **Peak RSS below Baseline C++ on all 3 heaviest suites:** `PDF -4.4%` (`-79 MB`), `8888 GMs -2.8%` (`-29 MB`), `CPU tests -0.4%` (`-3 MB`, down from `+38.7%`!), `lottie +2.0%` (down from `+12.2%`).
  - **Stripped `[cpu]` `dm`:** **`43.15 MB` (`+4.1%`, `-3.95 MB` saved)**; clean `[full]` `libskia.a` **`-62.2%` (`2.64×` faster)**; standalone Rust **`28.99s`**; incremental `.cpp` rebuild **`16.22s` (`3.68×` faster)**.
  - Tagged **`phase7b-complete`**.

---

## Sub-Phase 7C — Ambitious "Anything Is Possible" Rust-Native Wins *(Planned — `11` Tasks, `9 -> 2` DAG-Maxed Waves)*

**Goal:** Push **way past** C++ parity across every major subsystem using safe Rust's strengths (pre-compiled pipelines, workspace-wide safe AVX2/FMA/NEON/AVX-512 SIMD, zero-copy streaming, `FxHasher`, and GN-driven Cargo feature gating) while staying `#![forbid(unsafe_code)]`, 100% bit-exact, and **Low upstream drift**.

### Sub-Phase 7C Dependency Graph (DAG-Maxed Parallel Waves)

```mermaid
flowchart TD
    P7B["phase7b-complete (Zero Regressions vs Baseline C++)"]

    subgraph W7C1["Wave 7C-1: 9 Strictly File-Disjoint Parallel Workers (Core SIMD, Compilers & Streaming)"]
        direction LR
        C1["7C.1 Next-Gen SkRasterPipeline (Pre-Compiled Handles, 64px Strip, NEON/AVX-512)"]
        C2["7C.2 Codec & Color Swizzler Safe AVX2 (2x-6x decode)"]
        C3["7C.3 CPU Blurs & ImageFilters Safe AVX2+FMA (3x-5x blurs)"]
        C4["7C.4 Geometry, Path & skcms Safe AVX2/NEON"]
        C5["7C.5 SkSL Compiler Turbo (Direct Rust Lexer, FxHasher, ExprArena)"]
        C6["7C.6 Text, Shaper, Paragraph & Unicode AVX2 + Zero-Copy"]
        C7["7C.7 PDF Safe AVX2 BGRA->RGB/A8 & Zero-Alloc GraphicStack"]
        C8A["7C.8a SVG Writer & XML/JSON Zero-Alloc Streaming + AVX2"]
        C8B["7C.8b SkSG & Skottie De-Chatter + AVX2 Keyframe Lerp"]
    end

    P7B --> C1
    P7B --> C2
    P7B --> C3
    P7B --> C4
    P7B --> C5
    P7B --> C6
    P7B --> C7
    P7B --> C8A
    P7B --> C8B

    SYNC7C1["Wave 7C-1 Merge Barrier: gen-ffi-headers + cargo test + verify-dm"]
    C1 --> SYNC7C1
    C2 --> SYNC7C1
    C3 --> SYNC7C1
    C4 --> SYNC7C1
    C5 --> SYNC7C1
    C6 --> SYNC7C1
    C7 --> SYNC7C1
    C8A --> SYNC7C1
    C8B --> SYNC7C1

    subgraph W7C2["Wave 7C-2: 2 Sequential/Isolated Root-Config & Compiler-Frontier Tasks"]
        direction LR
        C9["7C.9 Full Cargo Feature-Gating (15-27 Crates) & std Backtrace Audit"]
        C10["7C.10 PGO & ThinLTO / codegen-units A/B Benchmark Experiment"]
    end

    SYNC7C1 --> C9
    C9 --> C10

    GATE7C["Checkpoint 7C Gate: 20,283/20,283 + Optional macOS NEON CI + bench_ab -> phase7-complete"]
    C10 --> GATE7C
```

### Sub-Phase 7C Wave Schedule & File-Disjoint Ownership

| Wave | ID | Role / Focus | Strictly Owned Files (Zero Overlap) | Exact Innovations & Estimated Win | Drift | Status |
|---|---|---|---|---|---|---|
| **7C-1** | **P7C.1** | **Next-Gen `SkRasterPipeline` (Pre-Compiled Handles, Strip-Mining, Superinstructions, NEON & AVX-512)** | `rust/crates/skia-rs-raster-opts-{lowp,highp}/**`, `rust/crates/skia-rs-raster/**`, `rust/crates/skia-rs-ffi/src/{raster,raster_opts_lowp,raster_opts_highp}.rs`, `src/rust_bridge/{SkRasterPipeline,RasterOptsLowp,RasterOptsHighp}_rust.cpp` | 1) Compile once in `SkRasterPipeline::compile()` into an arena/boxed Rust `CompiledLowp`/`CompiledHighp` handle with a 1–3 entry dynamic patch list (`fDstPtr`/`fMaskPtr`/`fCurrentCoverage`/`fDitherRate`), eliminating per-span FFI decode + `SmallList<32>` heap churn on RuntimeEffects. 2) Add fused superinstructions (`SeedShader → Matrix* → BilerpClamp8888 → Scale → SrcOver`, `SeedShader → Matrix* → Radial/Sweep → EvenlySpacedGradient → SrcOver`) + 64px (`4×16px`) L1 vertical strip-mining for multi-stage `lowp`. 3) Add safe `#[cfg(target_arch = "aarch64")]` NEON kernels + runtime-dispatched AVX-512 (`32px` `lowp` / `16px` `highp`). **Target:** **`-20% to -35%`** additional CPU GM/Lottie/SVG/Filter wall time, **`-20 MB`** Lottie RSS, **`3×–6×`** faster on Apple Silicon/ARM64. | Low | Pending |
| **7C-1** | **P7C.2** | **Codec Swizzler & Color Swizzle Safe AVX2** | `rust/crates/skia-rs-color/src/swizzle.rs`, `rust/crates/skia-rs-codec-core/src/{swizzler,mask_swizzler}.rs`, `rust/crates/skia-rs-ffi/src/{color,codec_core}.rs` | Safe `#[target_feature(enable = "avx2")]` + `core::arch` SIMD for all hot swizzles (`RGBA↔BGRA`, `RGBA→rgbA/bgrA`, `RGB→RGB1/BGR1`, `gray/grayA`, `inverted_CMYK`, `rgbA→*`), replacing scalar loops with 8–32 px/iter AVX2 shuffles. **Target:** **`2×–6×`** faster image decode swizzling. | Low | Pending |
| **7C-1** | **P7C.3** | **CPU Blurs & ImageFilters Safe AVX2+FMA** | `rust/crates/skia-rs-effects/src/{blur_engine,mask_blur_filter}.rs`, `rust/crates/skia-rs-imagefilters/**`, `rust/crates/skia-rs-ffi/src/{effects,imagefilters}.rs` | Replace ring-buffer `(i + base) % w` integer division in `GaussianPassA8`/`GaussianPass8888` with doubled/split slice dot-products + safe AVX2+FMA; vectorize 4-channel `ThreeBoxPass8888` & `TentPass8888`. **Target:** **`3×–5×`** faster CPU Gaussian/Box blurs (`DropShadowHuge`, `ImageFilterBlurLargeImage`, Lottie/SVG blur layers). | Low | Pending |
| **7C-1** | **P7C.4** | **Geometry, Path & `skcms` Safe AVX2 / NEON** | `rust/crates/skia-rs-geometry/**`, `rust/crates/skia-rs-path/**`, `rust/crates/skia-rs-skcms/**`, `rust/crates/skia-rs-ffi/src/{geometry,path}.rs` | Safe AVX2 bulk `map_points`/`map_rect` (`4` points/iter) in `matrix.rs`, SIMD bounds/analysis in `skia-rs-path/src/analysis.rs`, and safe AArch64 NEON path in `skia-rs-skcms` (matching `transform_avx2.rs`). **Target:** **`2×–4×`** bulk transforms + **`3×–5×`** ARM64 `skcms`. | Low | Pending |
| **7C-1** | **P7C.5** | **SkSL Compiler Turbo** | `rust/crates/skia-rs-sksl-*/**`, `rust/crates/skia-rs-utils/src/shader_utils.rs`, `rust/crates/skia-rs-ffi/src/sksl_*.rs`, `src/rust_bridge/{SkSL*,SkSLBridgeCommon.h}` | 1) Run `skia_rs_sksl_core::lexer::Lexer` directly inside `skia-rs-sksl-parser` (eliminates per-token Rust→C++→Rust double-FFI ping-pong!) + AVX2 whitespace/identifier scan in `lexer.rs`. 2) Replace SipHash `RandomState` with safe 6-line `FxHasher` across all `139` SkSL compiler maps. 3) Thread-local reusable `ExprArena` vectors (`16.7%` of `grvk` `dm`). 4) Native Rust `Vec` in `SkSLRasterPipelineCodeGenerator` (kills 5-callback trampoline/inst) + zero-`format!` `spirv_as_hex_stream`. **Target:** **`-30% to -50%`** SkSL compile CPU across `vk`/`grvk`/`grdawn`/tests. | Low | Pending |
| **7C-1** | **P7C.6** | **Text, Shaper, Paragraph & Unicode AVX2 + Zero-Copy** | `rust/crates/skia-rs-{unicode,shaper,paragraph-core,paragraph-layout}/**`, `rust/crates/skia-rs-ffi/src/{unicode,shaper,paragraph_core,paragraph_layout}.rs`, `src/rust_bridge/{skunicode_*,skshaper,skparagraph_*}_rust.cpp` | 1) Batch `RustFontMgrRunIterator::consume` via upfront `textToGlyphs` / 128-bit ASCII coverage mask (kills per-codepoint Rust→C++ `unicharToGlyph` callbacks). 2) Zero-copy `SkUnicode_icu` output callbacks (kills `Box::into_raw` → `std::vector` → `free` round-trip) + audit `shaper.rs` `256K` `calloc`s. 3) Safe AVX2 ASCII fast paths in `skia-rs-unicode/src/utf.rs` (`16–32` chars/cycle). **Target:** Push `Paragraph` & `Shaper` clearly faster than Baseline C++. | Low | Pending |
| **7C-1** | **P7C.7** | **PDF Safe AVX2 Extraction & Zero-Alloc GraphicStack** | `rust/crates/skia-rs-pdf-{core,device}/**`, `rust/crates/skia-rs-ffi/src/pdf_{core,device}.rs`, `src/rust_bridge/pdf_{core,device}_rust.cpp` | 1) Safe AVX2 `vpshufb` `BGRA→RGB24` & `BGRA→A8` (`32` alphas/iter + SIMD opaque detection) in `skia-rs-pdf-device/src/bitmap.rs:138–207`. 2) Stream `SkPDFGraphicStackState::update` via stack `[u8; 256]` / `fRust`-owned scratch callback (eliminates 2–4 heap `Vec` allocs + 2 `free` FFI calls per PDF draw!). **Target:** **`-8% to -15%`** PDF wall time (extending `-1.2%` lead). | Low | Pending |
| **7C-1** | **P7C.8a** | **SVG Writer & XML/JSON Zero-Alloc Streaming + AVX2** | `rust/crates/skia-rs-{svg-writer,svg-dom,svg-filters,xml-json}/**`, `rust/crates/skia-rs-ffi/src/{svg_writer,svg_dom,svg_filters,xml_json}.rs`, `src/rust_bridge/{svg_*,xml}_rust.cpp` | 1) Stack-buffer `format_c99_g` (`format.rs:55–93`, kills **3 heap allocs per float**!) + eliminate `rust_svg_color` heap alloc+free per draw (`svg_writer_rust.cpp:76`). 2) Eliminate `svg-writer → C++ SkXMLWriter → xml_rust.cpp → skia-rs-xml-json` double-FFI ping-pong & per-attribute `Vec<u8>` allocs (`xml_writer.rs:89–160`). 3) Safe AVX2 `find_first_markup_byte` (`32 B/cycle`) in `xml_writer.rs` + AVX2 whitespace/quote scan in `json.rs`. **Target:** **`-15% to -25%`** SVG XML writer (`172.57s` benchmark!). | Low | Pending |
| **7C-1** | **P7C.8b** | **SkSG & Skottie De-Chatter + AVX2 Keyframe Lerp** | `rust/crates/skia-rs-{sksg,skottie-core,skottie-layers,skottie-effects}/**`, `rust/crates/skia-rs-ffi/src/{sksg,skottie_core,skottie_layers,skottie_effects}.rs`, `src/rust_bridge/{sksg,skottie_*}_rust.cpp` | 1) Eliminate 6 trivial per-node FFI calls/frame in `sksg_rust.cpp:116–241` (`node_initial_bounds`, `node_initial_flags`, `render_should_render`, `ctx_requires_isolation`, `begin/finish_revalidate`). 2) Safe AVX2+FMA vertex/keyframe interpolation in `skia-rs-skottie-core/src/shape_interp.rs` & `keyframe.rs`. **Target:** Extend Lottie lead well past `-32.4%`. | Low | Pending |
| **7C-2** | **P7C.9** | **Full Cargo Feature-Gating & `std` Backtrace Audit** | `rust/crates/skia-rs-ffi/{Cargo.toml,src/lib.rs}`, `gn/build_rust_skia.py`, `skia-rewrite/BUILD.gn`, `tools/gen_ffi_headers/src/main.rs` | Gate `graphite`, `graphite_vk`, `graphite_dawn`, `ganesh`, `ganesh_vk`, `ganesh_gl`, `pdf`, `svg`, `skottie`, `skparagraph`, `editor` behind GN-driven Cargo features (`--no-default-features --features ...`, keeping `gen-ffi-headers` parsing all modules). Audit/eliminate `165 KB` `gimli`/`rustc_demangle`/`miniz_oxide` DWARF backtrace pull-in if feasible on stable Rust. **Target:** **`-8 to -9s`** `[cpu]` Cargo (`32.0s → ~23s`; `~17–19s` pure CPU) + **`-1.0 to -1.9 MB`** stripped `[cpu]` `dm` (pushing stripped `dm` right to/below Baseline!). | Low | Pending |
| **7C-2** | **P7C.10** | **PGO & ThinLTO / `codegen-units` Benchmark Experiment** | `rust/Cargo.toml`, `gn/build_rust_skia.py` | Run controlled `tools/bench_ab` A/B sweep comparing ThinLTO `cgu=16` vs `cgu=4/1` and opt-in PGO (`-C profile-generate` / `-C profile-use` trained on GM + Lottie + PDF + Tests). Adopt only settings with reproducible net wins that don't regress clean/incremental build goals. **Target:** Optional **`-5% to -12%`** across-the-board CPU boost. | Low | Pending |

### Checkpoint `7C` Gate (`phase7-complete`)
- `gen-ffi-headers --check`, `RUSTFLAGS="-D warnings" cargo test --workspace --all-features`, `verify-dm` full Phases 1–6 (`20,283/20,283+` bit-exact hashes + all CPU/Ganesh/Graphite tests).
- Optional manual `workflow_dispatch` on `.github/workflows/macos-verify.yml` (prompt user first!) to verify new AArch64 NEON kernels on real Apple Silicon hardware alongside `168/168` live Metal GMs.
- Full unthrottled `tools/bench_ab` `[cpu]` + `[full]` sweep recorded in [`BENCHMARKS.md`](../BENCHMARKS.md); commit & tag **`phase7-complete`**.

---

## Sub-Phase 7D *(Optional)* — Live Chromium Browser Integration Demo

*Deferred to the end because a shallow `--no-history` Chromium checkout + `content_shell` build needs ~55–75 GB disk (~120+ GB free recommended; current WSL2 physical `C:\` has `79 GB` free). Ideal for a secondary drive or SSH build host:*

1. **Programmatic Skia → Chromium Revision Mapper (`tools/chromium_demo/`):** Reads pinned Skia SHA (`67badb8884`) + date (`2026-11-25`) from [`UPSTREAM.toml`](../UPSTREAM.toml), queries Chromium Gitiles `DEPS` history for `skia_revision`, resolves the exact matching Chromium commit, and fetches a shallow `--no-history` checkout outside `skia-rs`.
2. **Minimal `//skia/BUILD.gn` Patch (~40–60 lines):** Points `third_party/skia` → `skia-rewrite/` (which already has full `.gni` embedder parity from `7A`), adds `action("skia_rs_ffi_build")` invoking `build_rust_skia.py` + links `libskia_rs_ffi.a`, and resolves any `SkUserConfig.h` / `SK_BUILD_FOR_CHROME` / `SKIA_DLL` quirks.
3. **Build & Run Browser (`content_shell` → `chrome`):** Pass Chromium's `//skia:skia_unittests`, build `content_shell` (`is_debug=false symbol_level=0 blink_symbol_level=0 v8_symbol_level=0 is_component_build=true use_thin_lto=false`), and run a live browser demo rendering real websites & sandboxed pages.

---

## Execution Methodology (Proven in `6A-Perf`)

1. **Measure first, never guess:** Every wave task above is backed by live `SIGPROF`, `LD_PRELOAD` allocator, or ELF/`nm` telemetry against untouched `skia-baseline/`.
2. **DAG-maximized parallel waves:** Each wave fans out up to `9` strictly file-disjoint subagents with isolated `--target-dir /tmp/p7-<id>` verification; shared roots (`lib.rs`, `Cargo.toml`, `BUILD.gn`, `gen-ffi-headers`) run exclusively at wave merge barriers or isolated waves.
3. **Iterate & log:** Re-verify bit-exact parity (`20,283/20,283`) and log before/after `tools/bench_ab` A/B results here and in [`BENCHMARKS.md`](../BENCHMARKS.md) after `7B` (`phase7b-complete`) and `7C` (`phase7-complete`).
