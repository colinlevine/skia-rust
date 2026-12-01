//! Safe Rust port of `GrDDLContext.cpp`, `GrDDLTask.cpp`,
//! `GrDeferredDisplayList.cpp`, and `GrDeferredDisplayListRecorder.cpp`.

use std::collections::VecDeque;

use crate::contexts::BackendApi;

/// Default capacity of `GrDDLContext::ProgramInfoMap` (`SkLRUCache(10)`).
pub const DDL_PROGRAM_INFO_MAP_CAPACITY: usize = 10;

/// Bitflags matching `GrInternalSurfaceFlags`.
pub mod internal_surface_flags {
    pub const NONE: u32 = 0;
    pub const READ_ONLY: u32 = 1 << 0;
    pub const GL_RT_FBOID_IS_0: u32 = 1 << 1;
    pub const REQUIRES_MANUAL_MSAA_RESOLVE: u32 = 1 << 2;
    pub const FRAMEBUFFER_ONLY: u32 = 1 << 3;
    pub const VK_RT_SUPPORTS_INPUT_ATTACHMENT: u32 = 1 << 4;
}

/// Returns whether `GrDDLContext::recordProgramInfo` supports recording program info
/// for the given backend (Metal and Direct3D require a live render target).
pub const fn backend_supports_ddl_program_recording(backend: BackendApi) -> bool {
    !matches!(backend, BackendApi::Metal | BackendApi::Direct3D)
}

/// Safe Rust port of `GrDDLContext::ProgramInfoMap` (`SkLRUCache<GrProgramDesc, const GrProgramInfo*>`
/// with capacity 10).
///
/// Exact `SkLRUCache` semantics:
/// - `find(key)` moves an existing entry to the head (most-recently-used).
/// - `add(key, val)`: if `find(key)` hits, it promotes the entry to head and does NOT overwrite value.
///   Otherwise inserts at head and evicts from tail while `len > capacity`.
/// - `iter_head_to_tail()` yields entries in exact `SkLRUCache::foreach` head-to-tail order.
#[derive(Clone, Debug)]
pub struct ProgramInfoLruMap {
    capacity: usize,
    /// Front = head (most-recently-used), back = tail (least-recently-used).
    entries: VecDeque<(Vec<u8>, usize)>,
}

impl ProgramInfoLruMap {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::with_capacity(capacity.min(64)),
        }
    }

    pub fn with_default_capacity() -> Self {
        Self::new(DDL_PROGRAM_INFO_MAP_CAPACITY)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Mirrors `ProgramInfoMap::add(desc, programInfo)`.
    /// Returns `true` if inserted as a new entry, `false` if already present (and promoted to head).
    pub fn add(&mut self, desc_bytes: &[u8], program_info_ptr: usize) -> bool {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k.as_slice() == desc_bytes) {
            // SkLRUCache::find moves found entry to head.
            if pos != 0 {
                if let Some(entry) = self.entries.remove(pos) {
                    self.entries.push_front(entry);
                }
            }
            return false;
        }

        self.entries.push_front((desc_bytes.to_vec(), program_info_ptr));
        while self.entries.len() > self.capacity {
            self.entries.pop_back();
        }
        true
    }

    /// Iterates entries from head to tail, matching `SkLRUCache::foreach`.
    pub fn iter_head_to_tail(&self) -> impl Iterator<Item = (&[u8], usize)> {
        self.entries.iter().map(|(k, v)| (k.as_slice(), *v))
    }

    /// Clears all entries.
    pub fn reset(&mut self) {
        self.entries.clear();
    }
}

/// Inputs for `GrDeferredDisplayListRecorder::init()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DdlRecorderInitInput {
    pub characterization_valid: bool,
    pub backend: BackendApi,
    pub uses_gl_fbo0: bool,
    pub is_textureable: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub vulkan_secondary_cb_compatible: bool,
    pub bottom_left_origin: bool,
    pub sample_count: i32,
    pub caps_msaa_resolves_automatically: bool,
}

/// Output of `plan_ddl_recorder_init()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DdlRecorderInitPlan {
    pub valid: bool,
    pub surface_flags: u32,
    pub include_texture_info: bool,
}

/// Validates characterization compatibility and computes `GrInternalSurfaceFlags` for
/// `GrDeferredDisplayListRecorder::init()`.
pub const fn plan_ddl_recorder_init(inp: DdlRecorderInitInput) -> DdlRecorderInitPlan {
    if !inp.characterization_valid {
        return DdlRecorderInitPlan {
            valid: false,
            surface_flags: internal_surface_flags::NONE,
            include_texture_info: false,
        };
    }

    if inp.uses_gl_fbo0 {
        if !matches!(inp.backend, BackendApi::OpenGL) || inp.is_textureable {
            return DdlRecorderInitPlan {
                valid: false,
                surface_flags: internal_surface_flags::NONE,
                include_texture_info: false,
            };
        }
    }

    if inp.vk_rt_supports_input_attachment && !matches!(inp.backend, BackendApi::Vulkan) {
        return DdlRecorderInitPlan {
            valid: false,
            surface_flags: internal_surface_flags::NONE,
            include_texture_info: false,
        };
    }

    if inp.vulkan_secondary_cb_compatible
        && (inp.uses_gl_fbo0
            || inp.vk_rt_supports_input_attachment
            || inp.is_textureable
            || inp.bottom_left_origin)
    {
        return DdlRecorderInitPlan {
            valid: false,
            surface_flags: internal_surface_flags::NONE,
            include_texture_info: false,
        };
    }

    let mut surface_flags = internal_surface_flags::NONE;
    if inp.uses_gl_fbo0 {
        surface_flags |= internal_surface_flags::GL_RT_FBOID_IS_0;
    } else if inp.sample_count > 1
        && !inp.caps_msaa_resolves_automatically
        && inp.is_textureable
    {
        surface_flags |= internal_surface_flags::REQUIRES_MANUAL_MSAA_RESOLVE;
    }

    if inp.vk_rt_supports_input_attachment {
        surface_flags |= internal_surface_flags::VK_RT_SUPPORTS_INPUT_ATTACHMENT;
    }

    DdlRecorderInitPlan {
        valid: true,
        surface_flags,
        include_texture_info: inp.is_textureable,
    }
}

