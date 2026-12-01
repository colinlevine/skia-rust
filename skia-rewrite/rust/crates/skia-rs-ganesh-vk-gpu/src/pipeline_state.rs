//! Safe Rust port of `GrVkPipelineState.cpp`, `GrVkPipelineStateBuilder.cpp`,
//! `GrVkPipelineStateCache.cpp`, and `GrVkMSAALoadManager.cpp`.
//!
//! Covers RTAdjust/RTFlip uniform math, sampler descriptor binding strategy, persistent shader
//! cache key/tag dispatch, pipeline layout & subpass selection, LRU pipeline state caching and
//! statistics, and MSAA resolve-to-MSAA load shaders and NDC transform computation.

use std::collections::VecDeque;

use crate::vk_constants::*;

/// SkSL vertex shader source used by `GrVkMSAALoadManager::createMSAALoadProgram()`.
pub const MSAA_LOAD_VERT_SKSL: &str = "layout(vulkan, set=0, binding=0) uniform vertexUniformBuffer {half4 uPosXform;}void main() {float2 position = float2(sk_VertexID >> 1, sk_VertexID & 1);sk_Position.xy = position * uPosXform.xy + uPosXform.zw;sk_Position.zw = half2(0, 1);}";

/// Exact SkSL vertex shader string (with `;` after uniform block) matching `GrVkMSAALoadManager.cpp`.
pub const MSAA_LOAD_VERT_SKSL_EXACT: &str = concat!(
    "layout(vulkan, set=0, binding=0) uniform vertexUniformBuffer {",
    "half4 uPosXform;",
    "};",
    "void main() {",
    "float2 position = float2(sk_VertexID >> 1, sk_VertexID & 1);",
    "sk_Position.xy = position * uPosXform.xy + uPosXform.zw;",
    "sk_Position.zw = half2(0, 1);",
    "}"
);

/// Exact SkSL fragment shader string matching `GrVkMSAALoadManager.cpp`.
pub const MSAA_LOAD_FRAG_SKSL_EXACT: &str = concat!(
    "layout(vulkan, input_attachment_index=0, set=2, binding=0) subpassInput uInput;",
    "void main() {",
    "sk_FragColor = subpassLoad(uInput);",
    "}"
);

/// Layout qualifier added to secondary fragment color output in `GrVkPipelineStateBuilder`.
pub const FRAG_SECONDARY_COLOR_LAYOUT_QUALIFIER: &str = "location = 0, index = 1";

/// Computes RTAdjust (`float4`) and RTFlip (`float2`) vectors for Vulkan NDC.
///
/// Exact port of `GrVkPipelineState::setRenderTargetState()` +
/// `SkSL::Compiler::GetRTAdjustVector()` / `GetRTFlipVector()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderTargetUniformVectors {
    pub rt_adjust: [f32; 4],
    pub rt_flip: [f32; 2],
}

#[inline]
pub fn compute_rt_adjust_and_flip(
    width: i32,
    height: i32,
    origin: i32,
) -> RenderTargetUniformVectors {
    let flip = origin == GR_SURFACE_ORIGIN_BOTTOM_LEFT;
    let mut rt_adjust = [2.0f32 / (width as f32), -1.0f32, 2.0f32 / (height as f32), -1.0f32];
    if flip {
        rt_adjust[2] = -rt_adjust[2];
        rt_adjust[3] = -rt_adjust[3];
    }
    let rt_flip = if flip {
        [height as f32, -1.0f32]
    } else {
        [0.0f32, 1.0f32]
    };
    RenderTargetUniformVectors { rt_adjust, rt_flip }
}

/// Persistent shader cache dispatch decision in `GrVkPipelineStateBuilder::finalize()`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderCacheLoadAction {
    CompileFromGeneratedSksl = 0,
    LoadSpirvFromCache = 1,
    CompileFromCachedSksl = 2,
}

