# Phase 5.5 Benchmarks (C++ Bridge Thinning)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase5.5-bridge-thinning.md`](phase5.5-bridge-thinning.md)**

---

## Phase 5.5 — C++ Bridge Thinning, Rust-Owned State & Build Optimization `[profiles: cpu & full]`

- **Date:** `2026-12-06`
- **Harness:** [`tools/bench_ab/`](../tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Completed (`15/15` checkpoints — `P5.5.0`–`P5.5.14`, see [`docs/phase5.5-bridge-thinning.md`](phase5.5-bridge-thinning.md)):**
  - **Build hygiene & `-g1` bridges:** Decoupled `:skia_rs_ffi_build` from C++ compile edges via `data_deps` (`0` C++ edges blocked behind Cargo, down from `1,726`), applied `-g1` (`-gline-tables-only`) to `src/rust_bridge/` release compiles, grouped `{{libs}}` inside `--start-group ... --end-group`, and plumbed GN `skia_use_*` flags into Cargo `--features`.
  - **Auto-generated FFI headers & zero-C++ `skcms`:** Added zero-dep `#![forbid(unsafe_code)]` [`tools/gen_ffi_headers/`](../tools/gen_ffi_headers/) generating `85` C++20-clean headers (`5,148` `extern "C"` fns, **`0` hand-written FFI `extern "C"` blocks remaining across all `252` bridges**); exported all `38` `skcms_*`/`powf_` symbols directly from Rust and deleted `skcms_rust.cpp` (`modules/skcms` → empty `group`).
  - **Direct C `third_party/` & GPU fn-ptr dispatch + subsystem thinning:** Cut `src/rust_bridge/*_rust.cpp` from **`293,890 → 179,300` LOC (`-114,590` LOC, `-39.0%`)** and `skia-rs-ffi` from **`103,417 → 98,092` LOC (`-5,325` LOC)** via direct Rust C ABI / fn-ptr invocation of `SkICULib`, `HarfBuzz` (`hb_*` + `hb-subset`), `zlib` (`Cr_z_deflate*`), `expat`, `libwebp`, `wuffs`, `GrGLInterface::fFunctions`, `VulkanInterface::fFunctions`, and Dawn `webgpu.h` (`wgpu*`) plus Rust-owned state in `SkSL`, `Skottie`, `Paragraph`, `PDF`, `Ganesh`, and `Graphite`.
  - **Unity bridge amalgamation & dead-header pruning:** Amalgamated `210` heavy `BUILD.gn` bridge entries (`:core`, `:skia`, `:gpu_shared`, `:gpu`, `:graphite`) into **`18` balanced domain unity TUs** under `src/rust_bridge/unity/` (+ `2` conditional VMA/EGL shims) and pruned **`20` strictly unused internal private `.h` files (`-2,664` LOC)**.
- **Correctness (Full Phases 1–5 Verification):** `gen-ffi-headers --check` (`85` headers / `5,148` fns), **`1,957/1,957`** Rust workspace tests (`-D warnings`), **`20,283 / 20,283`** bit-exact hashes across all 5 phases (`Phase 1: 1,000/1,000`, `Phase 2: 7,032/7,032`, `Phase 3: 3,792/3,792`, `Phase 4A Ganesh: 4,245/4,245`, `Phase 4B Graphite: 2,055/2,055`, `Phase 5: 2,159/2,159`), all `2,656` CPU + `685` Ganesh + `552` Graphite unit tests, and protected paths (`skia-baseline/`, `include/`, `gm/`, `tests/`, `dm/`, `bench/`, `third_party/`) 100% untouched.

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`phase5.5-complete`) | Delta vs. Baseline | Phase 5 → 5.5 Shift |
|---|---:|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall) | `6.75s` | **`5.55s`** | **`-17.7%` (faster)** | `-15.1% → -17.7%` |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `998 MB` | `1,030 MB` | `+3.2%` (`+32 MB`) | — |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall) | `13.17s` | **`13.79s`** | **`+4.8%`** (`+0.62s`) | `+6.5% → +4.8%` |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `687 MB` | `867 MB` | `+26.2%` | — |
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `25.65s` | **`25.72s`** | **`+0.3%`** (`+0.07s`) | `+0.8% → +0.3%` |
| **`--src lottie --config 8888`** (peak RSS) | `291 MB` | `314 MB` | `+7.9%` | — |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.17s` | **`0.15s`** | **`-8.6%` (faster)** | `-5.9% → -8.6%` |
| **`--src svg --config 8888`** (peak RSS) | `94 MB` | `97 MB` | `+3.2%` | — |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall) | `14.08s` | `15.00s` | `+6.5%` (`+0.92s`) | `+4.3% → +6.5%` |
| **`--src gm --config pdf`** (peak RSS) | `1,791 MB` | `2,195 MB` | `+22.6%` | — |
| **`--threads 0 --src gm --config svg`** (979 single-threaded SVG XML streams, wall) | `226.27s` | **`218.47s`** | **`-3.4%` (faster)** | `-1.9% → -3.4%` |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `584 MB` | `590 MB` | `+1.0%` | — |
| **`--src tests --match Paragraph`** (253 SkParagraph unit tests, wall) | `0.27s` | **`0.32s`** | **`+19.7%`** (`+0.05s`) | **`+48.8% → +19.7%`** |
| **`--src tests --match Paragraph`** (peak RSS) | `61 MB` | `67 MB` | `+9.8%` | — |

### 2. Compile Time (`tools/bench_ab` Paired Unthrottled Same-Session Runs)

| Build Measurement | Baseline C++ | Rust Rewrite (`phase5.5-complete`) | Delta vs. Baseline | Phase 5 → 5.5 Delta |
|---|---:|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `357.01s` *(gn `0.15s` + ninja `356.85s`)* | **`160.46s`** *(gn `0.25s` + parallel ninja `160.21s`)* | **`-55.1%` (`-196.55s`, `2.23×` faster)** | **`-48.43s` (`-23.2%`)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `268.53s` *(gn `0.16s` + ninja `268.37s`)* | **`147.05s`** *(gn `0.21s` + parallel ninja `146.84s`)* | **`-45.2%` (`-121.48s`, `1.83×` faster)** | **`-42.93s` (`-22.6%`)** |
| **Clean Rust workspace (standalone `cargo build --release`, all 84 crates)** | N/A | **`44.28s`** *(`[full]`) / `43.34s` (`[cpu]`)* | — | `+2.83s` *(new Rust-owned state)* |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** (`SkMath_rust.cpp` via `unity_core_base.cpp`) | — | **`30.85s`** | — | **`-0.71s` (`-2.2%`)** |
| **Incremental `dm` rebuild — leaf `.rs` touch** (`skia-rs-skottie-effects/src/lib.rs`) | — | **`55.13s`** *(crate + thin-LTO + `dm` link)* | — | **`-6.24s` (`-10.2%`)** |
| **Incremental `dm` rebuild — root `.rs` touch** (`skia-rs-math/src/lib.rs`) | — | **`61.82s`** *(dependent crates + thin-LTO + `dm` link)* | — | **`-11.42s` (`-15.6%`)** |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Phase 5 (`3d3910a`) | Phase 5.5 (`phase5.5-complete`) | Delta vs. Baseline | Phase 5 → 5.5 |
|---|---:|---:|---:|---:|---:|
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `737.11 MB` (`-14.5%`) | **`615.05 MB`** | **`-28.7%` (`-247.40 MB`)** | **`-122.06 MB` (`-16.6%`)** |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `45.94 MB` (`+10.8%`) | **`45.73 MB`** | `+10.3%` (`+4.28 MB`) | `-0.21 MB` (`-0.5%`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `1,025.82 MB` (`-29.2%`) | **`593.11 MB`** *(`568.33` + `24.78`)* | **`-59.0%` (`-855.00 MB`)** | **`-432.71 MB` (`-42.2%`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.54 MB` | `865.12 MB` (`-26.2%`) | **`567.19 MB`** *(`542.41` + `24.78`)* | **`-51.6%` (`-604.35 MB`)** | **`-297.93 MB` (`-34.4%`)** |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `959.18 MB` (`-27.2%`) | **`670.51 MB`** | **`-49.1%` (`-646.42 MB`)** | **`-288.67 MB` (`-30.1%`)** |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,824.30 MB` (`-26.7%`) | **`1,237.71 MB`** | **`-50.3%` (`-1,250.75 MB`)** | **`-586.59 MB` (`-32.2%`)** |

### 4. Summary Assessment

- **Compile time broke the `2×` barrier (`-55.1%` `[full]` / `-45.2%` `[cpu]`):** Clean combined `libskia.a` `[full]` dropped another **`-48.43s`** (`208.89s → 160.46s`, **`2.23×` faster** than Baseline C++ `357.01s`), and `[cpu]` dropped **`-42.93s`** (`189.98s → 147.05s`, **`1.83×` faster**). Even incremental `dm` rebuilds sped up across all three touch types (`.cpp` `30.85s`, leaf `.rs` `-10.2%`, root `.rs` `-15.6%`) thanks to `-g1` shrinking link input volume by over `430 MB` even when touching a file inside a unity TU.
- **Archives cut in half (`-59.0%` `[full]` / `-50.3%` combined `[cpu]` + modules):** `libskia.a` + `libskia_rs_ffi.a` `[full]` plummeted from `1,448.11 MB` (baseline) / `1,025.82 MB` (Phase 5) to **`593.11 MB` (`-855.00 MB`)**, and `libskia.a` + all 11 Phase 5 module archives dropped to **`1,237.71 MB` (`-1,250.75 MB`, `-50.3%`)** with `libskcms.a` eliminated completely (`0 MB`). Unstripped `dm` `[cpu]` shrank another `-122.06 MB` (`-28.7%` vs baseline).
- **Runtime improved across nearly every suite:** CPU `8888` GMs widened their lead to **`-17.7%`** (`5.55s` vs `6.75s`), SVG DOM hit **`-8.6%`**, SVG XML writer hit **`-3.4%`**, Lottie tightened to **`+0.3%`** (`+0.07s` across 187 animations), CPU unit tests improved to **`+4.8%`** (from `+6.5%`), and persistent Rust `ParagraphState` + direct `SkICULib`/`HarfBuzz` FFI slashed the `SkParagraph` unit test delta by **2.5×** (`+48.8% → +19.7%`, `+0.05s`).
- **Why stripped `dm` moved only `-0.21 MB` (`45.94 → 45.73 MB`, `+10.3%`):** Because `766` private C++ headers are still included directly by untouched upstream `gm/`/`tests/`/`dm/`, their C++ class vtables and thin forwarding methods must remain linked into `dm` alongside `libskia_rs_ffi.a` (`24.78 MB` unstripped) until Phase 6 completes and downstream callers can target native Rust APIs directly. All Phase 6 modules will follow this thin-bridge standard from day 1.
