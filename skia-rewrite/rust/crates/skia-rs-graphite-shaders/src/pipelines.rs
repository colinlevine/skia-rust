//! Safe Rust port of `src/gpu/graphite/GraphicsPipeline.cpp`,
//! `src/gpu/graphite/ComputePipeline.cpp`, and `src/gpu/graphite/PipelineManager.cpp`.
//!
//! Manages:
//! - `GraphicsPipeline::PipelineInfo` metadata construction & `GraphicsPipelineDesc::toString`
//! - `PipelineManager` active compilation task table, priority worklist routing (high=0, low=1),
//!   work stealing (`getWork`), shutdown state, and test statistics (`fNumPreemptivelyFoundTasks`,
//!   `fNumTasksCreated`).

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};

use crate::types::{pipeline_creation_flags, DstReadStrategy};

/// Fast, non-cryptographic, 100% safe FxHash-style hasher for internal pipeline tables.
#[derive(Clone, Debug, Default)]
pub struct FxHasher {
    hash: usize,
}

#[cfg(target_pointer_width = "64")]
const FX_SEED: usize = 0x517c_c1b7_2722_0a95;
#[cfg(not(target_pointer_width = "64"))]
const FX_SEED: usize = 0x9e37_79b9;

impl FxHasher {
    #[inline]
    fn add_word(&mut self, word: usize) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(FX_SEED);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash as u64
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        #[cfg(target_pointer_width = "64")]
        while bytes.len() >= 8 {
            let (chunk, rest) = bytes.split_at(8);
            self.add_word(u64::from_ne_bytes([
                chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
            ]) as usize);
            bytes = rest;
        }
        while bytes.len() >= 4 {
            let (chunk, rest) = bytes.split_at(4);
            self.add_word(u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize);
            bytes = rest;
        }
        if bytes.len() >= 2 {
            let (chunk, rest) = bytes.split_at(2);
            self.add_word(u16::from_ne_bytes([chunk[0], chunk[1]]) as usize);
            bytes = rest;
        }
        if let Some(&b) = bytes.first() {
            self.add_word(b as usize);
        }
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add_word(i as usize);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add_word(i);
    }
}

pub type FxBuildHasher = BuildHasherDefault<FxHasher>;

pub const HIGH_PRIORITY_WORK_LIST: i32 = 0;
pub const LOW_PRIORITY_WORK_LIST: i32 = 1;

/// Priority enum matching `PipelineManager::Priority`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PipelinePriority {
    High = 0,
    Low = 1,
}

impl PipelinePriority {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::High),
            1 => Some(Self::Low),
            _ => None,
        }
    }

    pub const fn work_list(self) -> i32 {
        match self {
            Self::High => HIGH_PRIORITY_WORK_LIST,
            Self::Low => LOW_PRIORITY_WORK_LIST,
        }
    }

    pub const fn from_creation_flags(flags: u8) -> Self {
        if (flags & pipeline_creation_flags::FOR_PRECOMPILATION) != 0 {
            Self::Low
        } else {
            Self::High
        }
    }
}

/// Pure-Rust representation of `GraphicsPipeline::PipelineInfo` metadata.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PipelineInfoMeta {
    pub dst_read_strategy: DstReadStrategy,
    pub num_frag_textures_and_samplers: i32,
    pub has_combined_uniforms: bool,
    pub storage_buffer_stages: u8,
    pub unique_key_hash: u32,
    pub compilation_id: u32,
    pub from_precompile: bool,
    pub was_used: bool,
    pub epoch: u16,
}

impl PipelineInfoMeta {
    pub const fn from_shader_info(
        dst_read_strategy: DstReadStrategy,
        num_frag_textures_and_samplers: i32,
        has_combined_uniforms: bool,
        storage_buffer_stages: u8,
        pipeline_creation_flags_val: u8,
        unique_key_hash: u32,
        compilation_id: u32,
    ) -> Self {
        Self {
            dst_read_strategy,
            num_frag_textures_and_samplers,
            has_combined_uniforms,
            storage_buffer_stages,
            unique_key_hash,
            compilation_id,
            from_precompile: (pipeline_creation_flags_val
                & pipeline_creation_flags::FOR_PRECOMPILATION)
                != 0,
            was_used: false,
            epoch: 0,
        }
    }
}

