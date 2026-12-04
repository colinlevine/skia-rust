# Skia Rust Rewrite — Porting Plan & Status

This document tracks the dependency graph, module porting order, architecture, and live verification status for rewriting Skia (everything except `third_party/`) in safe Rust behind Skia's unchanged C++ API in `include/`.

---

## Baseline & Verification Status

| Phase | Target | Baseline Coverage | Status |
|---|---|---|---|
| **Phase 1** | CPU raster backend (`config 8888`) — 314 files | Covered: `skia-baseline/out/dm/dm.json` (`1000` `8888` GM MD5 hashes) + `2644` CPU unit tests via `dm --src gm tests --nogpu --config 8888` | **Complete (`19/19` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md))** |
| **Phase 2** | Image codecs (`src/codec/`, `src/encode/`) — 62 files | Covered: `baselines/phase2-codecs/` (`7,032` `image`/`colorImage` hashes across `9,820` tasks + `494` codec/encode tests) | **Complete (`9/9` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md))** |
| **Phase 3** | SkSL shader compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`) — 128 files | Covered: `baselines/phase3-sksl/sksl_hashes.tsv` (`3,792` hashes across all `962` `resources/sksl/` shaders × 6 backends + mesh IR) + `~750+` SkSL/Runtime tests | **Complete (`13/13` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md))** |
| **Phase 4** | GPU backends (Ganesh `4A`, then Graphite `4B`; `src/gpu/`, `src/text/gpu/`, `SkSLGraphiteModules`) — 560 files (`463` Linux-active across Vulkan, OpenGL/EGL & Dawn; `97` OS-specific/off-by-default deferred) | Covered (`4A` + `4B`): `baselines/phase4-gpu/` (`4,245` Ganesh GM hashes across `vk`/`gl`/`gles`/`mock` + `685` Ganesh GPU tests; `2,055` Graphite GM hashes across Lavapipe `grvk` + `grdawn_vk` + `552` Graphite GPU tests) | **Complete (`4A`: `18/18` + `4B`: `11/11` = `29/29` modules, cleaned up, benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md), tagged `phase4-complete`)** |
| **Phase 5** | PDF, SVG, XML, XPS & `modules/` — 248 files | Needs PDF/SVG/module baseline verification before starting | Pending |
| **Phase 6** | Core runtime, SIMD opts & cross-platform ports (`src/ports/`, `src/opts/`, remaining `src/core/` & `src/utils/`, `src/{android,capture,lazy,sfnt}/`, plus deferred Windows D3D12 / Android / macOS Metal GPU backends) — 116 + deferred | Linux/Windows (WSL host) & Android (emulator) verifiable; **macOS/iOS (Metal `.mm` & Apple ports) cannot be fully compiled/tested locally without a Mac at the moment** (pure-Rust crates unit-tested on Linux; Apple bridges labeled untested until macOS CI/hardware) | Pending |

### Reference Baseline Details (from `UPSTREAM.toml` & `BASELINE.toml`)
- **Pinned Skia commit:** `67badb88843a848541ffb57fb0e7a3fc88c48051` (`main`, `2026-11-25`)
- **Baseline GN args:** `is_debug = false skia_use_fontconfig = false skia_use_system_freetype2 = false skia_use_gl = false`
- **Baseline DM flags:** `--src gm tests --nogpu --config 8888 --writePath out/dm`
- **Baseline Machine:** `x86_64, Linux, avx2` (20 cores, 15 GiB RAM)

---

## Architecture & Ground Rules

1. **Unchanged Public C++ API & Protected Paths**
   - `skia-baseline/` (renamed from `baseline/` in commit `88e8216d2ccddd50727971ac52939d5dc4feaf75`) is the untouched reference Skia checkout + reference `dm.json` (`skia-baseline/out/dm/dm.json`) and is **read-only forever**: never write anything into `skia-baseline/` (no build outputs, no scripts, no temp files).
   - `skia-rewrite/` is the working Skia copy, with external dependencies (`third_party/externals`, `buildtools`, `bin/gn`, `third_party/gn`, `third_party/ninja`) symlinked read-only to `skia-baseline/`.
   - All Rust builds live inside `skia-rewrite/out/Rust/` (and per-worktree `skia-rewrite/out/rust-<module>/`), completely separate from `skia-baseline/out/Original/`.
   - Protected invariants enforced before every commit to `main` (and by `tools/verify_dm/`):
     1. `skia-baseline/` never changes after `88e8216d2ccddd50727971ac52939d5dc4feaf75`:
        ```bash
        git diff --quiet 88e8216d2ccddd50727971ac52939d5dc4feaf75 -- skia-baseline
        git status --porcelain -- skia-baseline  # must be empty
        ```
     2. `skia-rewrite/{gm,tests,dm,bench,include}` must stay byte-for-byte identical to `skia-baseline/{gm,tests,dm,bench,include}`.
2. **Safe Rust + Minimal FFI Boundary**
   - The Rust toolchain is pinned in `rust-toolchain.toml` (`1.100.0`).
   - All Rust implementation crates live in a Cargo workspace under `skia-rewrite/rust/crates/*` and carry `#![forbid(unsafe_code)]`.
   - `unsafe` is permitted **only** at the C++/Rust FFI boundary in `skia-rewrite/rust/crates/skia-rs-ffi` (compiled as a single `staticlib` `libskia_rs_ffi.a` via `skia-rewrite/gn/build_rust_skia.py`) and thin C++ adapter shims in `skia-rewrite/src/rust_bridge/`.
3. **Per-Module GN Build Flags**
   - `skia-rewrite/gn/skia_rust.gni` defines one boolean flag per module (e.g. `skia_rust_md5`, `skia_rust_math`, `skia_rust_geometry`, `skia_rust_path`, `skia_rust_region`, etc.) plus a convenience umbrella flag `skia_rust_phase1`.
   - When `skia_rust_<module> = false`, GN compiles Skia's original C++ `.cpp` file(s).
   - When `skia_rust_<module> = true`, GN swaps in `skia-rewrite/src/rust_bridge/<module>_rust.cpp` and links `libskia_rs_ffi.a`. Original and Rust builds coexist side by side.
4. **Parallel Fan-Out & Shared File Ownership**
   - **Layer 0 & Layer 1 (Foundations):** Single agent to establish the bridge, verification script, and core math/geometry types cleanly.
   - **Layers 2–5:** Up to **4 agents in parallel**, each in its own `git worktree`, branch (`port/<module>`), and build directory (`skia-rewrite/out/rust-<module>`), with `-j 5` per worker across 20 cores.
   - **Shared file owner:** The coordinator / designated bridge owner manages edits to existing lines in `skia-rewrite/BUILD.gn`, `skia-rewrite/gn/skia_rust.gni`, `skia-rewrite/rust/Cargo.toml`, and `skia-rewrite/rust/crates/skia-rs-ffi/src/lib.rs`. Module agents add self-contained crates (`skia-rewrite/rust/crates/skia-rs-<mod>/`), FFI submodules (`skia-rewrite/rust/crates/skia-rs-ffi/src/<mod>.rs`), and bridge shims (`skia-rewrite/src/rust_bridge/<mod>_rust.cpp`).
   - **Merge & Verify:** Merge one module at a time into `main`, run `cargo run --release --manifest-path tools/verify_dm/Cargo.toml` (`--src gm tests --nogpu --config 8888`, comparing all `1000/1000` `dm.json` hashes against `skia-baseline/out/dm/dm.json` and checking protected paths), update **both `PORTING.md` and the `README.md` Progress section/bar** in the same commit, commit with `<module>: <what changed> (DM: X/Y match)`, push `main`, and delete the merged branch and worktree.
5. **Per-Phase Performance A/B Check**
   - Once a phase is 100% ported and passes full correctness verification, run the safe Rust benchmark harness (`cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --all`) comparing the untouched C++ baseline (`skia-baseline/`) against the Rust rewrite (`skia-rewrite/`, after cleanup) and record the results in `BENCHMARKS.md`:
     - **Execution time & peak memory:** Median of 3 runs of `skia-baseline/out/Original/dm` vs `skia-rewrite/out/Rust/dm` on `--src gm --nogpu --config 8888` and `--src tests --nogpu --config 8888` (plus peak RSS reported by `dm`, and phase-appropriate workloads/microbenchmarks where applicable).
     - **Compile time:** Clean `libskia.a` and full `dm` build times (breaking out Rust `cargo build --release` vs C++ `ninja` time) compared against clean C++ baseline builds (timed in isolated `/tmp` symlink trees so `skia-baseline/` remains read-only), plus single-file incremental rebuild time.
     - **Binary size:** Unstripped and stripped `dm` binary size and `libskia_rs_ffi.a` size.
   - Any major performance regression (runtime or compile time) is investigated and resolved before moving to the next phase.
6. **Post-Phase Cleanup**
   - While a phase is actively being ported, the original C++ `.cpp` files remain in `skia-rewrite/src/` so GN can compile unported neighbors incrementally and toggle individual modules between C++ and Rust for fast bisecting.
   - Once a phase is 100% ported and passes full verification:
     1. Tag the current `main` as `phase<N>-pre-cleanup` (so the toggleable C++/Rust state remains permanently addressable if ever needed for bisecting).
     2. In a dedicated cleanup commit, delete only that phase's ported `.cpp` implementation files from `skia-rewrite/src/`, remove their entries from `skia-rewrite/gn/*.gni`, and remove their `skia_rust_<module>` flags from `skia-rewrite/gn/skia_rust.gni` / `BUILD.gn` so Rust is unconditional for completed phases.
     3. Keep any private headers (`src/**/*.h`) still included by unported C++ and keep all unported C++ code/directories in place until they are rewritten. `skia-baseline/` and `skia-rewrite/{include,tests,gm,dm,bench}` stay untouched.
     4. Verify the cleanup commit with a full clean build and full `tools/verify_dm/` verification (`1000/1000` DM match + all CPU unit tests + protected paths), and log the Phase `<N>` Performance A/B Check (Section 5) results in `BENCHMARKS.md`. If the build fails to link, a deleted file still had unported code: restore it and port the remainder first.
     5. Once cleanup and `BENCHMARKS.md` are committed and pushed, tag `main` as `phase<N>-complete` (and push the tag) as the permanent milestone marker for that phase.

---

## Phase 1: CPU Raster Backend (`config 8888`) — Dependency Graph

```mermaid
flowchart TD
    L0_WS["0.1 Workspace Setup & Verify Script"] --> L0_BR["0.2 Rust Workspace & GN FFI Bridge"]
    L0_BR --> L1_MATH["1.1 skia-rs-math (Scalar, Half, MD5, Bezier, Cubic/Quad)"]
    L1_MATH --> L1_GEO["1.2 skia-rs-geometry (Point, Rect, RRect, Matrix, M44, Clippers)"]

    %% Layer 2 (Parallel Fan-Out - 4 Agents)
    L1_GEO --> L2_COLOR["2.1 skia-rs-color (Color, ColorSpace, BlendMode, Swizzle, ConvertPixels)"]
    L1_GEO --> L2_PATH["2.2 skia-rs-path (Path, PathBuilder, Iter, Measure, Stroke, Dash)"]
    L1_GEO --> L2_REGION["2.3 skia-rs-region (Region, AAClip, RasterClip, ClipStack, RTree)"]
    L1_MATH --> L2_CORE["2.4 skia-rs-core-types (Data, Stream, Read/WriteBuffer, Paint, Mask, BlurMask)"]
    L2_COLOR -.-> L2_CORE

    %% Layer 3 (Parallel Fan-Out - 4 Agents)
    L2_PATH --> L3_PATHOPS["3.1 skia-rs-pathops (PathOps: Op, Simplify, AsWinding)"]
    L2_PATH --> L3_SCAN["3.2 skia-rs-scan (Edge, AnalyticEdge, Scan_Path/AntiPath/AAA/Hairline)"]
    L2_REGION --> L3_SCAN
    L2_COLOR --> L3_RASTER["3.3 skia-rs-raster (RasterPipeline, Blitters, BlitRow/Mask, Opts)"]
    L2_REGION --> L3_RASTER
    L2_COLOR --> L3_IMAGE["3.4 skia-rs-image (Pixmap, Bitmap, Mipmap, Image_Raster, Surface_Raster)"]
    L2_CORE --> L3_IMAGE

    %% Layer 4 (Parallel Fan-Out - 4 Agents)
    L3_RASTER --> L4_SHADERS["4.1 skia-rs-shaders (Shaders & Linear/Radial/Sweep/Conical Gradients)"]
    L3_IMAGE --> L4_SHADERS
    L3_RASTER --> L4_CF["4.2 skia-rs-colorfilters (ColorFilters, ColorMatrix, Blenders)"]
    L2_PATH --> L4_EFF["4.3 skia-rs-effects (PathEffects, MaskFilters, BlurEngine, Shadows)"]
    L2_CORE --> L4_EFF
    L4_SHADERS --> L4_EFF
    L3_IMAGE --> L4_IF["4.4 skia-rs-imagefilters (ImageFilters & FilterResult)"]
    L4_CF --> L4_IF
    L4_SHADERS --> L4_IF
    L4_EFF --> L4_IF

    %% Layer 5 (Converge on Canvas)
    L2_PATH --> L5_TEXT["5.1 skia-rs-text (Font, Glyph, Strike, StrikeCache, TextBlob, GlyphRunPainter)"]
    L3_RASTER --> L5_TEXT
    L4_IF --> L5_PIC["5.2 skia-rs-picture (SkRecord, Picture, PictureRecorder, Playback)"]
    L3_SCAN --> L5_CANVAS["5.3 skia-rs-canvas (SkDraw, BitmapDevice, SkCanvas, RasterContext)"]
    L3_RASTER --> L5_CANVAS
    L3_IMAGE --> L5_CANVAS
    L4_IF --> L5_CANVAS
    L5_TEXT --> L5_CANVAS
    L5_PIC --> L5_CANVAS
