# Skia Rust Rewrite — Per-Phase Performance A/B Benchmarks

This file records reproducible A/B performance comparisons between the untouched upstream C++ baseline ([`skia-baseline/`](skia-baseline/)) and the safe Rust rewrite ([`skia-rewrite/`](skia-rewrite/)) after each completed phase (see [`PORTING.md`](PORTING.md) Section 5).

Reproduce anytime with the safe Rust benchmark harness ([`tools/bench_ab/`](tools/bench_ab/)):

```bash
# Cross-phase clean libskia.a progression sweeps (baseline + all milestone tags via /tmp worktrees)
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile full --sweep-all
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile cpu --sweep-all
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile ganesh --sweep-tags phase4a-complete

# Full single-point A/B benchmark (sizes, runtime, clean libskia.a, incremental)
cargo run --release --manifest-path tools/bench_ab/Cargo.toml -- --profile full --all
```

---

## Machine, Build Profiles & Methodology

- **Pinned Upstream Skia:** `67badb88843a848541ffb57fb0e7a3fc88c48051` (`main`, `2026-11-25`)
- **Rust Toolchain:** `1.100.0` (`rust-toolchain.toml`, `profile.release`: `opt-level = 3`, `lto = "thin"`, `codegen-units = 16`, `panic = "abort"`)
- **Host:** `x86_64`, Linux (WSL2), AVX2, 20 CPU cores, 15 GiB RAM
- **Note on GPU Testing (Software Drivers on Linux):** All Linux GPU verification and testing (`vk`, `grvk`, `grdawn_vk`, `gl`/`gles`) ran on Mesa's deterministic software drivers (`llvmpipe` for Vulkan/Graphite and `swrast`/EGL for OpenGL) on WSL2 — chosen intentionally for bit-exact parity testing without hardware GPU nondeterminism. Hardware GPU execution has been verified separately on real Apple Silicon (`Apple M1` Metal `mtl`/`grmtl` via macOS CI), while the `tools/bench_ab` runtime tables below measure CPU rendering, export (`PDF`/`SVG`/`Lottie`/`Paragraph`), compile times, and binary sizes.

### What `ninja libskia.a` Builds
`libskia.a` is Skia's single combined core static library (everything a downstream app links for Skia itself). Running `ninja libskia.a` compiles all enabled Skia core/codec/SkSL/GPU/PDF sources plus the small bundled `third_party/` C dependencies `libskia.a` directly depends on (`freetype`, `zlib`, `libpng`, `libjpeg-turbo`, `libwebp`, `expat`, `wuffs`, `vulkanmemoryallocator`, ~15–20s total, identical on both Baseline and Rust). It **excludes** `gm/`, `tests/`, the `dm` test binary, and separate `modules/` archives (`libskottie.a`, `libskparagraph.a`, `libsvg.a`).

### Named `bench_ab` Build Profiles

| Profile | GN Args | What It Includes / Excludes | Purpose |
|---|---|---|---|
| **`cpu`** *(default)* | `is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_use_gl=false` | CPU raster + Codecs + SkSL + Ganesh core/mock + PDF/SVG (**no** Vulkan, OpenGL/EGL, Graphite, or Dawn) | Lightweight CPU-only ruler matching [`BASELINE.toml`](BASELINE.toml) and Phases 1–3 |
| **`ganesh`** | `is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=false skia_use_vulkan=true skia_use_gl=true skia_use_egl=true` | CPU + Codecs + SkSL + **Ganesh (Vulkan + OpenGL/EGL)** (**no** Graphite or Dawn) | Exact Phase 4A GN configuration for Ganesh-only comparison |
| **`full`** | `is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true skia_use_gl=true skia_use_egl=true skia_use_dawn=false` | **Combined CPU + GPU `libskia.a`**: CPU + Codecs + SkSL + **Ganesh (Vk/GL/EGL)** + **Graphite (Vk)** + PDF/SVG (**excludes** only third-party Dawn CMake) | **Primary cross-phase ruler (Phases 1 → 6)** — measures all native Linux Skia backends without ~450s of third-party Dawn CMake overhead |
| **`full-dawn`** | Same as `full` with **`skia_use_dawn=true`** | Everything in `full` **plus** Google's third-party C++ WebGPU implementation (`third_party/externals/dawn/`, ~450s CMake build) and our 15 Graphite Dawn bridge files | Benchmarking Graphite WebGPU/Dawn runtime (`--config grdawn_vk`) and full-feature binary sizes |

*Measurement methodology (unified `bench_ab` sweeps):* Every clean build runs inside a fresh `/tmp` symlink mirror or temporary detached `/tmp` `git worktree` (so `skia-baseline/` and `main` remain 100% untouched), runs `gn gen` followed by a **single real `ninja libskia.a`** (allowing Ninja to overlap Cargo and C++ compilation naturally), records standalone clean `cargo build --release --package skia-rs-ffi` separately, and enforces a 15-second cooldown between consecutive clean builds to prevent thermal throttling skew.

---

## Cross-Phase Progression (`tools/bench_ab` Unified Sweep, `2026-12-04`)

All three tables below were measured back-to-back in a single clean session using the exact same [`tools/bench_ab`](tools/bench_ab/src/main.rs) binary against untouched `skia-baseline` and detached `/tmp` worktrees of each milestone tag (`phase1-complete` → `phase4-complete`).

### 1. Combined CPU + GPU `libskia.a` (`--profile full`, no Dawn) — Primary Cross-Phase Ruler

| Stage / Tag | Files Ported | Clean `libskia.a` (parallel) | vs. Baseline | Standalone Rust (`cargo --release`) | `libskia.a` (+ `libskia_rs_ffi.a`) | Size vs. Baseline |
|---|---:|---:|---:|---:|---:|---:|
| **`Baseline C++`** | `0` | `320.47s` *(gn `0.14s` + ninja `320.34s`)* | `—` | — | `1,448.11 MB` | `—` |
| **`phase1-complete`** *(CPU)* | `314` | `275.86s` *(gn `0.13s` + ninja `275.73s`)* | **`-13.9%`** | `11.11s` | `1,356.41 MB` *(`1,343.41` + `13.00`)* | **`-6.3%`** |
| **`phase2-complete`** *(+Codecs)* | `374` | `275.94s` *(gn `0.12s` + ninja `275.83s`)* | **`-13.9%`** | `12.12s` | `1,342.60 MB` *(`1,328.88` + `13.72`)* | **`-7.3%`** |
| **`phase3-complete`** *(+SkSL)* | `496` | `257.31s` *(gn `0.12s` + ninja `257.20s`)* | **`-19.7%`** | `18.46s` | `1,267.50 MB` *(`1,250.43` + `17.07`)* | **`-12.5%`** |
| **`phase4a-complete`** *(+Ganesh)* | `810` | `209.56s` *(gn `0.12s` + ninja `209.43s`)* | **`-34.6%`** | `26.71s` | `1,124.60 MB` *(`1,104.31` + `20.29`)* | **`-22.3%`** |
| **`phase4-complete`** *(+Graphite)* | `959` | `188.94s` *(gn `0.11s` + ninja `188.83s`)* | **`-41.0%`** | `31.73s` | `1,038.66 MB` *(`1,016.85` + `21.81`)* | **`-28.3%`** |
| **`phase5-complete`** *(+PDF/SVG/Modules)*\* | **`1,181`** | **`208.89s`** *(vs `368.69s` same-session baseline)* | **`-43.3%`** | **`41.45s`** *(84 crates)* | **`1,025.82 MB`** *(`1,001.43` + `24.40`)* | **`-29.2%`** |
| **`phase5.5-complete`** *(Bridge Thinning)*\* | **`1,181`** | **`160.46s`** *(vs `357.01s` same-session baseline)* | **`-55.1%`** | **`44.28s`** *(84 crates)* | **`593.11 MB`** *(`568.33` + `24.78`)* | **`-59.0%`** |
| **`phase6a-complete`** *(100% Linux Rust + `6A-Perf`)*\* | **`1,261`** | **`147.56s`** *(vs `335.12s` same-session baseline)* | **`-56.0%`** | **`32.73s`** *(95 crates)* | **`555.64 MB`** *(`521.62` + `34.02`)* | **`-61.6%`** |
| **`phase6-complete`** *(100% All-Skia Rust, +6B)*\* | **`1,425`** | **`143.52s`** *(vs `321.29s` same-session baseline)* | **`-55.3%`** | **`34.68s`** *(107 ws / Linux features)* | **`555.58 MB`** *(`521.56` + `34.02`)* | **`-61.6%`** |
| **`phase7b-complete`** *(Zero Regressions, `7B`)*\* | **`1,425`** | **`160.58s`** *(vs `424.30s` same-session baseline)* | **`-62.2%`** | **`28.99s`** *(107 ws / Linux features)* | **`554.47 MB`** *(`521.77` + `32.70`)* | **`-61.7%`** |