#[inline]
pub const fn classify_persistent_cache_shader_tag(tag: u32) -> ShaderCacheLoadAction {
    if tag == SPIRV_CACHE_TAG {
        ShaderCacheLoadAction::LoadSpirvFromCache
    } else if tag == SKSL_CACHE_TAG {
        ShaderCacheLoadAction::CompileFromCachedSksl
    } else {
        ShaderCacheLoadAction::CompileFromGeneratedSksl
    }
}

/// Persistent cache key length for Vulkan SPIR-V/SkSL shaders (`initialKeyLength + 4` to include
/// the `kShader_PersistentCacheKeyType` word).
#[inline]
pub const fn persistent_shader_cache_key_length(initial_key_length: usize) -> usize {
    initial_key_length + 4
}

/// Selects the cache tag (`'SPRV'` or `'SKSL'`) when storing compiled shaders.
#[inline]
pub const fn select_cache_store_tag(is_binary: bool) -> u32 {
    if is_binary {
        SPIRV_CACHE_TAG
    } else {
        SKSL_CACHE_TAG
    }
}

/// Planned `VkPipelineLayoutCreateInfo` counts and push constant range.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineLayoutPlan {
    pub set_layout_count: u32,
    pub push_constant_range_count: u32,
    pub push_constant_stage_flags: u32,
    pub push_constant_offset: u32,
    pub push_constant_size: u32,
}

/// Computes `VkPipelineLayoutCreateInfo` parameters matching `GrVkPipelineStateBuilder::finalize()`.
#[inline]
pub const fn plan_pipeline_layout(
    render_pass_barriers: u32,
    use_push_constants: bool,
    current_uniform_offset: u32,
    push_constant_stage_flags: u32,
) -> PipelineLayoutPlan {
    let uses_input = (render_pass_barriers & GR_XFER_BARRIER_FLAG_TEXTURE) != 0;
    let set_layout_count = if uses_input {
        VK_DESC_SET_COUNT
    } else {
        VK_DESC_SET_COUNT - 1
    };
    if use_push_constants {
        PipelineLayoutPlan {
            set_layout_count,
            push_constant_range_count: 1,
            push_constant_stage_flags,
            push_constant_offset: 0,
            push_constant_size: current_uniform_offset,
        }
    } else {
        PipelineLayoutPlan {
            set_layout_count,
            push_constant_range_count: 0,
            push_constant_stage_flags: 0,
            push_constant_offset: 0,
            push_constant_size: 0,
        }
    }
}

/// Computes the graphics pipeline subpass index (`0` normally, `1` when preceded by resolve load).
#[inline]
pub const fn compute_pipeline_subpass(
    override_subpass_for_resolve_load: bool,
    color_load_op: u32,
    will_use_discardable_msaa: bool,
) -> u32 {
    if override_subpass_for_resolve_load
        || (color_load_op == GR_LOAD_OP_LOAD && will_use_discardable_msaa)
    {
        1
    } else {
        0
    }
}

/// Computes `GrCaps::ProgramDescOverrideFlags` for `PipelineStateCache::findOrCreatePipelineState()`.
#[inline]
pub const fn compute_program_desc_override_flags(override_subpass_for_resolve_load: bool) -> u32 {
    if override_subpass_for_resolve_load {
        PROGRAM_DESC_OVERRIDE_VULKAN_RESOLVE_LOAD_SUBPASS
    } else {
        PROGRAM_DESC_OVERRIDE_NONE
    }
}

/// Sampler descriptor set binding path in `GrVkPipelineState::setAndBindTextures()`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SamplerBindingAction {
    NoSamplers = 0,
    UseCachedSingleDescSet = 1,
    AllocateAndUpdateDescSet = 2,
}

#[inline]
pub const fn plan_sampler_binding(
    num_samplers: i32,
    has_cached_single_ds: bool,
) -> SamplerBindingAction {
    if num_samplers <= 0 {
        SamplerBindingAction::NoSamplers
    } else if num_samplers == 1 && has_cached_single_ds {
        SamplerBindingAction::UseCachedSingleDescSet
    } else {
        SamplerBindingAction::AllocateAndUpdateDescSet
    }
}

