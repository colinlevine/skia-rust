# Phase 2: Image Codecs & Encoders (`src/codec/`, `src/encode/`)

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)**
>
> **Status:** Complete (`9/9` modules, `60/62` files — `50` ported + `10` pruned, `2` disabled AVIF/JXL deferred; cleaned up, tagged `phase2-pre-cleanup` / `phase2-complete`).

---

## Dependency Graph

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

## Module Porting Order & Status Tracker *(8 unique subagents + 1 coordinator = 9 logical agents, max 2 concurrent; 0 restarts)*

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
- **Verification, Benchmarks & Cleanup (Complete):** All `9/9` modules passed `tools/verify_dm --phase2`, pre-cleanup state is tagged `phase2-pre-cleanup`, `60` Phase 2 `.cpp` files & toggles were removed, clean rebuild + full verification (`541/541` Rust tests, `2644/2644` CPU tests, `1000/1000` GMs, `7032/7032` image hashes) passed, Phase 2 A/B results are logged in [`BENCHMARKS.md`](../BENCHMARKS.md), and completion is tagged `phase2-complete`.
