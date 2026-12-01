//! Safe Rust port of Ganesh GL programs, uniforms, data manager, and program cache:
//! - `GrGLUniformHandler.cpp`
//! - `GrGLProgramDataManager.cpp`
//! - `GrGLProgram.cpp`
//! - `GrGLGpuProgramCache.cpp`

use std::collections::HashMap;

use crate::gl_constants::SurfaceOrigin;

// ============================================================================
// 1. GrGLUniformHandler
// ============================================================================

pub const NO_MANGLE_PREFIX: &str = "sk_";
pub const RTADJUST_NAME: &str = "sk_RTAdjust";

/// Exact port of `valid_name(const char*)` in `GrGLUniformHandler.cpp`.
/// Disallows unknown names starting with `"sk_"` except `"sk_RTAdjust"`.
pub fn valid_uniform_name(name: &str) -> bool {
    if name.starts_with(NO_MANGLE_PREFIX) {
        return name == RTADJUST_NAME;
    }
    true
}

/// Exact port of prefix selection in `GrGLUniformHandler::internalAddUniformArray`.
/// Returns `0` (`'\0'`) if `name` starts with `'u'` or `"sk_"`, otherwise `b'u'`.
pub fn uniform_name_prefix(name: &str) -> u8 {
    if name.starts_with('u') || name.starts_with(NO_MANGLE_PREFIX) {
        0
    } else {
        b'u'
    }
}

/// Returns true if `GrGLUniformHandler::bindUniformLocations` should assign explicit locations.
pub const fn should_bind_uniform_locations(bind_uniform_location_support: bool) -> bool {
    bind_uniform_location_support
}

/// Returns true if `GrGLUniformHandler::getUniformLocations` should query locations from GL.
pub const fn should_get_uniform_locations(
    bind_uniform_location_support: bool,
    force: bool,
) -> bool {
    !bind_uniform_location_support || force
}

// ============================================================================
// 2. GrGLProgramDataManager
// ============================================================================

pub const UNUSED_UNIFORM_LOCATION: i32 = -1;
pub const NON_ARRAY_COUNT: i32 = 0;

/// Returns true when a uniform location is active (not `-1`).
#[inline]
pub const fn uniform_location_is_active(location: i32) -> bool {
    location != UNUSED_UNIFORM_LOCATION
}

/// Validates array upload bounds matching `ASSERT_ARRAY_UPLOAD_IN_BOUNDS`.
#[inline]
pub const fn uniform_array_upload_in_bounds(upload_count: i32, declared_array_count: i32) -> bool {
    upload_count > 0
        && (upload_count <= declared_array_count
            || (upload_count == 1 && declared_array_count == NON_ARRAY_COUNT))
}

/// Computes the texture unit index assigned to sampler `index` given `start_unit`.
#[inline]
pub const fn sampler_unit_for_index(index: i32, start_unit: i32) -> i32 {
    index + start_unit
}

// ============================================================================
// 3. GrGLProgram (RenderTarget uniform state & texture-unit sequencing)
// ============================================================================

/// Result of `GrGLProgram::setRenderTargetState` diff and vector calculation.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RtStateUpdatePlan {
    pub dirty: bool,
    pub rt_adjust: [f32; 4],
    pub rt_flip: [f32; 2],
}

