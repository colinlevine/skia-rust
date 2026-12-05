# Phase 5: PDF, SVG, XML, `skcms`, Text Shaping/Paragraph, SkSG & Skottie (`src/{pdf,svg,xml,xps}/`, `modules/`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** **Complete (`19/19` checkpoints — `18/18` modules unconditional in Rust; `222` C++ files & `18` GN toggles removed; verified across `20,283/20,283` hashes + `5,843` tests; benchmarked in [`BENCHMARKS.md`](../BENCHMARKS.md); tagged `phase5-pre-cleanup` → `phase5-complete`).**

---

## Dependency Graph

Phase 5 covers all **247** non-test source files in `src/{pdf,svg,xml,xps}/` (`29`) and `modules/` (`218`): **221** Linux-active files + **1** pruned stub (`SkDocument_PDF_None.cpp`) = **222** ported/pruned files across **18** `#![forbid(unsafe_code)]` Rust crates, plus **25** platform-specific / Emscripten-WASM / off-by-default files deferred to Phase 6.

Per project scope (*rewrite all of Skia except `third_party/`*), **zero `third_party/` libraries are replaced or modified**: `third_party/expat`, `third_party/icu`, `third_party/harfbuzz`, and `third_party/zlib` remain untouched behind thin FFI boundaries (`skia-rs-ffi` + `src/rust_bridge/`), matching the Phase 2 codec architecture. The remaining **14 crates have zero `third_party/` dependencies** and compile in 100% pure `#![forbid(unsafe_code)]` Rust.

```mermaid
flowchart TD
    P5_0["P5.0 Phase 5 Baseline (PDF, SVG, Lottie, Module Tests) & GN Flags"]

    %% Layer 1: Independent Foundations, Parsers & Resources (Max 2 concurrent per wave)
    P5_0 --> P5_1["P5.1 skia-rs-skcms (4 files: modules/skcms)"]
    P5_0 --> P5_2["P5.2 skia-rs-bentleyottmann (9 files: modules/bentleyottmann)"]
    P5_0 --> P5_3["P5.3 skia-rs-xml-json (4 files: src/xml + modules/jsonreader)"]
    P5_0 --> P5_4["P5.4 skia-rs-resources (4 files: skresources + audioplayer)"]

    %% Layer 2: SVG Writer, Unicode & Text Shaping (Max 2 concurrent per wave)
    P5_3 --> P5_5["P5.5 skia-rs-svg-writer (2 files: src/svg)"]
    P5_0 --> P5_6["P5.6 skia-rs-unicode (6 active files: modules/skunicode)"]
    P5_6 --> P5_7["P5.7 skia-rs-shaper (5 active files: modules/skshaper)"]

    %% Layer 3: PDF Backend (Pipelined)
    P5_3 --> P5_8["P5.8 skia-rs-pdf-core (13 active + 1 stub: src/pdf core/fonts/tags)"]
    P5_8 --> P5_9["P5.9 skia-rs-pdf-device (8 files: src/pdf device/document/shaders)"]

    %% Layer 4: Text Paragraph & Plain-Text Editor (Max 2 concurrent per wave)
    P5_6 --> P5_10["P5.10 skia-rs-paragraph-core (9 files: styles/fonts/cache/shaper)"]
    P5_7 --> P5_10
    P5_10 --> P5_11["P5.11 skia-rs-paragraph-layout (7 files: runs/wrapper/lines/builder)"]
    P5_6 --> P5_12["P5.12 skia-rs-editor (4 files: modules/skplaintexteditor)"]
    P5_7 --> P5_12

    %% Layer 5: Scene Graph & SVG DOM/Filters (Max 2 concurrent per wave)
    P5_0 --> P5_13["P5.13 skia-rs-sksg (23 files: modules/sksg)"]
    P5_3 --> P5_14["P5.14 skia-rs-svg-dom (28 files: modules/svg DOM/shapes/text)"]
    P5_4 --> P5_14
    P5_7 --> P5_14
    P5_14 --> P5_15["P5.15 skia-rs-svg-filters (17 files: SkSVGFilter + SkSVGFe*)"]

    %% Layer 6: Skottie Lottie Engine (Max 2 concurrent per wave)
    P5_3 --> P5_16["P5.16 skia-rs-skottie-core (22 files: root/animator/utils)"]
    P5_4 --> P5_16
    P5_13 --> P5_16
    P5_16 --> P5_17["P5.17 skia-rs-skottie-layers (25 files: layers/shapelayer/text)"]
    P5_6 --> P5_17
    P5_7 --> P5_17
    P5_16 --> P5_18["P5.18 skia-rs-skottie-effects (31 files: effects/*)"]

    %% Convergence: Cleanup & Performance A/B
    P5_1 --> P5_DONE["Phase 5 Cleanup (phase5-pre-cleanup -> delete 222 .cpp/toggles -> BENCHMARKS.md -> phase5-complete)"]
    P5_2 --> P5_DONE
    P5_5 --> P5_DONE
    P5_9 --> P5_DONE
    P5_11 --> P5_DONE
    P5_12 --> P5_DONE
    P5_15 --> P5_DONE
    P5_17 --> P5_DONE
    P5_18 --> P5_DONE
```

