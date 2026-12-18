# Proposition: Practical Workflow for Future Upstream Skia Rolls

> [!NOTE]
> **HYPOTHETICAL PROPOSITION / DRAFT** — High-level proposal for keeping `skia-rust` in sync with upstream Google Skia once the initial rewrite is complete. Details will be ironed out after Phase 6B & Phase 7 settle.

> Back to master plan: **[`PORTING.md`](../PORTING.md)** | Pinned upstream commit: **[`UPSTREAM.toml`](../UPSTREAM.toml)**

---

## Why Rolling Upstream Should Stay Manageable

1. **Most upstream Skia commits require zero Rust porting:** Roughly `80%–85%` of upstream Skia history consists of `DEPS` rolls, `third_party/` updates, CI/infra tweaks, and test/GM updates. Because `third_party/` is untouched and symlinked/shared, those rolls come essentially for free.
2. **1:1 module boundaries preserve traceability:** Even when our Rust crates use safe AVX2/FMA vectorization, streaming `zlib`, or lean dispatch loops, every crate and source file still maps cleanly back to its upstream `src/` or `modules/` counterpart.
3. **Skia's own test suite acts as an automated oracle:** Syncing `include/`, `gm/`, and `tests/` first immediately flags any API signature or behavioral change before touching Rust code.

---

## Drift Discipline (What to Keep vs. Avoid)

- **Low-drift (safe to optimize freely):** Eliminating FFI/allocation overhead (`#[cold]`, streaming instead of buffering, removing temp `Vec`s, fixing lock/syscall contention) and vectorizing the *exact same Skia algorithm* (`#[target_feature]`, `chunks_exact`, safe `core::arch`).
- **High-drift (avoid unless the payoff is huge):** Replacing a Skia subsystem's core algorithm or data structures with something structurally unrelated to upstream, which turns small upstream bugfixes into manual re-designs.

---

## Proposed 5-Step Batch-Roll Loop (Monthly or Quarterly)

Instead of chasing upstream commit-by-commit, roll in clean periodic batches on a dedicated branch (`roll/skia-YYYY-MM`):

1. **Bump `skia-baseline/` & `UPSTREAM.toml`:**
   - Advance `skia-baseline/` to the new pinned upstream SHA (and run `git-sync-deps` for updated `third_party/`).
   - Regenerate reference baseline hashes (`dm.json`, `baselines/phase2..5/`) on the new upstream commit.
2. **Filter the upstream diff to real Skia logic:**
   - Inspect `git log <old-sha>..<new-sha> --stat -- include/ src/ modules/` (ignoring `DEPS`, `third_party/`, `infra/`, `docs/`).
   - Group remaining commits by subsystem (Core, Codecs, SkSL, Ganesh, Graphite, Modules, Ports).
3. **Sync untouched Skia interfaces & tests into `skia-rewrite/` first:**
   - Copy updated `include/`, `gm/`, `tests/`, `dm/`, `bench/`, and `resources/sksl/` from `skia-baseline/` into `skia-rewrite/`.
   - Compile `dm` to surface any public header/API changes in `src/rust_bridge/` immediately.
4. **Port the filtered C++ logic deltas to their 1:1 Rust crates:**
   - Use parallel subagents grouped by subsystem (disjoint crates) to port bugfixes, new ops, and API updates while keeping `#![forbid(unsafe_code)]` and `gen-ffi-headers --check` clean.
5. **Verify & benchmark before merging:**
   - Pass full bit-exact verification against the newly generated baseline hashes (`tools/verify_dm/`).
   - Run `tools/bench_ab/` to confirm no performance or build-time regressions, then merge and tag the roll (e.g., `roll-YYYY-MM`).
