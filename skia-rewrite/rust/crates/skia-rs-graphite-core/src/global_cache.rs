//! Safe Rust port of `src/gpu/graphite/GlobalCache.cpp` and `src/gpu/graphite/GlobalCache.h`.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::types::sampler_desc;

static NEXT_COMPILATION_ID: AtomicU32 = AtomicU32::new(0);

/// Exact port of `next_compilation_id()` in `GlobalCache.cpp`.
pub fn next_compilation_id() -> u32 {
    NEXT_COMPILATION_ID.fetch_add(1, Ordering::Relaxed)
}

/// Exact port of `GlobalCache::PipelineStats`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PipelineStats {
    pub graphics_cache_hits: i32,
    pub graphics_cache_misses: i32,
    pub graphics_cache_additions: i32,
    pub graphics_races: i32,
    pub graphics_purges: i32,
    pub normal_preempted_by_precompile: u32,
    pub unpreempted_precompile_pipelines: u32,
    pub purged_unused_precompiled_pipelines: u32,
    pub pipeline_uses_in_epoch: u32,
}

/// Exact port of `PipelineCreationRace` enum in `GlobalCache.cpp`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PipelineCreationRace {
    NormalOverNormal = 0,
    NormalOverPrecompilation = 1,
    PrecompilationOverNormal = 2,
    PrecompilationOverPrecompilation = 3,
}

/// Action returned by `GlobalCacheState::on_graphics_pipeline_hit`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GraphicsHitAction {
    pub update_epoch: bool,
    pub new_epoch: u16,
    pub mark_used_and_access_time: bool,
}

/// Action returned by `GlobalCacheState::on_graphics_pipeline_added`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GraphicsAddAction {
    pub mark_epoch: u16,
    pub mark_used_and_access_time: bool,
}

/// Result of `GlobalCacheState::report_cache_stats`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EpochRolloverResult {
    pub pipeline_uses_in_epoch: u32,
    pub epoch_wrapped: bool,
}

/// Safe Rust state machine tracking `GlobalCache` stats, epochs, and race accounting.
#[derive(Clone, Debug)]
pub struct GlobalCacheState {
    stats: PipelineStats,
    epoch_counter: u16,
}

impl Default for GlobalCacheState {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalCacheState {
    pub fn new() -> Self {
        Self {
            stats: PipelineStats::default(),
            epoch_counter: 1,
        }
    }

    #[inline]
    pub fn stats(&self) -> PipelineStats {
        self.stats
    }

    #[inline]
    pub fn epoch(&self) -> u16 {
        self.epoch_counter
    }

    #[inline]
    pub fn force_next_epoch_overflow(&mut self) {
        self.epoch_counter = u16::MAX;
    }

    /// Exact port of `GlobalCache::LogPurge` stat update.
    pub fn on_graphics_pipeline_log_purge(&mut self, from_precompile: bool, was_used: bool) {
        if from_precompile && !was_used {
            self.stats.purged_unused_precompiled_pipelines += 1;
        }
    }

    /// Exact port of `GlobalCache::findGraphicsPipeline` hit bookkeeping.
    pub fn on_graphics_pipeline_hit(
        &mut self,
        for_precompile: bool,
        from_precompile: bool,
        was_used: bool,
        pipeline_epoch: u16,
    ) -> GraphicsHitAction {
        self.stats.graphics_cache_hits += 1;

        let update_epoch = pipeline_epoch != self.epoch_counter;
        if update_epoch {
            self.stats.pipeline_uses_in_epoch += 1;
        }
        if !for_precompile && from_precompile && !was_used {
            self.stats.normal_preempted_by_precompile += 1;
        }

        GraphicsHitAction {
            update_epoch,
            new_epoch: self.epoch_counter,
            mark_used_and_access_time: !for_precompile,
        }
    }

    /// Exact port of `GlobalCache::findGraphicsPipeline` miss bookkeeping.
    pub fn on_graphics_pipeline_miss(&mut self, want_compilation_id: bool) -> Option<u32> {
        self.stats.graphics_cache_misses += 1;
        if want_compilation_id {
            Some(next_compilation_id())
        } else {
            None
        }
    }

    /// Exact port of `GlobalCache::addGraphicsPipeline` successful insertion bookkeeping.
    pub fn on_graphics_pipeline_added(&mut self, from_precompile: bool) -> GraphicsAddAction {
        self.stats.graphics_cache_additions += 1;
        self.stats.pipeline_uses_in_epoch += 1;
        if from_precompile {
            self.stats.unpreempted_precompile_pipelines += 1;
        }
        GraphicsAddAction {
            mark_epoch: self.epoch_counter,
            mark_used_and_access_time: !from_precompile,
        }
    }

