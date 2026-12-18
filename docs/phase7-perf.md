# Phase 7: Embedder Parity & Visual Demo (`7A`), Regressions (`7B`), Ambitious Wins (`7C`) & Optional Chromium Demo (`7D`)

> [!NOTE]
> **Sub-Phase `7A` is Complete (`phase7a-complete`)** — upstream `gn/*.gni` & `modules/*/*.gni` embedder parity is verified with zero input drift and Skia's interactive `viewer` GUI demo was built and visually confirmed live on WSLg; Sub-Phases `7B` and `7C` remain rough drafts whose exact module targets and wave DAGs will be finalized from fresh full-stack `SIGPROF` / `objdump` / `strace` / GPU telemetry; Sub-Phase `7D` (full Chromium browser integration) is **optional** and deferred to the end (requires ~120+ GB free disk or a secondary build host).

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Upstream sync proposition: **[`docs/upstream-rolls.md`](upstream-rolls.md)**
>
> **Status:** `7A` Complete (`3/3` tasks, `phase7a-complete`) | `7B` & `7C` Draft | `7D` Optional (`1/4` sub-phases complete)

---

## Motivation & Guardrails

With **`phase6-complete` (`1,425 / 1,425` = `100.0%` of Skia in safe Rust)** shipped and already outperforming untouched upstream C++ across every rendering and export benchmark (`-32.4%` Lottie, `-24.2%` CPU `8888` GMs, `-9.8%` SVG-write, `-9.3%` SVG DOM, `-1.2%` PDF, `-55.3%` clean `[full]` build), Phase 7 breaks cleanly into four stages:

1. **Sub-Phase `7A` — Upstream `.gni` Embedder Parity & Live Skia `viewer` Visual Demo:** Restore 1:1 upstream `gn/*.gni` & `modules/*/*.gni` source-list parity so external embedders (Chromium, Flutter, Android) automatically pick up all thin Rust bridges via their existing `import(...)` lines, then build & launch Skia's interactive **`viewer`** GUI app on WSLg (`WAYLAND_DISPLAY=wayland-0`, `< 1 GB` disk) to visually confirm interactive CPU / Vulkan / OpenGL / Graphite rendering live on screen.
2. **Sub-Phase `7B` — Eliminate Every Remaining Regression:** Zero workloads behind untouched Baseline C++ (CPU `tests` wall/RSS, stripped `dm` size, Ganesh/Graphite GPU driver overhead).
3. **Sub-Phase `7C` — Ambitious "Anything Is Possible" Rust-Native Wins:** Push way past C++ parity across `SkRasterPipeline`, workspace-wide safe SIMD, zero-copy streaming, and CPU-vs-GPU Cargo feature gating.
4. **Sub-Phase `7D` *(Optional)* — Live Chromium Browser Integration Demo:** Programmatically map our pinned Skia SHA (`67badb8884`) to the exact Chromium revision, apply a minimal `//skia/BUILD.gn` patch to link `libskia_rs_ffi.a`, and run `content_shell` / `chrome` on a host/drive with ≥120 GB free disk.

**Non-Negotiable Guardrails:**
1. **100% bit-exact parity (`20,283/20,283+` MD5 hashes & all upstream Skia tests):** Never use fast-math/algebraic shortcuts that change rounding, NaN handling, or pixel/PDF/SVG/SkSL output.
2. **Safe Rust & zero external crates.io deps:** All logic crates stay `#![forbid(unsafe_code)]`; `unsafe` remains strictly inside `skia-rs-ffi` (safe `#[target_feature]` + safe value-only `core::arch` SIMD intrinsics in Rust `1.87+` are encouraged inside logic crates!).
3. **Low/medium upstream-drift discipline:** Keep 1:1 module and `.gni` boundaries with upstream Skia so future [upstream rolls](upstream-rolls.md) and embedder integrations remain straightforward.
4. **Protected paths & clean repo:** `skia-baseline/` and `skia-rewrite/{include,gm,tests,dm,bench,resources/sksl,third_party}` stay 100% untouched.
5. **Honest measurement:** Every performance claim is verified via unified [`tools/bench_ab/`](../tools/bench_ab/) A/B runs against untouched `skia-baseline/`.

---

## High-Level Four-Part Structure

