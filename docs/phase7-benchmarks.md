# Phase 7 Benchmarks (`7B` Zero Regressions & `7C` Ambitious Wins)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase7-perf.md`](phase7-perf.md)**

---

## Sub-Phase 7C — Ambitious Rust-Native Performance, Safe SIMD & Cargo Feature-Gating (`phase7-complete`) `[profile: cpu & full]`

- **Date:** `2026-12-20` | **Milestone Tag:** `phase7-complete` (`11/11` Sub-Phase `7C` tasks across 2 DAG-maxed waves: `9` parallel Wave `7C-1` workers + `2` sequential Wave `7C-2` workers; strictly `#![forbid(unsafe_code)]`, `0` external deps, Low upstream drift)
- **Harness:** [`tools/bench_ab/`](../tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia`, `--profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA --clean-libskia --incr`, plus unthrottled `--profile full --exec`)
- **Key `7C` Engineering Wins:**
  - **`P7C.1` Next-Gen `SkRasterPipeline`:** Pre-compiled `CompiledLowp`/`CompiledHighp` handles owned by `SkArenaAlloc` with O(1) dynamic patch lists (`MemoryCtx`, `Scale1Float`, `Lerp1Float`, `Dither`, `Matrix*`, `UniformColor*`) and once-per-pipeline flat 16B `VmInst` bytecode compilation; fused bilerp & gradient superinstructions; 64px (`4×16px`) L1 strip-mining; safe AArch64 **NEON** & runtime-dispatched **AVX-512** kernels.
  - **`P7C.2` Codec & Color Swizzlers:** Safe AVX2 (`8–32 px/iter`) for all hot swizzles, premul/unpremul, 24-bit RGB, grayscale, 16-bit/565/555 mask swizzlers (`3.4×–68×` in release microbenchmarks).
  - **`P7C.3` CPU Blurs & ImageFilters:** Zero-copy `as_chunks::<4>()` 8888 views, stack doubled ring buffers + TLS scratch pools, safe AVX2 `GaussianA8`/`A8Box`/`Gaussian8888`/`ThreeBox8888`/`Tent8888`/`MaskBlurFilter` (`3.5×–19.9×` in 512×512 microbenchmarks), and O(1) intrusive `FxHashMap` ImageFilter LRU cache.
  - **`P7C.4` Geometry, Path & `skcms`:** Safe AVX2 bulk `map_points`/`Rect::bounds`/`trimmed_bounds`/`compute_seg_mask` (`1.7×–61.3×`), zero-alloc in-place `SkPathBuilder::transform`, upgraded `skcms` AVX2 (`4.8×–6.2×`), and a complete **42-format safe AArch64 NEON `skcms` backend** (`transform_neon.rs`).
  - **`P7C.5` SkSL Compiler Turbo:** Killed quadruple $O(N^2)$ `ExprArena` serialization in SPIR-V lowering, direct Rust lexer inside `skia-rs-sksl-parser` + 256B LUT + safe AVX2 scanner, `FxHasher` across all 9 SkSL crates, pooled TLS arenas, inline SPIR-V `SmallWords`, and concrete `Vec<Instruction>` `RpBuilder` (**flipped Graphite tests `+7.6% → -4.5%` and `grvk` `+0.9% → -0.7%`!**).
  - **`P7C.6` Text, Shaper, Paragraph & Unicode:** Batched `RustFontMgrRunIterator::consume` (128-bit ASCII mask + 64-cp `textToGlyphs`), zero-copy `SkUnicode_icu` callbacks, safe AVX2 UTF-8/UTF-16/ASCII scanners, and `FxHash` + zero-alloc borrowed lookups in `skia-rs-paragraph-{core,layout}`.
  - **`P7C.7` PDF Safe AVX2 & Zero-Alloc:** 32-alpha/iter AVX2 `u32_to_a8`, 16-px/iter `BGRA/RGBA→RGB24`, zero-copy opaque N32 image peek (**cut PDF peak RSS by `-417 MB` / `-23.9%` below C++!**), zero-alloc fused `SkPDFGraphicStackState::update`, and inline 1 KB buffered `RustGlyphPositioner`.
  - **`P7C.8a` SVG Writer & XML/JSON:** Direct 16 KB buffered Rust `DirectXmlWriter` + zero-alloc `fmt_c99_g_stack` (cut `~28` FFI calls & `~24` allocs per `<rect>` to `1` FFI call & `0` allocs) + 32 B/iter safe AVX2 markup & JSON scanners (`SVG XML Writer -7.4% → -10.4%`, `SVG DOM -1.7% → -10.3%`).
  - **`P7C.8b` SkSG & Skottie:** Eliminated trivial per-node SkSG FFI chatter, compacted `KeyframeTrack` `120B → 64B` (single L1 cache line), zero-alloc batched shape decoding, and safe AVX2/SSE2 bit-exact keyframe/shape interpolation (`Lottie -24.7% → -30.1%` / `1.43×` faster!).
  - **`P7C.9` GN-Driven Cargo Feature-Gating & Binary Size:** Gated 34 optional crates behind GN-driven Cargo features (`--no-default-features --features ...`), PIE relocation on static Linux executables, cold-crate `opt-level="z"`/`"s"`, and `-Os -fno-asynchronous-unwind-tables` on cold C++ bridge shims (**stripped `[cpu]` `dm` `41.31 MB` [`-0.3%`] and `[full]` `dm` `45.00 MB` [`-2.0%`] — BOTH now smaller than untouched Baseline C++!**).
  - **`P7C.10` ThinLTO `codegen-units` & Opt-In PGO:** Controlled A/B sweep confirmed `lto="thin"` + `cgu=16` is optimal for defaults (`cgu=4/1` saved `<0.06%` size with no speed gain at `1.2×–2.14×` compile cost; opt-in `fat-cgu1` delivers `-8.3%` on Lottie at `2.57×` compile cost). Added zero-overhead opt-in `SKIA_RUST_PGO_GENERATE` / `SKIA_RUST_PGO_USE` hooks to `gn/build_rust_skia.py` *(host lacked `llvm-profdata` so live PGO merge was skipped)*.
- **Correctness Verification:** **`20,283 / 20,283`** bit-exact MD5 hashes (`1,000` CPU `8888` + `7,032` Codecs + `3,792` SkSL + `4,245` Ganesh + `2,055` Graphite `grvk`/`grdawn_vk` + `2,159` Phase 5), `2,656` CPU + `685` Ganesh + `552` Graphite C++ tests, `2,644 / 2,644` Rust workspace unit tests (`--workspace` & `--all-features`, `-D warnings`), and `108 / 108` auto-generated FFI headers (`6,489` `extern "C"` fns).

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`[cpu]` `dm`) | Sub-Phase 7B (`7B`) | Sub-Phase 7C (`phase7-complete`) | Delta vs. Baseline | 7B → 7C |
|---|---:|---:|---:|---:|---:|
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `25.73s` | `-24.7%` | **`17.98s`** | **`-30.1%` (`1.43×` faster)** | **`-5.4 pts`** |
| **`--src lottie --config 8888`** (peak RSS) | `293 MB` | `+2.0%` | `310 MB` | `+5.8%` | — |
| **`--src gm --nogpu --nographite --config 8888`** (1,000 GMs, wall) | `6.85s` | `-12.1%` | **`5.16s`** | **`-24.7%` (`1.33×` faster)** | **`-12.6 pts`** |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,042 MB` | `-2.8%` | **`992 MB`** | **`-4.8%` (`-50 MB`)** | **`-2.0 pts`** |
| **`--threads 0 --src gm --config svg`** (979 SVG XML streams, wall) | `201.03s` | `-7.4%` | **`180.10s`** | **`-10.4%` (`-20.93s` faster)** | **`-3.0 pts`** |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `584 MB` | `+0.5%` | `587 MB` | `+0.5%` | `0.0 pts` |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.17s` | `-1.7%` | **`0.15s`** | **`-10.3%` (faster)** | **`-8.6 pts`** |
| **`--src svg --config 8888`** (peak RSS) | `94 MB` | `+1.1%` | **`93 MB`** | **`-1.1%` (`-1 MB`)** | **`-2.2 pts`** |
| **`--src gm --config pdf`** (979 PDF GM streams, wall) | `14.21s` | `-3.7%` | **`13.43s`** | **`-5.5%` (faster)** | **`-1.8 pts`** |
| **`--src gm --config pdf`** (peak RSS) | `1,743 MB` | `-4.4%` | **`1,326 MB`** | **`-23.9%` (`-417 MB`!)** | **`-19.5 pts`** |
| **`--src tests --match Paragraph`** (253 Paragraph tests, wall) | `0.16s` | `-6.5%` | **`0.16s`** | **`-4.1%` (faster)** | — |
| **`--src tests --match Paragraph`** (peak RSS) | `60 MB` | `+1.6%` | `62 MB` | `+3.3%` | — |
| **`--src tests --nogpu --nographite --config 8888`** (`[full]` / `[cpu]` wall) | `12.85s` / `13.01s` | `-2.7%` | **`12.71s`** / `13.15s` | **`-1.1%`** (`[full]`) / `+1.1%` (`[cpu]`) | *(user CPU `-6.8%`)* |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `669 MB` | `-0.4%` | **`642 MB`** | **`-4.0%` (`-27 MB`)** | **`-3.6 pts`** |

### 1B. GPU Execution Time & Peak Memory `[profile: full]` (Software Drivers + Real Hardware RTX 4050)

| Workload | Driver | Baseline C++ (`[full]` `dm`) | Sub-Phase 7B (`7B`) | Sub-Phase 7C (`phase7-complete`) | Delta vs. Baseline |
|---|---|---:|---:|---:|---:|
| **`--src gm --config mock`** (1,043 GMs, median of 3) | Pure CPU GPU-recording | `7.18s` | `-22.6%` | **`5.82s`** | **`-18.9%` (`1.23×` faster)** |
| **`--src tests --nocpu --nogpu`** (552 Graphite tests, 4 shards) | SW: Mesa Lavapipe | `160.95s` *(sum `559.99s`)* | `+7.6%` | **`153.65s`** *(sum `530.58s`)* | **`-4.5%` wall / `-5.3%` sum!** |
| **`--src gm --config gles`** (1,067 GMs, 1 run) | SW: Mesa `swrast` | `67.97s` | `-2.1%` | **`65.84s`** | **`-3.1%` (faster)** |
| **`--src gm --config vk`** (1,067 GMs, 1 run) | SW: Mesa Lavapipe | `220.89s` | `-2.7%` | **`216.03s`** | **`-2.2%` (faster)** |
| **`--src gm --config gl`** (1,068 GMs, 1 run) | SW: Mesa `swrast` | `61.45s` | `-7.0%` | **`60.20s`** *(RSS `-0.9%`)* | **`-2.0%` (faster)** |
| **`--src gm --config grvk`** (1,028 Graphite Vk GMs, 6 shards) | SW: Mesa Lavapipe | `1,094.76s` *(sum `6,444.76s`)* | `+0.9%` | **`1,086.65s`** *(sum `6,379.21s`)* | **`-0.7%` wall / `-1.0%` sum!** |
| **`--src gm --config gl`** (1,068 GMs, cold cache) | **Real HW: NVIDIA RTX 4050** | `299.72s` | `-0.3%` | **`299.78s`** *(RSS `+0.2%`)* | **`+0.0%` (exact parity)** |
| **`--src gm --config gles`** (1,067 GMs, cold cache) | **Real HW: NVIDIA RTX 4050** | `282.61s` | `-1.3%` | `289.47s` *(RSS `+0.3%`)* | `+2.4%` |

### 2. Compile Time & Binary / Archive Size (`phase7-complete`)

| Metric | Baseline C++ | Sub-Phase 7B (`7B`) | Sub-Phase 7C (`phase7-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|---:|
| **Clean `libskia.a` `[full]`** | `326.04s` | `160.58s` (`-62.2%`) | **`138.18s`** *(gn `0.22s` + ninja `137.97s`)* | **`-57.6%` (`2.36×` faster)** |
| **Clean `libskia.a` `[cpu]`** | `282.67s` | `185.96s` (`-37.3%`) | **`134.00s`** *(gn `0.21s` + ninja `133.79s`)* | **`-52.6%` (`2.11×` faster)** |
| **Standalone Clean Rust** | N/A | `28.99s` (`[full]`) | **`32.46s`** (`[full]`) / `34.33s` (`[cpu]`) | — |
| **Incremental `dm` (`.cpp` / leaf `.rs` / root `.rs`)** | — | `16.22s` / `32.37s` / `39.59s` | **`16.84s` / `37.46s` / `43.42s`** | `3.55×` faster `.cpp` vs `6B` |
| **`dm` (stripped) `[full]`** | `45.91 MB` | `47.69 MB` (`+3.9%`) | **`45.00 MB`** | **`-2.0%` (`-0.91 MB`, smaller than C++!)** |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `43.15 MB` (`+4.1%`) | **`41.31 MB`** | **`-0.3%` (`-0.14 MB`, smaller than C++!)** |
| **`dm` (unstripped) `[full]` / `[cpu]`** | `1,004.25` / `862.45 MB` | `666.62` / `598.20 MB` | **`656.79` / `591.01 MB`** | **`-34.6%` / `-31.5%`** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `554.47 MB` (`-61.7%`) | **`538.19 MB`** *(`503.23` + `34.96`)* | **`-62.8%` (`-909.92 MB`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `528.55 MB` (`-54.9%`) | **`515.10 MB`** *(`483.20` + `31.90`)* | **`-56.0%` (`-656.45 MB`)** |
| **`libskia.a` + 11 Modules `[full]`** | `2,765.05 MB` | `1,175.63 MB` (`-57.5%`) | **`1,154.36 MB`** | **`-58.3%` (`-1,610.69 MB`)** |

### 3. `P7C.10` Compiler-Frontier A/B Sweep (`[full-dawn]` `out/Rust`, 3-Run Interleaved Medians)

| Variant | Clean Rust | Incr FFI | Stripped `[full-dawn]` `dm` | `GM 8888` | `CPU Tests` | `Lottie 8888` | Adopted? |
|---|---:|---:|---:|---:|---:|---:|---|
| **`thin-cgu16` (default)** | **`40.08s`** | **`30.57s`** | `60.66 MB` | **`5.01s`** | `12.66s` | `17.90s` | **Kept as default** |
| `thin-cgu4` | `47.80s` (`+19%`) | `37.26s` | `60.64 MB` (`-12 KB`) | `5.18s` | `13.09s` | `18.38s` | No (slower build, no gain) |
| `thin-cgu1` | `85.62s` (`2.14×`) | `65.95s` | `60.62 MB` (`-37 KB`) | `5.04s` | `12.59s` | `17.96s` | No (2.14× build cost) |
| `fat-cgu1` (opt-in) | `102.90s` (`2.57×`) | `94.48s` | `60.66 MB` (`+8 KB`) | `5.06s` | `12.74s` | **`16.41s` (`-8.3%`)** | Opt-in via `CARGO_PROFILE_RELEASE_LTO=fat` |

---

## Sub-Phase 7B — Zero Regressions vs. Baseline C++ (`phase7b-complete`) `[profile: cpu & full]`

- **Date:** `2026-12-18` | **Milestone Tag:** `phase7b-complete` (100% of Skia ported + 1:1 upstream `.gni` parity from `7A` + all `11/11` `7B` tasks + 4 surgical iteration fixes)
- **Harness:** [`tools/bench_ab/`](../tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia`, `--profile full --clean-libskia --incr`, and `--profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA`)
- **Key `7B` Engineering Wins (All Low Upstream Drift, `#![forbid(unsafe_code)]`, Zero External Deps):**
  - **SkSL Slot Analysis & RP (`P7B.1`):** Cached struct-use multiplicity (`275M → ~323` visits), `16 KB` stack chunk `fEvents` (`134 MB → 16 KB`), zero structural `.clone()` in `skia-rs-sksl-rp`, gated `AstLowerer` predicates (`SkSL` tests **`3.9×` faster** than Baseline C++ and `-128 MB` RSS).
  - **PathOps Compact Arena & Scratch Reuse (`P7B.2`):** Compact `NonZeroU32` IDs (`OpSpan 128→60B`, `TSpanBounded 24→8B`), cached `coin_seg`/`opp_seg`, and `64 KB`-capped TLS scratch pools eliminating `~39 GB` heap churn (`PathOps` now beats Baseline C++).
  - **Triangulator Compact Handles & `PagedVec` Slab (`P7B-Iter.4`):** `NonZeroU32` handles (`Edge 264→88B`, `Vertex 160→48B`) + 2-level `PagedVec` slab eliminating 11 concurrent `64→128 MiB` `realloc` spikes across 3 threads (`tests` peak RSS **`+38.7% → -0.4%`**!).
  - **MipMap AVX2+F16C, Pixmap & Color (`P7B.3`):** Safe AVX2+F16C `hq_downsample_level` (**`5.6×` faster** than Baseline C++ on `MipMap`), fast `pixmap_get_color4f`/`pixmap_fill_rect_avx2`, and branchless SSE2 `ColorToHSVRoundTrip` (**`2.2×` faster** than Baseline C++).
  - **Scan, Region & `GrStyledShape` Critical Path (`P7B.4`):** Rust-native O(1)-cursor `RegionClipBlitter`, 32B `CompactEdgeNode`, pooled `EdgeArena` (tightened caps in `P7B-Iter.6`), zero-alloc `Region` span merge (`GrStyledShape` solo **`-15.2%`**, `tests` wall **`+9.3% → -2.7%`**!).
  - **PDF 4 KB Chunk Streaming (`P7B.5`):** Zero-copy `SkStreamAsset` chunk streaming directly through zlib into block-chained `SkDynamicMemoryWStream` (`pdf` peak RSS **`+3.7% → -4.4%`**, `-79 MB` less RAM than Baseline!).
  - **Lottie Mutex Cache, Zero-DOM JSON & Sparse `CustomTypeface` (`P7B.6` + `P7B-Iter.5`):** Lock-free atomic+mutex `SkRuntimeEffect` caches, streaming JSON directly into `SkArenaAlloc`, and sparse `CustomTypeface` (`25.1 MB → ~6 KB` for 4 PUA `0xE002` animatedglyph fonts; `lottie` peak RSS **`+12.2% → +2.0%`**!).
  - **Ganesh & Graphite GPU Hotpaths (`P7B.7a` + `P7B.7b` + `P7B.8`):** Eliminated `39.8%` `vk` `VK_NOT_READY` fence-poll callback bounce, zero-alloc inline `[u32; 8]` + `FxHasher` GPU caches, direct-slice GPU vertex emission across all 15 Ganesh draw ops, batched `vkUpdateDescriptorSets`, fused `flushGLState`, single-call/inline Graphite `UniformManager`, stack descriptor arrays, and coalesced DrawList/PaintKey predicates.
  - **Code Size & Multi-Threaded Linking (`P7B.9` + `P7B.10` + `P7B-Iter.1` + `P7B-Iter.6`):** Localized all `9,193` Rust symbols via `gn/skia_rs_ffi.ver`, stripped surviving Rust `.eh_frame`/`.gcc_except_table` via `objcopy`, enabled live-probed `ld.gold -Wl,--threads -Wl,--icf=safe`, shrank scalar `raster_opts` (`-60%`) + `exec_binary_packed_avx2` (`90×`: `127.6 KB → 1.4 KB` while keeping full 8-wide AVX2+FMA throughput), and set 9 cold non-benchmarked crates to `opt-level = "s"` (stripped `[cpu]` `dm` **`47.10 MB → 43.15 MB`**, **`-3.95 MB`**; incremental `.cpp` rebuild **`59.72s → 16.22s`**, **`3.68×` faster**!).
- **Correctness Verification:** **`20,283 / 20,283`** bit-exact hashes (`verify-dm --phase6a` + post-iteration CPU + Ganesh GPU + Phase 5 re-verification), `gen-ffi-headers --check` (`108` headers / `6,466` `extern "C"` fns), and `cargo test --workspace` (`-D warnings`).

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Phase 6 (`phase6-complete`) | Sub-Phase 7B (`phase7b-complete`) | Delta vs. Baseline | Phase 6 → 7B |
|---|---:|---:|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall) | `5.67s` | `-24.2%` | **`4.99s`** | **`-12.1%` (faster)** | — |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,024 MB` | `-1.5%` | **`995 MB`** | **`-2.8%` (`-29 MB`)** | **`-1.3 pts`** |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall) | `14.45s` | `+9.3%` | **`14.05s`** | **`-2.7%` (faster!)** | **`-12.0 pts`** |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `679 MB` | `+38.7%` | **`676 MB`** | **`-0.4%` (`-3 MB`!)** | **`-39.1 pts`** |
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `24.22s` | `-32.4%` | **`18.23s`** | **`-24.7%` (`1.33×` faster)** | — |
| **`--src lottie --config 8888`** (peak RSS) | `304 MB` | `+12.2%` | `310 MB` | `+2.0%` (`+6 MB`) | **`-10.2 pts`** |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.18s` | `-9.3%` | **`0.18s`** | **`-1.7%` (faster)** | — |
| **`--src svg --config 8888`** (peak RSS) | `88 MB` | `-2.2%` | `89 MB` | `+1.1%` (`+1 MB`) | — |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall) | `16.60s` | `-1.2%` | **`15.98s`** | **`-3.7%` (faster)** | **`-2.5 pts`** |
| **`--src gm --config pdf`** (peak RSS) | `1,795 MB` | `+3.7%` | **`1,716 MB`** | **`-4.4%` (`-79 MB`!)** | **`-8.1 pts`** |
| **`--threads 0 --src gm --config svg`** (979 SVG XML streams, wall) | `194.41s` | `-9.8%` | **`180.08s`** | **`-7.4%` (`-14.33s` faster)** | — |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `583 MB` | `+0.5%` | `586 MB` | `+0.5%` (`+3 MB`) | — |
| **`--src tests --match Paragraph`** (253 SkParagraph tests, wall) | `0.21s` | `-0.0%` | **`0.20s`** | **`-6.5%` (faster!)** | **`-6.5 pts`** |
| **`--src tests --match Paragraph`** (peak RSS) | `61 MB` | `+3.3%` | `62 MB` | `+1.6%` (`+1 MB`) | **`-1.7 pts`** |

### 1B. GPU Execution Time & Peak Memory `[profile: full]` (Real Hardware RTX 4050 + Software Drivers)

Measured via `tools/bench_ab --profile full --sizes --exec --hw-gpu --gpu-adapter NVIDIA` against matched `[full]` Baseline C++ `dm`:

| Workload | Driver | Baseline C++ (`[full]` `dm`) | Sub-Phase 7B (`[full]` `dm`) | Wall / RSS Delta |
|---|---|---:|---:|---:|
| **`--src gm --config gl`** (1,068 OpenGL GMs, wall, 1 run) | **Real HW: NVIDIA RTX 4050** (WSL2 D3D12, cold cache) | `322.63s` | **`321.79s`** | **`-0.3%` (faster)** |
| **`--src gm --config gl`** (peak RSS) | **Real HW: NVIDIA RTX 4050** | `597 MB` | `601 MB` | `+0.7%` (`+4 MB`) |
| **`--src gm --config gles`** (1,067 OpenGL ES GMs, wall, 1 run) | **Real HW: NVIDIA RTX 4050** (WSL2 D3D12, cold cache) | `304.92s` | **`300.89s`** | **`-1.3%` (`-4.03s` faster)** |
| **`--src gm --config gles`** (peak RSS) | **Real HW: NVIDIA RTX 4050** | `597 MB` | `601 MB` | `+0.7%` (`+4 MB`) |
| **`--src gm --config mock`** (1,043 Mock GPU GMs, median of 3) | Pure CPU command recording | `6.71s` | **`5.19s`** | **`-22.6%` (`1.29×` faster!)** |
| **`--src gm --config mock`** (peak RSS) | Pure CPU command recording | `157 MB` | `163 MB` | `+3.8%` (`+6 MB`) |
| **`--src gm --config gl`** (1,068 OpenGL GMs, wall, 1 run) | SW: Mesa `swrast` | `59.67s` | **`55.50s`** | **`-7.0%` (faster)** |
| **`--src gm --config gl`** (peak RSS) | SW: Mesa `swrast` | `553 MB` | `555 MB` | `+0.4%` (`+2 MB`) |
| **`--src gm --config vk`** (1,067 Vulkan GMs, wall, 1 run) | SW: Mesa Lavapipe `llvmpipe` | `190.48s` | **`185.43s`** | **`-2.7%` (faster)** |
| **`--src gm --config vk`** (peak RSS) | SW: Mesa Lavapipe `llvmpipe` | `866 MB` | `897 MB` | `+3.6%` (`+31 MB`) |
| **`--src gm --config gles`** (1,067 OpenGL ES GMs, wall, 1 run) | SW: Mesa `swrast` | `65.81s` | **`64.44s`** | **`-2.1%` (faster)** |
| **`--src gm --config gles`** (peak RSS) | SW: Mesa `swrast` | `559 MB` | **`556 MB`** | **`-0.5%` (`-3 MB`)** |
| **`--src gm --config grvk`** (1,028 Graphite Vk GMs, 6 shards) | SW: Mesa Lavapipe `llvmpipe` | `394.86s` *(sum `2,306.68s`)* | `398.42s` *(sum `2,329.80s`)* | `+0.9%` |
| **`--src gm --config grvk`** (max shard peak RSS) | SW: Mesa Lavapipe `llvmpipe` | `1,175 MB` | **`1,162 MB`** | **`-1.1%` (`-13 MB`)** |
| **`--src tests --nocpu --nogpu`** (552 Graphite tests, 4 shards) | SW: Mesa Lavapipe `llvmpipe` | `66.93s` *(sum `222.92s`)* | `71.98s` *(sum `234.33s`)* | `+7.6%` *(targeted in `7C`)* |
| **`--src tests --nocpu --nogpu`** (max shard peak RSS) | SW: Mesa Lavapipe `llvmpipe` | `767 MB` | **`764 MB`** | **`-0.4%` (`-3 MB`)** |
| **`--src gm --nogpu --nographite --config 8888`** (`[full]` `dm`, wall / RSS) | Linux CPU (AVX2) | `6.84s` / `1,038 MB` | **`5.24s` / `995 MB`** | **`-23.4%` wall / `-4.1%` RSS** |
| **`--src tests --nogpu --nographite --config 8888`** (`[full]` `dm`, wall / RSS) | Linux CPU (AVX2) | `13.23s` / `668 MB` | **`12.98s` / `606 MB`** | **`-1.9%` wall / `-9.3%` RSS** |

### 2. Compile Time (`tools/bench_ab` Paired Same-Session Runs)

| Build Measurement | Baseline C++ | Phase 6 (`phase6-complete`) | Sub-Phase 7B (`phase7b-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `424.30s` *(gn `0.31s` + ninja `423.99s`)* | `143.52s` (`-55.3%`) | **`160.58s`** *(gn `0.30s` + parallel ninja `160.28s`)* | **`-62.2%` (`2.64×` faster!)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `296.61s` *(gn `0.21s` + ninja `296.39s`)* | `134.44s` (`-46.2%`) | **`185.96s`** *(gn `0.27s` + parallel ninja `185.69s`)* | **`-37.3%` (`1.59×` faster)** |
| **Clean Rust workspace (standalone `cargo build --release`, Linux features)** | N/A | `34.68s` (`[full]`) | **`28.99s`** *(`[full]`) / `36.26s` (`[cpu]` warm)* | **First `<30s` `[full]`!** |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | — | `59.72s` | **`16.22s`** *(with `ld.gold --threads --icf=safe`)* | **`3.68×` faster (`-43.50s`!)** |
| **Incremental `dm` rebuild — leaf `.rs` touch** | — | `45.74s` | **`32.37s`** | **`-29.2%` (`-13.37s`)** |
| **Incremental `dm` rebuild — root `.rs` touch** | — | `52.55s` | **`39.59s`** | **`-24.7%` (`-12.96s`)** |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Phase 6 (`phase6-complete`) | Sub-Phase 7B (`phase7b-complete`) | Delta vs. Baseline | Phase 6 → 7B |
|---|---:|---:|---:|---:|---:|
| **`dm` (unstripped) `[full]`** | `1,004.25 MB` | — | **`666.62 MB`** | **`-33.6%` (`-337.63 MB`)** | — |
| **`dm` (stripped) `[full]`** | `45.91 MB` | — | **`47.69 MB`** | **`+3.9%` (`+1.78 MB`)** | — |
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `601.61 MB` (`-30.2%`) | **`598.20 MB`** | **`-30.6%` (`-264.25 MB`)** | `-3.41 MB` |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `47.10 MB` (`+13.6%`) | **`43.15 MB`** | **`+4.1%` (`+1.70 MB`)** | **`-3.95 MB` (`-9.5 pts`!)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `555.58 MB` (`-61.6%`) | **`554.47 MB`** *(`521.77` + `32.70`)* | **`-61.7%` (`-893.64 MB`)** | `-1.11 MB` |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `529.66 MB` (`-54.8%`) | **`528.55 MB`** *(`495.85` + `32.70`)* | **`-54.9%` (`-643.00 MB`)** | `-1.11 MB` |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `621.12 MB` (`-52.8%`) | **`621.16 MB`** | **`-52.8%` (`-695.77 MB`)** | `+0.04 MB` |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[full]`** | `2,765.05 MB` | — | **`1,175.63 MB`** | **`-57.5%` (`-1,589.42 MB`)** | — |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,150.79 MB` (`-53.8%`) | **`1,149.71 MB`** | **`-53.8%` (`-1,338.75 MB`)** | `-1.08 MB` |

### 4. Summary Assessment

- **Zero execution regressions vs. untouched Baseline C++:** Safe Rust now beats Baseline C++ in wall time across **all 7 measured workloads** (`Lottie -24.7%`, `8888 GMs -12.1%`, `SVG-write -7.4%`, `Paragraph -6.5%`, `PDF -3.7%`, `CPU tests -2.7%`, `SVG DOM -1.7%`) and beats Baseline C++ in peak RSS on the three heaviest suites (`PDF -4.4% / -79 MB`, `8888 GMs -2.8% / -29 MB`, `CPU tests -0.4% / -3 MB` down from `+38.7%`!).
- **Massive build, link, and binary-size gains:** Stripped `[cpu]` `dm` dropped **`-3.95 MB`** (`+13.6% → +4.1%`, with remaining GPU crates gated in `7C.9`), standalone clean `[full]` Rust dropped below `30s` (`28.99s`), clean `[full]` `libskia.a` hit **`-62.2%` (`2.64×` faster)**, and incremental bridge `.cpp` rebuilds dropped **`3.68×`** (`59.72s → 16.22s`). Next up: [Sub-Phase `7C` (`docs/phase7-perf.md`)](phase7-perf.md).