---

## Module Porting Order & Status Tracker *(18 unique subagents + 1 coordinator = 19 logical agents, max 2 concurrent)*

### Layer 0 — Baseline Verification Harness & GN Scaffolding (Coordinator, 0 Subagents)
| # | Module / Crate | GN Flag | Scope & Deliverables | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.0 | `phase5-baseline` | `skia_rust_*` (18 flags) | Generate reference bit-exact MD5 baselines from untouched `skia-baseline/out/Original/dm` into git-ignored `baselines/phase5-modules/`: (1) `lottie/dm.json` (`187` Lottie animations via `--src lottie --lotties resources/skottie --config 8888`), (2) `svg-dom/dm.json` (`14` SVGs via `--src svg --svgs resources resources/fonts/svg resources/fonts/svg/planets --config 8888`), (3) `pdf/dm.json` (`979` PDF GM byte-streams via `--src gm --config pdf`), and (4) `svg-write/dm.json` (`979` deterministic SVG XML GM streams via `--threads 0 --src gm --config svg`); extend `tools/verify_dm/` with `--phase5` / `--phase5-only` (verifying all 4 Phase 5 hash suites + `~400+` module/PDF/SVG/XML/JSON unit tests + Phases 1–3 regression); add 18 Phase 5 per-module toggles to `gn/skia_rust.gni`; confirm 100% baseline parity before Wave A starts (also caught & fixed 2 Phase 1 vector-output parity bugs in `skia-rs-canvas/src/device.rs` and `skia-rs-path/src/parse.rs`) | Phase 4 | Solo | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `P3: 3792/3792`, `P5: lottie 187/187, svg-dom 14/14, pdf 979/979, svg-write 979/979`) |

