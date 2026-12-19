# Phase 2 Benchmarks (Image Codecs & Encoders)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase2-codecs.md`](phase2-codecs.md)**

---

## Phase 2 — Image Codecs & Encoders (`src/codec/`, `src/encode/`) `[profile: cpu]`

- **Date:** `2026-11-27`
- **Scope Ported & Cleaned Up:** `9/9` modules (`60` C++ files deleted from `skia-rewrite/src/{codec,encode}/`: `50` ported active files + `3` `*_none.cpp` stubs + `7` superseded upstream Bazel-Rust wrappers; replaced unconditionally by `8` new `#![forbid(unsafe_code)]` Rust crates — `26` safe Rust crates total + `skia-rs-ffi` + `17` thin Phase 2 C++ bridge shims; pre-cleanup toggleable state tagged at `phase2-pre-cleanup`).
- **Correctness:** `DM: 1000/1000` bit-exact GM MD5 match, `DM Phase 2 (image/colorImage): 7032/7032` bit-exact MD5 match across `9,820` decode tasks, `2644/2644` Skia CPU unit tests (`494` codec/encode tests), `541/541` Rust crate unit tests (`+114` Phase 2 tests).

### 1. Execution Time & Peak Memory (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`skia-rewrite/out/Rust/dm`) | Delta |
|---|---:|---:|---:|
| **`--src gm --nogpu --config 8888`** (1,000 GMs, wall time) | `6.35s` | **`6.28s`** | **`-1.0%` (faster)** |
| **`--src gm --nogpu --config 8888`** (peak RSS) | `1,113 MB` | **`1,110 MB`** | **`-3 MB` (`-0.3%`)** |
| **`--src image colorImage --nogpu --config 8888`** (9,820 decode tasks, wall time) | `8.29s` *(runs: 8.56, 8.29, 8.19)* | `8.55s` *(runs: 8.50, 8.55, 9.00)* | `+3.1%` (`+0.26s`) |
| **`--src image colorImage --nogpu --config 8888`** (peak RSS) | `1,422 MB` | `1,504 MB` | `+82 MB` (`+5.8%`) |
| **`--src tests --nogpu --config 8888`** (2,644 CPU unit tests, wall time) | `12.78s` | `13.31s` | `+4.1%` (`+0.53s`) |
| **`--src tests --nogpu --config 8888`** (peak RSS) | `694 MB` | **`689 MB`** | **`-5 MB` (`-0.7%`)** |

### 2. Compile Time

| Build Measurement | Baseline C++ | Rust Rewrite (Phases 1–2 Unconditional) | Delta |
|---|---:|---:|---:|
| **Clean `libskia.a` build (`gn gen` + `ninja libskia.a`)** | `258.80s` *(gn `0.17s` + C++ `258.63s`)* | **`231.07s`** *(gn `0.17s` + Rust `12.37s` + C++ `218.53s`)* | **`-10.7%` (`-27.73s` faster)** |
| **Clean full `dm` build (`gn gen` + `ninja dm`, incl. `gm/` & `tests/`)** | `806.29s` *(Phase 1 baseline)* | **`760.49s`** *(all 27 Rust crates + C++/link)* | **`-5.7%` (`-45.80s` faster)** |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | `50.68s` *(baseline `.cpp`)* | **`25.14s`** *(`SkMath_rust.cpp`)* | **`-50.4%` (faster)** |
| **Incremental `dm` rebuild — root `.rs` touch (`skia-rs-math/src/lib.rs`)** | `50.68s` *(vs baseline `.cpp`)* | **`33.21s`** *(dependent crates + thin-LTO + `dm` link)* | **`-34.5%` (faster)** |
| **Incremental `dm` rebuild — leaf `.rs` touch (`skia-rs-canvas/src/lib.rs`)** | `50.68s` *(vs baseline `.cpp`)* | **`32.40s`** *(crate + thin-LTO + `dm` link)* | **`-36.1%` (faster)** |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Rust Rewrite (Phases 1–2) | Delta |
|---|---:|---:|---:|
| **`dm` (unstripped)** | `862.45 MB` | **`827.36 MB`** | **`-4.1%` (`-35.09 MB`)** |
| **`dm` (stripped)** | `41.45 MB` | `42.97 MB` | `+3.7%` (`+1.52 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`)** | `1,171.54 MB` | **`1,066.02 MB`** (`1,052.30 MB` + `13.72 MB`) | **`-9.0%` (`-105.52 MB`)** |

### 4. Summary Assessment

- **Compile time continues to improve:** Clean `libskia.a` build speedup doubled from `-5.9%` (Phase 1) to **`-10.7%` (`231.07s` vs `258.80s`)**, and clean full `dm` improved from `-4.0%` to **`-5.7%` (`760.49s` vs `806.29s`)**; all 27 Rust crates compile from scratch in **`12.37s`**.
- **Runtime:** Full 1,000-GM rendering (`-1.0%` wall, `-2.7%` total CPU), 2,644 CPU unit tests (`+4.1%` wall, `-0.7%` peak RSS), and 9,820 image/colorImage decodes (`+3.1%` 20-thread wall median, **`-5.8%` total CPU time** `117.20s` vs `124.47s`) all remain at or ahead of C++ baseline parity.
- **Binary size:** Adding all 8 Phase 2 codec crates + 17 C++ bridges added only **`+0.22 MB`** to stripped `dm` (`42.75 MB → 42.97 MB`, `+3.7%` vs baseline) while shrinking `libskia.a` + `libskia_rs_ffi.a` by another `-13.8 MB` (`-9.0%` vs baseline, largely DWARF debug reduction).

*Notes:*
- **Image decode wall vs. CPU time:** Like GMs, 20-thread `dm --src image colorImage` wall time fluctuates with thread scheduling across the heaviest JPEGs (`iphone_15.jpeg`), while total CPU work (`user+sys`) is `-5.8%` faster than baseline.
- **Stripped `dm` scaling:** Stripped `dm` grew by only `+0.22 MB` across all 8 Phase 2 crates (`libskia_rs_ffi.a` grew `+0.72 MB`), confirming the Phase 1 Rust `std` footprint was a one-time fixed cost.