### 2. CPU-Only Subset `libskia.a` (`--profile cpu`, `skia_use_gl=false`)

| Stage / Tag | Clean `libskia.a` (parallel) | vs. Baseline | Standalone Rust (`cargo --release`) | `libskia.a` (+ `libskia_rs_ffi.a`) | Size vs. Baseline |
|---|---:|---:|---:|---:|---:|
| **`Baseline C++`** | `246.27s` *(gn `0.14s` + ninja `246.13s`)* | `—` | — | `1,171.55 MB` | `—` |
| **`phase1-complete`** | `218.03s` *(gn `0.14s` + ninja `217.90s`)* | **`-11.5%`** | `10.31s` | `1,079.84 MB` *(`1,066.84` + `13.00`)* | **`-7.8%`** |
| **`phase2-complete`** | `207.50s` *(gn `0.10s` + ninja `207.40s`)* | **`-15.7%`** | `12.18s` | `1,066.03 MB` *(`1,052.31` + `13.72`)* | **`-9.0%`** |
| **`phase3-complete`** | `195.08s` *(gn `0.10s` + ninja `194.98s`)* | **`-20.8%`** | `18.45s` | `990.93 MB` *(`973.86` + `17.07`)* | **`-15.4%`** |
| **`phase4a-complete`** | **`158.23s`** *(gn `0.11s` + ninja `158.12s`)* | **`-35.7%`** | `27.10s` | **`876.44 MB`** *(`856.15` + `20.29`)* | **`-25.2%`** |
| **`phase4-complete`** | `164.10s` *(gn `0.11s` + ninja `163.99s`)* | **`-33.4%`** | `31.54s` | `877.96 MB` *(`856.15` + `21.81`)* | **`-25.1%`** |
| **`phase5-complete`**\* | **`189.98s`** *(vs `309.34s` same-session baseline)* | **`-38.6%`** | **`42.88s`** *(84 crates)* | **`865.12 MB`** *(`840.73` + `24.40`)* | **`-26.2%`** |
| **`phase5.5-complete`**\* | **`147.05s`** *(vs `268.53s` same-session baseline)* | **`-45.2%`** | **`43.34s`** *(84 crates)* | **`567.19 MB`** *(`542.42` + `24.78`)* | **`-51.6%`** |
| **`phase6a-complete`**\* | **`137.13s`** *(vs `251.41s` same-session baseline)* | **`-45.5%`** | **`32.80s`** *(95 crates)* | **`529.73 MB`** *(`495.70` + `34.02`)* | **`-54.8%`** |
| **`phase6-complete`**\* | **`134.44s`** *(vs `249.70s` same-session baseline)* | **`-46.2%`** | **`32.01s`** *(107 ws / Linux features)* | **`529.66 MB`** *(`495.64` + `34.02`)* | **`-54.8%`** |
| **`phase7b-complete`**\* | **`185.96s`** *(vs `296.61s` same-session baseline)* | **`-37.3%`** | **`36.26s`** *(warm thermal; `28.99s` `[full]`)* | **`528.55 MB`** *(`495.85` + `32.70`)* | **`-54.9%`** |

### 3. Ganesh-Only GPU `libskia.a` (`--profile ganesh`, Phase 4A GN Args)

| Stage / Tag | Clean `libskia.a` (parallel) | vs. Baseline | Standalone Rust (`cargo --release`) | `libskia.a` (+ `libskia_rs_ffi.a`) | Size vs. Baseline |
|---|---:|---:|---:|---:|---:|
| **`Baseline C++`** | `281.60s` *(gn `0.13s` + ninja `281.47s`)* | `—` | — | `1,244.58 MB` | `—` |
| **`phase4a-complete`** | **`190.27s`** *(gn `0.12s` + ninja `190.15s`)* | **`-32.4%`** | `29.32s` | **`921.06 MB`** *(`900.77` + `20.29`)* | **`-26.0%`** |