### Layer 1 — Independent Foundations, Parsers & Resources (4 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (21 active files, ~7,466 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.1 | `skia-rs-skcms` | `skia_rust_skcms` | **4 files (`3,419` lines, 100% pure Rust):** `modules/skcms/`: `skcms.cc`, `src/skcms_TransformBaseline.cc`, `src/skcms_TransformHsw.cc`, `src/skcms_TransformSkx.cc` *(ICC profile parsing, transfer-function approximation, gamut matrices, color pixel-format transforms)* | P5.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `2656/2656` CPU tests, `14/14` Rust tests) |
| P5.2 | `skia-rs-bentleyottmann` | `skia_rust_bentleyottmann` | **9 files (`1,527` lines, 100% pure Rust):** `modules/bentleyottmann/src/`: `Int96`, `Point`, `Segment`, `Contour`, `EventQueue`, `SweepLine`, `Myers`, `BentleyOttmann1`, `BruteForceCrossings` | P5.0 | Wave A (2-way) | **Done** (`DM: 1000/1000`, `P2: 7032/7032`, `28/28` BentleyOttmann C++ tests, `28/28` Rust tests) |
| P5.3 | `skia-rs-xml-json` | `skia_rust_xml_json` | **4 files (`1,880` lines):** `src/xml/` (`SkDOM`, `SkXMLParser`, `SkXMLWriter`) + `modules/jsonreader/` (`SkJSONReader`) *(safe Rust DOM/writer/JSON parser; thin `third_party/expat` boundary for `SkXMLParser`)* | P5.0 | Wave B (2-way) | **Done** (`P5: 2159/2159 [lottie 187, svg-dom 14, pdf 979, svg-write 979]`, `DOM/JSON/SVG/Xmp/Skottie` C++ tests, `21/21` Rust tests) |
| P5.4 | `skia-rs-resources` | `skia_rust_resources` | **4 active files (`~640` lines, 100% pure Rust):** `modules/skresources/src/` (`SkResources`, `SkAnimCodecPlayer`) + `modules/audioplayer/` (`SkAudioPlayer`, `SkAudioPlayer_none`; `3` platform audio files deferred) | P5.0 | Wave B (2-way) | **Done** (`DM: 1000/1000`, `2656/2656` CPU tests, `P5` verified, `17/17` Rust tests) |

### Layer 2 — SVG Writer, Unicode & Text Shaping (3 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (13 active files, ~5,900 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.5 | `skia-rs-svg-writer` | `skia_rust_svg_writer` | **2 files (`1,413` lines, 100% pure Rust):** `src/svg/`: `SkSVGCanvas`, `SkSVGDevice` | P5.3 | Wave C (2-way) | **Done** (`P5: 2159/2159 [svg-write 979/979, pdf 979/979, lottie 187/187, svg-dom 14/14]`, `SVG*` C++ tests, `16/16` Rust tests) |
| P5.6 | `skia-rs-unicode` | `skia_rust_unicode` | **6 active files (`~2,100` lines):** `modules/skunicode/src/`: `SkUnicode`, `SkUnicode_hardcoded`, `SkUnicode_icu`, `SkUnicode_icu_bidi`, `SkUnicode_icu_builtin`, `SkBidiFactory_icu_full` *(safe Rust Unicode/bidi/break-iterator orchestration; thin `third_party/icu` boundary; `7` alt/OS backends deferred)* | P5.0 | Wave C (2-way) | **Done** (`DM: 1000/1000`, `2656/2656` CPU tests incl. `Unicode/Shaper/Paragraph/Skottie`, `lottie: 187/187`, `30/30` Rust tests) |
| P5.7 | `skia-rs-shaper` | `skia_rust_shaper` | **5 active files (`~2,400` lines):** `modules/skshaper/src/`: `SkShaper`, `SkShaper_factory`, `SkShaper_primitive`, `SkShaper_skunicode`, `SkShaper_harfbuzz` *(safe Rust run/font/bidi iteration & primitive shaper; thin `third_party/harfbuzz` shaping boundary; macOS CoreText deferred)* | P5.6 | Wave D (2-way w/ P5.8) | **Done** (`DM: 1000/1000`, `2656/2656` CPU tests, `lottie: 187/187`, `svg-dom: 14/14`, `25/25` Rust tests) |