/// Bounds check for `GrDeferredDisplayList::ProgramIterator::compile()`.
pub const fn program_iterator_can_compile(
    has_direct_context: bool,
    index: i32,
    program_data_count: usize,
) -> bool {
    has_direct_context && index >= 0 && (index as usize) < program_data_count
}

/// Done check for `GrDeferredDisplayList::ProgramIterator::done()`.
pub const fn program_iterator_done(index: i32, program_data_count: usize) -> bool {
    index >= program_data_count as i32
}

/// Formats `GrDDLTask::dump()` sub-task label (`sub-task %d/%d`).
pub fn format_ddl_subtask_label(index: i32, total: i32) -> String {
    format!("sub-task {}/{}", index, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_info_lru_dedup_promotion_and_eviction() {
        let mut map = ProgramInfoLruMap::new(3);
        assert!(map.add(b"a", 1));
        assert!(map.add(b"b", 2));
        assert!(map.add(b"c", 3));
        // Order head->tail: c, b, a
        let vals: Vec<usize> = map.iter_head_to_tail().map(|(_, v)| v).collect();
        assert_eq!(vals, vec![3, 2, 1]);

        // Re-adding "a" does NOT overwrite and promotes "a" to head -> order: a, c, b
        assert!(!map.add(b"a", 99));
        let vals2: Vec<usize> = map.iter_head_to_tail().map(|(_, v)| v).collect();
        assert_eq!(vals2, vec![1, 3, 2]);

        // Adding "d" evicts tail ("b") -> order: d, a, c
        assert!(map.add(b"d", 4));
        let vals3: Vec<usize> = map.iter_head_to_tail().map(|(_, v)| v).collect();
        assert_eq!(vals3, vec![4, 1, 3]);
    }

    #[test]
    fn ddl_recorder_init_validation_and_flags() {
        let ok_vk = plan_ddl_recorder_init(DdlRecorderInitInput {
            characterization_valid: true,
            backend: BackendApi::Vulkan,
            uses_gl_fbo0: false,
            is_textureable: true,
            vk_rt_supports_input_attachment: true,
            vulkan_secondary_cb_compatible: false,
            bottom_left_origin: false,
            sample_count: 4,
            caps_msaa_resolves_automatically: false,
        });
        assert!(ok_vk.valid);
        assert!(ok_vk.include_texture_info);
        assert_eq!(
            ok_vk.surface_flags,
            internal_surface_flags::REQUIRES_MANUAL_MSAA_RESOLVE
                | internal_surface_flags::VK_RT_SUPPORTS_INPUT_ATTACHMENT
        );

        let ok_gl_fbo0 = plan_ddl_recorder_init(DdlRecorderInitInput {
            characterization_valid: true,
            backend: BackendApi::OpenGL,
            uses_gl_fbo0: true,
            is_textureable: false,
            vk_rt_supports_input_attachment: false,
            vulkan_secondary_cb_compatible: false,
            bottom_left_origin: true,
            sample_count: 4,
            caps_msaa_resolves_automatically: false,
        });
        assert!(ok_gl_fbo0.valid);
        assert!(!ok_gl_fbo0.include_texture_info);
        assert_eq!(ok_gl_fbo0.surface_flags, internal_surface_flags::GL_RT_FBOID_IS_0);

        // Secondary CB with bottom-left origin is rejected.
        let bad_sec_cb = plan_ddl_recorder_init(DdlRecorderInitInput {
            characterization_valid: true,
            backend: BackendApi::Vulkan,
            uses_gl_fbo0: false,
            is_textureable: false,
            vk_rt_supports_input_attachment: false,
            vulkan_secondary_cb_compatible: true,
            bottom_left_origin: true,
            sample_count: 1,
            caps_msaa_resolves_automatically: false,
        });
        assert!(!bad_sec_cb.valid);
    }

    #[test]
    fn backend_ddl_recording_and_iterator() {
        assert!(backend_supports_ddl_program_recording(BackendApi::OpenGL));
        assert!(backend_supports_ddl_program_recording(BackendApi::Vulkan));
        assert!(backend_supports_ddl_program_recording(BackendApi::Mock));
        assert!(!backend_supports_ddl_program_recording(BackendApi::Metal));
        assert!(!backend_supports_ddl_program_recording(BackendApi::Direct3D));

        assert!(program_iterator_can_compile(true, 0, 2));
        assert!(!program_iterator_can_compile(false, 0, 2));
        assert!(!program_iterator_can_compile(true, 2, 2));
        assert!(!program_iterator_done(1, 2));
        assert!(program_iterator_done(2, 2));
    }
}
