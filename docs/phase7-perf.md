# Phase 7: Full-Codebase Performance & Profiling Pass — Regressions (`7A`) & Ambitious Wins (`7B`)

> [!WARNING]
> **ROUGH PLAN / UNFINISHED DRAFT** — Written prior to completing Sub-Phase `6B`. Exact module lists, hot-function targets, and wave DAGs will be finalized from fresh full-stack `SIGPROF` / `objdump` / `strace` / `cargo --timings` / GPU telemetry once Phase 6 is 100% complete.

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Performance A/B report: **[`BENCHMARKS.md`](../BENCHMARKS.md)** | Upstream sync proposition: **[`docs/upstream-rolls.md`](upstream-rolls.md)**
>
> **Status:** Draft / Unfinished (`0/2` sub-phases — gated on `phase6-complete`)

---

## Motivation & Guardrails

Our Sub-Phase `6A-Perf` profiling sprint (`SIGPROF` + `--wrap` telemetry + `strace` + `objdump` + `cargo --timings`) turned `+177%` Lottie, `+110%` PDF, and `82.3s` clean Rust builds into **`-17%+` faster than C++** and **`30s` clean builds** — while revealing that Phases 1–5 (which prioritized bit-exact correctness first) have never undergone an instruction-level profiling pass.

**Non-Negotiable Guardrails:**
1. **100% bit-exact parity (`20,283/20,283+` MD5 hashes & all upstream Skia tests):** Never use fast-math/algebraic shortcuts that change rounding, NaN handling, or pixel/PDF/SVG/SkSL output.
2. **Safe Rust & zero external crates.io deps:** All logic crates stay `#![forbid(unsafe_code)]`; `unsafe` remains strictly inside `skia-rs-ffi` (safe `#[target_feature]` + safe value-only `core::arch` SIMD intrinsics in Rust `1.87+` are encouraged inside logic crates!).
3. **Low/medium upstream-drift discipline:** Keep 1:1 module boundaries with upstream Skia so future [upstream rolls](upstream-rolls.md) remain straightforward — prefer eliminating Rust/FFI overhead and vectorizing existing Skia algorithms over foreign algorithmic rewrites.
4. **Honest measurement:** Every optimization is verified via unified [`tools/bench_ab/`](../tools/bench_ab/) A/B runs against untouched `skia-baseline/`.

---

## High-Level Two-Part Structure

```mermaid
flowchart TD
    P6["phase6-complete (100% Skia Ported)"] --> P7_PROF["P7.0 Full-Codebase Telemetry Sweep (SIGPROF + objdump + strace + GPU + cargo --timings)"]

    %% Sub-Phase 7A: Eliminate All Remaining Regressions
    P7_PROF --> P7A_1["7A.1 PathOps & Geometry Hotspots (eval_cubic_at, coincidence, intersections)"]
    P7_PROF --> P7A_2["7A.2 Bitmap, Swizzler & Scan Rasterizer AVX2 (hq_downsample, pixmap, codecs)"]
    P7_PROF --> P7A_3["7A.3 Text, Paragraph & Shaper Remaining Bridge Overhead"]
    P7_PROF --> P7A_4["7A.4 Ganesh & Graphite GPU Profiling & Hotpath Fixes"]
    P7_PROF --> P7A_5["7A.5 Peak RSS, Stripped Binary Size & Allocator Audit"]

    P7A_1 --> P7A_GATE["Checkpoint 7A Gate (Zero Workloads Behind Baseline C++ -> phase7a-complete)"]
    P7A_2 --> P7A_GATE
    P7A_3 --> P7A_GATE
    P7A_4 --> P7A_GATE
    P7A_5 --> P7A_GATE

    %% Sub-Phase 7B: Ambitious "Anything Is Possible" Rust-Native Wins
    P7A_GATE --> P7B_1["7B.1 Pre-Compiled SkRasterPipeline Handles & Strip-Mined / Superinstruction SIMD"]
    P7A_GATE --> P7B_2["7B.2 Workspace-Wide Safe AVX2/FMA/AVX-512/NEON Dispatch (Effects, Filters, SkSL, Codecs)"]
    P7A_GATE --> P7B_3["7B.3 Zero-Copy Streaming, Scratch Pools & PGO/ThinLTO Experiments"]
    P7A_GATE --> P7B_4["7B.4 Build-Time Push (Cargo Feature-Gating CPU vs GPU Crates & Linker Tuning)"]

    P7B_1 --> P7_DONE["Phase 7 Final Verify (20,283+ hashes) + BENCHMARKS.md -> phase7-complete"]
    P7B_2 --> P7_DONE
    P7B_3 --> P7_DONE
    P7B_4 --> P7_DONE
```

---

## Sub-Phase 7A — Eliminate Every Remaining Regression *(Target: 0 Workloads Behind Baseline C++)*

*Preliminary candidates already surfaced during `6A-Perf` profiling (to be expanded and re-ranked by `P7.0` after Phase 6B):*

- **CPU Tests / PathOps & Geometry:** `PathOps` (`+2.9s` CPU in `tests` — `eval_cubic_at`, `coincidence_check_overlap`, `add_intersect_ts`, `coincidence_add_missing`), `scan_rasterizer` (`+0.7s` CPU).
- **Bitmap, Pixmap & Codecs:** `skia-rs-bitmap` (`hq_downsample_level`, `pixmap_get_color4f`), `skia-rs-codec-core` (`swizzler` / `mask_swizzler` still SSE2-only vs upstream SIMD).
- **Text / Paragraph / Shaper / SkSL:** Any residual C++/Rust marshaling overhead in `SkParagraph`, `SkShaper`, `SkUnicode`, or `SkSL` compilation.
- **Ganesh & Graphite GPU (`vk`, `gl`, `gles`, `grvk`, `grdawn_vk`):** First-ever instruction-level CPU-driver/command-buffer profiling of our Rust GPU backends against untouched `skia-baseline/` via `bench_ab --profile full --exec` & `--profile full-dawn --exec`.
- **Memory & Binary Size:** Peak RSS deltas (e.g., `tests`, `pdf` SMask/buffer lifetimes) and stripped binary size (`dm` stripped `+10–13%` vs baseline).

---

## Sub-Phase 7B — Ambitious "Anything Is Possible" Wins *(Push Way Past C++ Parity)*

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

## Execution Methodology (Proven in `6A-Perf`)

1. **Measure first, never guess:** Run parallel profiling subagents (`SIGPROF` sampling, `objdump -d`, `strace -f -c`, `cargo --timings`, GPU frame/draw timers) to produce an exact ranked list of PC-level bottlenecks.
2. **DAG-maximized parallel waves:** Partition fixes into strictly file-disjoint subagents with isolated `--target-dir /tmp/p7-<slug>` checks.
3. **Iterate & log:** Re-profile after each wave, repeat until targets are crushed, verify full bit-exact parity, and record before/after results here and in [`BENCHMARKS.md`](../BENCHMARKS.md).