### Layer 3 — PDF Backend (`src/pdf/`) (2 Subagents, Pipelined)
| # | Module / Crate | GN Flag | Key Skia Files Covered (21 active + 1 stub = 22 files, 9,902 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.8 | `skia-rs-pdf-core` | `skia_rust_pdf_core` | **13 active files (`4,825` lines) + `SkDocument_PDF_None` stub:** `src/pdf/`: `SkClusterator`, `SkDeflate`, `SkKeyedImage`, `SkPDFTypes`, `SkPDFUtils`, `SkPDFMetadata`, `SkPDFResourceDict`, `SkPDFTag`, `SkPDFFont`, `SkPDFType1Font`, `SkPDFSubsetFont`, `SkPDFMakeCIDGlyphWidthsArray`, `SkPDFMakeToUnicodeCmap` *(safe Rust PDF object model, metadata, accessibility tags, Type1/CID fonts & CMap generation; thin `third_party/zlib` deflate + `third_party/harfbuzz` `hb-subset` boundary)* | P5.3 | Wave D (2-way w/ P5.7) | **Done** (`pdf: 979/979`, `DM: 1000/1000`, `2656/2656` CPU tests incl. all `30` `PDF*` tests, `38/38` Rust tests) |
| P5.9 | `skia-rs-pdf-device` | `skia_rust_pdf_device` | **8 files (`5,055` lines, 100% pure Rust):** `src/pdf/`: `SkPDFDocument`, `SkPDFDevice`, `SkPDFBitmap`, `SkPDFFormXObject`, `SkPDFShader`, `SkPDFGradientShader`, `SkPDFGraphicState`, `SkPDFGraphicStackState` | P5.8 | Wave E (2-way w/ P5.13) | **Done** (`P5: 2159/2159 [pdf 979/979, lottie 187/187, svg-dom 14/14, svg-write 979/979]`, `DM: 1000/1000`, `2656/2656` CPU tests incl. `29/29` `PDF*`, `37/37` Rust tests) |

### Layer 4 — Text Paragraph & Plain-Text Editor (3 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (20 active files, 8,787 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.10 | `skia-rs-paragraph-core` | `skia_rust_paragraph_core` | **9 files (`~3,100` lines, 100% pure Rust):** `modules/skparagraph/src/`: `ParagraphStyle`, `TextStyle`, `TextShadow`, `FontArguments`, `FontCollection`, `TypefaceFontProvider`, `ParagraphCache`, `OneLineShaper` + `modules/skparagraph/utils/TestFontCollection.cpp` | P5.6, P5.7 | Wave F (2-way w/ P5.14) | **Done** (`253/253` Paragraph C++ tests, `DM: 1000/1000`, `2656/2656` CPU tests, `24/24` Rust tests) |
| P5.11 | `skia-rs-paragraph-layout` | `skia_rust_paragraph_layout` | **7 files (`~4,650` lines, 100% pure Rust):** `modules/skparagraph/src/`: `Run`, `TextWrapper`, `TextLine`, `Decorations`, `ParagraphPainterImpl`, `ParagraphBuilderImpl`, `ParagraphImpl` | P5.10 | Wave G (2-way w/ P5.15) | **Done** (`253/253` Paragraph C++ tests, `DM: 1000/1000`, `2656/2656` CPU tests, `28/28` Rust tests) |
| P5.12 | `skia-rs-editor` | `skia_rust_editor` | **4 files (`1,039` lines, 100% pure Rust):** `modules/skplaintexteditor/src/`: `editor`, `shape`, `stringslice`, `word_boundaries` | P5.6, P5.7 | Wave H (2-way w/ P5.16) | **Done** (`editor_lib`/`shape`/`word_boundaries` built, `DM: 1000/1000`, `2656/2656` CPU tests, `22/22` Rust tests) |

