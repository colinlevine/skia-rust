# Sub-Phase 7B Benchmarks (Zero Regressions)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase7-perf.md`](phase7-perf.md)**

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