    /// Exact port of `GlobalCache::addGraphicsPipeline` race bookkeeping.
    pub fn on_graphics_pipeline_race(
        &mut self,
        winner_from_precompile: bool,
        loser_from_precompile: bool,
    ) -> PipelineCreationRace {
        self.stats.graphics_races += 1;
        match (winner_from_precompile, loser_from_precompile) {
            (false, false) => PipelineCreationRace::NormalOverNormal,
            (false, true) => PipelineCreationRace::NormalOverPrecompilation,
            (true, false) => PipelineCreationRace::PrecompilationOverNormal,
            (true, true) => PipelineCreationRace::PrecompilationOverPrecompilation,
        }
    }

    /// Exact port of `GlobalCache::purgePipelinesNotUsedSince` per-removed stat increment.
    pub fn on_graphics_pipeline_purged(&mut self) {
        self.stats.graphics_purges += 1;
    }

    /// Exact port of `GlobalCache::reportCacheStats` epoch rollover.
    pub fn report_cache_stats(&mut self) -> EpochRolloverResult {
        let uses = self.stats.pipeline_uses_in_epoch;
        self.stats.pipeline_uses_in_epoch = 0;
        self.epoch_counter = self.epoch_counter.wrapping_add(1);
        let wrapped = self.epoch_counter == 0;
        if wrapped {
            self.epoch_counter = 1;
        }
        EpochRolloverResult {
            pipeline_uses_in_epoch: uses,
            epoch_wrapped: wrapped,
        }
    }
}

/// Exact port of `GlobalCache::initializeDynamicSamplers` descriptor enumeration.
/// Returns the exact sequence of packed `SamplerDesc::fDesc` values to create.
pub fn enumerate_dynamic_sampler_descs(supports_clamp_to_border: bool) -> Vec<u32> {
    // SkTileMode: kClamp=0, kRepeat=1, kMirror=2, kDecal=3
    const TILE_MODES: [u32; 4] = [0, 1, 2, 3];
    // (SkFilterMode, SkMipmapMode): Nearest=0, Linear=1; None=0, Nearest=1, Linear=2
    const SAMPLING_OPTIONS: [(u32, u32); 6] = [
        (0, 0),
        (1, 0),
        (0, 1),
        (1, 1),
        (0, 2),
        (1, 2),
    ];

    let mut out = Vec::with_capacity(if supports_clamp_to_border { 96 } else { 54 });
    for &(filter, mipmap) in &SAMPLING_OPTIONS {
        for &tile_x in &TILE_MODES {
            for &tile_y in &TILE_MODES {
                if !supports_clamp_to_border && (tile_x == 3 || tile_y == 3) {
                    continue;
                }
                let desc = sampler_desc::pack_dynamic(tile_x, tile_y, filter, mipmap);
                debug_assert!(!sampler_desc::is_immutable(desc));
                debug_assert!((desc as usize) < sampler_desc::NUM_DYNAMIC_SAMPLERS);
                out.push(desc);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_sampler_enumeration_counts() {
        let with_decal = enumerate_dynamic_sampler_descs(true);
        assert_eq!(with_decal.len(), 6 * 4 * 4);
        let without_decal = enumerate_dynamic_sampler_descs(false);
        assert_eq!(without_decal.len(), 6 * 3 * 3);
        // Ensure all indices are distinct and < 128
        let mut seen = [false; sampler_desc::NUM_DYNAMIC_SAMPLERS];
        for d in with_decal {
            assert!(!seen[d as usize]);
            seen[d as usize] = true;
        }
    }

    #[test]
    fn stats_and_epoch_overflow() {
        let mut gc = GlobalCacheState::new();
        assert_eq!(gc.epoch(), 1);

        let id = gc.on_graphics_pipeline_miss(true).unwrap();
        let id2 = next_compilation_id();
        assert_eq!(id2, id + 1);

        let add = gc.on_graphics_pipeline_added(true);
        assert_eq!(add.mark_epoch, 1);
        assert!(!add.mark_used_and_access_time);
        assert_eq!(gc.stats().unpreempted_precompile_pipelines, 1);
        assert_eq!(gc.stats().pipeline_uses_in_epoch, 1);

        let hit = gc.on_graphics_pipeline_hit(false, true, false, 1);
        assert!(!hit.update_epoch);
        assert!(hit.mark_used_and_access_time);
        assert_eq!(gc.stats().normal_preempted_by_precompile, 1);

        let race = gc.on_graphics_pipeline_race(true, false);
        assert_eq!(race, PipelineCreationRace::PrecompilationOverNormal);
        assert_eq!(gc.stats().graphics_races, 1);

        gc.force_next_epoch_overflow();
        let roll = gc.report_cache_stats();
        assert!(roll.epoch_wrapped);
        assert_eq!(roll.pipeline_uses_in_epoch, 1);
        assert_eq!(gc.epoch(), 1);
        assert_eq!(gc.stats().pipeline_uses_in_epoch, 0);
    }
}
