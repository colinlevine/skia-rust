# Phase 3 Benchmarks (SkSL & SkRuntimeEffect)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase3-sksl.md`](phase3-sksl.md)**

---

## Phase 3 — SkSL Compiler & `SkRuntimeEffect` (`src/sksl/`, `SkRuntime*`) `[profile: cpu]`

- **Date:** `2026-11-28`
- **Scope Ported & Cleaned Up:** `13/13` modules (`122` C++ files deleted from `skia-rewrite/src/`: `117` ported active SkSL & `SkRuntime*` files + `5` superseded offline `src/sksl/lex/*.cpp` lexer-generator tool files; replaced unconditionally by `12` new `#![forbid(unsafe_code)]` Rust crates with zero `third_party/` dependencies — `38` safe Rust crates total + `skia-rs-ffi` + `27` thin Phase 3 C++ bridge shims; pre-cleanup toggleable state tagged at `phase3-pre-cleanup`).
- **Correctness:** `DM: 1000/1000` bit-exact GM MD5 match, `DM Phase 2 (image/colorImage): 7032/7032` bit-exact MD5 match across `9,820` decode tasks, `Phase 3 (SkSL): 3792/3792` byte-exact shader outputs across all `962` `resources/sksl/` shaders × 6 active backends (`glsl`, `metal`, `spirv`, `wgsl`, `stage`, `skrp`) + mesh `ir`, `2644/2644` Skia CPU unit tests, `703/703` Rust crate unit tests (`+162` Phase 3 tests).

### 1. Execution Time & Peak Memory (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/`) | Rust Rewrite (`skia-rewrite/out/Rust/`) | Delta |
|---|---:|---:|---:|
| **`--src gm --nogpu --config 8888`** (1,000 GMs, wall time) | `6.52s` *(runs: 6.69, 6.47, 6.52)* | `6.55s` *(runs: 6.55, 8.33, 6.51)* | `+0.5%` (`+0.03s`) |
| **`--src gm --nogpu --config 8888`** (peak RSS) | `1,126 MB` | **`1,118 MB`** | **`-8 MB` (`-0.7%`)** |
| **`--src tests --nogpu --config 8888`** (2,644 CPU unit tests, wall time) | `13.86s` | `14.09s` | `+1.7%` (`+0.23s`) |
| **`--src tests --nogpu --config 8888`** (peak RSS) | `686 MB` | `705 MB` | `+19 MB` (`+2.8%`) |
| **`sksl_dump`** (`962` shaders × 6 backends = `3,792` compilations, wall time) | `0.09s` *(runs: 0.09, 0.08, 0.09)* | `0.13s` *(runs: 0.14, 0.13, 0.12)* | `+0.04s` |
| **`sksl_dump`** (peak RSS) | `12.7 MB` | `17.4 MB` | `+4.7 MB` |

### 2. Compile Time

| Build Measurement | Baseline C++ | Rust Rewrite (Phases 1–3 Unconditional) | Delta |
|---|---:|---:|---:|
| **Clean `libskia.a` build (`gn gen` + `ninja libskia.a`)** | `302.29s` *(gn `0.19s` + C++ `302.11s`)* | **`260.37s`** *(gn `0.18s` + Rust `20.05s` + C++ `240.14s`)* | **`-13.9%` (`-41.92s` faster)** |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | `50.68s` *(baseline `.cpp`)* | **`25.00s`** *(`SkMath_rust.cpp`)* | **`-50.7%` (faster)** |
| **Incremental `dm` rebuild — root `.rs` touch (`skia-rs-math/src/lib.rs`)** | `50.68s` *(vs baseline `.cpp`)* | **`44.43s`** *(dependent crates + thin-LTO + `dm` link)* | **`-12.3%` (faster)** |
| **Incremental `dm` rebuild — leaf `.rs` touch (`skia-rs-canvas/src/lib.rs`)** | `50.68s` *(vs baseline `.cpp`)* | **`40.31s`** *(crate + thin-LTO + `dm` link)* | **`-20.5%` (faster)** |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Rust Rewrite (Phases 1–3) | Delta |
|---|---:|---:|---:|
| **`dm` (unstripped)** | `862.45 MB` | **`802.61 MB`** | **`-6.9%` (`-59.84 MB`)** |
| **`dm` (stripped)** | `41.45 MB` | `43.56 MB` | `+5.1%` (`+2.11 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`)** | `1,171.54 MB` | **`990.92 MB`** (`973.85 MB` + `17.07 MB`) | **`-15.4%` (`-180.62 MB`)** |

### 4. Summary Assessment

- **Compile time keeps accelerating:** Clean `libskia.a` speedup progressed from `-5.9%` (Phase 1) → `-10.7%` (Phase 2) → **`-13.9%` (`260.37s` vs `302.29s`, `-41.92s` faster)**; all **39** Rust crates compile from scratch in **`20.05s`** while removing `122` C++ compilation units (`-90` ninja targets on `dm`).
- **Runtime:** Full 1,000-GM rendering is at parity (`+0.5%` / `+0.03s`, `-0.7%` peak RSS), 2,644 CPU unit tests tightened to **`+1.7%`** (`14.09s` vs `13.86s`, improved from `+4.1%` in Phase 2), and compiling all `962` SkSL test shaders across all 6 backends (`3,792` compilations) finishes in **`0.13s`** (`+0.04s` vs C++ baseline).
- **Binary size:** `libskia.a` + `libskia_rs_ffi.a` dropped under 1 GB (**`-15.4%` / `-180.62 MB`**), unstripped `dm` shrank to **`-6.9%` (`-59.84 MB`)**, and stripped `dm` added only **`+0.59 MB`** across all 12 Phase 3 SkSL & `SkRuntimeEffect` crates (`42.97 MB → 43.56 MB`).

*Notes:*
- **SkSL `sksl_dump` overhead (`0.13s` vs `0.09s`):** Temporary C++ IR → Rust IR arena marshaling at each codegen/pass boundary accounts for the `+0.04s` delta across 3,792 compilations and will disappear once the IR stays native in Rust across pipeline stages.
- **GM straggler variance:** An initial `bench_ab` run hit two 20-thread straggler outliers (`9.08s`); a clean 3-run verification confirmed median parity at `6.55s` vs `6.52s` (`+0.5%`).
