# Phase 4 Benchmarks (Ganesh 4A & Graphite 4B GPU)

> Current final-state benchmarks: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Phase plan: **[`phase4-gpu.md`](phase4-gpu.md)**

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