```

---

## Phase 1: Module Porting Order & Status Tracker *(16 unique subagents + 1 coordinator = 17 logical agents, max 2 concurrent from Layer 3 onward)*

### Layer 0 — Foundations & Infrastructure (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| 0.1 | `workspace-setup` | — | `skia-baseline/` rename + `skia-rewrite/` working copy + `tools/verify_dm/` (safe Rust) + `rust-toolchain.toml` (`1.100.0`) | — | Solo | **Done** |
| 0.2 | `rust-bridge` | `skia_rust_md5` | `skia-rewrite/rust/Cargo.toml`, `crates/skia-rs-ffi`, `gn/skia_rust.gni`, `BUILD.gn` `skia_rs_ffi`, `SkMD5` bridge smoke test | 0.1 | Solo | **Done** |

### Layer 1 — Core Math & Geometry (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| 1.1 | `skia-rs-math` | `skia_rust_math` | `SkScalar`, `SkFloatingPoint`, `SkHalf`, `SkSafeMath`, `SkMathPriv`, `SkMD5`, `SkChecksum`, `SkBase64`, `SkCubicMap`, `SkQuads`, `SkCubics`, `SkBezierCurves`, `SkUTF`, `SkFloatToDecimal` | 0.2 | Solo | **Done** (`DM: 1000/1000`) |
| 1.2 | `skia-rs-geometry` | `skia_rust_geometry` | `SkPoint`, `SkPoint3`, `SkRect`, `SkRRect`, `SkRSXform`, `SkMatrix`, `SkMatrixInvert`, `SkM44`, `SkMatrix22`, `SkGeometry`, `SkLineClipper`, `SkQuadClipper`, `SkCubicClipper`, `SkEdgeClipper`, `SkVertices`, `SkVertState` | 1.1 | Solo | **Done** (`DM: 1000/1000`) |

### Layer 2 — Core Primitives & Data Structures (4 Subagents, 4-way Parallel)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| 2.1 | `skia-rs-color` | `skia_rust_color` | `SkColor`, `SkColorSpace`, `SkColorSpaceXformSteps`, `SkColorTable`, `SkUnPreMultiply`, `SkImageInfo`, `SkBlendMode`, `SkBlendModeBlender`, `SkSwizzle`, `SkSwizzler_opts`, `SkConvertPixels`, `SkYUVMath`, `SkYUVAInfo`, `SkYUVAPixmaps`, `SkMasks` | 1.1, 1.2 | Wave A (4-way) | **Done** (`DM: 1000/1000`) |
| 2.2 | `skia-rs-path` | `skia_rust_path` | `SkPath`, `SkPathBuilder`, `SkPathData`, `SkPathDump`, `SkPathIter`, `SkPathRaw`, `SkPathRawShapes`, `SkPathPriv`, `SkPathMeasure`, `SkContourMeasure`, `SkPathUtils`, `SkPath_interpolate`, `SkPath_serial`, `SkStroke`, `SkStrokeRec`, `SkStrokerPriv`, `SkDashPath`, `SkParsePath` | 1.1, 1.2 | Wave A (4-way) | **Done** (`DM: 1000/1000`) |
| 2.3 | `skia-rs-region` | `skia_rust_region` | `SkRegion`, `SkRegion_path`, `SkAAClip`, `SkRasterClip`, `SkClipStack`, `SkClipStackUtils`, `SkRTree`, `SkBBHFactory` | 1.2 | Wave A (4-way) | **Done** (`DM: 1000/1000`) |
| 2.4 | `skia-rs-core-types` | `skia_rust_core_types` | `SkData`, `SkDataTable`, `SkStream`, `SkBuffer`, `SkReadBuffer`, `SkWriteBuffer`, `SkWriter32`, `SkString`, `SkStringUtils`, `SkFlattenable`, `SkPaint`, `SkPaintPriv`, `SkDescriptor`, `SkMask`, `SkBlurMask`, `SkGaussFilter`, `SkMaskGamma`, `SkMaskCache` | 1.1 | Wave A (4-way) | **Done** (`DM: 1000/1000`) |

### Layer 3 — Rasterization Core, PathOps & Pixel Surfaces (5 Subagents: 3.4 split into `bitmap` + `image`, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| 3.1 | `skia-rs-pathops` | `skia_rust_pathops` | All of `src/pathops/*` (`Op`, `Simplify`, `AsWinding`, `TightBounds`, `SkOpBuilder`) | 1.2, 2.2 | Wave B (2-way) | **Done** (`DM: 1000/1000`) |
| 3.2 | `skia-rs-scan` | `skia_rust_scan` | `SkEdge`, `SkAnalyticEdge`, `SkEdgeBuilder`, `SkAlphaRuns`, `SkScan`, `SkScan_Path`, `SkScan_AntiPath`, `SkScan_AAAPath`, `SkScan_Hairline`, `SkScan_Antihair`, `SkDistanceFieldGen` | 1.2, 2.2, 2.3 | Wave B (2-way) | **Done** (`DM: 1000/1000`) |
| 3.3 | `skia-rs-raster` | `skia_rust_raster` | `SkRasterPipeline`, `SkRasterPipelineBlitter`, `SkBlitter`, `SkBlitter_ARGB32`, `SkBlitter_A8`, `SkBlitter_Sprite`, `SkSpriteBlitter_ARGB32`, `SkBlitRow_D32`, `SkBlitRow_opts`, `SkBlitMask_opts`, `SkMemset_opts`, `SkOpts` | 1.2, 2.1, 2.3 | Wave B (2-way) | **Done** (`DM: 1000/1000`) |
| 3.4 | `skia-rs-image` (`skia-rs-bitmap` + `skia-rs-image`) | `skia_rust_image` | `SkPixmap`, `SkPixmapDraw`, `SkPixelRef`, `SkMallocPixelRef`, `SkBitmap`, `SkBitmapCache`, `SkBitmapProcState`, `SkMipmap*`, `SkSpecialImage`, `SkImageGenerator`, `SkImage*`, `SkRescaleAndReadPixels`, `SkSurface*` | 1.2, 2.1, 2.4 | Wave B (2-way, 2 subagents) | **Done** (`DM: 1000/1000`) |

### Layer 4 — Shaders, Color Filters, Path/Mask Effects & Image Filters (4 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| 4.1 | `skia-rs-shaders` | `skia_rust_shaders` | `SkShader`, `SkShaderBase`, `SkColorShader`, `SkEmptyShader`, `SkBlendShader`, `SkColorFilterShader`, `SkCoordClampShader`, `SkLocalMatrixShader`, `SkTransformShader`, `SkTriColorShader`, `SkWorkingColorSpaceShader`, `SkImageShader`, `SkBitmapProcShader`, `SkPictureShader`, `SkPerlinNoiseShaderImpl`, `SkGainmapShader`, `src/shaders/gradients/*` | 2.1, 3.3, 3.4 | Wave C (2-way) | **Done** (`DM: 1000/1000`) |
| 4.2 | `skia-rs-colorfilters` | `skia_rust_colorfilters` | `SkColorFilter`, `src/effects/colorfilters/*` (except `SkRuntimeColorFilter` → Phase 3), `SkColorMatrix`, `SkColorMatrixFilter`, `SkHighContrastFilter`, `SkBlenders` | 2.1, 3.3 | Wave C (2-way) | **Done** (`DM: 1000/1000`) |
| 4.3 | `skia-rs-effects` | `skia_rust_effects` | `SkPathEffect`, `Sk1DPathEffect`, `Sk2DPathEffect`, `SkCornerPathEffect`, `SkDashPathEffect`, `SkDiscretePathEffect`, `SkTrimPathEffect`, `SkMaskFilter`, `SkBlurMaskFilterImpl`, `SkMaskBlurFilter`, `SkBlurEngine`, `SkEmbossMask*`, `SkShaderMaskFilterImpl`, `SkTableMaskFilter`, `SkDrawShadowInfo`, `SkShadowTessellator`, `SkShadowUtils` | 2.2, 2.4, 4.1 | Wave D (2-way) | **Done** (`DM: 1000/1000`) |
| 4.4 | `skia-rs-imagefilters` | `skia_rust_imagefilters` | `SkImageFilter`, `SkImageFilterTypes`, `SkImageFilterCache`, `SkLocalMatrixImageFilter`, `src/effects/imagefilters/*` (except `SkRuntimeImageFilter` → Phase 3) | 3.4, 4.1, 4.2, 4.3 | Wave D (2-way) | **Done** (`DM: 1000/1000`) |

### Layer 5 — Text, Picture Recording & Canvas (3 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| 5.1 | `skia-rs-text` | `skia_rust_text` | `SkFont`, `SkFontMetricsPriv`, `SkFontDescriptor`, `SkFontMgr`, `SkTypeface`, `SkTypefaceCache`, `SkGlyph`, `SkScalerContext`, `SkStrike`, `SkStrikeCache`, `SkStrikeSpec`, `SkTextBlob`, `GlyphRun`, `SkGlyphRunPainter`, `SkTextUtils` | 1.2, 2.2, 2.4, 3.3 | Wave E (2-way) | **Done** (`DM: 1000/1000`) |
| 5.2 | `skia-rs-picture` | `skia_rust_picture` | `SkRecord`, `SkRecords`, `SkRecordCanvas`, `SkRecordDraw`, `SkRecordOpts`, `SkPicture`, `SkPictureRecorder`, `SkPictureRecord`, `SkPicturePlayback`, `SkPictureData`, `SkPictureFlat`, `SkDrawable`, `SkRecordedDrawable`, `SkAnnotation`, `SkLatticeIter`, `SkMultiPictureDocument` | 2.2, 2.4, 4.1, 4.3, 4.4 | Wave E (2-way) | **Done** (`DM: 1000/1000`) |
| 5.3 | `skia-rs-canvas` | `skia_rust_canvas` | `SkDraw`, `SkDraw_atlas`, `SkDraw_text`, `SkDraw_vertices`, `SkDevice`, `SkBitmapDevice`, `SkClipStackDevice`, `SkCanvas`, `SkCanvas_Raster`, `SkCanvasPriv`, `SkOverdrawCanvas`, `SkNWayCanvas`, `SkNoDrawCanvas`, `SkNullCanvas`, `SkPaintFilterCanvas`, `SkCanvasStack`, `SkRecorder`, `RasterContext`, `src/cpu/Recorder` | 3.2, 3.3, 3.4, 4.4, 5.1, 5.2 | Wave F (2-way w/ 5.2) | **Done** (`DM: 1000/1000`) |

---

## Sub-Module Granularity Note

Large modules (such as `skia-rs-geometry`, `skia-rs-path`, `skia-rs-raster`, `skia-rs-shaders`, and `skia-rs-canvas`) will be merged in **incremental, independently verified commits** (e.g. `SkMatrix`, `SkRect`, `SkRRect` individually; `SkPathIter`, `SkPathBuilder`, `SkStroke` individually) so every commit on `main` is small, reviewable, and verified against the full `1000/1000` DM `8888` baseline + `2644/2644` CPU unit tests.

---

## Phase 2: Image Codecs & Encoders (`src/codec/`, `src/encode/`) — Dependency Graph

Phase 2 covers all **62** files in `src/codec/` (49) and `src/encode/` (13): **50** actively compiled in the baseline Linux build plus **12** disabled-by-default stubs/alternate backends (`3` `*_none.cpp`, `7` upstream Bazel-Rust wrappers, `2` disabled AVIF/JXL wrappers).

```mermaid
flowchart TD
    P2_0["P2.0 Codec Baseline (--src image colorImage, 9,581 tasks) & GN Flags"]

    %% Layer 1 (Parallel Fan-Out - 2 Agents)
    P2_0 --> P2_CORE["P2.1 skia-rs-codec-core (13 files: SkCodec, Swizzler, Sampler, AndroidCodec, SkEncoder)"]
    P2_0 --> P2_META["P2.2 skia-rs-codec-meta (10 files: Exif, Tiff, ColorProfile, Gainmap, HDR/AGTM, Xmp, SkICC)"]

    %% Layer 2 (Parallel Waves - 2 Agents max per wave)
    P2_CORE --> P2_BMP["P2.3 skia-rs-codec-bmp (7 files: BMP/Mask/RLE/Standard, WBMP, ICO)"]
    P2_META --> P2_BMP

    P2_CORE --> P2_PNG["P2.4 skia-rs-codec-png (5 files: PngCodecBase, ChunkReader, PngCodec, PngEncoder*)"]
    P2_META --> P2_PNG

    P2_CORE --> P2_JPG["P2.5 skia-rs-codec-jpeg (11 files: JpegCodec, SegmentScan, MPF, Xmp, Metadata, JpegEncoder, GainmapEncoder)"]
    P2_META --> P2_JPG

    P2_CORE --> P2_WEBP["P2.6 skia-rs-codec-webp (2 files: WebpCodec, WebpEncoderImpl)"]
    P2_META --> P2_WEBP

    P2_CORE --> P2_GIF["P2.7 skia-rs-codec-gif (1 file: WuffsCodec GIF/animation)"]
    P2_META --> P2_GIF

    P2_CORE --> P2_RAW["P2.8 skia-rs-codec-raw (1 file: RawCodec DNG/PIEX)"]
    P2_META --> P2_RAW
    P2_JPG --> P2_RAW

    %% Convergence: Cleanup & Performance A/B
    P2_BMP --> P2_DONE["Phase 2 Cleanup (phase2-pre-cleanup -> delete .cpp/toggles -> BENCHMARKS.md -> phase2-complete)"]
    P2_PNG --> P2_DONE
    P2_JPG --> P2_DONE
    P2_WEBP --> P2_DONE
    P2_GIF --> P2_DONE
    P2_RAW --> P2_DONE
```

---

## Phase 2: Module Porting Order & Status Tracker *(8 unique subagents + 1 coordinator = 9 logical agents, max 2 concurrent; 0 restarts)*

### Layer 0 — Baseline Verification & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P2.0 | `codec-baseline` | `skia_rust_codec_*` | Generate reference baseline hashes for `--src image colorImage --nogpu --config 8888 --images resources/images --colorImages resources/images --match ~progressive_kitten_missing_eof` (**9,820 tasks**, **7,032 unique MD5 hashes** across 180 images) from read-only `skia-baseline/out/Original/dm` into git-ignored `baselines/phase2-dm/dm.json`; extend `tools/verify_dm/` with `--phase2` mode checking `1,000` GMs + `7,032` image/colorImage hashes + all `2,644` CPU unit tests (`494` codec/encode tests across 70 test files); add Phase 2 per-module flags to `gn/skia_rust.gni` | Phase 1 | Solo | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |

### Layer 1 — Codec Framework, Swizzlers & Metadata/HDR/ICC (2 Subagents, 2-way Parallel)
| # | Module / Crate | GN Flag | Key Skia Files Covered (23 files) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P2.1 | `skia-rs-codec-core` | `skia_rust_codec_core` | **13 files (100% pure Rust):** `SkCodec`, `SkEncodedInfo`, `SkColorPalette`, `SkSampler`, `SkSwizzler`, `SkMaskSwizzler`, `SkPixmapUtils`, `SkCodecImageGenerator`, `SkImageGenerator_FromEncoded`, `SkAndroidCodec`, `SkAndroidCodecAdapter`, `SkSampledCodec`, `SkEncoder` | P2.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |
| P2.2 | `skia-rs-codec-meta` | `skia_rust_codec_meta` | **10 files (100% pure Rust):** `SkExif`, `SkTiffUtility`, `SkParseEncodedOrigin`, `SkCodecColorProfile`, `SkGainmapInfo`, `SkHdrMetadata`, `SkHdrAgtm`, `SkHdrAgtmParse`, `SkXmp`, `SkICC` | P2.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |

### Layer 2 — Format Decoders & Encoders (6 Subagents, 2-way Parallel Waves)
| # | Module / Crate | GN Flag | Key Skia Files Covered (27 active + 3 `*_none` stubs) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P2.3 | `skia-rs-codec-bmp` | `skia_rust_codec_bmp` | **7 files (100% pure Rust):** `SkBmpBaseCodec`, `SkBmpCodec`, `SkBmpMaskCodec`, `SkBmpRLECodec`, `SkBmpStandardCodec`, `SkWbmpCodec`, `SkIcoCodec` | P2.1, P2.2 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |
| P2.4 | `skia-rs-codec-png` | `skia_rust_codec_png` | **5 files (+ `SkPngEncoder_none`):** `SkPngCodecBase`, `SkPngCompositeChunkReader`, `SkPngCodec`, `SkPngEncoderBase`, `SkPngEncoderImpl` *(safe Rust PNG codec/encoder state machine & chunk/ICC/gainmap logic; thin `third_party/libpng` boundary for bit-exact parity)* | P2.1, P2.2 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |
| P2.5 | `skia-rs-codec-jpeg` | `skia_rust_codec_jpeg` | **11 files (+ `SkJpegEncoder_none`):** `SkJpegCodec`, `SkJpegDecoderMgr`, `SkJpegMetadataDecoderImpl`, `SkJpegMultiPicture`, `SkJpegSegmentScan`, `SkJpegSourceMgr`, `SkJpegUtility`, `SkJpegXmp`, `SkJPEGWriteUtility`, `SkJpegEncoderImpl`, `SkJpegGainmapEncoder` *(pure Rust segment scanner, MPF, XMP, metadata & gainmap logic; thin `third_party/libjpeg-turbo` IDCT/Huffman boundary for bit-exact parity)* | P2.1, P2.2 | Wave C (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |
| P2.6 | `skia-rs-codec-webp` | `skia_rust_codec_webp` | **2 files (+ `SkWebpEncoder_none`):** `SkWebpCodec`, `SkWebpEncoderImpl` *(safe Rust animation/frame/color/swizzle/encode state machine; thin `third_party/libwebp` boundary)* | P2.1, P2.2 | Wave C (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |
| P2.7 | `skia-rs-codec-gif` | `skia_rust_codec_gif` | **1 file:** `SkWuffsCodec` *(safe Rust GIF frame holder, disposal, incremental/scaled decode state machine; thin `third_party/wuffs` boundary)* | P2.1, P2.2 | Wave D (pipelined w/ P2.5) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |
| P2.8 | `skia-rs-codec-raw` | `skia_rust_codec_raw` | **1 file:** `SkRawCodec` *(safe Rust RAW/DNG orientation, dimension, color/swizzle & preview selection; thin `third_party/{dng_sdk,piex}` boundary)* | P2.1, P2.2, P2.5 | Wave D (pipelined w/ P2.7) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`) |

### Disabled-by-Default Files in `src/codec/` & `src/encode/` (12 of 62 files)
- **3 `*_none.cpp` stubs** (`SkPngEncoder_none.cpp`, `SkJpegEncoder_none.cpp`, `SkWebpEncoder_none.cpp`): **Removed during Phase 2 cleanup.**
- **7 upstream Bazel-Rust wrappers** (`SkBmpRustCodec.cpp`, `SkBmpRustDecoder.cpp`, `SkCodecColorProfileRust.cpp`, `SkPngRustCodec.cpp`, `SkPngRustDecoder.cpp`, `SkPngRustEncoder.cpp`, `SkPngRustEncoderImpl.cpp`): **Pruned during Phase 2 cleanup** now that our unconditional safe Rust BMP/PNG/ICC codecs replace them (along with their `.cpp` references in `gn/codec.gni` & `gn/core.gni`).
- **2 optional external-library wrappers** (`SkCrabbyAvifCodec.cpp` [`skia_use_crabbyavif = false`], `SkJpegxlCodec.cpp` [`skia_use_libjxl_decode = false`]): Not compiled in baseline; left untouched until AVIF/JXL baselines are established.

### Phase 2 Architectural Notes
- **Bit-exact parity & `third_party/` boundary:** Per project scope (*rewrite all of Skia except `third_party/`*), every Skia codec/encoder C++ file (`src/codec/`, `src/encode/`) is rewritten in `#![forbid(unsafe_code)]` Rust crates with zero external crates.io dependencies. Pure-Skia codecs (core framework, swizzlers, EXIF/TIFF/XMP/ICC/HDR/AGTM/gainmaps, BMP/WBMP/ICO, JPEG container/MPF/segment scanning) run 100% in safe Rust, while low-level bitstream engines in `third_party/` (`libpng`, `libjpeg-turbo`, `libwebp`, `wuffs`, `dng_sdk`, `piex`) remain behind thin FFI/bridge calls so all `1,000` GMs + `7,032` `image`/`colorImage` hashes (`9,820` tasks) + `494` codec unit tests stay **100% bit-exact** against `skia-baseline`.
- **Verification, Benchmarks & Cleanup (Complete):** All `9/9` modules passed `tools/verify_dm --phase2`, pre-cleanup state is tagged `phase2-pre-cleanup`, `60` Phase 2 `.cpp` files & toggles were removed, clean rebuild + full verification (`541/541` Rust tests, `2644/2644` CPU tests, `1000/1000` GMs, `7032/7032` image hashes) passed, Phase 2 A/B results are logged in [`BENCHMARKS.md`](BENCHMARKS.md), and completion is tagged `phase2-complete`.

---

## Phase 3: SkSL Compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`) — Dependency Graph

Phase 3 covers all **128** files in `src/sksl/` (121) and `SkRuntime*` / `SkSLTypeShared` (7): **117** actively compiled in the baseline Linux build plus **11** disabled/offline-tool files (`5` offline `src/sksl/lex/*.cpp` lexer-generator tool files to be pruned during cleanup, `4` disabled HLSL/validator wrappers, `2` alternate module-loader files). **100% of all 117 active files have zero `third_party/` dependencies** and will be rewritten in pure `#![forbid(unsafe_code)]` Rust.

```mermaid
flowchart TD
    P3_0["P3.0 SkSL Baseline (962 resources/sksl shaders x 6 backends) & GN Flags"]

    %% Layer 1: Frontend Core, Lexer, IR & Parser (Max 2 concurrent per wave)
    P3_0 --> P3_1["P3.1 skia-rs-sksl-core (17 files: Lexer, Types/Ops, Pool, Modules, SkSLTypeShared)"]
    P3_0 --> P3_2["P3.2 skia-rs-sksl-ir-types (23 files: Type, SymbolTable, Vars, Statements)"]

    P3_1 --> P3_3["P3.3 skia-rs-sksl-ir-expr (23 files: Exprs, Constructors, Swizzles, Functions)"]
    P3_2 --> P3_3

    P3_1 --> P3_4["P3.4 skia-rs-sksl-parser (4 files: Parser, ConstantFolder, Inliner, Compiler)"]
    P3_2 --> P3_4
    P3_3 --> P3_4

    %% Layer 2: Analysis, Transform Passes & Tracing
    P3_2 --> P3_5["P3.5 skia-rs-sksl-analysis (18 files: SkSLAnalysis + 17 analysis/* passes)"]
    P3_3 --> P3_5

    P3_4 --> P3_6["P3.6 skia-rs-sksl-transform (19 files: 16 transform/* + 3 tracing/* files)"]
    P3_5 --> P3_6

    %% Layer 3: Code Generators & RuntimeEffect
    P3_4 --> P3_7["P3.7 skia-rs-sksl-rp (2 files: RasterPipelineBuilder + RPCodeGenerator)"]
    P3_5 --> P3_7
    P3_6 --> P3_7

    P3_6 --> P3_8["P3.8 skia-rs-sksl-glsl (2 files: GLSLCodeGenerator + PipelineStageCodeGenerator)"]
    P3_6 --> P3_9["P3.9 skia-rs-sksl-metal (1 file: MetalCodeGenerator)"]
    P3_6 --> P3_10["P3.10 skia-rs-sksl-spirv (1 file: SPIRVCodeGenerator)"]
    P3_6 --> P3_11["P3.11 skia-rs-sksl-wgsl (1 file: WGSLCodeGenerator)"]

    P3_7 --> P3_12["P3.12 skia-rs-runtime-effect (6 files: SkRuntimeEffect/Shader/ColorFilter/ImageFilter/Blender, KnownEffects)"]
    P3_8 --> P3_12

    %% Convergence: Cleanup & Performance A/B
    P3_9 --> P3_DONE["Phase 3 Cleanup (phase3-pre-cleanup -> delete .cpp/toggles -> BENCHMARKS.md -> phase3-complete)"]
    P3_10 --> P3_DONE
    P3_11 --> P3_DONE
    P3_12 --> P3_DONE
```

---

## Phase 3: Module Porting Order & Status Tracker *(12 unique subagents + 1 coordinator = 13 logical agents, max 2 concurrent; 0 restarts)*

### Layer 0 — Differential Baseline Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.0 | `sksl-baseline` | `skia_rust_sksl_*` | Build a lightweight read-only SkSL differential driver (`tools/verify_sksl/sksl_dump.cpp` + `--phase3` / `--phase3-only` in `tools/verify_dm/`) that compiles all **962** shaders in `resources/sksl/` through `Compiler::convertProgram` (including `errors/` diagnostics & `/*#pragma settings*/` `ShaderCapsTestFactory`) and all 6 active backends (`glsl` 646, `metal` 646, `spirv` 646, `wgsl` 646, `skrp` 892, `stage` 304, plus `ir` 12 for mesh shaders = **3,792 rows**: `2,323` ok + `1,469` err) against read-only `skia-baseline/out/Original/libskia.a` into git-ignored `baselines/phase3-sksl/sksl_hashes.tsv`; verify `verify_dm --phase3` checks `1,000` GMs + `2,644` CPU tests (`~750+` `SkSL*`/`Runtime*` tests) + `7,032` Phase 2 image hashes + all `3,792` Phase 3 golden outputs; add 12 Phase 3 per-module toggles to `gn/skia_rust.gni` | Phase 2 | Solo | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Layer 1 — Frontend Core, Lexer, IR & Parser (4 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (67 active files, ~21,078 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.1 | `skia-rs-sksl-core` | `skia_rust_sksl_core` | **17 files (100% pure Rust):** `SkSLLexer` (hand-written safe Rust lexer replacing the 2,103-line `sksllex` DFA), `SkSLOperator`, `SkSLBuiltinTypes`, `SkSLModule`, `SkSLModuleDataDefault`, `SkSLModuleLoader`, `SkSLPosition`, `SkSLString`, `SkSLUtil`, `SkSLOutputStream`, `SkSLPool`, `SkSLErrorReporter`, `SkSLContext`, `SkSLMangler`, `SkSLSampleUsage`, `SkSLIntrinsicList`, `src/core/SkSLTypeShared` | P3.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.2 | `skia-rs-sksl-ir-types` | `skia_rust_sksl_ir_types` | **23 files (100% pure Rust):** `src/sksl/ir/`: `SkSLType`, `SkSLSymbol`, `SkSLSymbolTable`, `SkSLVariable`, `SkSLVariableReference`, `SkSLVarDeclarations`, `SkSLTypeReference`, `SkSLStructDefinition`, `SkSLInterfaceBlock`, `SkSLLayout`, `SkSLModifierFlags`, `SkSLModifiersDeclaration`, `SkSLExtension`, `SkSLProgram`, `SkSLSetting`, `SkSLBlock`, `SkSLDoStatement`, `SkSLForStatement`, `SkSLIfStatement`, `SkSLSwitchCase`, `SkSLSwitchStatement`, `SkSLDiscardStatement`, `SkSLExpressionStatement` | P3.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.3 | `skia-rs-sksl-ir-expr` | `skia_rust_sksl_ir_expr` | **23 files (100% pure Rust):** `src/sksl/ir/`: `SkSLExpression`, `SkSLLiteral`, `SkSLBinaryExpression`, `SkSLPrefixExpression`, `SkSLPostfixExpression`, `SkSLTernaryExpression`, `SkSLFieldAccess`, `SkSLIndexExpression`, `SkSLSwizzle`, `SkSLChildCall`, `SkSLFunctionCall`, `SkSLFunctionDeclaration`, `SkSLFunctionDefinition`, `SkSLConstructor`, `SkSLConstructorArray`, `SkSLConstructorArrayCast`, `SkSLConstructorCompound`, `SkSLConstructorCompoundCast`, `SkSLConstructorDiagonalMatrix`, `SkSLConstructorMatrixResize`, `SkSLConstructorScalarCast`, `SkSLConstructorSplat`, `SkSLConstructorStruct` | P3.1, P3.2 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.4 | `skia-rs-sksl-parser` | `skia_rust_sksl_parser` | **4 files (100% pure Rust):** `SkSLParser` (recursive-descent parser), `SkSLConstantFolder`, `SkSLInliner`, `SkSLCompiler` | P3.1, P3.2, P3.3 | Wave C (pipelined w/ P3.6) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Layer 2 — Analysis, Transform Passes & Debug Tracing (2 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (37 active files, ~5,723 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.5 | `skia-rs-sksl-analysis` | `skia_rust_sksl_analysis` | **18 files (100% pure Rust):** `SkSLAnalysis` + all 17 `src/sksl/analysis/*` passes (`CanExitWithoutReturningValue`, `CheckProgramStructure`, `CheckSymbolTableCorrectness`, `FinalizationChecks`, `GetLoopControlFlowInfo`, `GetLoopUnrollInfo`, `GetReturnComplexity`, `HasSideEffects`, `IsConstantExpression`, `IsDynamicallyUniformExpression`, `IsSameExpressionTree`, `IsTrivialExpression`, `ProgramUsage`, `ReturnsInputAlpha`, `Specialization`, `SwitchCaseContainsExit`, `SymbolTableStackBuilder`) | P3.1, P3.2 | Wave B (2-way w/ P3.3) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.6 | `skia-rs-sksl-transform` | `skia_rust_sksl_transform` | **19 files (100% pure Rust):** all 16 `src/sksl/transform/*` passes (`AddConstToVarModifiers`, `EliminateDead*`, `EliminateEmptyStatements`, `EliminateUnnecessaryBraces`, `EliminateUnreachableCode`, `FindAndDeclareBuiltin*`, `HoistSwitchVarDeclarationsAtTopLevel`, `RenamePrivateSymbols`, `ReplaceConstVarsWithLiterals`, `ReplaceSplatCastsWithSwizzles`, `RewriteIndexedSwizzle`, `Transform`) + all 3 `src/sksl/tracing/*` files (`SkSLDebugTracePlayer`, `SkSLDebugTracePriv`, `SkSLTraceHook`) | P3.4, P3.5 | Wave C (pipelined w/ P3.4) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Layer 3 — Code Generators & `SkRuntimeEffect` (6 Subagents, 2-way Pipelined)
| # | Module / Crate | GN Flag | Key Skia Files Covered (13 active files, ~28,479 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P3.7 | `skia-rs-sksl-rp` | `skia_rust_sksl_rp` | **2 files (100% pure Rust):** `SkSLRasterPipelineBuilder` (3,909 lines) + `SkSLRasterPipelineCodeGenerator` (4,154 lines) — CPU bytecode emitter, slot allocator, register/branch/swizzle builder & `.skrp` dumper | P3.4, P3.5, P3.6 | Wave D (pipelined w/ P3.4, P3.8) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.8 | `skia-rs-sksl-glsl` | `skia_rust_sksl_glsl` | **2 files (100% pure Rust):** `SkSLGLSLCodeGenerator` (1,969 lines) + `SkSLPipelineStageCodeGenerator` (950 lines) | P3.6 | Wave E (pipelined w/ P3.7, P3.9) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.9 | `skia-rs-sksl-metal` | `skia_rust_sksl_metal` | **1 file (100% pure Rust):** `SkSLMetalCodeGenerator` (3,898 lines) | P3.6 | Wave E (pipelined w/ P3.8, P3.10) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.10 | `skia-rs-sksl-spirv` | `skia_rust_sksl_spirv` | **1 file (100% pure Rust):** `SkSLSPIRVCodeGenerator` (6,023 lines) — binary SPIR-V word emitter | P3.6 | Wave F (pipelined w/ P3.9, P3.11) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.11 | `skia-rs-sksl-wgsl` | `skia_rust_sksl_wgsl` | **1 file (100% pure Rust):** `SkSLWGSLCodeGenerator` (5,101 lines) | P3.6 | Wave F (pipelined w/ P3.10, P3.12) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |
| P3.12 | `skia-rs-runtime-effect` | `skia_rust_runtime_effect` | **6 files (100% pure Rust):** `src/core/SkRuntimeEffect`, `src/core/SkKnownRuntimeEffects`, `src/core/SkRuntimeBlender`, `src/shaders/SkRuntimeShader`, `src/effects/colorfilters/SkRuntimeColorFilter`, `src/effects/imagefilters/SkRuntimeImageFilter` | P3.7, P3.8 | Wave G (pipelined w/ P3.11) | **Done** (`DM: 1000/1000`, `Phase 2: 7032/7032`, `Phase 3: 3792/3792`) |

### Disabled / Offline Files in `src/sksl/` (11 of 128 files)
- **5 offline lexer-generator files (`src/sksl/lex/{Main,NFA,RegexNode,RegexParser,TransitionTable}.cpp`):** Build-time C++ tool `sksllex` that generated `SkSLLexer.cpp` from `sksl.lex`; **pruned during Phase 3 cleanup** now that our hand-written safe Rust lexer unconditionally replaces `SkSLLexer.cpp` (along with the `sksllex` target in `BUILD.gn`).
- **4 optional backend/validator wrappers (`SkSLHLSLCodeGenerator.cpp`, `SkSLSPIRVtoHLSL.cpp`, `SkSLSPIRVValidator.cpp`, `SkSLWGSLValidator.cpp`, 241 lines total):** Thin wrappers around `third_party/{spirv-cross,spirv-tools,tint}` only compiled under Direct3D / debug-Vulkan / `skslc`; not compiled in Linux CPU baseline and left untouched until D3D/validator baselines are established.
- **2 alternate module-loader files (`SkSLGraphiteModules.cpp` [36 lines, Graphite → Phase 4], `SkSLModuleDataFile.cpp` [30 lines, standalone `skslc`]):** Not compiled in CPU baseline; `SkSLGraphiteModules.cpp` will be covered with Graphite in Phase 4.

### Phase 3 Architectural Notes
- **100% Pure Safe Rust (Zero `third_party/` dependencies):** Unlike Phase 2's codec bitstream boundary, all 117 active Phase 3 files are pure Skia code with zero `third_party/` library calls — every crate compiles under `#![forbid(unsafe_code)]` with zero external crates.io dependencies.
- **Why `P3.0` differential codegen verification matters:** `dm --src tests` compiles all 5 GPU codegen testbeds (`SkSL{GLSL,Metal,SPIRV,WGSL,PipelineStage}Testbed`), but each only compiles a 1-line shader (`sk_FragColor = half4(0)`). Running all `962` shaders from `resources/sksl/` through all 6 backends against `skia-baseline` in `P3.0` guarantees 100% byte-for-byte codegen parity before Phase 4 GPU begins.
- **Verification, Benchmarks & Cleanup (Complete):** All `13/13` modules passed `tools/verify_dm --phase3`, pre-cleanup state is tagged `phase3-pre-cleanup`, `122` Phase 3 `.cpp` files (`117` active + `5` offline `sksllex`) & toggles were removed, clean from-scratch rebuild (`2,725` targets) + full verification (`703/703` Rust tests, `2644/2644` CPU tests, `1000/1000` GMs, `7032/7032` Phase 2 image hashes, `3792/3792` Phase 3 SkSL hashes) passed, Phase 3 A/B results are logged in [`BENCHMARKS.md`](BENCHMARKS.md), and completion is tagged `phase3-complete`.

---

## Phase 4: GPU Backends — Ganesh (`4A`) & Graphite (`4B`) (`src/gpu/`, `src/text/gpu/`) — Dependency Graph

Phase 4 covers all **560** GPU files (`546` in `src/gpu/` + `13` in `src/text/gpu/` + `1` deferred `src/sksl/SkSLGraphiteModules.cpp` from Phase 3): **463** Linux-active files across **all three Linux-possible GPU backends** (**Vulkan**, **OpenGL/EGL**, and **WebGPU/Dawn**) plus **97** platform-impossible (`Metal`, `Direct3D 12`, `Android`, non-EGL GL glue) and off-by-default experimental/wrapper files deferred to a later cross-platform/optional pass.

Phase 4 is split into two milestone checkpoints so **4A (Ganesh)** stays fast and clean before enabling Dawn's CMake build in **4B (Graphite)**:
- **Sub-Phase 4A (`314` active files → `17` safe Rust crates):** Shared GPU + GPU Text + Shared Vulkan + Ganesh Core + Ganesh Vulkan + Ganesh OpenGL/EGL → `phase4a-pre-cleanup` → `phase4a-complete`.
- **Sub-Phase 4B (`149` active files → `10` safe Rust crates):** Graphite Core + Precompile + Graphite Vulkan + Graphite Dawn → `phase4-pre-cleanup` → `phase4-complete`.

```mermaid
flowchart TD
    P4_0["P4.0a 4A GPU Baseline (Lavapipe vk + Mesa EGL gl/gles + mock) & GN Flags"]

    %% Sub-Phase 4A: Shared GPU, Text & Ganesh + Vulkan + OpenGL/EGL (314 files, 17 crates)
    P4_0 --> P4_1["P4.1 skia-rs-gpu-shared (18 files: src/gpu + tessellate)"]
    P4_0 --> P4_2["P4.2 skia-rs-gpu-text (13 files: src/text/gpu Slug/SubRun)"]
    P4_1 --> P4_3["P4.3 skia-rs-gpu-vk-shared (7 files: src/gpu/vk + VMA)"]

    P4_1 --> P4_4["P4.4 skia-rs-ganesh-geom (13 files: geometry + tessellate)"]
    P4_1 --> P4_5["P4.5 skia-rs-ganesh-core (26 files: Caps, Types, Mock)"]
    P4_5 --> P4_6["P4.6 skia-rs-ganesh-resources (28 files: Gpu, Cache, Proxies)"]

    P4_6 --> P4_7["P4.7 skia-rs-ganesh-glsl (24 files: GLSL Builder, Processors, Pipeline)"]
    P4_7 --> P4_8["P4.8 skia-rs-ganesh-effects (22 files: effects/* + gradients/*)"]

    P4_4 --> P4_9["P4.9 skia-rs-ganesh-ops-draw (19 files: Draw/Rect/Oval/Texture Ops)"]
    P4_8 --> P4_9
    P4_4 --> P4_10["P4.10 skia-rs-ganesh-ops-path (22 files: PathRenderers & Tess Ops)"]
    P4_8 --> P4_10
    P4_2 --> P4_11["P4.11 skia-rs-ganesh-atlas-text (8 files: Atlas, TextStrike, AtlasTextOp)"]
    P4_6 --> P4_11

    P4_9 --> P4_12["P4.12 skia-rs-ganesh-tasks (25 files: RenderTasks, Contexts, DDL)"]
    P4_10 --> P4_12
    P4_11 --> P4_13["P4.13 skia-rs-ganesh-surface (23 files: SurfaceContext, Device, Images)"]
    P4_12 --> P4_13

    P4_3 --> P4_14["P4.14 skia-rs-ganesh-vk-core (19 files: VkCaps, Images, Descriptors)"]
    P4_13 --> P4_14
    P4_14 --> P4_15["P4.15 skia-rs-ganesh-vk-gpu (15 files: VkCmdBuf, Pipelines, GrVkGpu)"]

    P4_13 --> P4_16["P4.16 skia-rs-ganesh-gl-core (15 files: GLCaps, Assemble, EGL Interface)"]
    P4_16 --> P4_17["P4.17 skia-rs-ganesh-gl-gpu (17 files: GLGpu, GLProgramBuilder, GLPasses)"]

    P4_15 --> P4A_DONE["Checkpoint 4A Cleanup (phase4a-pre-cleanup -> delete 314 .cpp -> BENCHMARKS.md -> phase4a-complete)"]
    P4_17 --> P4A_DONE

    %% Sub-Phase 4B: Graphite + Vulkan + Dawn (149 files, 10 crates)
    P4A_DONE --> P4_0B["P4.0b 4B GPU Baseline (Lavapipe grvk + grdawn_vk) & Graphite GN Flags"]
    P4_0B --> P4_18["P4.18 skia-rs-graphite-geom (11 files: geom, layout, buffer)"]
    P4_0B --> P4_19["P4.19 skia-rs-graphite-core (19 files: Caps, Formats, Resources, Caches)"]

    P4_18 --> P4_20["P4.20 skia-rs-graphite-shaders (12 files: ShaderDict, PaintParams, SkSLGraphiteModules)"]
    P4_19 --> P4_20
    P4_20 --> P4_21["P4.21 skia-rs-graphite-precompile (10 files: PrecompileContext + precompile/*)"]

    P4_18 --> P4_22["P4.22 skia-rs-graphite-render (18 files: Renderer + 16 RenderSteps)"]
    P4_20 --> P4_22
    P4_22 --> P4_23["P4.23 skia-rs-graphite-tasks (19 files: draw/*, task/*, compute/*, Queue)"]
    P4_21 --> P4_24["P4.24 skia-rs-graphite-device (23 files: Context, Recorder, Device, Atlas, Text, Images)"]
    P4_23 --> P4_24

    P4_24 --> P4_25["P4.25 skia-rs-graphite-vk-core (13 files: VulkanCaps, Buffers, Textures, RenderPass)"]
    P4_25 --> P4_26["P4.26 skia-rs-graphite-vk-exec (9 files: VulkanCmdBuf, Pipelines, SPIR-V, Queue)"]
    P4_24 --> P4_27["P4.27 skia-rs-graphite-dawn (15 files: DawnCaps, CmdBuf, Pipelines, Queue)"]

    P4_26 --> P4B_DONE["Phase 4 Final Cleanup (phase4-pre-cleanup -> delete 149 .cpp -> BENCHMARKS.md -> phase4-complete)"]
    P4_27 --> P4B_DONE
```

---

## Phase 4: Module Porting Order & Status Tracker *(Active — max 2 concurrent subagents per wave)*

### Prerequisites (One-Time Linux Host Setup)
- **Vulkan (Lavapipe):** Already installed (`libvulkan.so.1`, `lvp_icd.x86_64.json`, bundled `third_party/externals/{vulkan-headers,vulkanmemoryallocator}`).
- **OpenGL/EGL (`4A`):** `sudo apt install libegl-dev libgles-dev` (`libegl-dev` provides `EGL/egl.h` + `libEGL.so`; `libgles-dev` provides `GLES2/gl2.h`; runtime Mesa EGL 1.5 `OpenGL` + `OpenGL_ES` with `LIBGL_ALWAYS_SOFTWARE=1 EGL_PLATFORM=surfaceless` already verified working headless).
- **WebGPU/Dawn (`4B`):** `sudo apt install cmake libx11-xcb-dev` (required for `third_party/dawn/build_dawn.py` and Dawn's Linux X11/XCB headers in `xlib_with_undefs.h`) plus Ninja ≥ 1.11 on `PATH` (prepend `third_party/ninja` `1.12.1` ahead of Ubuntu 22.04's `1.10.1`, which lacks `-t inputs`).

### Sub-Phase 4A — Shared GPU, GPU Text, Ganesh Core, Ganesh Vulkan & Ganesh OpenGL/EGL (`314` active files → `17` crates)

#### Layer 0A — Ganesh GPU Baseline Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.0a | `ganesh-baseline` | `skia_rust_gpu_*`, `skia_rust_ganesh_*` | Build read-only `skia-baseline` in `/tmp` symlink tree with `skia_enable_ganesh = true skia_use_vulkan = true skia_use_gl = true skia_use_egl = true skia_enable_graphite = false`; run `dm` twice on headless Mesa Lavapipe (`--config vk`), headless Mesa EGL (`--config gl gles`), and `--config mock` to produce deterministic baselines in git-ignored `baselines/phase4-gpu/` & log counts/skiplist in `BASELINE.toml`; extend `tools/verify_dm` with `--phase4a`; enable `skia_use_vulkan = true skia_use_gl = true skia_use_egl = true` in `skia-rewrite/out/Rust/args.gn` and verify 100% baseline parity; add 17 Phase 4A toggles to `gn/skia_rust.gni` | Phase 3, `libegl-dev`, `libgles-dev` | Solo | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: vk 1067/1067, gl 1068/1068, gles 1067/1067, mock 1043/1043, GPU tests 685/685`) |

#### Layer 1 — Shared GPU, GPU Text & Shared Vulkan (`38` active files, `~11,058` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.1 | `skia-rs-gpu-shared` | `skia_rust_gpu_shared` | **18 files (`2,928` lines, 100% pure Rust):** All `16` `src/gpu/*.cpp` (`Blend`, `BlendFormula`, `BlurUtils`, `DataUtils`, `DitherUtils`, `GlobalResourceStats`, `GradientBitmap`, `MutableTextureState`, `RectanizerPow2`, `RectanizerSkyline`, `ResourceKey`, `ShaderErrorHandler`, `SkBackingFit`, `SkSLToBackend`, `Swizzle`, `TiledTextureUtils`) + both `2` `src/gpu/tessellate/*.cpp` (`FixedCountBufferUtils`, `Tessellation`) | P4.0a | Wave A (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `35/35` Rust tests) |
| P4.2 | `skia-rs-gpu-text` | `skia_rust_gpu_text` | **13 files (`4,372` lines, 100% pure Rust):** All `13` `src/text/gpu/*.cpp` (`DistanceFieldAdjustTable`, `GlyphVector`, `SDFMaskFilter`, `SkChromeRemoteGlyphCache`, `Slug`, `SlugImpl`, `StrikeCache`, `SubRunAllocator`, `SubRunContainer`, `SubRunControl`, `TextBlob`, `TextBlobRedrawCoordinator`, `VertexFiller`) | P4.0a | Wave A (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `43/43` Rust tests) |
| P4.3 | `skia-rs-gpu-vk-shared` | `skia_rust_gpu_vk_shared` | **7 files (`3,758` lines):** `src/gpu/vk/`: `VulkanExtensions`, `VulkanInterface`, `VulkanMemory`, `VulkanMutableTextureState`, `VulkanPreferredFeatures`, `VulkanUtilsPriv` + `vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp` *(Vulkan C API dispatch & third-party VMA wrapper behind thin FFI)* | P4.1 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `29/29` Rust tests) |

#### Layer 2 — Ganesh Geometry, Core Types, Mock & Resources (`67` active files, `~23,055` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.4 | `skia-rs-ganesh-geom` | `skia_rust_ganesh_geom` | **13 files (`8,718` lines, 100% pure Rust):** All `8` `ganesh/geometry/*.cpp` (`GrAAConvexTessellator`, `GrAATriangulator`, `GrPathUtils`, `GrQuad`, `GrQuadUtils`, `GrShape`, `GrStyledShape`, `GrTriangulator`) + all `5` `ganesh/tessellate/*.cpp` (`GrPathTessellationShader`, `GrStrokeTessellationShader`, `GrTessellationShader`, `PathTessellator`, `StrokeTessellator`) | P4.1 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `26/26` Rust tests) |
| P4.5 | `skia-rs-ganesh-core` | `skia_rust_ganesh_core` | **26 files (`5,928` lines, 100% pure Rust):** `GrCaps`, `GrShaderCaps`, `GrDriverBugWorkarounds`, `GrColorInfo`, `GrColorSpaceXform`, `GrImageInfo`, `GrDataUtils`, `GrStyle`, `GrStencilSettings`, `GrUtil`, `GrBackendUtils`, `GrBackendSurface`, `GrBackendSemaphore`, `GrYUVABackendTextures`, `GrSurfaceCharacterization`, `GrShaderVar`, `GrMemoryPool`, `GrAuditTrail`, `GrPersistentCacheUtils`, `GrTestUtils`, `GrDistanceFieldGenFromVector`, `SkGr` + all `4` `ganesh/mock/*.cpp` | P4.1 | Wave C (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `37/37` Rust tests) |
| P4.6 | `skia-rs-ganesh-resources` | `skia_rust_ganesh_resources` | **28 files (`8,409` lines, 100% pure Rust):** `GrGpu`, `GrGpuResource`, `GrManagedResource`, `GrAttachment`, `GrSurface`, `GrTexture`, `GrRenderTarget`, `GrGpuBuffer`, `GrBufferAllocPool`, `GrRingBuffer`, `GrStagingBufferManager`, `GrClientMappedBufferManager`, `GrEagerVertexAllocator`, `GrMeshBuffers`, `GrVertexChunkArray`, `GrResourceCache`, `GrResourceProvider`, `GrResourceAllocator`, `GrThreadSafeCache`, `GrThreadSafePipelineBuilder`, `GrSurfaceProxy`, `GrTextureProxy`, `GrTextureProxyCacheAccess`, `GrRenderTargetProxy`, `GrTextureRenderTargetProxy`, `GrSurfaceProxyView`, `GrYUVATextureProxies`, `GrProxyProvider` | P4.5 | Wave C/D | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `29/29` Rust tests) |

#### Layer 3 — Ganesh GLSL Builder, Processors, Effects & Gradients (`46` active files, `~14,901` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.7 | `skia-rs-ganesh-glsl` | `skia_rust_ganesh_glsl` | **24 files (`6,340` lines, 100% pure Rust):** All `8` `ganesh/glsl/*.cpp` + `GrSPIRVUniformHandler`, `GrSPIRVVaryingHandler`, `GrUniformDataManager`, `GrProcessor`, `GrProcessorAnalysis`, `GrProcessorSet`, `GrProcessorUnitTest`, `GrProgramDesc`, `GrProgramInfo`, `GrPipeline`, `GrPaint`, `GrGeometryProcessor`, `GrDefaultGeoProcFactory`, `GrXferProcessor`, `GrFragmentProcessor`, `GrFragmentProcessors` | P4.6 | Wave D (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `38/38` Rust tests) |
| P4.8 | `skia-rs-ganesh-effects` | `skia_rust_ganesh_effects` | **22 files (`8,561` lines, 100% pure Rust):** All `20` `ganesh/effects/*.cpp` (`GrBezierEffect`, `GrBicubicEffect`, `GrBitmapTextGeoProc`, `GrBlendFragmentProcessor`, `GrColorTableEffect`, `GrConvexPolyEffect`, `GrCoverageSetOpXP`, `GrCustomXfermode`, `GrDisableColorXP`, `GrDistanceFieldGeoProc`, `GrMatrixEffect`, `GrModulateAtlasCoverageEffect`, `GrOvalEffect`, `GrPerlinNoise2Effect`, `GrPorterDuffXferProcessor`, `GrRRectEffect`, `GrShadowGeoProc`, `GrSkSLFP`, `GrTextureEffect`, `GrYUVtoRGBEffect`) + both `2` `ganesh/gradients/*.cpp` | P4.7 | Wave E (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `27/27` Rust tests) |

#### Layer 4 — Ganesh Ops, Path Renderers, Atlas & Text (`49` active files, `~27,549` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.9 | `skia-rs-ganesh-ops-draw` | `skia_rust_ganesh_ops_draw` | **19 files (`15,753` lines, 100% pure Rust):** `GrOp`, `GrMeshDrawOp`, `GrSimpleMeshDrawOpHelper`, `GrSimpleMeshDrawOpHelperWithStencil`, `ClearOp`, `FillRectOp`, `FillRRectOp`, `StrokeRectOp`, `QuadPerEdgeAA`, `GrOvalOpFactory`, `ShadowRRectOp`, `TextureOp`, `LatticeOp`, `RegionOp`, `DrawAtlasOp`, `DrawMeshOp`, `DrawableOp`, `DashOp`, `OpsTask` | P4.4, P4.8 | Wave F (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `34/34` Rust tests) |
| P4.10 | `skia-rs-ganesh-ops-path` | `skia_rust_ganesh_ops_path` | **22 files (`9,131` lines, 100% pure Rust):** `PathRenderer`, `PathRendererChain`, `GrDrawOpTest`, `AAConvexPathRenderer`, `AAHairLinePathRenderer`, `AALinearizingConvexPathRenderer`, `AtlasInstancedHelper`, `AtlasPathRenderer`, `AtlasRenderTask`, `DashLinePathRenderer`, `DefaultPathRenderer`, `DrawAtlasPathOp`, `PathInnerTriangulateOp`, `PathStencilCoverOp`, `PathTessellateOp`, `SmallPathAtlasMgr`, `SmallPathRenderer`, `SmallPathShapeData`, `SoftwarePathRenderer`, `StrokeTessellateOp`, `TessellationPathRenderer`, `TriangulatingPathRenderer` | P4.4, P4.8 | Wave F (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `42/42` Rust tests) |
| P4.11 | `skia-rs-ganesh-atlas-text` | `skia_rust_ganesh_atlas_text` | **8 files (`2,665` lines, 100% pure Rust):** `GrAtlasTypes`, `GrDrawOpAtlas`, `GrDynamicAtlas`, `GrSWMaskHelper`, `AtlasTextOp` + all `3` `ganesh/text/*.cpp` (`GlyphData`, `GrAtlasManager`, `TextStrike`) | P4.2, P4.6 | Wave E (2-way w/ P4.8) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `26/26` Rust tests) |

#### Layer 5 — Ganesh Tasks, Contexts, SurfaceContext, Device & Images (`48` active files, `~21,337` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.12 | `skia-rs-ganesh-tasks` | `skia_rust_ganesh_tasks` | **25 files (`6,039` lines, 100% pure Rust):** `GrRenderTask`, `GrRenderTaskCluster`, `GrBufferTransferRenderTask`, `GrBufferUpdateRenderTask`, `GrCopyRenderTask`, `GrTextureResolveRenderTask`, `GrTransferFromRenderTask`, `GrWaitRenderTask`, `GrWritePixelsRenderTask`, `GrOpsRenderPass`, `GrOpFlushState`, `GrOnFlushResourceProvider`, `GrMeshDrawTarget`, `GrDrawingManager`, `GrContext_Base`, `GrContextThreadSafeProxy`, `GrImageContext`, `GrRecordingContext`, `GrRecordingContextPriv`, `GrDirectContext`, `GrDirectContextPriv`, `GrDDLContext`, `GrDDLTask`, `GrDeferredDisplayList`, `GrDeferredDisplayListRecorder` | P4.9, P4.10 | Wave G (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `38/38` Rust tests) |
| P4.13 | `skia-rs-ganesh-surface` | `skia_rust_ganesh_surface` | **23 files (`15,298` lines, 100% pure Rust):** `SurfaceContext`, `SurfaceFillContext`, `SurfaceDrawContext`, `ClipStack`, `GrFixedClip`, `StencilMaskHelper`, `GrBlurUtils`, `Device`, `Device_drawTexture`, `GrCanvas`, `GrBackendTextureImageGenerator`, `GrPromiseImageTexture` + all `10` active `ganesh/image/*.cpp` + `ganesh/surface/SkSurface_Ganesh.cpp` | P4.11, P4.12 | Wave G/H | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `35/35` Rust tests) |

#### Layer 6 — Ganesh Native Linux Backends: Vulkan & OpenGL/EGL (`66` active files, `~32,340` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.14 | `skia-rs-ganesh-vk-core` | `skia_rust_ganesh_vk_core` | **19 files (`6,483` lines):** `ganesh/vk/`: `GrVkCaps`, `GrVkUtil`, `GrVkTypesPriv`, `GrVkBackendSurface`, `GrVkBackendSemaphore`, `GrVkBuffer`, `GrVkImage`, `GrVkImageView`, `GrVkTexture`, `GrVkRenderTarget`, `GrVkTextureRenderTarget`, `GrVkFramebuffer`, `GrVkRenderPass`, `GrVkSampler`, `GrVkSamplerYcbcrConversion`, `GrVkSemaphore`, `GrVkDescriptorPool`, `GrVkDescriptorSet`, `GrVkDescriptorSetManager` | P4.3, P4.13 | Wave H (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `28/28` Rust tests) |
| P4.15 | `skia-rs-ganesh-vk-gpu` | `skia_rust_ganesh_vk_gpu` | **15 files (`8,091` lines):** `ganesh/vk/`: `GrVkCommandBuffer`, `GrVkCommandPool`, `GrVkOpsRenderPass`, `GrVkPipeline`, `GrVkPipelineState`, `GrVkPipelineStateBuilder`, `GrVkPipelineStateCache`, `GrVkPipelineStateDataManager`, `GrVkUniformHandler`, `GrVkVaryingHandler`, `GrVkMSAALoadManager`, `GrVkResourceProvider`, `GrVkContextThreadSafeProxy`, `GrVkDirectContext`, `GrVkGpu` | P4.14 | Wave I (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `25/25` Rust tests) |
| P4.16 | `skia-rs-ganesh-gl-core` | `skia_rust_ganesh_gl_core` | **15 files (`9,466` lines):** `ganesh/gl/`: `GrGLAssembleGLESInterfaceAutogen`, `GrGLAssembleGLInterfaceAutogen`, `GrGLAssembleHelpers`, `GrGLAssembleInterface`, `GrGLAssembleWebGLInterfaceAutogen`, `GrGLInterfaceAutogen`, `GrGLExtensions`, `GrGLCaps`, `GrGLContext`, `GrGLUtil`, `GrGLTypesPriv`, `GrGLBackendSurface`, `GrGLGLSL` + `egl/GrGLMakeEGLInterface`, `egl/GrGLMakeNativeInterface_egl` | P4.13 | Wave H (2-way w/ P4.14) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `23/23` Rust tests) |
| P4.17 | `skia-rs-ganesh-gl-gpu` | `skia_rust_ganesh_gl_gpu` | **17 files (`8,300` lines):** `ganesh/gl/`: `GrGLAttachment`, `GrGLBuffer`, `GrGLDirectContext`, `GrGLFinishCallbacks`, `GrGLGpu`, `GrGLGpuProgramCache`, `GrGLOpsRenderPass`, `GrGLProgram`, `GrGLProgramDataManager`, `GrGLRenderTarget`, `GrGLSemaphore`, `GrGLTexture`, `GrGLTextureRenderTarget`, `GrGLUniformHandler`, `GrGLVertexArray` + `builders/GrGLProgramBuilder`, `builders/GrGLShaderStringBuilder` | P4.16 | Wave I (2-way w/ P4.15) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 GM + 685/685 GPU tests`, `33/33` Rust tests) |

- **Checkpoint 4A Cleanup & Benchmarks (Complete):** Tagged `phase4a-pre-cleanup` → deleted all `314` ported Phase 4A C++ files & `17` toggles (unconditional safe Rust in `BUILD.gn`, `gn/gpu.gni`, `gn/sksl.gni`, `gn/skia_rust.gni`) → clean rebuild + full `verify_dm --phase4a` (`1,251/1,251` Rust tests, `2,654/2,654` CPU tests, `685/685` GPU tests, `1,000/1,000` CPU GMs, `7,032/7,032` Phase 2 image hashes, `3,792/3,792` Phase 3 SkSL hashes, `4,245/4,245` Ganesh GPU GM hashes) → Phase 4A A/B benchmarks logged in [`BENCHMARKS.md`](BENCHMARKS.md) → tagged `phase4a-complete`.

---

### Sub-Phase 4B — Graphite Core, Precompile, Graphite Vulkan & Graphite Dawn (`149` active files → `10` crates)

#### Layer 0B — Graphite GPU Baseline Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.0b | `graphite-baseline` | `skia_rust_graphite_*` | Build read-only `skia-baseline` in `/tmp` with `skia_enable_graphite = true skia_use_vulkan = true skia_use_dawn = true skia_use_gl = true skia_use_egl = true`; run `dm` twice on Lavapipe (`--config grvk` and `--config grdawn_vk`) to record deterministic Graphite baselines in `baselines/phase4-gpu/` & `BASELINE.toml`; extend `tools/verify_dm` with `--phase4b` / `--phase4`; enable `skia_enable_graphite = true skia_use_dawn = true` in `skia-rewrite/out/Rust/args.gn` and verify 100% baseline parity; add 10 Phase 4B toggles to `gn/skia_rust.gni` | `phase4a-complete`, `cmake`, `libx11-xcb-dev`, Ninja ≥ 1.11 | Solo | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 + 685 tests`, `P4B: grvk 1029/1029, grdawn_vk 1029/1029 + 552 Graphite tests`) |

#### Layer 7 — Graphite Foundations: Geometry, Layout, Buffers & Resources (`30` active files, `~8,357` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.18 | `skia-rs-graphite-geom` | `skia_rust_graphite_geom` | **11 files (`3,046` lines, 100% pure Rust):** `graphite/geom/*` (`AnalyticBlurMask`, `AnalyticRRectBlurMask`, `IntersectionTree`, `Shape`, `Transform`), `graphite/layout/*` (`StorageContext`, `UniformManager`), `graphite/buffer/*` (`Buffer`, `BufferManager`, `ClientMappedBufferManager`, `UploadBufferManager`) | P4.0b | Wave J (2-way) | **Done** (`P4B: grvk 1029/1029, grdawn_vk 1029/1029 + 552 Graphite tests + 2656 CPU tests`, `21/21` Rust tests) |
| P4.19 | `skia-rs-graphite-core` | `skia_rust_graphite_core` | **19 files (`5,311` lines, 100% pure Rust):** `Caps`, `TextureFormat`, `TextureFormatXferFn`, `TextureInfo`, `BackendTexture`, `BackendSemaphore`, `YUVABackendTextures`, `GraphiteResourceKey`, `Resource`, `ResourceCache`, `ResourceProvider`, `ThreadSafeResourceProvider`, `ScratchResourceManager`, `GlobalCache`, `ProxyCache`, `Texture`, `TextureProxy`, `Sampler`, `SharedContext` | P4.0b | Wave J (2-way) | **Done** (`P4B: grvk 1029/1029, grdawn_vk 1029/1029 + 552 Graphite tests + 2656 CPU tests`, `32/32` Rust tests) |

#### Layer 8 — Graphite Shaders, Paint Keys & Precompile (`22` active files, `~12,674` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.20 | `skia-rs-graphite-shaders` | `skia_rust_graphite_shaders` | **12 files (`8,736` lines, 100% pure Rust):** `ShaderCodeDictionary`, `ShaderInfo`, `PaintParams`, `PaintParamsKey`, `KeyContext`, `KeyHelpers`, `RuntimeEffectDictionary`, `SerializationUtils`, `GraphicsPipeline`, `ComputePipeline`, `PipelineManager` + `src/sksl/SkSLGraphiteModules.cpp` *(deferred from Phase 3)* | P4.18, P4.19 | Wave K (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `27/27` Rust tests) |
| P4.21 | `skia-rs-graphite-precompile` | `skia_rust_graphite_precompile` | **10 files (`3,938` lines, 100% pure Rust):** `PrecompileContext`, `PublicPrecompile` + all `8` `graphite/precompile/*.cpp` (`PaintOption`, `PaintOptions`, `PrecompileBlender`, `PrecompileColorFilter`, `PrecompileImageFilter`, `PrecompileMaskFilter`, `PrecompileRuntimeEffect`, `PrecompileShader`) | P4.20 | Wave L (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `39/39` Rust tests) |

#### Layer 9 — Graphite RenderSteps, Tasks, Atlas, Text & Device (`60` active files, `~21,986` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.22 | `skia-rs-graphite-render` | `skia_rust_graphite_render` | **18 files (`4,693` lines, 100% pure Rust):** `Renderer`, `RendererProvider` + all `16` active `graphite/render/*.cpp` RenderSteps (`AnalyticBlur`, `AnalyticRRect`, `AnalyticRRectBlur`, `BitmapText`, `CircularArc`, `CoverBounds`, `CoverageMask`, `Mesh`, `MiddleOutFan`, `PerEdgeAAQuad`, `SDFText`, `SDFTextLCD`, `TessellateCurves`, `TessellateStrokes`, `TessellateWedges`, `Vertices`) | P4.18, P4.20 | Wave K/L (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `26/26` Rust tests) |
| P4.23 | `skia-rs-graphite-tasks` | `skia_rust_graphite_tasks` | **19 files (`4,424` lines, 100% pure Rust):** `graphite/draw/*` (`5`), `graphite/task/*` (`8`), `graphite/compute/*` (`2`: `ComputeStep`, `DispatchGroup`), `CommandBuffer`, `GpuWorkSubmission`, `QueueManager`, `RenderPassDesc` | P4.22 | Wave M (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `32/32` Rust tests) |
| P4.24 | `skia-rs-graphite-device` | `skia_rust_graphite_device` | **23 files (`12,869` lines, 100% pure Rust):** `Context`, `ContextUtils`, `Recorder`, `Recording`, `Device`, `ClipStack`, `ClipAtlasManager`, `AtlasProvider`, `DrawAtlas`, `PathAtlas`, `RasterPathAtlas`, `RasterPathUtils`, `ComputePathAtlas`, `graphite/text/*` (`3`), `Surface_Graphite`, `Image_Base_Graphite`, `Image_Graphite`, `Image_YUVA_Graphite`, `ImageFactories`, `SpecialImage_Graphite`, `TextureUtils` | P4.21, P4.23 | Wave M/N | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `35/35` Rust tests) |

#### Layer 10 — Graphite Native Linux Backends: Vulkan & Dawn (`37` active files, `~16,435` lines)
| # | Module / Crate | GN Flag | Key Skia Files Covered | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P4.25 | `skia-rs-graphite-vk-core` | `skia_rust_graphite_vk_core` | **13 files (`4,485` lines):** `graphite/vk/`: `VulkanCaps`, `VulkanGraphiteUtils`, `VulkanTextureInfo`, `VulkanBackendTexture`, `VulkanBackendSemaphore`, `VulkanBuffer`, `VulkanTexture`, `VulkanImageView`, `VulkanSampler`, `VulkanYcbcrConversion`, `VulkanFramebuffer`, `VulkanRenderPass`, `VulkanSharedContext` | P4.24 | Wave N (2-way) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `27/27` Rust tests) |
| P4.26 | `skia-rs-graphite-vk-exec` | `skia_rust_graphite_vk_exec` | **9 files (`5,753` lines):** `graphite/vk/`: `VulkanCommandBuffer`, `VulkanDescriptorPool`, `VulkanDescriptorSet`, `VulkanGraphicsPipeline`, `VulkanComputePipeline`, `VulkanSpirvTransforms`, `VulkanResourceProvider`, `VulkanQueueManager`, `vk/precompile/VulkanPrecompileShader` | P4.25 | Wave O (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P4A: 4245/4245 + 685 GPU tests`, `P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `27/27` crate / `1545/1545` workspace Rust tests) |
| P4.27 | `skia-rs-graphite-dawn` | `skia_rust_graphite_dawn` | **15 files (`6,197` lines):** All `15` `graphite/dawn/*.cpp` (`DawnAsyncWait`, `DawnBackendTexture`, `DawnBuffer`, `DawnCaps`, `DawnCommandBuffer`, `DawnComputePipeline`, `DawnErrorChecker`, `DawnGraphicsPipeline`, `DawnGraphiteUtils`, `DawnQueueManager`, `DawnResourceProvider`, `DawnSampler`, `DawnSharedContext`, `DawnTexture`, `DawnTextureInfo`) | P4.24 | Wave N/O (2-way w/ P4.25/26) | **Done** (`P4B: grvk 1028/1028, grdawn_vk 1027/1027 + 552 Graphite tests + 2656 CPU tests`, `28/28` Rust tests) |

- **Checkpoint 4B (Phase 4 Complete):** Tagged `phase4-pre-cleanup` → deleted all `149` ported Phase 4B C++ files (`148` under `src/gpu/graphite/` + `src/sksl/SkSLGraphiteModules.cpp`) & `10` Phase 4B toggles (unconditional safe Rust in `BUILD.gn`, `gn/graphite.gni`, `gn/sksl.gni`, `gn/skia_rust.gni`) → clean rebuild (`2,687/2,687` targets) + full Phase 1–4 verification (`1,545/1,545` Rust tests, `2,656/2,656` CPU tests, `685/685` Ganesh GPU tests, `552/552` Graphite GPU tests, `1,000/1,000` CPU GMs, `7,032/7,032` Phase 2 image hashes, `3,792/3,792` Phase 3 SkSL hashes, `4,245/4,245` Ganesh GPU GM hashes, `2,055/2,055` Graphite GPU GM hashes) → full Phase 4 A/B benchmarks logged in [`BENCHMARKS.md`](BENCHMARKS.md) → tagged `phase4-complete`.

### Platform-Specific & Off-By-Default Files Deferred From Phase 4 (`97` of `560` files)
- **macOS/iOS Metal (`42` `.mm` files — *untestable on Mac locally at the moment*):** `src/gpu/mtl/` (`2`), `src/gpu/ganesh/mtl/` (`25`), `src/gpu/ganesh/surface/SkSurface_GaneshMtl.mm` (`1`), `src/gpu/graphite/mtl/` (`14`) — requires Apple Xcode + `Metal.framework`. Deferred to the cross-platform phase: pure-Rust Metal logic crates can be ported and unit-tested via `cargo test` on Linux, while the `.mm` Objective-C++ bridges will be explicitly labeled **untested on macOS** until verified on macOS hardware or a GitHub Actions `macos-14` runner.
- **Windows Direct3D 12 (`27` files):** `src/gpu/ganesh/d3d/` (`27`) — requires Windows + `d3d12.lib`/`dxgi.lib`/`d3dcompiler.lib` (Windows / WSL host pass).
- **Android `AHardwareBuffer` / NDK (`9` files):** `src/gpu/android/` (`2`), `GrAHardwareBuffer*` (`2`), `SkImage_GaneshFactories_Android`, `SkSurface_AndroidFactories`, `AHardwareBufferGL`, `AHardwareBufferVk`, `graphite/surface/Surface_AndroidFactories` — requires Android NDK / emulator pass.
- **Non-EGL OpenGL platform glue (`10` files):** `GrGLMakeNativeInterface_{none,android,iOS,mac,webgl,win}`, `GrGLMakeWinInterface`, `GrGLMakeEpoxyEGLInterface`, `GrGLMakeGLXInterface`, `GrGLMakeNativeInterface_glx`.
- **Off-by-default experimental / Chromium / VMA header wrapper (`9` files):** Experimental Graphite `Vello` (`2`) & `sparse_strips` (`5`), Chromium-only `GrVkSecondaryCBDrawContext` (`1`), and the 32-line `#define VMA_IMPLEMENTATION` third-party header wrapper `src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorWrapper.cpp` (`1`, retained alongside `third_party/externals/vulkanmemoryallocator`).

### Phase 4 Architectural Notes
- **`third_party/` & Driver API Boundary:** Every Skia GPU crate compiles under `#![forbid(unsafe_code)]` with zero external crates.io dependencies. All core GPU logic (`353` files across Shared GPU, GPU Text, Ganesh Core, Graphite Core & Precompile) is 100% pure safe Rust; low-level C API calls into system GPU drivers (`libvulkan.so.1`, `libEGL.so.1`), `third_party/externals/vulkanmemoryallocator`, and `third_party/externals/dawn` stay behind thin `skia-rs-ffi` + `src/rust_bridge/` shims.
- **Deterministic Headless Verification:** Running Mesa Lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`) for `vk`/`grvk`/`grdawn_vk` and headless Mesa EGL (`LIBGL_ALWAYS_SOFTWARE=1 EGL_PLATFORM=surfaceless`) for `gl`/`gles` keeps GPU verification 100% headless and deterministic across runs on Linux without needing a display server or hardware GPU.

---

## Upcoming Phases (High-Level Roadmap)

- **Phase 2 — Image Codecs (`src/codec/`, `src/encode/`, 62 files):** **Complete (`phase2-complete`)** — `9/9` modules (`50` active files ported to `8` `#![forbid(unsafe_code)]` Rust crates + `10` stub/superseded files pruned; `2` disabled AVIF/JXL files deferred). Verified against `--src image colorImage` (`7,032/7,032` hashes across `9,820` tasks) + `1,000/1,000` GMs + `2,644/2,644` CPU unit tests (`494` codec/encode tests) + `541/541` Rust tests, cleaned up, and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md).
- **Phase 3 — SkSL & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`, 128 files):** **Complete (`phase3-complete`)** — `13/13` modules (`117` active files ported to `12` pure `#![forbid(unsafe_code)]` Rust crates with zero `third_party/` dependencies + `5` offline `sksllex` files pruned; `6` disabled HLSL/validator/Graphite files deferred). Verified via `verify_dm --phase3` (`3,792/3,792` hashes across all `962` `resources/sksl/` shaders × 6 active backends + mesh IR, `1,000/1,000` GMs, `2,644/2,644` CPU tests, `7,032/7,032` image hashes, `703/703` Rust tests), cleaned up, and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md).
- **Phase 4 — GPU Backends (`4A` Ganesh + `4B` Graphite; `src/gpu/`, `src/text/gpu/`, `SkSLGraphiteModules`, 560 files):** **Complete (`phase4-complete`)** — Sub-Phase 4A (`18/18` modules, `314` active Linux Ganesh GPU files → `17` `#![forbid(unsafe_code)]` safe Rust crates) and Sub-Phase 4B (`11/11` modules, `149` active Linux Graphite Vk+Dawn files → `10` `#![forbid(unsafe_code)]` safe Rust crates) are both cleaned up, verified on a clean unconditional build (`1,545/1,545` workspace Rust tests, `1,000/1,000` CPU GMs, `2,656/2,656` CPU tests, `7,032/7,032` image hashes, `3,792/3,792` SkSL hashes, `4,245/4,245` Ganesh GPU GMs, `685/685` Ganesh GPU tests, `2,055/2,055` Graphite GPU GMs, `552/552` Graphite GPU tests), and benchmarked in [`BENCHMARKS.md`](BENCHMARKS.md); `97` OS-specific/off-by-default files remain deferred to Phase 6.
- **Phase 5 — PDF, SVG, XML, XPS & `modules/` (`src/{pdf,svg,xml,xps}/`, `modules/`, 248 files):** `src/pdf/`, `src/svg/`, `src/xml/`, `src/xps/`, `modules/skunicode`, `modules/skshaper`, `modules/skparagraph`, `modules/skottie`, `modules/sksg`, `modules/bentleyottmann`, etc. Same performance A/B check & post-phase cleanup process as Phase 1 (Sections 5–6, `phase5-pre-cleanup`).
- **Phase 6 — Core Runtime, SIMD Opts & Cross-Platform Ports (`src/ports/`, `src/opts/`, remaining `src/core/` runtime & `src/utils/`, `src/{android,capture,lazy,sfnt}/`, 116 files + deferred Win/Android/Mac GPU backends):** Low-level C++ allocators/sync/threading (`SkArenaAlloc`, `SkMalloc`, `SkSpinlock`, `SkSemaphore`, `SkSharedMutex`, `SkExecutor`, `SkResourceCache`, `SkTDArray`), arch-specific SIMD dispatch targets (`*_opts_*`), remaining misc utilities (`SkCamera`, `SkParse*`, `SkJSONWriter`, `SkPatchUtils`, `SkPolyUtils`), OS/font platform ports (`src/ports/`), and deferred non-Linux GPU backends (Windows Direct3D 12, Android `AHardwareBuffer`, macOS/iOS Metal). Scheduled last so C++ runtime primitives collapse cleanly into Rust `std` / native crates once Phases 2–5 no longer call them from C++. **Cross-platform testing note:** Windows (WSL host) and Android (emulator) can be tested directly, whereas **macOS/iOS (Metal `.mm` bridges & Apple `src/ports/`) cannot be fully compiled or tested locally without a Mac at the moment** — pure-Rust crates will be unit-tested on Linux while macOS/iOS bridges remain explicitly labeled **untested on macOS** until verified via GitHub Actions `macos-14` or Mac hardware. Same performance A/B check & post-phase cleanup process (Sections 5–6, `phase6-pre-cleanup`).