/// Formats `GraphicsPipelineDesc::toString` (`"<RenderStepName> - <PaintParamsKey>"`).
pub fn format_graphics_pipeline_desc(render_step_name: &str, paint_key_str: &str) -> String {
    format!("{} - {}", render_step_name, paint_key_str)
}

/// Statistics matching `PipelineManager::Stats`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PipelineManagerStats {
    pub num_preemptively_found_tasks: i32,
    pub num_tasks_created: i32,
}

/// Inline capacity (in `u32` words) for [`PipelineKeyWords`] before spilling to heap.
pub const INLINE_PIPELINE_KEY_WORDS: usize = 8;

/// Key words for an active `PipelineCreationTask` (`skgpu::UniqueKey` bytes/words).
/// Stores up to [`INLINE_PIPELINE_KEY_WORDS`] inline and implements `Borrow<[u32]>` for
/// zero-allocation lookups.
#[derive(Clone, Debug)]
pub enum PipelineKeyWords {
    Inline {
        len: u8,
        words: [u32; INLINE_PIPELINE_KEY_WORDS],
    },
    Heap(Vec<u32>),
}

impl PipelineKeyWords {
    #[inline]
    pub fn from_slice(words: &[u32]) -> Self {
        if words.len() <= INLINE_PIPELINE_KEY_WORDS {
            let mut buf = [0u32; INLINE_PIPELINE_KEY_WORDS];
            buf[..words.len()].copy_from_slice(words);
            Self::Inline {
                len: words.len() as u8,
                words: buf,
            }
        } else {
            Self::Heap(words.to_vec())
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[u32] {
        match self {
            Self::Inline { len, words } => &words[..(*len as usize)],
            Self::Heap(v) => v.as_slice(),
        }
    }
}

impl PartialEq for PipelineKeyWords {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for PipelineKeyWords {}

impl Hash for PipelineKeyWords {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}

impl Borrow<[u32]> for PipelineKeyWords {
    #[inline]
    fn borrow(&self) -> &[u32] {
        self.as_slice()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct ActiveTaskEntry {
    task_handle: u64,
    started: bool,
}

/// Pure-Rust state machine for `PipelineManager`'s active task table, executor toggle, and stats.
#[derive(Clone, Debug, Default)]
pub struct PipelineManagerState {
    active_tasks: HashMap<PipelineKeyWords, ActiveTaskEntry, FxBuildHasher>,
    has_executor: bool,
    stats: PipelineManagerStats,
}

impl PipelineManagerState {
    pub fn new(has_executor: bool) -> Self {
        Self {
            active_tasks: HashMap::with_hasher(FxBuildHasher::default()),
            has_executor,
            stats: PipelineManagerStats::default(),
        }
    }

    pub fn has_executor(&self) -> bool {
        self.has_executor
    }

    pub fn active_task_count(&self) -> usize {
        self.active_tasks.len()
    }

    pub fn stats(&self) -> PipelineManagerStats {
        self.stats
    }

    /// Looks up an existing active task by `UniqueKey` words (zero allocation via `Borrow<[u32]>`).
    /// Increments `num_preemptively_found_tasks` on hit, or `num_tasks_created` on miss
    /// (matching `PipelineManager::findOrCreateTask`).
    pub fn find_existing_task(&mut self, key: &[u32]) -> Option<u64> {
        if let Some(entry) = self.active_tasks.get(key) {
            self.stats.num_preemptively_found_tasks += 1;
            Some(entry.task_handle)
        } else {
            self.stats.num_tasks_created += 1;
            None
        }
    }

    /// Inserts a newly created task handle for `key`.
    pub fn insert_task(&mut self, key: &[u32], task_handle: u64) {
        self.active_tasks.insert(
            PipelineKeyWords::from_slice(key),
            ActiveTaskEntry {
                task_handle,
                started: false,
            },
        );
    }

    /// Marks a task as started (`fStarted` transition) so `get_work(false)` skips it.
    pub fn mark_task_started(&mut self, key: &[u32]) {
        if let Some(entry) = self.active_tasks.get_mut(key) {
            entry.started = true;
        }
    }

    /// Removes a completed task from the active table (`PipelineManager::removeTask`).
    pub fn remove_task(&mut self, key: &[u32]) -> Option<u64> {
        self.active_tasks.remove(key).map(|e| e.task_handle)
    }

    /// Returns an active task handle for work stealing or waiting (`PipelineManager::getWork`).
    /// When `incl_in_progress` is false, only returns a task whose `started` flag is false.
    pub fn get_work(&self, incl_in_progress: bool) -> Option<u64> {
        for entry in self.active_tasks.values() {
            if incl_in_progress || !entry.started {
                return Some(entry.task_handle);
            }
        }
        None
    }

    /// Decides which work list to enqueue onto if executor is active, or `None` for inline compile.
    pub fn select_work_list(&self, priority: PipelinePriority) -> Option<i32> {
        if self.has_executor {
            Some(priority.work_list())
        } else {
            None
        }
    }

    /// Disables executor submission (`PipelineManager::shutDown`).
    pub fn detach_executor(&mut self) {
        self.has_executor = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_manager_lifecycle_and_stats() {
        let mut mgr = PipelineManagerState::new(true);
        assert_eq!(mgr.select_work_list(PipelinePriority::High), Some(0));
        assert_eq!(mgr.select_work_list(PipelinePriority::Low), Some(1));

        let key1 = [1u32, 2, 3];
        assert_eq!(mgr.find_existing_task(&key1), None);
        mgr.insert_task(&key1, 0x100);
        assert_eq!(mgr.find_existing_task(&key1), Some(0x100));
        assert_eq!(mgr.stats().num_tasks_created, 1);
        assert_eq!(mgr.stats().num_preemptively_found_tasks, 1);

        assert_eq!(mgr.get_work(false), Some(0x100));
        mgr.mark_task_started(&key1);
        assert_eq!(mgr.get_work(false), None);
        assert_eq!(mgr.get_work(true), Some(0x100));

        assert_eq!(mgr.remove_task(&key1), Some(0x100));
        assert_eq!(mgr.active_task_count(), 0);

        // Oversized key (> 8 words) exercises PipelineKeyWords::Heap + Borrow<[u32]>.
        let big_key = [1u32, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        assert!(matches!(PipelineKeyWords::from_slice(&big_key), PipelineKeyWords::Heap(_)));
        assert_eq!(mgr.find_existing_task(&big_key), None);
        mgr.insert_task(&big_key, 0x200);
        assert_eq!(mgr.find_existing_task(&big_key), Some(0x200));
        mgr.mark_task_started(&big_key);
        assert_eq!(mgr.get_work(false), None);
        assert_eq!(mgr.remove_task(&big_key), Some(0x200));

        mgr.detach_executor();
        assert_eq!(mgr.select_work_list(PipelinePriority::High), None);
    }

    #[test]
    fn pipeline_info_and_desc_formatting() {
        let meta = PipelineInfoMeta::from_shader_info(
            DstReadStrategy::TextureCopy,
            3,
            true,
            0b11,
            pipeline_creation_flags::FOR_PRECOMPILATION,
            0xABCD,
            7,
        );
        assert!(meta.from_precompile);
        assert_eq!(meta.num_frag_textures_and_samplers, 3);
        assert_eq!(
            format_graphics_pipeline_desc("CoverBounds", "SolidColor SrcOver "),
            "CoverBounds - SolidColor SrcOver "
        );
    }
}
