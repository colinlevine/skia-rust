//! Safe Rust port of `GrOpsRenderPass.cpp` state machine, draw validation,
//! indirect draw polyfill planning, and index-pattern draw chunking.

/// Mirrors `GrOpsRenderPass::DrawPipelineStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum DrawPipelineStatus {
    Ok = 0,
    NotConfigured = 1,
    FailedToBind = 2,
}

impl DrawPipelineStatus {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Ok,
            2 => Self::FailedToBind,
            _ => Self::NotConfigured,
        }
    }
}

/// Mirrors `GrOpsRenderPass::DynamicStateStatus` (used in `SK_DEBUG`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum DynamicStateStatus {
    Disabled = 0,
    Uninitialized = 1,
    Configured = 2,
}

impl DynamicStateStatus {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Uninitialized,
            2 => Self::Configured,
            _ => Self::Disabled,
        }
    }
}

/// Result of `GrOpsRenderPass::bindPipeline` pre-check before calling backend `onBindPipeline`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindPipelinePreCheck {
    /// Proceed to `onBindPipeline`.
    Proceed,
    /// Too many vertex attributes for `caps->maxVertexAttributes()`; mark `FailedToBind`.
    ExceedsMaxVertexAttributes,
}

/// Validates vertex attribute count against `max_vertex_attributes`.
pub const fn check_bind_pipeline_attributes(
    num_vertex_attributes: i32,
    max_vertex_attributes: i32,
) -> BindPipelinePreCheck {
    if num_vertex_attributes > max_vertex_attributes {
        BindPipelinePreCheck::ExceedsMaxVertexAttributes
    } else {
        BindPipelinePreCheck::Proceed
    }
}

/// Dynamic state expectations computed after `onBindPipeline` succeeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundDynamicStates {
    pub scissor: DynamicStateStatus,
    pub texture_binding: DynamicStateStatus,
    pub has_index_buffer: bool,
    pub instance_buffer: DynamicStateStatus,
    pub vertex_buffer: DynamicStateStatus,
    pub pipeline_status: DrawPipelineStatus,
}

/// Computes post-`onBindPipeline` dynamic state statuses.
pub const fn compute_bound_dynamic_states(
    scissor_test_enabled: bool,
    has_textures: bool,
    has_instance_attributes: bool,
    has_vertex_attributes: bool,
) -> BoundDynamicStates {
    BoundDynamicStates {
        scissor: if scissor_test_enabled {
            DynamicStateStatus::Uninitialized
        } else {
            DynamicStateStatus::Disabled
        },
        texture_binding: if has_textures {
            DynamicStateStatus::Uninitialized
        } else {
            DynamicStateStatus::Disabled
        },
        has_index_buffer: false,
        instance_buffer: if has_instance_attributes {
            DynamicStateStatus::Uninitialized
        } else {
            DynamicStateStatus::Disabled
        },
        vertex_buffer: if has_vertex_attributes {
            DynamicStateStatus::Uninitialized
        } else {
            DynamicStateStatus::Disabled
        },
        pipeline_status: DrawPipelineStatus::Ok,
    }
}

/// Decision for `GrOpsRenderPass::prepareToDraw()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrepareToDrawDecision {
    pub ok: bool,
    pub inc_failed_draws: bool,
    pub issue_xfer_barrier: bool,
}

/// Evaluates `GrOpsRenderPass::prepareToDraw()` (where `xfer_barrier_type == 0` is `kNone`).
pub const fn plan_prepare_to_draw(
    status: DrawPipelineStatus,
    xfer_barrier_type: i32,
) -> PrepareToDrawDecision {
    match status {
        DrawPipelineStatus::Ok => PrepareToDrawDecision {
            ok: true,
            inc_failed_draws: false,
            issue_xfer_barrier: xfer_barrier_type != 0,
        },
        DrawPipelineStatus::NotConfigured | DrawPipelineStatus::FailedToBind => {
            PrepareToDrawDecision {
                ok: false,
                inc_failed_draws: true,
                issue_xfer_barrier: false,
            }
        }
    }
}

/// Whether `drawIndirect` should polyfill with instanced draw calls.
pub const fn should_polyfill_draw_indirect(native_draw_indirect_support: bool) -> bool {
    !native_draw_indirect_support
}

/// Whether `drawIndexedIndirect` should polyfill with indexed-instanced draw calls.
pub const fn should_polyfill_draw_indexed_indirect(
    native_draw_indirect_support: bool,
    native_draw_indexed_indirect_is_broken: bool,
) -> bool {
    !native_draw_indirect_support || native_draw_indexed_indirect_is_broken
}

/// Single chunk emitted by `GrOpsRenderPass::drawIndexPattern`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexPatternDrawChunk {
    pub index_count: i32,
    pub base_index: i32,
    pub min_index_value: u16,
    pub max_index_value: u16,
    pub base_vertex: i32,
}