/// Draw parameters for `GrVkMSAALoadManager::loadMSAAFromResolve()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MsaaLoadDrawParams {
    pub viewport: VkViewportData,
    pub scissor: VkRect2DData,
    pub pos_xform: [f32; 4],
    pub vertex_count: u32,
    pub instance_count: u32,
}

/// Computes viewport, scissor, and NDC `uPosXform` for loading a resolve attachment into MSAA.
/// Matches `GrVkMSAALoadManager::loadMSAAFromResolve()`.
#[inline]
pub fn compute_msaa_load_draw_params(dst_w: i32, dst_h: i32, rect: IRect) -> MsaaLoadDrawParams {
    let w = rect.width();
    let h = rect.height();
    let dw = dst_w as f32;
    let dh = dst_h as f32;

    let dx0 = 2.0f32 * (rect.left as f32) / dw - 1.0f32;
    let dx1 = 2.0f32 * ((rect.left + w) as f32) / dw - 1.0f32;
    let dy0 = 2.0f32 * (rect.top as f32) / dh - 1.0f32;
    let dy1 = 2.0f32 * ((rect.top + h) as f32) / dh - 1.0f32;

    MsaaLoadDrawParams {
        viewport: VkViewportData {
            x: 0.0,
            y: 0.0,
            width: dw,
            height: dh,
            min_depth: 0.0,
            max_depth: 1.0,
        },
        scissor: VkRect2DData {
            offset_x: 0,
            offset_y: 0,
            extent_width: dst_w as u32,
            extent_height: dst_h as u32,
        },
        pos_xform: [dx1 - dx0, dy1 - dy0, dx0, dy0],
        vertex_count: 4,
        instance_count: 1,
    }
}

/// Pure safe Rust LRU pipeline state cache with hit/miss/failure statistics modeling
/// `GrVkResourceProvider::PipelineStateCache`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineCacheStats {
    pub inline_hits: u32,
    pub inline_misses: u32,
    pub inline_failures: u32,
    pub pre_hits: u32,
    pub pre_misses: u32,
    pub pre_failures: u32,
}

impl PipelineCacheStats {
    pub fn total_requests(&self) -> u32 {
        self.inline_hits + self.inline_misses + self.pre_hits + self.pre_misses
    }

    pub fn total_misses(&self) -> u32 {
        self.inline_misses + self.pre_misses
    }

    pub fn miss_percentage(&self) -> f32 {
        let total = self.total_requests();
        if total > 0 {
            100.0 * (self.total_misses() as f32) / (total as f32)
        } else {
            0.0
        }
    }
}

/// Bounded LRU cache preserving MRU-front eviction semantics matching `SkLRUCache`.
#[derive(Debug)]
pub struct LruPipelineStateCache<K, V> {
    max_entries: usize,
    entries: VecDeque<(K, V)>,
    pub stats: PipelineCacheStats,
}