/// Exact port of `GrGLProgram::setRenderTargetState`, computing `GetRTAdjustVector` and
/// `GetRTFlipVector` bit-identically to `SkSL::Compiler`.
pub fn plan_rt_state_update(
    cached_origin: i32,
    cached_width: i32,
    cached_height: i32,
    new_origin: SurfaceOrigin,
    new_width: i32,
    new_height: i32,
) -> RtStateUpdatePlan {
    let origin_i32 = new_origin as i32;
    if cached_origin == origin_i32 && cached_width == new_width && cached_height == new_height {
        return RtStateUpdatePlan {
            dirty: false,
            rt_adjust: [0.0; 4],
            rt_flip: [0.0; 2],
        };
    }

    let flip = matches!(new_origin, SurfaceOrigin::BottomLeft);
    let mut rt_adjust = [
        2.0_f32 / (new_width as f32),
        -1.0_f32,
        2.0_f32 / (new_height as f32),
        -1.0_f32,
    ];
    if flip {
        rt_adjust[2] = -rt_adjust[2];
        rt_adjust[3] = -rt_adjust[3];
    }
    let rt_flip = if flip {
        [new_height as f32, -1.0_f32]
    } else {
        [0.0_f32, 1.0_f32]
    };

    RtStateUpdatePlan {
        dirty: true,
        rt_adjust,
        rt_flip,
    }
}

/// Computes the expected total sampler count bound in `GrGLProgram::bindTextures`.
pub const fn total_program_sampler_count(
    gp_samplers: usize,
    has_dst_texture: bool,
    fp_samplers: usize,
) -> usize {
    gp_samplers + (has_dst_texture as usize) + fp_samplers
}

// ============================================================================
// 4. GrGLGpuProgramCache (Safe Rust LRU Program Cache + Stats)
// ============================================================================

/// Mirrors `GrThreadSafePipelineBuilder::Stats::ProgramCacheResult`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProgramCacheResult {
    Hit = 0,
    Miss = 1,
    Partial = 2,
}

/// Action required by `GrGLGpu::ProgramCache::findOrCreateProgramImpl`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProgramCacheLookupAction {
    /// Entry exists with compiled `GrGLProgram`.
    Hit = 0,
    /// Entry exists with precompiled program ID only; must build `GrGLProgram` scaffolding.
    PromotePrecompiled = 1,
    /// Cache miss; must compile & link from scratch.
    Miss = 2,
}

/// Determines lookup action from whether an entry exists and has a compiled program.
pub const fn plan_program_cache_lookup(
    entry_exists: bool,
    has_compiled_program: bool,
) -> ProgramCacheLookupAction {
    if !entry_exists {
        ProgramCacheLookupAction::Miss
    } else if !has_compiled_program {
        ProgramCacheLookupAction::PromotePrecompiled
    } else {
        ProgramCacheLookupAction::Hit
    }
}

/// Statistics tracked by [`GlProgramCacheLru`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgramCacheStats {
    pub compilation_successes: u64,
    pub partial_compilation_successes: u64,
    pub compilation_failures: u64,
    pub inline_hits: u64,
    pub inline_misses: u64,
    pub inline_partials: u64,
    pub inline_failures: u64,
    pub pre_hits: u64,
    pub pre_misses: u64,
    pub pre_partials: u64,
    pub pre_failures: u64,
}

/// Entry state inside [`GlProgramCacheLru`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlProgramCacheEntry<P> {
    Compiled(P),
    Precompiled { program_id: u32 },
}

/// Safe Rust doubly-linked-list-on-Vec LRU cache matching `SkLRUCache` semantics used by
/// `GrGLGpu::ProgramCache` (arbitrary byte-slice `GrProgramDesc` keys, fixed max capacity,
/// MRU promotion on `find`, LRU eviction on `insert` when full).
#[derive(Debug)]
pub struct GlProgramCacheLru<P> {
    max_entries: usize,
    /// Index of most-recently-used node in `nodes` (or `None`).
    head: Option<usize>,
    /// Index of least-recently-used node in `nodes` (or `None`).
    tail: Option<usize>,
    nodes: Vec<Option<LruNode<P>>>,
    free_list: Vec<usize>,
    key_to_idx: HashMap<Vec<u8>, usize>,
    pub stats: ProgramCacheStats,
}

#[derive(Debug)]
struct LruNode<P> {
    key: Vec<u8>,
    entry: GlProgramCacheEntry<P>,
    prev: Option<usize>,
    next: Option<usize>,
}