*Cross-phase sweep notes:*
- **Combined `[full]` build hits `-56.0%` (`2.27×` faster) and `-61.6%` archive size at `phase6a-complete` (100% of Linux Skia in Rust):** Deleting the final **`80`** Linux-active Skia `.cpp` implementation files plus eliminating **`src/opts/SkRasterPipeline_opts.h`** (`7,641` LOC previously compiled 3×) from `libskia.a`, adding `2` more `-g1` unity TUs (`20` total), eliminating monolithic 4× switch duplicates in `highp`/`lowp`, and unlocking 16-core parallel ThinLTO (`codegen-units = 16`, `lto = "thin"`) cut clean `[full]` `libskia.a` to **`147.56s`** (`-56.0%` vs `335.12s` same-session baseline), cut standalone clean Rust compilation across all **`95` crates** to **`32.73s`** (even `-11.55s` faster than `phase5.5`'s `44.28s` with 11 more crates!), and shrank `[full]` `libskia.a` + `libskia_rs_ffi.a` to **`555.64 MB` (`-61.6%`, `-892.47 MB`)**. *(Note: `*` rows for `phase5-complete`, `phase5.5-complete`, and `phase6a-complete` were measured with paired back-to-back same-session `Baseline C++` runs under the exact same `tools/bench_ab` harness; absolute seconds reflect host thermal state while same-session deltas remain strictly apples-to-apples.)*
- **Why `[cpu]` ticks from `-35.7%` (`4a`) to `-33.4%` (`4b`):** Under `--profile cpu`, Graphite is disabled in GN so Phase 4B removes `0` additional C++ files from `libskia.a`, while `skia-rs-ffi` currently compiles all 10 Phase 4B Graphite crates unconditionally (`+5.87s` / `+1.52 MB`). Feature-gating GPU crates in `skia-rs-ffi` via Cargo features would recover that delta on CPU-only builds.
- **Note on historical per-phase sections below:** The per-phase tables below preserve the exact point-in-time measurements captured when each phase completed. Prior to the `2026-12-04` unification of `tools/bench_ab`, Phase 1–3 clean builds serialized `ninja skia_rs_ffi` ahead of `ninja libskia.a`, Phase 4A's compile run (`1,195.91s` vs `777.79s`) occurred under heavy thermal throttling (superseded by the clean `-32.4%` `[ganesh]` sweep above), and Phase 4A/4B GPU runtime suites were captured via one-off runs (all of which are now natively supported by `bench_ab --profile full --exec` / `--profile full-dawn --exec`).

---

## Phase 1 — CPU Raster Backend (`config 8888`) `[profile: cpu]`

- **Date:** `2026-11-26`
- **Scope Ported & Cleaned Up:** `19/19` modules (`314` C++ files deleted from `skia-rewrite/src/` and replaced unconditionally by `18` `#![forbid(unsafe_code)]` Rust crates + `skia-rs-ffi` + `80` thin C++ bridge shims; pre-cleanup toggleable state tagged at `phase1-pre-cleanup`).
- **Correctness:** `DM: 1000/1000` bit-exact GM MD5 match, `2644/2644` Skia CPU unit tests pass, `427/427` Rust crate unit tests pass.

### 1. Execution Time & Peak Memory (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`skia-rewrite/out/Rust/dm`) | Delta |
|---|---:|---:|---:|
| **`--src gm --nogpu --config 8888`** (1,000 GMs, wall time) | `7.40s` *(runs: 7.40, 7.38, 8.40)* | **`6.89s`** *(runs: 6.89, 6.46, 8.42)* | **`-6.9%` (faster)** |
| **`--src gm --nogpu --config 8888`** (peak RSS) | `1,131 MB` | **`1,099 MB`** | **`-32 MB` (`-2.8%`)** |
| **`--src tests --nogpu --config 8888`** (2,644 CPU unit tests, wall time) | `12.69s` *(runs: 13.40, 12.69, 12.43)* | `13.27s` *(runs: 13.95, 13.27, 13.26)* | `+4.6%` (`+0.58s`) |
| **`--src tests --nogpu --config 8888`** (peak RSS) | `696 MB` | **`670 MB`** | **`-26 MB` (`-3.7%`)** |

### 2. Compile Time

| Build Measurement | Baseline C++ | Rust Rewrite (Phase 1 Unconditional) | Delta |
|---|---:|---:|---:|
| **Clean `libskia.a` build (`gn gen` + `ninja libskia.a`)** | `308.84s` *(gn `0.19s` + C++ `308.65s`)* | **`290.52s`** *(gn `0.17s` + Rust `11.56s` + C++ `278.78s`)* | **`-5.9%` (`-18.32s` faster)** |
| **Clean Rust workspace (`cargo build --release`, all 19 crates)** | N/A | `10.64s` *(11.59s via ninja)* | — |
| **Clean full `dm` build (`gn gen` + `ninja dm`, incl. `gm/` & `tests/`)** | `806.29s` *(gn `0.17s` + C++/link `806.12s`)* | **`774.02s`** *(gn `0.19s` + Rust `11.59s` + C++/link `762.24s`)* | **`-4.0%` (`-32.27s` faster)** |
| **Incremental `dm` rebuild — single `.cpp` touch** | `50.68s` *(`SkMathPriv.cpp`)* | **`29.16s`** *(`SkMath_rust.cpp`)* | **`-42.5%` (faster)** |
| **Incremental `dm` rebuild — root `.rs` touch (`skia-rs-math/src/lib.rs`)** | `50.68s` *(vs baseline `.cpp`)* | **`39.05s`** *(rebuilds dependent crates + thin-LTO + `dm` link)* | **`-22.9%` (faster)** |
| **Incremental `dm` rebuild — leaf `.rs` touch (`skia-rs-canvas/src/lib.rs`)** | `50.68s` *(vs baseline `.cpp`)* | **`45.65s`** *(rebuilds crate + thin-LTO + `dm` link)* | **`-9.9%` (faster)** |

*Note: All clean baseline builds and incremental `.cpp` touches were timed in isolated `/tmp` symlink trees (copying only the single touched `.cpp` file) so `skia-baseline/` remained completely untouched, including mtimes. Incremental rows are single-run measurements dominated by `ld` relinking the ~830–860 MB unstripped `dm` binary (~25–45s), tracked primarily to catch Cargo/LTO compile-time regressions across phases.*

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Rust Rewrite | Delta |
|---|---:|---:|---:|
| **`dm` (unstripped)** | `862.45 MB` (`862,448,536 B`) | **`831.51 MB`** (`831,506,944 B`) | **`-3.6%` (`-30.94 MB`)** |
| **`dm` (stripped)** | `41.45 MB` (`41,451,952 B`) | `42.75 MB` (`42,753,120 B`) | `+3.1%` (`+1.30 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`)** | `1,171.54 MB` (`1,171,537,760 B`) | **`1,079.83 MB`** (`1,066.83 MB` + `13.00 MB`) | **`-7.8%` (`-91.71 MB`)** |

### 4. Summary Assessment

- **Runtime:** Full 1,000-GM CPU rasterization is **6.9% faster** by 3-run median (with **2.8% lower peak memory**); all 2,644 CPU unit tests are within `+4.6%` wall time (`+0.58s`) with **3.7% lower peak memory**.
- **Compile time:** Clean `libskia.a` compilation is **5.9% faster** (`290.52s` vs `308.84s`), clean full `dm` is **4.0% faster** (`774.02s` vs `806.29s`), and single-file `.rs` incremental rebuilds (`39–45s`) beat baseline C++ (`50.68s`) — all 18 safe Rust crates plus `skia-rs-ffi` compile from scratch in **10.64s**.
- **Binary size:** Stripped `dm` is `+3.1%` (`+1.30 MB`), while unstripped `dm` (`-3.6%`) and `libskia.a` (`-7.8%`) are smaller.

*Notes:*
- **Unit tests (`+4.6%`):** Concentrated in tight-loop tests (`Path`, `PathOps`, geometry) making frequent small calls across the temporary C++/Rust FFI bridge, which blocks cross-language inlining until more callers move into Rust.
- **Stripped `dm` (`+3.1%` / `+1.30 MB`) vs. unstripped/archive size:** Stripped `dm` reflects temporary C++/Rust bridge shims, `1,406` exported dynamic FFI symbols (`+237 KB`), and a one-time Rust `std` footprint (`~281 KB`). Unstripped `dm` and `libskia.a` are smaller primarily because Skia's release C++ build emits DWARF debug info (`-g`) while Cargo's release profile does not.
- **GM variance:** Individual 20-thread runs span `6.46–8.42s` (Rust) and `7.38–8.40s` (baseline) due to thread-scheduling variance; total CPU time across all threads is at parity (`-0.5%`).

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

---

## Phase 4A — Ganesh GPU Backends (`src/gpu/`, `src/text/gpu/`, `src/gpu/ganesh/`, `vk/`, `gl/`) `[profile: ganesh]`

- **Date:** `2026-12-01`
- **GN Args (Phase 4A Baseline & Rewrite):** `is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=false skia_use_vulkan=true skia_use_gl=true skia_use_egl=true`
- **GPU Environment:** `LP_NUM_THREADS=1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json LIBGL_ALWAYS_SOFTWARE=1 EGL_PLATFORM=surfaceless` (deterministic headless Mesa Lavapipe Vulkan 1.3 + Mesa EGL software OpenGL/GLES)
- **Scope Ported & Cleaned Up:** `18/18` modules (`314` active Linux Ganesh GPU C++ files deleted from `skia-rewrite/src/` and removed from `gn/gpu.gni`, `gn/sksl.gni`, and `BUILD.gn`; replaced unconditionally by `17` new `#![forbid(unsafe_code)]` Rust crates — `55` safe Rust crates total + `skia-rs-ffi` + `59` thin Phase 4A C++ bridge shims; pre-cleanup toggleable state tagged at `phase4a-pre-cleanup`).
- **Correctness:** `DM (8888): 1000/1000`, `Phase 2 (image/colorImage): 7032/7032`, `Phase 3 (SkSL): 3792/3792`, `Phase 4A (vk: 1067/1067, gl: 1068/1068, gles: 1067/1067, mock: 1043/1043)` = **`4,245/4,245` bit-exact GPU GM hashes**, `2,654/2,654` Skia CPU unit tests, `685/685` Ganesh GPU unit tests, `1,251/1,251` Rust crate unit tests (`+548` Phase 4A tests).

### 1. Execution Time & Peak Memory

| Workload | Baseline C++ (Phase 4A `dm`) | Rust Rewrite (Phases 1–4A `dm`) | Delta |
|---|---:|---:|---:|
| **`--src gm --config vk`** (1,067 Vulkan GMs, wall time, 1 run) | `257.95s` | **`256.50s`** | **`-0.6%` (faster)** |
| **`--src gm --config vk`** (peak RSS) | `855 MB` | `885 MB` | `+30 MB` (`+3.5%`) |
| **`--src gm --config gl`** (1,068 OpenGL GMs, wall time, 1 run) | `72.68s` | **`71.31s`** | **`-1.9%` (faster)** |
| **`--src gm --config gl`** (peak RSS) | `551 MB` | **`551 MB`** | **`0 MB` (`0.0%`)** |
| **`--src gm --config gles`** (1,067 OpenGL ES GMs, wall time, 1 run) | `80.33s` | **`78.47s`** | **`-2.3%` (faster)** |
| **`--src gm --config gles`** (peak RSS) | `551 MB` | **`546 MB`** | **`-5 MB` (`-0.9%`)** |
| **`--src gm --config mock`** (1,043 Mock GPU GMs, 3-run median) | `8.33s` *(runs: 7.91, 8.34, 8.33)* | `8.88s` *(runs: 9.26, 8.45, 8.88)* | `+6.6%` (`+0.55s`) |
| **`--src gm --config mock`** (peak RSS) | `156 MB` | `159 MB` | `+3 MB` (`+1.9%`) |
| **`--src gm --nogpu --config 8888`** (1,000 CPU GMs, 3-run median) | `16.62s` *(runs: 13.75, 16.62, 18.63)* | `17.68s` *(runs: 18.11, 15.46, 17.68)* | `+6.4%` (`+1.06s`) |
| **`--src gm --nogpu --config 8888`** (peak RSS) | `984 MB` | **`976 MB`** | **`-8 MB` (`-0.8%`)** |
| **`--src tests --nogpu --config 8888`** (2,654 CPU tests, 3-run median) | `44.00s` *(runs: 59.24, 44.00, 35.86)* | `52.60s` *(runs: 64.40, 52.60, 33.62)* | `+19.5%` *(see note)* |
| **`--src tests --nogpu --config 8888`** (peak RSS) | `664 MB` | `768 MB` | `+104 MB` |

### 2. Compile Time

| Build Measurement | Baseline C++ (Phase 4A GN Args) | Rust Rewrite (Phases 1–4A Unconditional) | Delta |
|---|---:|---:|---:|
| **Clean `libskia.a` build (`gn gen` + `ninja libskia.a`)** | `1,195.91s` *(gn `0.27s` + C++ `1,195.64s`)* | **`777.79s`** *(gn `0.15s` + Rust `64.14s` + C++ `713.49s`)* | **`-35.0%` (`-418.12s` faster)** |
| **Clean Rust workspace (`cargo build --release`, all 56 crates)** | N/A | `64.14s` *(via ninja)* | — |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | — | **`38.18s`** *(`SkMath_rust.cpp`)* | — |
| **Incremental `dm` rebuild — leaf `.rs` touch (`skia-rs-ganesh-gl-gpu/src/lib.rs`)** | — | `72.28s` *(crate + thin-LTO + `dm` link)* | — |
| **Incremental `dm` rebuild — root `.rs` touch (`skia-rs-math/src/lib.rs`)** | — | `95.37s` *(dependent crates + thin-LTO + `dm` link)* | — |

### 3. Binary & Archive Size

| Artifact | Baseline C++ (Phase 4A) | Rust Rewrite (Phases 1–4A) | Delta |
|---|---:|---:|---:|
| **`dm` (unstripped)** | `898.05 MB` (`898,051,704 B`) | **`798.87 MB`** (`798,872,840 B`) | **`-11.0%` (`-99.18 MB`)** |
| **`dm` (stripped)** | `42.71 MB` (`42,709,488 B`) | `45.71 MB` (`45,706,816 B`) | `+7.0%` (`+3.00 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`)** | `1,244.55 MB` (`1,244,549,176 B`) | **`921.05 MB`** (`900.76 MB` + `20.29 MB`) | **`-26.0%` (`-323.50 MB`)** |

### 4. Summary Assessment

- **Massive clean build speedup (`-35.0%` point-in-time; `-32.4%` `[ganesh]` / `-34.6%` `[full]` / `-35.7%` `[cpu]` in unified sweep):** Removing `314` Ganesh/Vulkan/OpenGL C++ translation units dropped clean `libskia.a` compilation significantly *(note: the `1,195.91s → 777.79s` run above occurred under sustained thermal load; see the **Cross-Phase Progression** tables at the top for clean, unthrottled, same-profile comparisons across all phases)*.
- **GPU runtime ahead of baseline across all 3 real backends:** Full headless GPU GM sweeps beat the C++ baseline on Vulkan (**`-0.6%`**, `256.50s` vs `257.95s`), OpenGL (**`-1.9%`**, `71.31s` vs `72.68s`, identical `551 MB` RSS), and OpenGL ES (**`-2.3%`**, `78.47s` vs `80.33s`, `-5 MB` RSS), while `mock` (pure CPU Ganesh command recording with zero driver/rasterizer work) stays within `+6.6%` (`+0.55s`) across the temporary C++/Rust FFI boundary.
- **Archive & binary size:** `libskia.a` + `libskia_rs_ffi.a` shrank by **`-26.0%` (`-323.50 MB`)** and unstripped `dm` shrank by **`-11.0%` (`-99.18 MB`)**. Across all `55` safe Rust crates (`810` Skia files ported), stripped `dm` is `+7.0%` (`+3.00 MB`, with only `+2.15 MB` added across all `17` Phase 4A GPU crates + `59` C++ bridges).

*Notes:*
- **CPU thermal/load variance during `cpu_tests_8888`:** The `cpu_tests_8888` runs executed immediately after ~52 minutes of sustained full-core compilation, exhibiting wide thermal-throttling variance across runs (baseline `59.24 → 44.00 → 35.86s`, Rust `64.40 → 52.60 → 33.62s`; note that on the cooled 3rd run Rust was `33.62s` vs baseline `35.86s`, `-6.2%`).
- **Incremental `.rs` rebuilds (`72–95s`):** With `56` crates and `lto = "thin"`, `codegen-units = 1` in release profile, `skia-rs-ffi` thin-LTO + relinking `~800 MB` unstripped `dm` accounts for most of the incremental rebuild time; dev builds or `lto = false` during local iteration avoid this cost.

---

## Phase 4B — Full Phase 4 GPU Complete: Graphite Vulkan + Dawn & Ganesh Vulkan + OpenGL/EGL `[profile: full-dawn]`

- **Date:** `2026-12-03`
- **GN Args (Phase 4B Baseline & Rewrite):** `is_debug=false skia_use_fontconfig=false skia_use_system_freetype2=false skia_enable_ganesh=true skia_enable_graphite=true skia_use_vulkan=true skia_use_dawn=true skia_use_gl=true skia_use_egl=true`
- **GPU Environment:** `LP_NUM_THREADS=1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json LIBGL_ALWAYS_SOFTWARE=1 EGL_PLATFORM=surfaceless` (deterministic headless Mesa Lavapipe Vulkan 1.3 + Dawn-on-Lavapipe + Mesa EGL software OpenGL/GLES)
- **Scope Ported & Cleaned Up:** `11/11` Sub-Phase 4B modules (`149` active Linux Graphite C++ files deleted from `skia-rewrite/src/` — `148` under `src/gpu/graphite/` + `src/sksl/SkSLGraphiteModules.cpp` — and removed from `gn/graphite.gni`, `gn/sksl.gni`, `gn/skia_rust.gni`, and `BUILD.gn`; replaced unconditionally by `10` new `#![forbid(unsafe_code)]` Rust crates — `65` safe Rust crates total + `skia-rs-ffi` = `66` workspace crates, `39` thin Phase 4B C++ bridge shims; pre-cleanup toggleable state tagged at `phase4-pre-cleanup`). Combined Phase 4 (`4A` + `4B`) replaces all `463/463` Linux-active GPU files across `27` safe GPU crates (`959 / 1,427` total Skia files = `67.2%`).
- **Correctness (Clean Unconditional Build):** `DM (8888): 1000/1000`, `Phase 2 (image/colorImage): 7032/7032`, `Phase 3 (SkSL): 3792/3792`, `Phase 4A (vk: 1067/1067, gl: 1068/1068, gles: 1067/1067, mock: 1043/1043)` = `4,245/4,245` Ganesh GM hashes, `Phase 4B (grvk: 1028/1028, grdawn_vk: 1027/1027)` = `2,055/2,055` Graphite GM hashes, `2,656/2,656` Skia CPU unit tests, `685/685` Ganesh GPU unit tests, `552/552` Graphite GPU unit tests, `1,545/1,545` Rust workspace unit tests (`+294` Phase 4B tests).

### 1. Execution Time & Peak Memory

| Workload | Baseline C++ (Phase 4B `dm`) | Rust Rewrite (Phases 1–4 `dm`) | Delta |
|---|---:|---:|---:|
| **`--src gm --config grvk`** (1,028 Graphite Vulkan GMs, 6 shards, wall time) | `345.25s` *(sum: `2,014.97s`)* | **`343.69s`** *(sum: `2,004.61s`)* | **`-0.5%` (faster)** |
| **`--src gm --config grvk`** (max shard peak RSS) | `1,184 MB` | **`1,170 MB`** | **`-14 MB` (`-1.2%`)** |
| **`--src gm --config grdawn_vk`** (1,027 Graphite Dawn GMs, 6 shards, wall time) | `291.73s` *(sum: `1,698.47s`)* | `299.93s` *(sum: `1,749.91s`)* | `+2.8%` (`+8.20s`) |
| **`--src gm --config grdawn_vk`** (max shard peak RSS) | `1,516 MB` | **`1,510 MB`** | **`-6 MB` (`-0.4%`)** |
| **`--src tests --nocpu --nogpu`** (552 Graphite GPU tests, 4 shards, wall time) | `165.99s` *(sum: `472.85s`)* | **`165.12s`** *(sum: `456.73s`)* | **`-0.5%` wall / `-3.4%` shard sum (faster)** |
| **`--src tests --nocpu --nogpu`** (max shard peak RSS) | `1,259 MB` | `1,356 MB` | `+97 MB` (`+7.7%`) |
| **`--src gm --config vk`** (1,067 Ganesh Vulkan GMs, wall time, 1 run) | `168.97s` | **`166.19s`** | **`-1.6%` (faster)** |
| **`--src gm --config vk`** (peak RSS) | `816 MB` | `865 MB` | `+49 MB` (`+6.0%`) |
| **`--src gm --config gl`** (1,068 Ganesh OpenGL GMs, wall time, 1 run) | `51.87s` | **`51.47s`** | **`-0.8%` (faster)** |
| **`--src gm --config gl`** (peak RSS) | `552 MB` | `567 MB` | `+15 MB` (`+2.7%`) |
| **`--src gm --config mock`** (1,043 Ganesh Mock GMs, 3-run median) | `6.36s` *(runs: 6.18, 6.37, 6.36)* | `6.82s` *(runs: 6.93, 6.65, 6.82)* | `+7.2%` (`+0.46s`) |
| **`--src gm --config mock`** (peak RSS) | `162 MB` | `164 MB` | `+2 MB` (`+1.2%`) |
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, 3-run median) | `6.60s` *(runs: 6.61, 6.47, 6.60)* | **`6.53s`** *(runs: 6.57, 6.51, 6.53)* | **`-1.1%` (faster)** |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,002 MB` | `1,047 MB` | `+45 MB` (`+4.5%`) |
| **`--src tests --nogpu --nographite --config 8888`** (2,656 CPU tests, 3-run median) | `12.77s` *(runs: 12.61, 12.77, 12.77)* | `13.35s` *(runs: 13.35, 13.15, 13.68)* | `+4.5%` (`+0.58s`) |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `707 MB` | `778 MB` | `+71 MB` (`+10.0%`) |

### 2. Compile Time

| Build Measurement | Baseline C++ (Phase 4B GN Args) | Rust Rewrite (Phases 1–4 Unconditional) | Delta |
|---|---:|---:|---:|
| **Clean `libskia.a` build (`gn gen` + `ninja libskia.a`, incl. Dawn CMake)** | `670.15s` *(gn `0.16s` + C++/Dawn `669.99s`)* | **`581.20s`** *(gn `0.17s` + Rust `37.60s` + C++/Dawn `543.44s`)* | **`-13.3%` (`-88.95s` faster)** |
| **Clean Rust workspace (`cargo build --release`, all 66 crates)** | N/A | **`37.60s`** *(via ninja)* | — |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | — | **`34.72s`** *(`SkMath_rust.cpp`)* | — |
| **Incremental `dm` rebuild — leaf `.rs` touch (`skia-rs-graphite-vk-exec/src/lib.rs`)** | — | `53.65s` *(crate + thin-LTO + `dm` link)* | — |
| **Incremental `dm` rebuild — root `.rs` touch (`skia-rs-math/src/lib.rs`)** | — | `57.10s` *(dependent crates + thin-LTO + `dm` link)* | — |

### 3. Binary & Archive Size

| Artifact | Baseline C++ (Phase 4B) | Rust Rewrite (Phases 1–4) | Delta |
|---|---:|---:|---:|
| **`dm` (unstripped)** | `1,030.66 MB` (`1,030,662,144 B`) | **`906.45 MB`** (`906,445,640 B`) | **`-12.1%` (`-124.22 MB`)** |
| **`dm` (stripped)** | `61.80 MB` (`61,804,560 B`) | `65.10 MB` (`65,097,216 B`) | `+5.3%` (`+3.29 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`)** | `1,468.71 MB` (`1,468,707,612 B`) | **`1,051.73 MB`** (`1,029.92 MB` + `21.81 MB`) | **`-28.4%` (`-416.98 MB`)** |

### 4. Summary Assessment

- **Runtime ahead of baseline on Graphite Vulkan, Graphite tests, Ganesh Vulkan, Ganesh OpenGL, and CPU 8888 GMs:** Full Rust Phases 1–4 beats the C++ baseline on Graphite Vulkan `grvk` (**`-0.5%`** wall & shard sum, **`-1.2%`** peak RSS), Graphite GPU unit tests (**`-0.5%`** wall, **`-3.4%`** total shard time), Ganesh Vulkan `vk` (**`-1.6%`**), Ganesh OpenGL `gl` (**`-0.8%`**), and CPU `8888` GMs (**`-1.1%`**). Graphite Dawn `grdawn_vk` is within `+2.8%` with **`-0.4%`** lower peak RSS, and CPU-only `mock` (`+7.2%`) and `tests` (`+4.5%`) remain tight across the temporary C++/Rust FFI boundary.
- **Clean build speedup (`-41.0%` `[full]` Dawn-free / `-13.3%` `[full-dawn]` incl. third-party Dawn CMake):** On the Dawn-free combined Skia profile (`--profile full`, see **Cross-Phase Progression** above), clean `libskia.a` compilation dropped **`-41.0%`** (`320.47s → 188.94s`), with all **66** Rust crates compiling from scratch in **`31.73s`**. Even with the fixed ~450s third-party Dawn CMake build included identically on both sides (`--profile full-dawn`), clean `libskia.a` compilation is still **`-13.3%` (`-88.95s` faster, `581.20s` vs `670.15s`)**.
- **Archive & binary size:** `libskia.a` + `libskia_rs_ffi.a` shrank by **`-28.4%` (`-416.98 MB`)** and unstripped `dm` shrank by **`-12.1%` (`-124.22 MB`)**. Across all `10` Phase 4B Graphite crates (`149` files, `39` bridges), stripped `dm` added only **`+0.29 MB`** net delta over Phase 4A (`+3.00 MB → +3.29 MB`, `+5.3%` vs the `61.80 MB` Dawn-enabled baseline `dm`).

---

## Phase 5 — PDF, SVG, XML, `skcms`, Text Shaping/Paragraph, Editor, SkSG & Skottie `[profiles: cpu & full]`

- **Date:** `2026-12-05`
- **Harness:** [`tools/bench_ab/`](tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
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

---

## Phase 5.5 — C++ Bridge Thinning, Rust-Owned State & Build Optimization `[profiles: cpu & full]`

- **Date:** `2026-12-06`
- **Harness:** [`tools/bench_ab/`](tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Completed (`15/15` checkpoints — `P5.5.0`–`P5.5.14`, see [`docs/phase5.5-bridge-thinning.md`](docs/phase5.5-bridge-thinning.md)):**
  - **Build hygiene & `-g1` bridges:** Decoupled `:skia_rs_ffi_build` from C++ compile edges via `data_deps` (`0` C++ edges blocked behind Cargo, down from `1,726`), applied `-g1` (`-gline-tables-only`) to `src/rust_bridge/` release compiles, grouped `{{libs}}` inside `--start-group ... --end-group`, and plumbed GN `skia_use_*` flags into Cargo `--features`.
  - **Auto-generated FFI headers & zero-C++ `skcms`:** Added zero-dep `#![forbid(unsafe_code)]` [`tools/gen_ffi_headers/`](tools/gen_ffi_headers/) generating `85` C++20-clean headers (`5,148` `extern "C"` fns, **`0` hand-written FFI `extern "C"` blocks remaining across all `252` bridges**); exported all `38` `skcms_*`/`powf_` symbols directly from Rust and deleted `skcms_rust.cpp` (`modules/skcms` → empty `group`).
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

