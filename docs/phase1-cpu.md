# Phase 1: CPU Raster Backend (`config 8888`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** Complete (`19/19` modules, `314` files, cleaned up, tagged `phase1-pre-cleanup` / `phase1-complete`).

---

## Dependency Graph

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

## Module Porting Order & Status Tracker *(16 unique subagents + 1 coordinator = 17 logical agents, max 2 concurrent from Layer 3 onward)*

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

Large modules (such as `skia-rs-geometry`, `skia-rs-path`, `skia-rs-raster`, `skia-rs-shaders`, and `skia-rs-canvas`) were merged in **incremental, independently verified commits** (e.g. `SkMatrix`, `SkRect`, `SkRRect` individually; `SkPathIter`, `SkPathBuilder`, `SkStroke` individually) so every commit on `main` is small, reviewable, and verified against the full `1000/1000` DM `8888` baseline + `2644/2644` CPU unit tests.