### Layer 5 — Scene Graph (`sksg`) & SVG DOM/Filters (`modules/svg/`) (3 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (68 active files, 8,729 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.13 | `skia-rs-sksg` | `skia_rust_sksg` | **23 files (`2,454` lines, 100% pure Rust):** `modules/sksg/src/`: `SkSGNode`, `SkSGRenderNode`, `SkSGGeometryNode`, `SkSGEffectNode`, `SkSGPaint`, `SkSGPath`, `SkSGRect`, `SkSGPlane`, `SkSGGroup`, `SkSGDraw`, `SkSGImage`, `SkSGText`, `SkSGGradient`, `SkSGTransform`, `SkSGClipEffect`, `SkSGColorFilter`, `SkSGMaskEffect`, `SkSGOpacityEffect`, `SkSGRenderEffect`, `SkSGGeometryEffect`, `SkSGMerge`, `SkSGInvalidationController`, `SkSGScene` | P5.0 | Wave E (2-way w/ P5.9) | **Done** (`lottie: 187/187`, `DM: 1000/1000`, `2656/2656` CPU tests incl. `SkSG`/`Skottie`, `18/18` Rust tests) |
| P5.14 | `skia-rs-svg-dom` | `skia_rust_svg_dom` | **28 files (`4,788` lines, 100% pure Rust):** `modules/svg/src/`: `SkSVGDOM`, `SkSVGNode`, `SkSVGAttribute`, `SkSVGAttributeParser`, `SkSVGValue`, `SkSVGRenderContext`, `SkSVGSVG`, `SkSVGContainer`, `SkSVGTransformableNode`, `SkSVGShape`, `SkSVGCircle`, `SkSVGEllipse`, `SkSVGLine`, `SkSVGPath`, `SkSVGPoly`, `SkSVGRect`, `SkSVGGradient`, `SkSVGLinearGradient`, `SkSVGRadialGradient`, `SkSVGStop`, `SkSVGClipPath`, `SkSVGMask`, `SkSVGPattern`, `SkSVGImage`, `SkSVGUse`, `SkSVGText`, `SkSVGOpenTypeSVGDecoder` + `modules/svg/utils/SvgTool.cpp` | P5.3, P5.4, P5.7 | Wave F (2-way w/ P5.10) | **Done** (`P5: 2159/2159 [svg-dom 14/14, lottie 187/187, pdf 979/979, svg-write 979/979]`, `DM: 1000/1000`, `2656/2656` CPU tests incl. `SVG*`, `svg_tool` linked, `9/9` Rust test suites) |
| P5.15 | `skia-rs-svg-filters` | `skia_rust_svg_filters` | **17 files (`1,487` lines, 100% pure Rust):** `modules/svg/src/`: `SkSVGFilter`, `SkSVGFilterContext`, `SkSVGFe`, `SkSVGFeBlend`, `SkSVGFeColorMatrix`, `SkSVGFeComponentTransfer`, `SkSVGFeComposite`, `SkSVGFeDisplacementMap`, `SkSVGFeFlood`, `SkSVGFeGaussianBlur`, `SkSVGFeImage`, `SkSVGFeLightSource`, `SkSVGFeLighting`, `SkSVGFeMerge`, `SkSVGFeMorphology`, `SkSVGFeOffset`, `SkSVGFeTurbulence` | P5.14 | Wave G (2-way w/ P5.11) | **Done** (`P5: 2159/2159 [svg-dom 14/14, lottie 187/187, pdf 979/979, svg-write 979/979]`, `DM: 1000/1000`, `2656/2656` CPU tests incl. `SVG*`, `svg_tool` linked, `12/12` Rust tests) |