```mermaid
flowchart TD
    P6["phase6-complete (100% Skia Ported, 107 Crates)"] --> P7A_1

    %% Sub-Phase 7A: Upstream .gni Embedder Parity & Skia Viewer Visual Demo
    P7A_1["7A.1 Move all rust_bridge entries into upstream gn/*.gni & modules/*/*.gni"] --> P7A_2["7A.2 Verify exact libskia.a input parity + gen-ffi-headers + Rust tests"]
    P7A_2 --> P7A_3["7A.3 Build & Run Interactive Skia viewer GUI on WSLg (CPU/Vk/GL/Graphite)"]
    P7A_3 --> P7A_GATE["Checkpoint 7A Gate -> phase7a-complete"]

    %% Sub-Phase 7B: Eliminate All Remaining Regressions
    P7A_GATE --> P7_PROF["P7B.0 Full-Codebase Telemetry Sweep (SIGPROF + objdump + strace + GPU)"]
    P7_PROF --> P7B_1["7B.1 PathOps & Geometry Hotspots (eval_cubic_at, coincidence, intersections)"]
    P7_PROF --> P7B_2["7B.2 Bitmap, Swizzler & Scan Rasterizer AVX2 (hq_downsample, pixmap, codecs)"]
    P7_PROF --> P7B_3["7B.3 Text, Paragraph & Shaper Remaining Bridge Overhead"]
    P7_PROF --> P7B_4["7B.4 Ganesh & Graphite GPU Profiling & Hotpath Fixes"]
    P7_PROF --> P7B_5["7B.5 Peak RSS, Stripped Binary Size & Allocator Audit"]

    P7B_1 --> P7B_GATE["Checkpoint 7B Gate (Zero Workloads Behind Baseline C++ -> phase7b-complete)"]
    P7B_2 --> P7B_GATE
    P7B_3 --> P7B_GATE
    P7B_4 --> P7B_GATE
    P7B_5 --> P7B_GATE

    %% Sub-Phase 7C: Ambitious "Anything Is Possible" Rust-Native Wins
    P7B_GATE --> P7C_1["7C.1 Pre-Compiled SkRasterPipeline Handles & Strip-Mined / Superinstruction SIMD"]
    P7B_GATE --> P7C_2["7C.2 Workspace-Wide Safe AVX2/FMA/AVX-512/NEON Dispatch (Effects, Filters, SkSL, Codecs)"]
    P7B_GATE --> P7C_3["7C.3 Zero-Copy Streaming, Scratch Pools & PGO/ThinLTO Experiments"]
    P7B_GATE --> P7C_4["7C.4 Build-Time Push (Cargo Feature-Gating CPU vs GPU Crates & Linker Tuning)"]

    P7C_1 --> P7C_GATE["Checkpoint 7C Gate (20,283+ hashes + BENCHMARKS.md) -> phase7-complete"]
    P7C_2 --> P7C_GATE
    P7C_3 --> P7C_GATE
    P7C_4 --> P7C_GATE

    %% Sub-Phase 7D (Optional): Chromium Browser Integration Demo
    P7C_GATE -. "Optional (>=120 GB free disk)" .-> P7D["7D Optional: Programmatic Skia->Chromium Mapper, //skia/BUILD.gn Patch & Browser Demo"]
```

---

## Sub-Phase 7A — Upstream `.gni` Embedder Parity & Live Skia `viewer` Visual Demo *(Complete — `phase7a-complete`)*