/// Invokes `f` for each chunk of `GrOpsRenderPass::drawIndexPattern` with zero heap allocation.
/// Stops early and returns `false` if `f` returns `false`.
pub fn for_each_index_pattern_draw<F>(
    pattern_index_count: i32,
    pattern_repeat_count: i32,
    max_pattern_repetitions_in_index_buffer: i32,
    pattern_vertex_count: i32,
    base_vertex: i32,
    mut f: F,
) -> bool
where
    F: FnMut(IndexPatternDrawChunk) -> bool,
{
    if pattern_repeat_count <= 0 || max_pattern_repetitions_in_index_buffer <= 0 {
        return true;
    }
    let mut base_repetition = 0;
    while base_repetition < pattern_repeat_count {
        let repeat_count =
            (pattern_repeat_count - base_repetition).min(max_pattern_repetitions_in_index_buffer);
        let draw_index_count = repeat_count * pattern_index_count;
        let max_index_value = (pattern_vertex_count * repeat_count - 1) as u16;
        let chunk = IndexPatternDrawChunk {
            index_count: draw_index_count,
            base_index: 0,
            min_index_value: 0,
            max_index_value,
            base_vertex: pattern_vertex_count * base_repetition + base_vertex,
        };
        if !f(chunk) {
            return false;
        }
        base_repetition += repeat_count;
    }
    true
}

/// Plans all `drawIndexed` calls required by `GrOpsRenderPass::drawIndexPattern`.
pub fn plan_index_pattern_draws(
    pattern_index_count: i32,
    pattern_repeat_count: i32,
    max_pattern_repetitions_in_index_buffer: i32,
    pattern_vertex_count: i32,
    base_vertex: i32,
) -> Vec<IndexPatternDrawChunk> {
    let mut chunks = Vec::new();
    for_each_index_pattern_draw(
        pattern_index_count,
        pattern_repeat_count,
        max_pattern_repetitions_in_index_buffer,
        pattern_vertex_count,
        base_vertex,
        |c| {
            chunks.push(c);
            true
        },
    );
    chunks
}

/// Mirror of `GrDrawIndirectCommand` (`struct { uint32_t fVertexCount, fInstanceCount, fBaseVertex, fBaseInstance; }`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawIndirectCommand {
    pub vertex_count: u32,
    pub instance_count: u32,
    pub base_vertex: u32,
    pub base_instance: u32,
}

/// Mirror of `GrDrawIndexedIndirectCommand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawIndexedIndirectCommand {
    pub index_count: u32,
    pub instance_count: u32,
    pub base_index: u32,
    pub base_vertex: i32,
    pub base_instance: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_bind_checks_and_dynamic_state() {
        assert_eq!(
            check_bind_pipeline_attributes(16, 16),
            BindPipelinePreCheck::Proceed
        );
        assert_eq!(
            check_bind_pipeline_attributes(17, 16),
            BindPipelinePreCheck::ExceedsMaxVertexAttributes
        );

        let ds = compute_bound_dynamic_states(true, false, true, true);
        assert_eq!(ds.scissor, DynamicStateStatus::Uninitialized);
        assert_eq!(ds.texture_binding, DynamicStateStatus::Disabled);
        assert_eq!(ds.instance_buffer, DynamicStateStatus::Uninitialized);
        assert_eq!(ds.vertex_buffer, DynamicStateStatus::Uninitialized);
        assert!(!ds.has_index_buffer);
        assert_eq!(ds.pipeline_status, DrawPipelineStatus::Ok);
    }

    #[test]
    fn prepare_to_draw_and_polyfill_decisions() {
        let ok = plan_prepare_to_draw(DrawPipelineStatus::Ok, 1);
        assert!(ok.ok);
        assert!(!ok.inc_failed_draws);
        assert!(ok.issue_xfer_barrier);

        let fail = plan_prepare_to_draw(DrawPipelineStatus::FailedToBind, 1);
        assert!(!fail.ok);
        assert!(fail.inc_failed_draws);
        assert!(!fail.issue_xfer_barrier);

        assert!(should_polyfill_draw_indirect(false));
        assert!(!should_polyfill_draw_indirect(true));
        assert!(should_polyfill_draw_indexed_indirect(true, true));
        assert!(!should_polyfill_draw_indexed_indirect(true, false));
    }

    #[test]
    fn index_pattern_chunking_exact() {
        // 6 indices, 4 verts per quad; 10 quads total; buffer holds 4 quads.
        let chunks = plan_index_pattern_draws(6, 10, 4, 4, 100);
        assert_eq!(chunks.len(), 3);
        assert_eq!(
            chunks[0],
            IndexPatternDrawChunk {
                index_count: 24,
                base_index: 0,
                min_index_value: 0,
                max_index_value: 15,
                base_vertex: 100,
            }
        );
        assert_eq!(
            chunks[1],
            IndexPatternDrawChunk {
                index_count: 24,
                base_index: 0,
                min_index_value: 0,
                max_index_value: 15,
                base_vertex: 116,
            }
        );
        assert_eq!(
            chunks[2],
            IndexPatternDrawChunk {
                index_count: 12,
                base_index: 0,
                min_index_value: 0,
                max_index_value: 7,
                base_vertex: 132,
            }
        );
    }
}