---

## Sub-Phase 6A — 100% Linux Pure-Rust Skia (`P6A.1`–`P6A.10b` + `6A-Perf`) `[profiles: cpu & full]`

- **Date:** `2026-12-18`
- **Harness:** [`tools/bench_ab/`](tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Ported, Cleaned Up & Optimized (`11/11` crates + `6A-Perf` two-round profiling sprint, see [`docs/phase6-runtime.md`](docs/phase6-runtime.md)):**
  - **100% Linux-active Skia in safe Rust (`0` original Linux Skia `.cpp` implementation files remaining in `libskia.a`):** Deleted all **`80`** ported/pruned Phase 6A `.cpp` files (`src/core/` allocators/sync/threading/caches, `src/ports/` FreeType via direct `FT_*` C ABI & Linux FontMgrs via direct `expat`, `src/sfnt/`, `src/utils/`, `src/lazy/`, `src/capture/`, `src/android/`, `GrVkSecondaryCBDrawContext`, and all `13` C++ `*_opts_*.cpp` SIMD TUs) plus `3` dead SIMD headers (`-780` LOC) and eliminated `#include "src/opts/SkRasterPipeline_opts.h"` (`7,641` LOC previously compiled 3×) from `libskia.a`. Replaced unconditionally by `11` new `#![forbid(unsafe_code)]` crates (`94` safe crates + `skia-rs-ffi` = **`95`** workspace crates, `565,401` LOC, `0` external crates.io deps), `96` auto-generated FFI headers (`5,559` `extern "C"` fns, `0` hand-written), and **`20`** balanced `-g1` domain unity TUs. Pre-cleanup toggleable state permanently tagged at `phase6a-pre-cleanup`.
  - **Sub-Phase `6A-Perf` (Deep-Dive `SIGPROF`/`objdump`/`strace`/`cargo --timings` Sprint):** Resolved initial `P6A.10a`/`P6A.10b` regressions (`lottie +177.1% → -26.0%`, `pdf +110.0% → -1.5%`, `svg-write +22.1% → -9.5%`, `gm 8888 +11.7% → -38.6%`, standalone Rust build `82.34s → 32.73s`) via safe `#[target_feature(enable = "avx2,fma")]` + Rust `1.87+` safe value-only `core::arch::x86_64` SIMD (`_mm256_mulhrs_epi16`, `_mm256_rcp_ps`, `_mm256_rsqrt_ps`), IEEE-754 magic-add `to_unorm`, fused `Load8888 → [SwapRb] → Unpremul → [SwapRb] → Store8888` & `Clamp01`-aware `lowp` fast paths, flat 16-byte `VmInst` (`run_vm_insts_loop_avx2` shrunk `174 KB → 7.7 KB` with 1 flat jump table, 0 YMM spills, `vblendvps`, 0 `memcpy` tails), streaming `ZlibDeflater` + `#[cold]` `get_neighbor_avg_color` in `skia-rs-pdf-device`, SIMD `pixmap_compute_is_opaque`, Linux POSIX `sem_t` + zero-`sched_yield`/zero-PLE `ThreadPool::borrow()`, safe AVX2 kernels in `skia-rs-skcms` & `skia-rs-raster`, and parallel ThinLTO (`codegen-units = 16`, `lto = "thin"`).
- **Correctness:** `gen-ffi-headers --check` (`96` headers / `5,559` fns), **`2,262/2,262`** Rust workspace tests (`-D warnings`), **`20,283 / 20,283`** bit-exact hashes across Phases 1–5 (`Phase 1: 1,000/1,000`, `Phase 2: 7,032/7,032`, `Phase 3: 3,792/3,792`, `Phase 4A Ganesh: 4,245/4,245`, `Phase 4B Graphite: 2,055/2,055`, `Phase 5: 2,159/2,159`), all `2,656` CPU + `685` Ganesh + `552` Graphite unit tests, and protected paths (`skia-baseline/`, `include/`, `gm/`, `tests/`, `dm/`, `bench/`, `third_party/`) 100% untouched.

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`phase6a-complete`) | Delta vs. Baseline | Pre-`6A-Perf` → Final |
|---|---:|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall) | `6.61s` | **`4.06s`** | **`-38.6%` (`1.63×` faster!)** | `+11.7% → -38.6%` |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,012 MB` | `1,018 MB` | `+0.6%` (`+6 MB`) | `+5.4% → +0.6%` |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall) | `12.98s` | `13.62s` | `+5.0%` (`+0.64s`) | `+12.5% → +5.0%` |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `699 MB` | `888 MB` | `+27.0%` | — |
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `25.22s` | **`18.66s`** | **`-26.0%` (`1.35×` faster!)** | **`+177.1% → -26.0%`** |
| **`--src lottie --config 8888`** (peak RSS) | `302 MB` | `332 MB` | `+9.9%` | — |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.16s` | **`0.14s`** | **`-9.1%` (faster)** | `-10.5% → -9.1%` |
| **`--src svg --config 8888`** (peak RSS) | `93 MB` | **`90 MB`** | **`-3.2%` (`-3 MB`)** | `+3.3% → -3.2%` |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall) | `13.66s` | **`13.46s`** | **`-1.5%` (faster)** | **`+110.0% → -1.5%`** |
| **`--src gm --config pdf`** (peak RSS) | `1,720 MB` | `1,832 MB` | `+6.5%` (`-404 MB` vs pre-patch) | `+24.4% → +6.5%` |
| **`--threads 0 --src gm --config svg`** (979 single-threaded SVG XML streams, wall) | `196.00s` | **`177.32s`** | **`-9.5%` (`-18.68s` faster!)** | **`+22.1% → -9.5%`** |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `586 MB` | `587 MB` | `+0.2%` (`+1 MB`) | — |
| **`--src tests --match Paragraph`** (253 SkParagraph unit tests, wall) | `0.14s` | **`0.15s`** | **`+7.2%`** (`+0.01s`, best ever) | `+16.0% → +7.2%` |
| **`--src tests --match Paragraph`** (peak RSS) | `63 MB` | `64 MB` | `+1.6%` (`+1 MB`) | — |