| # | Task | Key Files / Deliverables | Details & Verification | Status |
|---|---|---|---|---|
| **P7A.1** | **Upstream `.gni` Embedder Parity** | `skia-rewrite/gn/{core,codec,effects,gpu,graphite,pathops,pdf,ports,sksl,svg,utils,xml,xps}.gni` (13 root `.gni` files), `skia-rewrite/modules/{bentleyottmann,jsonreader,skottie,skparagraph,skresources,sksg,skshaper,skunicode,svg}/*.gni` (9 module `.gni` files), `skia-rewrite/BUILD.gn`, `skia-rewrite/modules/*/BUILD.gn` | Moved every `src/rust_bridge/...` (including `unity/*.cpp` and platform `.cpp`/`.mm` bridges) out of standalone `BUILD.gn` / `modules/*/BUILD.gn` back into the exact upstream `.gni` source lists (`skia_core_sources`, `skia_effects_sources`, `skia_sksl_core_sources`, `skia_codec_shared`, `skia_shared_gpu_sources`, `skia_ganesh_private`, `skia_gpu_gl_private`, `skia_gpu_vk_private`, `skia_ganesh_d3d_private`, `skia_gpu_metal_private`, `skia_graphite_sources`, `skia_pdf_sources`, `skia_ports_*`, etc.) so any external embedder importing `gn/*.gni` or `modules/*/*.gni` automatically receives the exact Rust bridge set with zero manual file lists. Kept `SkTypeface_rust.cpp` Apple-safe (`if (is_mac \|\| is_ios)` in `gn/core.gni`) to avoid `MacTypes.h` `struct Rect` collision. | **Done** |
| **P7A.2** | **Verify Zero-Drift Build & Input Parity** | `skia-rewrite/out/Rust/` | Diffed `ninja -C out/Rust -t inputs libskia.a` before vs. after `P7A.1`: **zero lost or extra translation units** (`0` original Skia `.cpp`/`.mm` files remaining), and `fontmgr_custom` + `typeface_freetype` now also inherit the `-g1` `__rust_bridge` split automatically. Rebuilt `dm`, `skottie_tool`, `svg_tool`, `modules/audioplayer:audioplayer`, passed `gen-ffi-headers --check` (`108` headers / `6,453` FFI fns), `RUSTFLAGS="-D warnings" cargo test --workspace` (`2,552/2,552`), `verify-dm` (`3,743` tasks: `2,656` unit tests + `1,000/1,000` bit-exact `8888` GMs), and headless `dm --config grvk` (`62/62`). | **Done** |
| **P7A.3** | **Build & Run Interactive Skia `viewer` GUI Demo on WSLg** | `skia-rewrite/out/Viewer/viewer` | Built Skia's official interactive GUI app (`viewer`, `1,240/1,240` targets) with CPU Raster (`sw`), Ganesh Vulkan (`vk`), and Graphite Vulkan (`grvk`) backends plus all GM, Lottie (`resources/skottie`), SVG (`resources/svg`), SkSL, Paragraph, and 3D slides, and ran it visually on WSLg (`DISPLAY=:0`). Confirmed live interactive animation & rendering (`skottie3d` rotating 3D cube with 6 live Lottie scenes, multi-style RTL paragraph layout, `Thin-AA`, backend switching). Captured a `SIGSEGV` stack trace when switching away from `grvk` on `Thin-AA` and verified via `addr2line` + `google/skia` `main` that it is an unpatched upstream bug in unmodified `tools/viewer/ThinAASlide.cpp` (`fLastRendered` missing `gpuTeardown()`) paired with upstream `Resource::internalDispose()`. Added a note near the top of [`BENCHMARKS.md`](../BENCHMARKS.md) clarifying that Linux GPU tests run on Mesa software drivers (`llvmpipe`/`swrast`). Tagged **`phase7a-complete`**. | **Done** |

---

## Sub-Phase 7B — Eliminate Every Remaining Regression *(Target: 0 Workloads Behind Baseline C++)*

*Preliminary candidates already surfaced during `6A-Perf` / `phase6-complete` profiling (to be expanded and re-ranked by `P7B.0`):*

- **CPU Tests / PathOps & Geometry:** `PathOps` (`+2.9s` CPU in `tests` — `eval_cubic_at`, `coincidence_check_overlap`, `add_intersect_ts`, `coincidence_add_missing`), `scan_rasterizer` (`+0.7s` CPU); overall CPU `tests` currently `+9.3%` (`13.34s` vs `12.20s`).
- **Bitmap, Pixmap & Codecs:** `skia-rs-bitmap` (`hq_downsample_level`, `pixmap_get_color4f`), `skia-rs-codec-core` (`swizzler` / `mask_swizzler` still SSE2-only vs upstream SIMD).
- **Text / Paragraph / Shaper / SkSL:** Any residual C++/Rust marshaling overhead in `SkParagraph`, `SkShaper`, `SkUnicode`, or `SkSL` compilation.
- **Ganesh & Graphite GPU (`vk`, `gl`, `gles`, `grvk`, `grdawn_vk`):** First-ever instruction-level CPU-driver/command-buffer profiling of our Rust GPU backends against untouched `skia-baseline/` via `bench_ab --profile full --exec` & `--profile full-dawn --exec`.
- **Memory & Binary Size:** Peak RSS deltas (`tests` `+38.7%`, `lottie` `+12.2%`, `pdf` SMask/buffer lifetimes) and stripped binary size (`dm` stripped `+13.6%` vs baseline).