impl<P> GlProgramCacheLru<P> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            head: None,
            tail: None,
            nodes: Vec::new(),
            free_list: Vec::new(),
            key_to_idx: HashMap::new(),
            stats: ProgramCacheStats::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.key_to_idx.len()
    }

    pub fn is_empty(&self) -> bool {
        self.key_to_idx.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.max_entries
    }

    /// Finds an entry by `key`, promoting it to MRU if present.
    pub fn find(&mut self, key: &[u8]) -> Option<&mut GlProgramCacheEntry<P>> {
        let idx = *self.key_to_idx.get(key)?;
        self.move_to_front(idx);
        self.nodes[idx].as_mut().map(|n| &mut n.entry)
    }

    /// Inserts `entry` under `key`, evicting the LRU entry if at capacity.
    /// Returns the evicted entry (if any) so the caller can release GL resources.
    pub fn insert(
        &mut self,
        key: Vec<u8>,
        entry: GlProgramCacheEntry<P>,
    ) -> Option<GlProgramCacheEntry<P>> {
        if self.max_entries == 0 {
            return Some(entry);
        }

        if let Some(&idx) = self.key_to_idx.get(&key) {
            self.move_to_front(idx);
            if let Some(node) = self.nodes[idx].as_mut() {
                let old = std::mem::replace(&mut node.entry, entry);
                return Some(old);
            }
        }

        let mut evicted = None;
        if self.key_to_idx.len() >= self.max_entries {
            evicted = self.evict_tail();
        }

        let idx = if let Some(free_idx) = self.free_list.pop() {
            free_idx
        } else {
            self.nodes.push(None);
            self.nodes.len() - 1
        };

        let old_head = self.head;
        self.nodes[idx] = Some(LruNode {
            key: key.clone(),
            entry,
            prev: None,
            next: old_head,
        });
        if let Some(h) = old_head {
            if let Some(h_node) = self.nodes[h].as_mut() {
                h_node.prev = Some(idx);
            }
        } else {
            self.tail = Some(idx);
        }
        self.head = Some(idx);
        self.key_to_idx.insert(key, idx);
        evicted
    }

    /// Clears all entries, calling `on_entry` on each stored entry (e.g. for `abandon()`).
    pub fn reset_with<F: FnMut(&mut GlProgramCacheEntry<P>)>(&mut self, mut on_entry: F) {
        let mut cur = self.head;
        while let Some(idx) = cur {
            if let Some(mut node) = self.nodes[idx].take() {
                cur = node.next;
                on_entry(&mut node.entry);
            } else {
                break;
            }
        }
        self.head = None;
        self.tail = None;
        self.nodes.clear();
        self.free_list.clear();
        self.key_to_idx.clear();
    }

    pub fn record_inline_result(&mut self, result: Option<ProgramCacheResult>) {
        match result {
            None => self.stats.inline_failures += 1,
            Some(ProgramCacheResult::Hit) => self.stats.inline_hits += 1,
            Some(ProgramCacheResult::Miss) => self.stats.inline_misses += 1,
            Some(ProgramCacheResult::Partial) => self.stats.inline_partials += 1,
        }
    }

    pub fn record_precompile_result(&mut self, result: Option<ProgramCacheResult>) {
        match result {
            None => self.stats.pre_failures += 1,
            Some(ProgramCacheResult::Hit) => self.stats.pre_hits += 1,
            Some(ProgramCacheResult::Miss) => self.stats.pre_misses += 1,
            Some(ProgramCacheResult::Partial) => self.stats.pre_partials += 1,
        }
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        let (prev, next) = match self.nodes[idx].as_ref() {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pn) = self.nodes[p].as_mut() {
                pn.next = next;
            }
        }
        if let Some(n) = next {
            if let Some(nn) = self.nodes[n].as_mut() {
                nn.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        let old_head = self.head;
        if let Some(h) = old_head {
            if let Some(hn) = self.nodes[h].as_mut() {
                hn.prev = Some(idx);
            }
        }
        if let Some(node) = self.nodes[idx].as_mut() {
            node.prev = None;
            node.next = old_head;
        }
        self.head = Some(idx);
    }

    fn evict_tail(&mut self) -> Option<GlProgramCacheEntry<P>> {
        let tail_idx = self.tail?;
        let node = self.nodes[tail_idx].take()?;
        self.key_to_idx.remove(&node.key);
        self.tail = node.prev;
        if let Some(p) = node.prev {
            if let Some(pn) = self.nodes[p].as_mut() {
                pn.next = None;
            }
        } else {
            self.head = None;
        }
        self.free_list.push(tail_idx);
        Some(node.entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_uniform_name_validation_and_prefix() {
        assert!(valid_uniform_name("color"));
        assert!(valid_uniform_name("uMatrix"));
        assert!(valid_uniform_name("sk_RTAdjust"));
        assert!(!valid_uniform_name("sk_Unknown"));
        assert!(!valid_uniform_name("sk_"));

        assert_eq!(uniform_name_prefix("color"), b'u');
        assert_eq!(uniform_name_prefix("uMatrix"), 0);
        assert_eq!(uniform_name_prefix("sk_RTAdjust"), 0);
    }

    #[test]
    fn test_rt_state_update_math() {
        let tl = plan_rt_state_update(-1, -1, -1, SurfaceOrigin::TopLeft, 200, 100);
        assert!(tl.dirty);
        assert_eq!(tl.rt_adjust, [0.01, -1.0, 0.02, -1.0]);
        assert_eq!(tl.rt_flip, [0.0, 1.0]);

        let same = plan_rt_state_update(0, 200, 100, SurfaceOrigin::TopLeft, 200, 100);
        assert!(!same.dirty);

        let bl = plan_rt_state_update(0, 200, 100, SurfaceOrigin::BottomLeft, 200, 100);
        assert!(bl.dirty);
        assert_eq!(bl.rt_adjust, [0.01, -1.0, -0.02, 1.0]);
        assert_eq!(bl.rt_flip, [100.0, -1.0]);
    }

    #[test]
    fn test_program_cache_lru_eviction_and_promotion() {
        let mut cache: GlProgramCacheLru<u32> = GlProgramCacheLru::new(2);
        assert!(cache.insert(b"k1".to_vec(), GlProgramCacheEntry::Compiled(10)).is_none());
        assert!(cache
            .insert(b"k2".to_vec(), GlProgramCacheEntry::Precompiled { program_id: 20 })
            .is_none());
        assert_eq!(cache.len(), 2);

        // Touch k1 so k2 becomes LRU
        assert_eq!(cache.find(b"k1"), Some(&mut GlProgramCacheEntry::Compiled(10)));

        // Insert k3 -> must evict k2
        let evicted = cache.insert(b"k3".to_vec(), GlProgramCacheEntry::Compiled(30));
        assert_eq!(evicted, Some(GlProgramCacheEntry::Precompiled { program_id: 20 }));
        assert!(cache.find(b"k2").is_none());
        assert!(cache.find(b"k1").is_some());
        assert!(cache.find(b"k3").is_some());

        let mut abandoned = 0;
        cache.reset_with(|_| abandoned += 1);
        assert_eq!(abandoned, 2);
        assert!(cache.is_empty());
    }

    #[test]
    fn test_program_data_manager_bounds() {
        assert!(uniform_array_upload_in_bounds(1, NON_ARRAY_COUNT));
        assert!(!uniform_array_upload_in_bounds(2, NON_ARRAY_COUNT));
        assert!(uniform_array_upload_in_bounds(3, 4));
        assert!(!uniform_array_upload_in_bounds(5, 4));
        assert!(!uniform_array_upload_in_bounds(0, 4));
        assert_eq!(sampler_unit_for_index(2, 0), 2);
    }
}