### Layer 6 — Skottie Lottie Engine (`modules/skottie/`) (3 Subagents, max 2 Concurrent)
| # | Module / Crate | GN Flag | Key Skia Files Covered (78 active files, 17,403 lines) | Depends On | Parallel Group | Status |
|---|---|---|---|---|---|---|
| P5.16 | `skia-rs-skottie-core` | `skia_rust_skottie_core` | **22 files (`5,614` lines, 100% pure Rust):** `modules/skottie/src/` (`BlendModes`, `Camera`, `Composition`, `Layer`, `Path`, `Skottie`, `SkottieJson`, `SkottieProperty`, `SkottieTool`, `SlotManager`, `Transform`) + all `7` `src/animator/*.cpp` (`Animator`, `KeyframeAnimator`, `Scalar/Shape/Text/Vec2/VectorKeyframeAnimator`) + all `4` `utils/*.cpp` (`PreshapeTool`, `SkottieUtils`, `TextEditor`, `TextPreshape`) | P5.3, P5.4, P5.13 | Wave H (2-way w/ P5.12) | **Done** (`lottie: 187/187`, `DM: 1000/1000`, `2656/2656` CPU tests incl. all `24` Skottie tests, `skottie_tool` linked, `28/28` Rust tests) |
| P5.17 | `skia-rs-skottie-layers` | `skia_rust_skottie_layers` | **25 files (`5,944` lines, 100% pure Rust):** all `6` `src/layers/*.cpp` (`AudioLayer`, `FootageLayer`, `NullLayer`, `PrecompLayer`, `SolidLayer`, `TextLayer`) + all `12` `src/layers/shapelayer/*.cpp` (`Ellipse`, `FillStroke`, `Gradient`, `MergePaths`, `OffsetPaths`, `Polystar`, `PuckerBloat`, `Rectangle`, `Repeater`, `RoundCorners`, `ShapeLayer`, `TrimPaths`) + all `7` `src/text/*.cpp` (`Font`, `RangeSelector`, `TextAdapter`, `TextAnimator`, `TextShaper`, `TextValue`, `Unicode`) | P5.16, P5.6, P5.7 | Wave I (2-way) | **Done** (`P5: 2159/2159 [lottie 187/187, svg-dom 14/14, pdf 979/979, svg-write 979/979]`, `DM: 1000/1000`, `2656/2656` CPU tests incl. `Skottie*`, `skottie_tool` linked, `23/23` Rust tests) |
| P5.18 | `skia-rs-skottie-effects` | `skia_rust_skottie_effects` | **31 files (`5,845` lines, 100% pure Rust):** `modules/skottie/src/effects/`: `Effects.cpp` + all `30` Lottie effect implementations (`BlackAndWhite`, `BrightnessContrast`, `Bulge`, `CCToner`, `ColorOverlayStyles`, `CornerPin`, `DirectionalBlur`, `DisplacementMap`, `DropShadow`, `Fill`, `FractalNoise`, `GaussianBlur`, `GlowStyles`, `Gradient`, `HueSaturation`, `Invert`, `Levels`, `LinearWipe`, `MotionTile`, `RadialWipe`, `ShadowStyles`, `Sharpen`, `ShiftChannels`, `SkSL`, `Sphere`, `Threshold`, `Tint`, `Transform`, `Tritone`, `VenetianBlinds`) | P5.16 | Wave I (2-way) | **Done** (`P5: 2159/2159 [lottie 187/187, svg-dom 14/14, pdf 979/979, svg-write 979/979]`, `DM: 1000/1000`, `2656/2656` CPU tests incl. `Skottie*`, `skottie_tool` linked, `14/14` Rust tests) |

---

### Deferred Platform / Emscripten / Off-by-Default Files (25 of 247 files)
- **`src/xps/` (`2` files):** `SkXPSDevice.cpp`, `SkXPSDocument.cpp` — Windows-only XPS COM APIs; deferred to Phase 6 cross-platform Windows pass.
- **`modules/canvaskit/` (`12` files):** `bidi_bindings.cpp`, `bidi_bindings_gen.cpp`, `bidi_c_api.cpp`, `canvaskit_bindings.cpp`, `debugger_bindings.cpp`, `gm_bindings.cpp`, `paragraph_bindings.cpp`, `paragraph_bindings_gen.cpp`, `skottie_bindings.cpp`, `viewer_bindings.cpp`, `wasm_tools/*` — Emscripten/WebAssembly bindings; deferred to Phase 6 / optional WASM pass.
- **`modules/skunicode/src/` (`7` files):** `SkUnicode_apple.cpp`, `SkUnicode_icu4x.cpp`, `SkUnicode_libgrapheme.cpp`, `SkUnicode_client.cpp`, `SkUnicode_bidi.cpp`, `SkBidiFactory_icu_subset.cpp`, `SkUnicode_icu_runtime.cpp` — disabled alternate/OS-specific backends; deferred to Phase 6.
- **`modules/skshaper/src/` (`1` file):** `SkShaper_coretext.cpp` — macOS/iOS CoreText backend; deferred to Phase 6 Apple pass.
- **`modules/audioplayer/` (`3` files):** `SkAudioPlayer_mac.mm`, `SkAudioPlayer_oboe.cpp`, `SkAudioPlayer_sfml.cpp` — platform/optional audio backends; deferred to Phase 6.

