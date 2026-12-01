//! Safe Rust port of `src/gpu/ganesh/gl/GrGLOpsRenderPass.cpp`.
//!
//! Handles DMSAA load/store planning, pipeline bounds computation, deferred vs eager vertex and
//! instance buffer binding rules, draw/indexed/instanced/indirect dispatch planning, and
//! ANGLE/WebGL multi-draw command batch unpacking.

use crate::gl_constants::{IRect, LoadOp, MultiDrawType, NativeRect, StoreOp, SurfaceOrigin};

pub const MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH: usize = 128;

// ============================================================================
// 1. DMSAA Load/Store & Begin/End Planning
// ============================================================================

/// Exact port of `GrGLOpsRenderPass::dmsaaLoadStoreBounds`.
pub const fn dmsaa_load_store_bounds(
    origin: SurfaceOrigin,
    rt_width: i32,
    rt_height: i32,
    content_bounds: IRect,
    resolves_must_be_full_size: bool,
) -> NativeRect {
    let rect = if resolves_must_be_full_size {
        IRect::make_wh(rt_width, rt_height)
    } else {
        content_bounds
    };
    NativeRect::make_relative_to(origin, rt_height, rect)
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BeginDmsaaLoadAction {
    None = 0,
    ResolveSingleToMsaa = 1,
    DrawSingleIntoMsaa = 2,
}

/// Exact port of `GrGLOpsRenderPass::onBegin` DMSAA pre-load decision.
pub const fn plan_begin_dmsaa_load(
    use_multisample_fbo: bool,
    color_load_op: LoadOp,
    has_dynamic_msaa_attachment: bool,
    can_resolve_single_to_msaa: bool,
) -> BeginDmsaaLoadAction {
    if use_multisample_fbo
        && matches!(color_load_op, LoadOp::Load)
        && has_dynamic_msaa_attachment
    {
        if can_resolve_single_to_msaa {
            BeginDmsaaLoadAction::ResolveSingleToMsaa
        } else {
            BeginDmsaaLoadAction::DrawSingleIntoMsaa
        }
    } else {
        BeginDmsaaLoadAction::None
    }
}

/// Exact port of `GrGLOpsRenderPass::onEnd` DMSAA post-store resolve decision.
pub const fn should_end_dmsaa_resolve(
    use_multisample_fbo: bool,
    color_store_op: StoreOp,
    has_dynamic_msaa_attachment: bool,
) -> bool {
    use_multisample_fbo
        && matches!(color_store_op, StoreOp::Store)
        && has_dynamic_msaa_attachment
}

// ============================================================================
// 2. Pipeline Bounds & Buffer Binding Decisions
// ============================================================================

/// Exact port of `fCurrentPipelineBounds` computation in `GrGLOpsRenderPass::onBindPipeline`.
pub fn compute_pipeline_bounds(
    rt_width: i32,
    rt_height: i32,
    has_dst_read_bounds: bool,
    dst_read_bounds: IRect,
) -> IRect {
    let full = IRect::make_wh(rt_width, rt_height);
    if !has_dst_read_bounds {
        return full;
    }
    full.intersect(&dst_read_bounds).unwrap_or(IRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    })
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BindBuffersPlan {
    pub bind_instance_now: bool,
    pub bind_vertex_now: bool,
}

/// Exact port of deferred-vs-eager binding rules in `GrGLOpsRenderPass::onBindBuffers`.
pub const fn plan_bind_buffers(
    base_vertex_base_instance_support: bool,
    draw_arrays_base_vertex_is_broken: bool,
    has_index_buffer: bool,
    has_instance_buffer: bool,
    instance_buffer_is_cpu: bool,
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
) -> BindBuffersPlan {
    let bind_instance_now =
        base_vertex_base_instance_support && (!has_instance_buffer || !instance_buffer_is_cpu);
    let bind_vertex_now = (!has_vertex_buffer || !vertex_buffer_is_cpu)
        && ((has_index_buffer && base_vertex_base_instance_support)
            || (!has_index_buffer && !draw_arrays_base_vertex_is_broken));
    BindBuffersPlan {
        bind_instance_now,
        bind_vertex_now,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RebaseVertexPlan {
    pub need_rebind: bool,
    pub effective_base_vertex: i32,
}

/// Exact port of `GrGLOpsRenderPass::rebaseVertexBufferForDrawArrays`.
pub const fn plan_rebase_vertex_for_draw_arrays(
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
    draw_arrays_base_vertex_is_broken: bool,
    base_vertex: i32,
) -> RebaseVertexPlan {
    let rebase = (has_vertex_buffer && vertex_buffer_is_cpu) || draw_arrays_base_vertex_is_broken;
    if rebase {
        RebaseVertexPlan {
            need_rebind: true,
            effective_base_vertex: 0,
        }
    } else {
        RebaseVertexPlan {
            need_rebind: false,
            effective_base_vertex: base_vertex,
        }
    }
}

/// Computes `offsetForBaseIndex(baseIndex)` in bytes/address space.
pub const fn compute_index_buffer_address(
    has_index_buffer: bool,
    index_buffer_is_cpu: bool,
    cpu_data_addr: usize,
    base_index: i32,
) -> usize {
    let byte_offset = (base_index as isize * 2) as usize;
    if has_index_buffer && index_buffer_is_cpu {
        cpu_data_addr.wrapping_add(byte_offset)
    } else {
        byte_offset
    }
}

/// Computes `buffer_offset_to_gl_address` for indirect draw buffers.
pub const fn compute_indirect_buffer_address(
    is_cpu_buffer: bool,
    cpu_data_addr: usize,
    offset: usize,
) -> usize {
    if is_cpu_buffer {
        cpu_data_addr.wrapping_add(offset)
    } else {
        offset
    }
}

// ============================================================================
// 3. DrawIndexed, DrawInstanced, DrawIndexedInstanced & Indirect Planning
// ============================================================================

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DrawIndexedMethod {
    DrawElementsInstancedBaseVertexBaseInstance = 0,
    DrawRangeElements = 1,
    DrawElements = 2,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawIndexedPlan {
    pub rebind_vertex_buffer: bool,
    pub method: DrawIndexedMethod,
}

/// Exact port of `GrGLOpsRenderPass::onDrawIndexed` dispatch logic.
pub const fn plan_draw_indexed(
    base_vertex_base_instance_support: bool,
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
    base_vertex: i32,
    draw_range_elements_support: bool,
) -> DrawIndexedPlan {
    let can_use_base_vertex =
        base_vertex_base_instance_support && (!has_vertex_buffer || !vertex_buffer_is_cpu);
    if can_use_base_vertex {
        if base_vertex != 0 {
            return DrawIndexedPlan {
                rebind_vertex_buffer: false,
                method: DrawIndexedMethod::DrawElementsInstancedBaseVertexBaseInstance,
            };
        }
        return DrawIndexedPlan {
            rebind_vertex_buffer: false,
            method: if draw_range_elements_support {
                DrawIndexedMethod::DrawRangeElements
            } else {
                DrawIndexedMethod::DrawElements
            },
        };
    }

    DrawIndexedPlan {
        rebind_vertex_buffer: true,
        method: if draw_range_elements_support {
            DrawIndexedMethod::DrawRangeElements
        } else {
            DrawIndexedMethod::DrawElements
        },
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawInstancedFlags {
    pub can_use_base_vertex: bool,
    pub can_use_base_instance: bool,
    pub effective_base_vertex: i32,
}

/// Plans baseVertex/baseInstance capabilities for `onDrawInstanced` and `onDrawIndexedInstanced`.
pub const fn plan_draw_instanced_flags(
    base_vertex_base_instance_support: bool,
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
    has_instance_buffer: bool,
    instance_buffer_is_cpu: bool,
    base_vertex: i32,
) -> DrawInstancedFlags {
    let can_use_base_vertex =
        base_vertex_base_instance_support && (!has_vertex_buffer || !vertex_buffer_is_cpu);
    let can_use_base_instance =
        base_vertex_base_instance_support && (!has_instance_buffer || !instance_buffer_is_cpu);
    DrawInstancedFlags {
        can_use_base_vertex,
        can_use_base_instance,
        effective_base_vertex: if can_use_base_vertex { base_vertex } else { 0 },
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IndirectDrawStrategy {
    AngleOrWebGL = 0,
    MultiDrawIndirect = 1,
    LoopSingleIndirect = 2,
}

/// Exact port of `onDrawIndirect` and `onDrawIndexedIndirect` dispatch strategy.
pub const fn plan_indirect_draw_strategy(
    multi_draw_type: MultiDrawType,
    draw_count: i32,
) -> IndirectDrawStrategy {
    match multi_draw_type {
        MultiDrawType::AngleOrWebGL => IndirectDrawStrategy::AngleOrWebGL,
        MultiDrawType::MultiDrawIndirect if draw_count > 1 => {
            IndirectDrawStrategy::MultiDrawIndirect
        }
        _ => IndirectDrawStrategy::LoopSingleIndirect,
    }
}

/// Matches `GrDrawIndirectCommand` (16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawIndirectCommand {
    pub vertex_count: u32,
    pub instance_count: u32,
    pub base_vertex: i32,
    pub base_instance: u32,
}

const _: () = assert!(std::mem::size_of::<DrawIndirectCommand>() == 16);

/// Matches `GrDrawIndexedIndirectCommand` (20 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawIndexedIndirectCommand {
    pub index_count: u32,
    pub instance_count: u32,
    pub base_index: u32,
    pub base_vertex: i32,
    pub base_instance: u32,
}

const _: () = assert!(std::mem::size_of::<DrawIndexedIndirectCommand>() == 20);

/// Unpacks up to `MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH` `DrawIndirectCommand` records into SoA arrays
/// for `glMultiDrawArraysInstancedBaseInstance` / `glDrawArraysInstancedBaseInstance`.
pub fn unpack_indirect_arrays_batch(
    cmds: &[DrawIndirectCommand],
    firsts: &mut [i32],
    counts: &mut [i32],
    instance_counts: &mut [i32],
    base_instances: &mut [u32],
) -> usize {
    let n = cmds
        .len()
        .min(MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH)
        .min(firsts.len())
        .min(counts.len())
        .min(instance_counts.len())
        .min(base_instances.len());
    for i in 0..n {
        let cmd = cmds[i];
        firsts[i] = cmd.base_vertex;
        counts[i] = cmd.vertex_count as i32;
        instance_counts[i] = cmd.instance_count as i32;
        base_instances[i] = cmd.base_instance;
    }
    n
}

/// Unpacks up to `MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH` `DrawIndexedIndirectCommand` records into SoA
/// arrays for `glMultiDrawElementsInstancedBaseVertexBaseInstance`.
#[allow(clippy::too_many_arguments)]
pub fn unpack_indexed_indirect_batch(
    cmds: &[DrawIndexedIndirectCommand],
    has_index_buffer: bool,
    index_buffer_is_cpu: bool,
    cpu_index_addr: usize,
    counts: &mut [i32],
    indices_addrs: &mut [usize],
    instance_counts: &mut [i32],
    base_vertices: &mut [i32],
    base_instances: &mut [u32],
) -> usize {
    let n = cmds
        .len()
        .min(MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH)
        .min(counts.len())
        .min(indices_addrs.len())
        .min(instance_counts.len())
        .min(base_vertices.len())
        .min(base_instances.len());
    for i in 0..n {
        let cmd = cmds[i];
        counts[i] = cmd.index_count as i32;
        indices_addrs[i] = compute_index_buffer_address(
            has_index_buffer,
            index_buffer_is_cpu,
            cpu_index_addr,
            cmd.base_index as i32,
        );
        instance_counts[i] = cmd.instance_count as i32;
        base_vertices[i] = cmd.base_vertex;
        base_instances[i] = cmd.base_instance;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dmsaa_bounds_and_actions() {
        let content = IRect::make_xywh(10, 20, 30, 40);
        let full = dmsaa_load_store_bounds(SurfaceOrigin::BottomLeft, 200, 100, content, true);
        assert_eq!(
            full,
            NativeRect {
                x: 0,
                y: 0,
                width: 200,
                height: 100
            }
        );
        let partial = dmsaa_load_store_bounds(SurfaceOrigin::BottomLeft, 200, 100, content, false);
        assert_eq!(
            partial,
            NativeRect {
                x: 10,
                y: 40,
                width: 30,
                height: 40
            }
        );

        assert_eq!(
            plan_begin_dmsaa_load(true, LoadOp::Load, true, true),
            BeginDmsaaLoadAction::ResolveSingleToMsaa
        );
        assert_eq!(
            plan_begin_dmsaa_load(true, LoadOp::Load, true, false),
            BeginDmsaaLoadAction::DrawSingleIntoMsaa
        );
        assert_eq!(
            plan_begin_dmsaa_load(true, LoadOp::Clear, true, true),
            BeginDmsaaLoadAction::None
        );
        assert!(should_end_dmsaa_resolve(true, StoreOp::Store, true));
        assert!(!should_end_dmsaa_resolve(true, StoreOp::Discard, true));
    }

    #[test]
    fn test_bind_buffers_and_draw_indexed_plans() {
        // CPU vertex buffer is always deferred
        let plan_cpu = plan_bind_buffers(true, false, true, true, false, true, true);
        assert!(plan_cpu.bind_instance_now);
        assert!(!plan_cpu.bind_vertex_now);

        // GPU vertex buffer with drawArraysBaseVertexIsBroken and no index buffer -> deferred
        let plan_broken = plan_bind_buffers(true, true, false, false, false, true, false);
        assert!(!plan_broken.bind_vertex_now);

        // DrawIndexed with baseVertex != 0 and GPU vertex buffer + baseVertex support
        let di = plan_draw_indexed(true, true, false, 5, true);
        assert!(!di.rebind_vertex_buffer);
        assert_eq!(
            di.method,
            DrawIndexedMethod::DrawElementsInstancedBaseVertexBaseInstance
        );

        // DrawIndexed with CPU vertex buffer falls back to rebind + DrawRangeElements
        let di_cpu = plan_draw_indexed(true, true, true, 5, true);
        assert!(di_cpu.rebind_vertex_buffer);
        assert_eq!(di_cpu.method, DrawIndexedMethod::DrawRangeElements);
    }

    #[test]
    fn test_angle_webgl_indirect_unpack() {
        let cmds = [
            DrawIndirectCommand {
                vertex_count: 6,
                instance_count: 2,
                base_vertex: 10,
                base_instance: 3,
            },
            DrawIndirectCommand {
                vertex_count: 12,
                instance_count: 4,
                base_vertex: 20,
                base_instance: 5,
            },
        ];
        let mut firsts = [0; 4];
        let mut counts = [0; 4];
        let mut insts = [0; 4];
        let mut bases = [0; 4];
        let n = unpack_indirect_arrays_batch(&cmds, &mut firsts, &mut counts, &mut insts, &mut bases);
        assert_eq!(n, 2);
        assert_eq!(&firsts[..2], &[10, 20]);
        assert_eq!(&counts[..2], &[6, 12]);
        assert_eq!(&insts[..2], &[2, 4]);
        assert_eq!(&bases[..2], &[3, 5]);

        let icmds = [DrawIndexedIndirectCommand {
            index_count: 18,
            instance_count: 1,
            base_index: 4,
            base_vertex: -2,
            base_instance: 7,
        }];
        let mut icounts = [0; 2];
        let mut iaddrs = [0; 2];
        let mut iinsts = [0; 2];
        let mut ibvs = [0; 2];
        let mut ibis = [0; 2];
        let m = unpack_indexed_indirect_batch(
            &icmds,
            true,
            true,
            0x2000,
            &mut icounts,
            &mut iaddrs,
            &mut iinsts,
            &mut ibvs,
            &mut ibis,
        );
        assert_eq!(m, 1);
        assert_eq!(icounts[0], 18);
        assert_eq!(iaddrs[0], 0x2008); // 4 * sizeof(uint16_t)
        assert_eq!(ibvs[0], -2);
        assert_eq!(ibis[0], 7);
    }

    #[test]
    fn test_instanced_and_indirect_strategies() {
        let flags = plan_draw_instanced_flags(true, true, true, true, false, 7);
        assert!(!flags.can_use_base_vertex);
        assert!(flags.can_use_base_instance);
        assert_eq!(flags.effective_base_vertex, 0);

        let rebase = plan_rebase_vertex_for_draw_arrays(true, false, true, 12);
        assert!(rebase.need_rebind);
        assert_eq!(rebase.effective_base_vertex, 0);

        assert_eq!(
            plan_indirect_draw_strategy(MultiDrawType::AngleOrWebGL, 1),
            IndirectDrawStrategy::AngleOrWebGL
        );
        assert_eq!(
            plan_indirect_draw_strategy(MultiDrawType::MultiDrawIndirect, 4),
            IndirectDrawStrategy::MultiDrawIndirect
        );
        assert_eq!(
            plan_indirect_draw_strategy(MultiDrawType::MultiDrawIndirect, 1),
            IndirectDrawStrategy::LoopSingleIndirect
        );
    }
}