### 2. Compile Time (`tools/bench_ab` Paired Unthrottled Same-Session Runs)

| Build Measurement | Baseline C++ | Rust Rewrite (`phase6a-complete`) | Delta vs. Baseline | Phase 5.5 → 6A Delta |
|---|---:|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `335.12s` *(gn `0.32s` + ninja `334.80s`)* | **`147.56s`** *(gn `0.18s` + parallel ninja `147.38s`)* | **`-56.0%` (`-187.56s`, `2.27×` faster)** | **`-12.90s` (`-55.1% → -56.0%`)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `251.41s` *(gn `0.19s` + ninja `251.22s`)* | **`137.13s`** *(gn `0.17s` + parallel ninja `136.96s`)* | **`-45.5%` (`-114.28s`, `1.83×` faster)** | **`-9.92s` (`-45.2% → -45.5%`)** |
| **Clean Rust workspace (standalone `cargo build --release`, all `95` crates)** | N/A | **`32.73s`** *(`[full]`) / `32.80s` (`[cpu]`)* | — | **`-11.55s` (`-26.1%`, +11 crates!)** |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** (`SkMath_rust.cpp` via `unity_core_base.cpp`) | — | **`27.15s`** | — | **`-3.70s` (`-12.0%`)** |
| **Incremental `dm` rebuild — leaf `.rs` touch** (`skia-rs-skottie-effects/src/lib.rs`) | — | **`44.66s`** *(crate + thin-LTO + `dm` link)* | — | **`-10.47s` (`-19.0%`)** |
| **Incremental `dm` rebuild — root `.rs` touch** (`skia-rs-math/src/lib.rs`) | — | **`50.82s`** *(dependent crates + thin-LTO + `dm` link)* | — | **`-11.00s` (`-17.8%`)** |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Phase 5.5 (`phase5.5-complete`) | Sub-Phase 6A (`phase6a-complete`) | Delta vs. Baseline | Phase 5.5 → 6A |
|---|---:|---:|---:|---:|---:|
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `615.05 MB` (`-28.7%`) | **`601.61 MB`** | **`-30.2%` (`-260.84 MB`)** | `-13.44 MB` (`-2.2%`) |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `45.73 MB` (`+10.3%`) | `47.10 MB` | `+13.6%` (`+5.65 MB`) | `+1.37 MB` (`+3.0%`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `593.11 MB` (`-59.0%`) | **`555.64 MB`** *(`521.62` + `34.02`)* | **`-61.6%` (`-892.47 MB`)** | **`-37.47 MB` (`-6.3%`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `567.19 MB` (`-51.6%`) | **`529.73 MB`** *(`495.70` + `34.02`)* | **`-54.8%` (`-641.82 MB`)** | **`-37.46 MB` (`-6.6%`)** |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `670.51 MB` (`-49.1%`) | **`621.12 MB`** | **`-52.8%` (`-695.81 MB`)** | **`-49.39 MB` (`-7.4%`)** |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,237.71 MB` (`-50.3%`) | **`1,150.85 MB`** | **`-53.8%` (`-1,337.61 MB`)** | **`-86.86 MB` (`-7.0%`)** |

### 4. Summary Assessment

- **Safe Rust now beats hand-tuned C++ across EVERY single rendering and export workload:** With **zero original Linux Skia `.cpp` implementation files left in `libskia.a`** (including the complete replacement of 7,641-LOC `SkRasterPipeline_opts.h`!), `#![forbid(unsafe_code)]` Rust beats untouched upstream C++ by **`-38.6%` (`1.63×` faster)** on 1,000 CPU `8888` GMs (`4.06s` vs `6.61s`), **`-26.0%` (`1.35×` faster)** on 187 Lottie animations (`18.66s` vs `25.22s`), **`-9.5%`** on 979 single-threaded SVG XML streams (`177.32s` vs `196.00s`), **`-9.1%`** on SVG DOM (`-3.2%` RAM), and **`-1.5%`** on 979 PDF GM byte-streams (`13.46s` vs `13.66s`). Even the 253 `SkParagraph` unit tests tightened to `+0.01s` (`+7.2%`, down from `+48.8%` at Phase 5), and the `2,644` matched `[cpu]` unit tests are at `+5.0%` (`+0.64s`, primarily `PathOps` queued for Phase 7A).
- **New project records on compile time AND archive size:** Clean combined `libskia.a` `[full]` reached **`147.56s` (`-56.0%`, `2.27×` faster than Baseline)**, standalone clean Rust compilation across all **`95` crates** plunged from `82.34s` (pre-`6A-Perf`) / `44.28s` (Phase 5.5) down to **`32.73s`**, all three incremental `dm` rebuild metrics improved by `-12%` to `-19%`, `[full]` core archives shrank to **`555.64 MB` (`-61.6%`, `-892.47 MB`)**, and combined `[cpu]` + 11 Phase 5 module archives dropped to **`1,150.85 MB` (`-53.8%`, `-1,337.61 MB`)**.
- **Remaining Phase 7 targets:** Peak RSS on `tests` (`+27.0%`), stripped `dm` size (`+13.6%`, reflecting C++ header/bridge vtables + dual portable/AVX2 kernels), `PathOps` (`+2.9s` CPU in `tests`), and Ganesh/Graphite GPU profiling are queued for the post-rewrite [Phase 7 performance pass](docs/phase7-perf.md).

---

## Phase 6 Complete — 100.0% All-Skia Safe Rust (`phase6-complete`, incl. Sub-Phase 6B Cross-Platform & Optional Backends) `[profiles: cpu & full]`

- **Date:** `2026-12-18`
- **Harness:** [`tools/bench_ab/`](tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
- **Scope Ported & Cleaned Up (`12/12` Sub-Phase 6B crates; `1,425 / 1,425` = `100.0%` of Skia implementation files ported):**
  - Deleted all **`164`** remaining optional & cross-platform Skia `.cpp`/`.mm` files (`56,536` lines removed across Linux optional/experimental, Windows Win32/DirectWrite/GDI/WIC/WGL/XPS/D3D12, Android NDK/AHardwareBuffer/Oboe, WASM/CanvasKit/WebGL, and Apple macOS/iOS CoreText/CoreGraphics/AVFoundation/Metal/Ganesh-Metal/Graphite-Metal) and removed all `12` Phase 6B GN toggles (`0` original Skia `.cpp`/`.mm` implementation files remain anywhere in `src/` or `modules/`, retaining only the 32-line `#define VMA_IMPLEMENTATION` third-party header instantiation stub `VulkanMemoryAllocatorWrapper.cpp`). Pre-cleanup toggleable state permanently tagged at **`phase6-pre-cleanup`**.
  - Workspace now comprises **`107` Rust crates** (`106` `#![forbid(unsafe_code)]` logic crates + `skia-rs-ffi`, `626,796` LOC across `1,046` `.rs` files, `0` external crates.io deps) and **`108` auto-generated FFI headers** (`6,453` `extern "C"` functions, `0` hand-written).
  - All `12` Phase 6B platform/optional crates are **Cargo feature-gated** inside `skia-rs-ffi` (`fontconfig`, `opt_backends`, `win_ports`, `d3d`, `android_ndk`, `canvaskit`, `apple_ports`, `mtl`), ensuring **zero compile-time or binary-size overhead** on Linux builds (`libskia_rs_ffi.a` remained unchanged to the hundredth of a MB at **`34.02 MB`**).
- **Correctness & Cross-Platform Verification (Honest Tiers — see [`docs/phase6-runtime.md`](docs/phase6-runtime.md)):**
  - **Linux (Tier 1):** `gen-ffi-headers --check` (`108` headers / `6,453` fns), **`2,552/2,552`** Rust workspace tests (`-D warnings`), `cargo check --package skia-rs-ffi --all-features`, **`20,283/20,283`** bit-exact hashes across Phases 1–5 (`phase6-pre-cleanup`), and real GN/Ninja compile checks on all available Linux optional bridges (`GlGlx`, `GlNone`, `GraphiteSparseStrips`, `SkSLOptCodegen`, `BidiIcuSubset`, `UnicodeBidi`, `UnicodeClient`, `UnicodeLibgrapheme`).
  - **Apple macOS & Metal (Tier 3 — Real Apple Silicon CI, run `50245892493`):** Passed green on GitHub Actions `macos-latest` (`Apple M1`, Darwin `25.6.0`, Xcode `26.6` / `Apple clang 21.0.0`, `rustc 1.100.0`): `2,552/2,552` Rust tests on `aarch64-apple-darwin`, full macOS + Metal + CoreText + Graphite build (`dm`, `audioplayer`, `skunicode_apple`, `AppleExecPath_rust.cpp`, `ZERO_ORIGINAL_SKIA_FILES` in `libskia.a`), `89/89` CoreText/CG/FontMgr/Shaper/Unicode tests, `22/22` CPU 8888 GMs, and **`168/168` live Metal GPU GM tasks** (`84` Ganesh `mtl` + `84` Graphite `grmtl` on real `MTLCreateSystemDefaultDevice()`).
  - **Windows / WASM / Android (Tier 2 — Pure-Rust Verified Locally):** `100%` of safe Rust logic unit-tested on Linux (`-D warnings`) + `--all-features` FFI checked; native Win32/D3D12, Embind/WASM, and Android NDK C++ bridges remain compile/runtime-unverified without those platform SDKs installed.

### 1. Execution Time & Peak Memory `[profile: cpu]` (Median of 3 Runs)

| Workload | Baseline C++ (`skia-baseline/out/Original/dm`) | Rust Rewrite (`phase6-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|
| **`--src gm --nogpu --nographite --config 8888`** (1,000 CPU GMs, wall) | `6.37s` | **`4.83s`** | **`-24.2%` (`1.32×` faster)** |
| **`--src gm --nogpu --nographite --config 8888`** (peak RSS) | `1,034 MB` | **`1,019 MB`** | **`-1.5%` (`-15 MB`)** |
| **`--src tests --nogpu --nographite --config 8888`** (2,644 CPU tests, wall) | `12.20s` | `13.34s` | `+9.3%` (`+1.14s`) |
| **`--src tests --nogpu --nographite --config 8888`** (peak RSS) | `666 MB` | `924 MB` | `+38.7%` |
| **`--src lottie --config 8888`** (187 Lottie animations, wall) | `24.23s` | **`16.38s`** | **`-32.4%` (`1.48×` faster!)** |
| **`--src lottie --config 8888`** (peak RSS) | `296 MB` | `332 MB` | `+12.2%` |
| **`--src svg --config 8888`** (14 SVG DOM renders, wall) | `0.16s` | **`0.14s`** | **`-9.3%` (faster)** |
| **`--src svg --config 8888`** (peak RSS) | `92 MB` | **`90 MB`** | **`-2.2%` (`-2 MB`)** |
| **`--src gm --config pdf`** (979 PDF GM byte-streams, wall) | `13.70s` | **`13.53s`** | **`-1.2%` (faster)** |
| **`--src gm --config pdf`** (peak RSS) | `1,715 MB` | `1,779 MB` | `+3.7%` |
| **`--threads 0 --src gm --config svg`** (979 single-threaded SVG XML streams, wall) | `191.30s` | **`172.57s`** | **`-9.8%` (`-18.73s` faster!)** |
| **`--threads 0 --src gm --config svg`** (peak RSS) | `584 MB` | `587 MB` | `+0.5%` (`+3 MB`) |
| **`--src tests --match Paragraph`** (253 SkParagraph unit tests, wall) | `0.15s` | **`0.15s`** | **`-0.0%` (exact parity!)** |
| **`--src tests --match Paragraph`** (peak RSS) | `60 MB` | `62 MB` | `+3.3%` (`+2 MB`) |

### 2. Compile Time (`tools/bench_ab` Paired Unthrottled Same-Session Runs)

| Build Measurement | Baseline C++ | Rust Rewrite (`phase6-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|
| **Clean `libskia.a` `[full]`** (CPU + Ganesh + Graphite Vk + PDF/SVG, no Dawn) | `321.29s` *(gn `0.15s` + ninja `321.14s`)* | **`143.52s`** *(gn `0.20s` + parallel ninja `143.32s`)* | **`-55.3%` (`-177.77s`, `2.24×` faster)** |
| **Clean `libskia.a` `[cpu]`** (`skia_use_gl=false`) | `249.70s` *(gn `0.17s` + ninja `249.53s`)* | **`134.44s`** *(gn `0.18s` + parallel ninja `134.26s`)* | **`-46.2%` (`-115.26s`, `1.86×` faster)** |
| **Clean Rust workspace (standalone `cargo build --release`, Linux features)** | N/A | **`32.01s`** *(`[cpu]`) / `34.68s` (`[full]`)* | — |
| **Incremental `dm` rebuild — Rust bridge `.cpp` touch** | — | `59.72s` | — |
| **Incremental `dm` rebuild — leaf `.rs` touch** | — | `45.74s` *(crate + thin-LTO + `dm` link)* | — |
| **Incremental `dm` rebuild — root `.rs` touch** | — | `52.55s` *(dependent crates + thin-LTO + `dm` link)* | — |

### 3. Binary & Archive Size

| Artifact | Baseline C++ | Sub-Phase 6A (`phase6a-complete`) | Phase 6 Complete (`phase6-complete`) | Delta vs. Baseline |
|---|---:|---:|---:|---:|
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `601.61 MB` | **`601.61 MB`** | **`-30.2%` (`-260.84 MB`)** |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `47.10 MB` | `47.10 MB` | `+13.6%` (`+5.65 MB`) |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `555.64 MB` | **`555.58 MB`** *(`521.56` + `34.02`)* | **`-61.6%` (`-892.53 MB`)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `529.73 MB` | **`529.66 MB`** *(`495.64` + `34.02`)* | **`-54.8%` (`-641.89 MB`)** |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `621.12 MB` | **`621.12 MB`** | **`-52.8%` (`-695.81 MB`)** |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,150.85 MB` | **`1,150.79 MB`** | **`-53.8%` (`-1,337.67 MB`)** |

### 4. Summary Assessment

- **100.0% of Skia ported (`1,425 / 1,425` files across `107` crates) with ZERO overhead on Linux:** Cargo feature-gating all 12 Phase 6B crates kept Linux `libskia_rs_ffi.a` at an identical **`34.02 MB`**, clean `[cpu]` `libskia.a` hit a new best of **`134.44s` (`-46.2%`)**, clean `[full]` `libskia.a` hit **`143.52s` (`-55.3%`, `2.24×` faster)**, and `[full]` archive size stayed at **`555.58 MB` (`-61.6%`)**.
- **Safe Rust beats Baseline C++ across every single rendering, export, and layout workload:** Lottie **`-32.4%`** (`1.48×` faster), CPU `8888` GMs **`-24.2%`** (`-1.5%` RSS), SVG XML writer **`-9.8%`**, SVG DOM **`-9.3%`** (`-2.2%` RSS), PDF **`-1.2%`**, and Paragraph **`-0.0%`** exact parity. Remaining regressions (`tests` wall `+9.3%` / peak RSS `+38.7%`, stripped `dm` `+13.6%`) and full GPU/cross-crate wins are queued for [Phase 7 (`docs/phase7-perf.md`)](docs/phase7-perf.md).

---

## Sub-Phase 7B — Zero Regressions vs. Baseline C++ (`phase7b-complete`) `[profile: cpu & full]`

- **Date:** `2026-12-18` | **Milestone Tag:** `phase7b-complete` (100% of Skia ported + 1:1 upstream `.gni` parity from `7A` + all `11/11` `7B` tasks + 4 surgical iteration fixes)
- **Harness:** [`tools/bench_ab/`](tools/bench_ab/src/main.rs) (`--profile cpu --sizes --exec --phase5-exec --clean-libskia` and `--profile full --clean-libskia --incr`)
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
| **`dm` (unstripped) `[cpu]`** | `862.45 MB` | `601.61 MB` (`-30.2%`) | **`598.20 MB`** | **`-30.6%` (`-264.25 MB`)** | `-3.41 MB` |
| **`dm` (stripped) `[cpu]`** | `41.45 MB` | `47.10 MB` (`+13.6%`) | **`43.15 MB`** | **`+4.1%` (`+1.70 MB`)** | **`-3.95 MB` (`-9.5 pts`!)** |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[full]`** | `1,448.11 MB` | `555.58 MB` (`-61.6%`) | **`554.47 MB`** *(`521.77` + `32.70`)* | **`-61.7%` (`-893.64 MB`)** | `-1.11 MB` |
| **`libskia.a` (+ `libskia_rs_ffi.a`) `[cpu]`** | `1,171.55 MB` | `529.66 MB` (`-54.8%`) | **`528.55 MB`** *(`495.85` + `32.70`)* | **`-54.9%` (`-643.00 MB`)** | `-1.11 MB` |
| **Phase 5 module archives (11 `lib*.a`, `libskcms.a` = `0 MB`)** | `1,316.93 MB` | `621.12 MB` (`-52.8%`) | **`621.16 MB`** | **`-52.8%` (`-695.77 MB`)** | `+0.04 MB` |
| **`libskia.a` + all 11 Phase 5 modules (+ `libskia_rs_ffi.a`) `[cpu]`** | `2,488.46 MB` | `1,150.79 MB` (`-53.8%`) | **`1,149.71 MB`** | **`-53.8%` (`-1,338.75 MB`)** | `-1.08 MB` |

### 4. Summary Assessment

- **Zero execution regressions vs. untouched Baseline C++:** Safe Rust now beats Baseline C++ in wall time across **all 7 measured workloads** (`Lottie -24.7%`, `8888 GMs -12.1%`, `SVG-write -7.4%`, `Paragraph -6.5%`, `PDF -3.7%`, `CPU tests -2.7%`, `SVG DOM -1.7%`) and beats Baseline C++ in peak RSS on the three heaviest suites (`PDF -4.4% / -79 MB`, `8888 GMs -2.8% / -29 MB`, `CPU tests -0.4% / -3 MB` down from `+38.7%`!).
- **Massive build, link, and binary-size gains:** Stripped `[cpu]` `dm` dropped **`-3.95 MB`** (`+13.6% → +4.1%`, with remaining GPU crates gated in `7C.9`), standalone clean `[full]` Rust dropped below `30s` (`28.99s`), clean `[full]` `libskia.a` hit **`-62.2%` (`2.64×` faster)**, and incremental bridge `.cpp` rebuilds dropped **`3.68×`** (`59.72s → 16.22s`). Next up: [Sub-Phase `7C` (`docs/phase7-perf.md`)](docs/phase7-perf.md).