---

### Phase 5 Architectural Notes & Subagent Ownership
- **Zero `third_party/` Replacement:** All `third_party/` C/C++ libraries (`expat`, `icu`, `harfbuzz`, `zlib`) remain 100% untouched and are invoked only at the `skia-rs-ffi` / `src/rust_bridge/` FFI boundary, while all Skia logic lives in `#![forbid(unsafe_code)]` Rust crates with zero external crates.io dependencies.
- **Coordinator vs. `rust-porter-p5` Subagent Boundary:**
  - A dedicated `rust-porter-p5` subagent type is defined once at Phase 5 start and launched at **max 2 concurrent subagents per wave** (`18` unique subagents total across Waves A–I).
  - Each subagent writes ONLY its own self-contained crate (`skia-rewrite/rust/crates/skia-rs-<mod>/`), its FFI submodule (`skia-rewrite/rust/crates/skia-rs-ffi/src/<mod>.rs`), and its C++ bridge shim (`skia-rewrite/src/rust_bridge/<mod>_rust.cpp`).
  - The **coordinator alone** owns all shared files (`skia-rewrite/BUILD.gn`, `skia-rewrite/gn/skia_rust.gni`, `skia-rewrite/modules/*/BUILD.gn`, `skia-rewrite/rust/Cargo.toml`, `skia-rewrite/rust/crates/skia-rs-ffi/Cargo.toml`, `skia-rewrite/rust/crates/skia-rs-ffi/src/lib.rs`), wires one module at a time, runs `RUSTFLAGS="-D warnings"` tests + `tools/verify_dm --phase5`, updates `docs/phase5-modules.md` + `README.md`, and commits/pushes.
- **Bit-Exact Verification (`P5.0` & `tools/verify_dm --phase5`):**
  - **Lottie (`187` animations):** `dm --src lottie --lotties resources/skottie --config 8888` hashes end-to-end across `jsonreader`, `skresources`, `skunicode`, `skshaper`, `sksg`, and `skottie`.
  - **SVG DOM (`14` SVGs):** `dm --src svg --svgs resources resources/fonts/svg resources/fonts/svg/planets --config 8888` + `coloremoji_svg` / `scaledemoji_svg` GMs + `4` `modules/svg/tests`.
  - **PDF Sink (`979` GMs):** `dm --src gm --config pdf` produces 100% deterministic PDF byte-stream MD5 hashes + `30` `PDF*` unit tests.
  - **SVG Sink (`979` GMs):** `dm --threads 0 --src gm --config svg` (`--threads 0` runs strictly single-threaded so `SkClipStack::gGenID`-based `<clipPath id="cl_N">` IDs are 100% deterministic) + `19` `SVGDeviceTest` + `SkDOMTest`.
  - **Module Unit Tests & Core Regression:** `28` BentleyOttmann, `30` Unicode, `4` Shaper, `259` SkParagraph, `24` Skottie, `2` SkSG, `5` JSON tests + `paragraph_*` GMs + `1,000` CPU `8888` GMs + `7,032` Phase 2 ICC/color-space hashes (`skcms`).
- **Single Milestone Cleanup & Unified Benchmarks:** Once all `18/18` modules pass full verification, tag `phase5-pre-cleanup`, remove all `222` ported/pruned Phase 5 C++ files (`221` active + `SkDocument_PDF_None.cpp`) & `18` GN toggles, run a clean from-scratch rebuild + full Phases 1–5 verification (including Ganesh/Graphite GPU regression), run the unified `tools/bench_ab` harness (`--profile full`, `--profile cpu`, plus Phase 5 exec workloads) into [`BENCHMARKS.md`](../BENCHMARKS.md), and tag `phase5-complete`.