---

## Sub-Phase 7C — Ambitious "Anything Is Possible" Wins *(Push Way Past C++ Parity)*

*Exploratory high-upside tracks — iterate with parallel profiling & strictly file-disjoint optimization subagents:*

1. **Next-Gen `SkRasterPipeline` Execution:**
   - Pre-compiled Rust handles owned by `SkRasterPipeline::compile()` (eliminate per-span FFI decoding on 1–4px anti-aliased runs).
   - Strip-mined vertical execution (`64`-px L1 strips) and/or superinstruction fusion for common multi-stage gradients, bilerp shaders, and SkRP runtime effects.
   - Runtime-dispatched safe AVX-512 (`x86-64-v4`) and AArch64 NEON fast paths alongside AVX2+FMA.
2. **Workspace-Wide Safe SIMD Sweep:**
   - Runtime-dispatched safe `#[target_feature]` + `core::arch` SIMD across remaining CPU-heavy crates (`skia-rs-path`, `skia-rs-geometry`, `skia-rs-effects`, `skia-rs-imagefilters`, `skia-rs-codecs`, `skia-rs-pdf-*`, `skia-rs-svg-*`).
3. **Zero-Copy Streaming, Allocator & Compiler Frontier:**
   - Eliminate any remaining temporary `Vec` copies in codecs, PDF, SVG, and Skottie; evaluate thread-local/arena scratch reuse where bit-exact.
   - Experiment with Profile-Guided Optimization (**PGO**) and ThinLTO / `codegen-units` tuning for `libskia_rs_ffi.a`.
4. **Build-Time Push:**
   - Cargo feature-gating (`--no-default-features` + GN-driven `ganesh`/`graphite`/`pdf`/`skottie` features) so `--profile cpu` only compiles CPU crates (recovering unused GPU crate compile time & archive size).

---

## Sub-Phase 7D *(Optional)* — Live Chromium Browser Integration Demo

*Deferred to the end because a shallow `--no-history` Chromium checkout + `content_shell` build needs ~55–75 GB disk (~120+ GB free recommended; current WSL2 physical `C:\` has `79 GB` free). Ideal for a secondary drive or SSH build host:*

1. **Programmatic Skia → Chromium Revision Mapper (`tools/chromium_demo/`):** Reads pinned Skia SHA (`67badb8884`) + date (`2026-11-25`) from [`UPSTREAM.toml`](../UPSTREAM.toml), queries Chromium Gitiles `DEPS` history for `skia_revision`, resolves the exact matching Chromium commit, and fetches a shallow `--no-history` checkout outside `skia-rs`.
2. **Minimal `//skia/BUILD.gn` Patch (~40–60 lines):** Points `third_party/skia` → `skia-rewrite/` (which already has full `.gni` embedder parity from `7A`), adds `action("skia_rs_ffi_build")` invoking `build_rust_skia.py` + links `libskia_rs_ffi.a`, and resolves any `SkUserConfig.h` / `SK_BUILD_FOR_CHROME` / `SKIA_DLL` quirks.
3. **Build & Run Browser (`content_shell` → `chrome`):** Pass Chromium's `//skia:skia_unittests`, build `content_shell` (`is_debug=false symbol_level=0 blink_symbol_level=0 v8_symbol_level=0 is_component_build=true use_thin_lto=false`), and run a live browser demo rendering real websites & sandboxed pages.

---

## Execution Methodology (Proven in `6A-Perf`)

1. **Measure first, never guess:** Run parallel profiling subagents (`SIGPROF` sampling, `objdump -d`, `strace -f -c`, `cargo --timings`, GPU frame/draw timers) to produce an exact ranked list of PC-level bottlenecks.
2. **DAG-maximized parallel waves:** Partition fixes into strictly file-disjoint subagents with isolated `--target-dir /tmp/p7-<slug>` checks.
3. **Iterate & log:** Re-profile after each wave, repeat until targets are crushed, verify full bit-exact parity (`20,283/20,283`), and record before/after results here and in [`BENCHMARKS.md`](../BENCHMARKS.md).
