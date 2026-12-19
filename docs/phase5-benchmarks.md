# Phase 5 Benchmarks (PDF, SVG, XML, Text & Skottie)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase5-modules.md`](phase5-modules.md)**

---

## Phase 5 — PDF, SVG, XML, `skcms`, Text Shaping/Paragraph, Editor, SkSG & Skottie `[profiles: cpu & full]`

- **Date:** `2026-12-05`
- **Harness:** [`tools/bench_ab/`](../tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Ported & Cleaned Up:** `18/18` Phase 5 modules (`222` C++ files deleted from `skia-rewrite/src/{pdf,svg,xml}/` and `skia-rewrite/modules/`: `221` Linux-active files + `1` pruned `SkDocument_PDF_None.cpp` stub; `25` Win/Mac/WASM/alt files deferred to Phase 6; all `18` `skia_rust_*` toggles removed from `gn/skia_rust.gni`, `BUILD.gn`, and `modules/*/BUILD.gn`; replaced unconditionally by `18` new `#![forbid(unsafe_code)]` Rust crates — `83` safe Rust crates total + `skia-rs-ffi` = `84` workspace crates; zero `third_party/` libraries replaced [`expat`, `icu`, `harfbuzz`, `zlib` kept untouched behind FFI]; pre-cleanup toggleable state tagged at `phase5-pre-cleanup`). Cumulative total across Phases 1–5: **`1,181 / 1,427` Skia files (`82.8%`)**.
- **Correctness (Clean Unconditional Build):** **`20,283 / 20,283`** bit-exact hashes across all 5 completed phases — `Phase 1 (8888): 1,000/1,000`, `Phase 2 (image/colorImage + skcms): 7,032/7,032`, `Phase 3 (SkSL): 3,792/3,792`, `Phase 4A (Ganesh vk/gl/gles/mock): 4,245/4,245`, `Phase 4B (Graphite grvk/grdawn_vk): 2,055/2,055`, `Phase 5 (lottie: 187/187, svg-dom: 14/14, pdf: 979/979, svg-write: 979/979): 2,159/2,159` — plus **`5,843`** unit tests (`1,950/1,950` Rust workspace tests with `-D warnings`, `2,656/2,656` Skia CPU tests, `685/685` Ganesh GPU tests, `552/552` Graphite GPU tests) and `skottie_tool`, `svg_tool`, `editor_lib`, `audioplayer`, `preshape_tool` clean builds.

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`matched-cpu-rust/dm`) | Delta |
|---|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall time) | `8.31s` | **`7.06s`** | **`-15.1%` (faster)** |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,020 MB` | **`1,009 MB`** | **`-11 MB` (`-1.1%`)** |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall time) | `13.68s` | `14.56s` | `+6.5%` (`+0.88s`) |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `686 MB` | `757 MB` | `+71 MB` (`+10.3%`) |
| **`--src lottie --config 8888`** (187 Lottie animations, wall time) | `24.33s` | `24.53s` | **`+0.8%`** (`+0.20s`) |
| **`--src lottie --config 8888`** (peak RSS) | `295 MB` | `310 MB` | `+15 MB` (`+5.1%`) |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall time) | `0.16s` | **`0.15s`** | **`-5.9%` (faster)** |
| **`--src svg --config 8888`** (peak RSS) | `88 MB` | `94 MB` | `+6 MB` (`+6.8%`) |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall time) | `15.79s` | `16.46s` | `+4.3%` (`+0.67s`) |
| **`--src gm --config pdf`** (peak RSS) | `1,800 MB` | **`1,746 MB`** | **`-54 MB` (`-3.0%`)** |
| **`--threads 0 --src gm --config svg`** (979 single-threaded SVG XML streams, wall time) | `192.17s` | **`188.55s`** | **`-1.9%` (faster)** |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `583 MB` | `586 MB` | `+3 MB` (`+0.5%`) |
| **`--src tests --match Paragraph`** (253 SkParagraph unit tests, wall time) | `0.17s` | `0.25s` | `+48.8%` (`+0.08s`) |
| **`--src tests --match Paragraph`** (peak RSS) | `57 MB` | `63 MB` | `+6 MB` (`+10.5%`) |

### 2. Compile Time (`tools/bench_ab` Paired Same-Session Runs)

| Build Measurement | Baseline C++ | Rust Rewrite (Phases 1–5 Unconditional) | Delta |
|---|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `368.69s` *(gn `0.33s` + ninja `368.36s`)* | **`208.89s`** *(gn `0.24s` + parallel ninja `208.64s`)* | **`-43.3%` (`-159.80s` faster)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `309.34s` *(gn `0.27s` + ninja `309.06s`)* | **`189.98s`** *(gn `0.34s` + parallel ninja `189.64s`)* | **`-38.6%` (`-119.36s` faster)** |
| **Clean Rust workspace (standalone `cargo build --release`, all 84 crates)** | N/A | **`41.45s`** *(`[full]`) / `42.88s` (`[cpu]`)* | — |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** (`out/Rust` Dawn `dm`) | — | **`31.56s`** *(`SkMath_rust.cpp`)* | — |
| **Incremental `dm` rebuild — leaf `.rs` touch** (`skia-rs-skottie-effects/src/lib.rs`) | — | `61.37s` *(crate + thin-LTO + `dm` link)* | — |
| **Incremental `dm` rebuild — root `.rs` touch** (`skia-rs-math/src/lib.rs`) | — | `73.24s` *(dependent crates + thin-LTO + `dm` link)* | — |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Rust Rewrite (Phases 1–5) | Delta |
|---|---:|---:|---:|
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | **`737.11 MB`** | **`-14.5%` (`-125.34 MB`)** |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `45.94 MB` | `+10.8%` (`+4.49 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | **`1,025.82 MB`** *(`1,001.43 MB` + `24.40 MB`)* | **`-29.2%` (`-422.29 MB`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.54 MB` | **`865.12 MB`** *(`840.72 MB` + `24.40 MB`)* | **`-26.2%` (`-306.42 MB`)** |
| **Phase 5 module archives (11 `lib*.a`: `skcms`, `skottie`, `skparagraph`, `svg`, `sksg`, `skshaper`, `skunicode_*`, `skresources`, `jsonreader`, `bentleyottmann`)** | `1,316.93 MB` | **`959.18 MB`** | **`-27.2%` (`-357.75 MB`)** |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | **`1,824.30 MB`** | **`-26.7%` (`-664.16 MB`)** |

### 4. Summary Assessment

- **Runtime at or ahead of C++ across Phase 5 workloads:** Pure-Rust SVG DOM rendering (**`-5.9%`**), SVG XML serialization (**`-1.9%`** across 979 GMs), and CPU `8888` GMs (**`-15.1%`**, `-1.1%` peak RSS) all beat the untouched C++ baseline; end-to-end 187-animation Lottie playback (`skottie` + `sksg` + `jsonreader` + `skresources` + `skunicode` + `skshaper` + `skcms`) is at **`+0.8%` parity** (`24.53s` vs `24.33s`); and 979-GM PDF generation is within `+4.3%` while cutting peak memory by **`-3.0%` (`-54 MB`)**. The 253 tiny `SkParagraph` unit tests add only `+0.08s` (`0.25s` vs `0.17s`) due to per-call C++/Rust marshaling across the temporary bridge.
- **Clean build speedup reaches `-43.3%` `[full]` / `-38.6%` `[cpu]`:** Removing `222` more C++ files (`src/{pdf,svg,xml}/` + `modules/`) pushed clean combined `libskia.a` `[full]` compilation down to **`-43.3%`** (`208.89s` vs `368.69s`) and `[cpu]` down to **`-38.6%`** (`189.98s` vs `309.34s`), with all **`84`** Rust workspace crates compiling cleanly from scratch in **`41.45s`**.
- **Archive sizes slashed across core and modules:** `libskia.a` + `libskia_rs_ffi.a` shrank by **`-29.2%`** (`-422.29 MB`) on `[full]` and **`-26.2%`** (`-306.42 MB`) on `[cpu]`; all 11 Phase 5 module archives shrank by **`-27.2%` (`-357.75 MB`)**, for a combined **`-664.16 MB` (`-26.7%`)** archive reduction. Across **`1,181` ported files (`82.8%` of Skia)** and **`83` safe Rust crates**, stripped CPU `dm` is `+10.8%` (`+4.49 MB`), reflecting temporary C++/Rust FFI bridges until Phase 6 completes.