impl<K: Eq, V> LruPipelineStateCache<K, V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            entries: VecDeque::new(),
            stats: PipelineCacheStats::default(),
        }
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn reset(&mut self) {
        self.entries.clear();
    }

    pub fn find(&mut self, key: &K) -> Option<&V> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let item = self.entries.remove(pos)?;
        self.entries.push_front(item);
        self.entries.front().map(|(_, v)| v)
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<(K, V)> {
        let mut evicted = None;
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        } else if self.max_entries > 0 && self.entries.len() >= self.max_entries {
            evicted = self.entries.pop_back();
        }
        if self.max_entries > 0 {
            self.entries.push_front((key, value));
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rt_adjust_and_flip_top_and_bottom_left() {
        let tl = compute_rt_adjust_and_flip(200, 100, GR_SURFACE_ORIGIN_TOP_LEFT);
        assert_eq!(tl.rt_adjust, [0.01, -1.0, 0.02, -1.0]);
        assert_eq!(tl.rt_flip, [0.0, 1.0]);

        let bl = compute_rt_adjust_and_flip(200, 100, GR_SURFACE_ORIGIN_BOTTOM_LEFT);
        assert_eq!(bl.rt_adjust, [0.01, -1.0, -0.02, 1.0]);
        assert_eq!(bl.rt_flip, [100.0, -1.0]);
    }

    #[test]
    fn builder_layout_subpass_and_cache_tags() {
        assert_eq!(
            classify_persistent_cache_shader_tag(SPIRV_CACHE_TAG),
            ShaderCacheLoadAction::LoadSpirvFromCache
        );
        assert_eq!(
            classify_persistent_cache_shader_tag(SKSL_CACHE_TAG),
            ShaderCacheLoadAction::CompileFromCachedSksl
        );
        assert_eq!(
            classify_persistent_cache_shader_tag(0),
            ShaderCacheLoadAction::CompileFromGeneratedSksl
        );
        assert_eq!(persistent_shader_cache_key_length(24), 28);
        assert_eq!(select_cache_store_tag(true), SPIRV_CACHE_TAG);
        assert_eq!(select_cache_store_tag(false), SKSL_CACHE_TAG);

        let lp = plan_pipeline_layout(GR_XFER_BARRIER_FLAG_TEXTURE, true, 64, 0x11);
        assert_eq!(lp.set_layout_count, 3);
        assert_eq!(lp.push_constant_range_count, 1);
        assert_eq!(lp.push_constant_size, 64);

        let lp2 = plan_pipeline_layout(GR_XFER_BARRIER_FLAG_NONE, false, 128, 0x11);
        assert_eq!(lp2.set_layout_count, 2);
        assert_eq!(lp2.push_constant_range_count, 0);

        assert_eq!(compute_pipeline_subpass(true, GR_LOAD_OP_CLEAR, false), 1);
        assert_eq!(compute_pipeline_subpass(false, GR_LOAD_OP_LOAD, true), 1);
        assert_eq!(compute_pipeline_subpass(false, GR_LOAD_OP_CLEAR, true), 0);
        assert_eq!(
            compute_program_desc_override_flags(true),
            PROGRAM_DESC_OVERRIDE_VULKAN_RESOLVE_LOAD_SUBPASS
        );
    }

    #[test]
    fn msaa_load_draw_params_and_lru_cache() {
        let p = compute_msaa_load_draw_params(100, 200, IRect::new(25, 50, 75, 150));
        assert_eq!(p.viewport.width, 100.0);
        assert_eq!(p.viewport.height, 200.0);
        assert_eq!(p.scissor.extent_width, 100);
        assert_eq!(p.scissor.extent_height, 200);
        // dx0 = -0.5, dx1 = 0.5 -> width 1.0; dy0 = -0.5, dy1 = 0.5 -> height 1.0
        assert!((p.pos_xform[0] - 1.0).abs() < 1e-6);
        assert!((p.pos_xform[1] - 1.0).abs() < 1e-6);
        assert!((p.pos_xform[2] - (-0.5)).abs() < 1e-6);
        assert!((p.pos_xform[3] - (-0.5)).abs() < 1e-6);
        assert_eq!((p.vertex_count, p.instance_count), (4, 1));

        let mut cache = LruPipelineStateCache::new(2);
        assert_eq!(cache.insert(1, "a"), None);
        assert_eq!(cache.insert(2, "b"), None);
        assert_eq!(cache.find(&1), Some(&"a"));
        // 2 is now LRU, so inserting 3 evicts 2
        assert_eq!(cache.insert(3, "c"), Some((2, "b")));
        assert_eq!(cache.count(), 2);
        cache.reset();
        assert_eq!(cache.count(), 0);
    }
}
