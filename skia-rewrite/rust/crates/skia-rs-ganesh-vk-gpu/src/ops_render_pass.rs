//! Safe Rust port of `GrVkOpsRenderPass.cpp`.
//!
//! Handles load/store op mapping, render area granularity snapping, attachment layout transition
//! planning, clear rect & stencil clear value calculation, additional render pass splitting
//! (inline upload / drawable / resolve-load override), pipeline/scissor bounds intersection,
//! vertex/instance binding assignment, and indirect draw chunking.

use crate::vk_constants::*;

/// Converts a Ganesh `GrLoadOp` to `VkAttachmentLoadOp`.
#[inline]
pub const fn gr_load_op_to_vk(load_op: u32) -> u32 {
    match load_op {
        GR_LOAD_OP_LOAD => VK_ATTACHMENT_LOAD_OP_LOAD,
        GR_LOAD_OP_CLEAR => VK_ATTACHMENT_LOAD_OP_CLEAR,
        GR_LOAD_OP_DISCARD => VK_ATTACHMENT_LOAD_OP_DONT_CARE,
        _ => VK_ATTACHMENT_LOAD_OP_DONT_CARE,
    }
}

/// Converts a Ganesh `GrStoreOp` to `VkAttachmentStoreOp`.
#[inline]
pub const fn gr_store_op_to_vk(store_op: u32) -> u32 {
    match store_op {
        GR_STORE_OP_STORE => VK_ATTACHMENT_STORE_OP_STORE,
        GR_STORE_OP_DISCARD => VK_ATTACHMENT_STORE_OP_DONT_CARE,
        _ => VK_ATTACHMENT_STORE_OP_DONT_CARE,
    }
}

/// Planned layout transition for a single render pass attachment.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttachmentTransition {
    pub enabled: bool,
    pub layout: u32,
    pub dst_access: u32,
    pub dst_stages: u32,
}

/// Full attachment layout transition plan for `GrVkOpsRenderPass::setAttachmentLayouts()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentLayoutPlan {
    pub color: AttachmentTransition,
    pub resolve: AttachmentTransition,
    pub stencil: AttachmentTransition,
}

/// Plans image layout transitions for color, optional resolve, and optional stencil attachments.
#[inline]
pub const fn plan_attachment_layouts(
    self_dep_flags: u32,
    with_resolve: bool,
    with_stencil: bool,
    load_from_resolve: u32,
) -> AttachmentLayoutPlan {
    let color = if (self_dep_flags & SELF_DEP_FLAG_FOR_INPUT_ATTACHMENT) != 0 {
        AttachmentTransition {
            enabled: true,
            layout: VK_IMAGE_LAYOUT_GENERAL,
            dst_access: VK_ACCESS_INPUT_ATTACHMENT_READ_BIT
                | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT
                | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_stages: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
                | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
        }
    } else {
        AttachmentTransition {
            enabled: true,
            layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            dst_access: VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_stages: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
        }
    };

    let resolve = if with_resolve {
        if load_from_resolve == LOAD_FROM_RESOLVE_LOAD {
            AttachmentTransition {
                enabled: true,
                layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                dst_access: VK_ACCESS_INPUT_ATTACHMENT_READ_BIT
                    | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT,
                dst_stages: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
                    | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            }
        } else {
            AttachmentTransition {
                enabled: true,
                layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                dst_access: VK_ACCESS_COLOR_ATTACHMENT_READ_BIT
                    | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dst_stages: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            }
        }
    } else {
        AttachmentTransition {
            enabled: false,
            layout: VK_IMAGE_LAYOUT_UNDEFINED,
            dst_access: 0,
            dst_stages: 0,
        }
    };

    let stencil = if with_stencil {
        AttachmentTransition {
            enabled: true,
            layout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            dst_access: VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT,
            dst_stages: VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT,
        }
    } else {
        AttachmentTransition {
            enabled: false,
            layout: VK_IMAGE_LAYOUT_UNDEFINED,
            dst_access: 0,
            dst_stages: 0,
        }
    };

    AttachmentLayoutPlan {
        color,
        resolve,
        stencil,
    }
}

/// Snaps `src_bounds` outward to Vulkan render pass `granularity` boundaries while clamping to
/// `[0, max_width] x [0, max_height]`.
///
/// Exact port of `adjust_bounds_to_granularity()` in `GrVkOpsRenderPass.cpp`:
/// - `left` must be a multiple of `granularity_w`
/// - `right` must be a multiple of `granularity_w` or equal to `max_width` (in which case `left = 0`)
/// - Same for `top`/`bottom` and `granularity_h`/`max_height`.
#[inline]
pub const fn adjust_bounds_to_granularity(
    src_bounds: IRect,
    granularity_w: u32,
    granularity_h: u32,
    max_width: i32,
    max_height: i32,
) -> IRect {
    let (left, right) = if granularity_w != 0 && granularity_w != 1 {
        let gw = granularity_w as i32;
        let mut right_adj = src_bounds.right % gw;
        if right_adj != 0 {
            right_adj = gw - right_adj;
        }
        let r = src_bounds.right + right_adj;
        if r > max_width {
            (0, max_width)
        } else {
            (src_bounds.left - (src_bounds.left % gw), r)
        }
    } else {
        (src_bounds.left, src_bounds.right)
    };

    let (top, bottom) = if granularity_h != 0 && granularity_h != 1 {
        let gh = granularity_h as i32;
        let mut bottom_adj = src_bounds.bottom % gh;
        if bottom_adj != 0 {
            bottom_adj = gh - bottom_adj;
        }
        let b = src_bounds.bottom + bottom_adj;
        if b > max_height {
            (0, max_height)
        } else {
            (src_bounds.top - (src_bounds.top % gh), b)
        }
    } else {
        (src_bounds.top, src_bounds.bottom)
    };

    IRect::new(left, top, right, bottom)
}

/// Converts a logical rect relative to `origin` into top-left device/native coordinates
/// matching `GrNativeRect::MakeIRectRelativeTo`.
#[inline]
pub const fn make_native_rect(origin: i32, surface_height: i32, bounds: IRect) -> IRect {
    if origin == GR_SURFACE_ORIGIN_BOTTOM_LEFT {
        IRect::new(
            bounds.left,
            surface_height - bounds.bottom,
            bounds.right,
            surface_height - bounds.top,
        )
    } else {
        bounds
    }
}

/// Planned parameters for `GrVkOpsRenderPass::beginRenderPass()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeginRenderPassPlan {
    pub first_subpass_uses_secondary_cb: bool,
    pub adjusted_bounds: IRect,
    pub should_load_resolve_into_msaa: bool,
}

#[inline]
pub const fn plan_begin_render_pass(
    origin: i32,
    surface_w: i32,
    surface_h: i32,
    bounds: IRect,
    granularity_w: u32,
    granularity_h: u32,
    has_resolve_attachment: bool,
    must_load_full_image_with_discardable_msaa: bool,
    load_from_resolve: u32,
    has_secondary_cb: bool,
) -> BeginRenderPassPlan {
    let first_subpass_uses_secondary_cb =
        load_from_resolve != LOAD_FROM_RESOLVE_LOAD && has_secondary_cb;
    let use_full_bounds = has_resolve_attachment && must_load_full_image_with_discardable_msaa;
    let src_rect = if use_full_bounds {
        IRect::make_wh(surface_w, surface_h)
    } else {
        bounds
    };
    let native_bounds = make_native_rect(origin, surface_h, src_rect);
    let adjusted_bounds =
        adjust_bounds_to_granularity(native_bounds, granularity_w, granularity_h, surface_w, surface_h);
    BeginRenderPassPlan {
        first_subpass_uses_secondary_cb,
        adjusted_bounds,
        should_load_resolve_into_msaa: load_from_resolve == LOAD_FROM_RESOLVE_LOAD,
    }
}

/// Computes the `VkRect2D` clear rectangle for `onClear()` and `onClearStencilClip()`.
#[inline]
pub const fn compute_clear_rect(
    origin: i32,
    surface_w: i32,
    surface_h: i32,
    scissor_enabled: bool,
    scissor_rect: IRect,
) -> VkRect2DData {
    let vk_rect = if !scissor_enabled {
        IRect::make_wh(surface_w, surface_h)
    } else if origin != GR_SURFACE_ORIGIN_BOTTOM_LEFT {
        scissor_rect
    } else {
        IRect::new(
            scissor_rect.left,
            surface_h - scissor_rect.bottom,
            scissor_rect.right,
            surface_h - scissor_rect.top,
        )
    };
    VkRect2DData {
        offset_x: vk_rect.left,
        offset_y: vk_rect.top,
        extent_width: vk_rect.width() as u32,
        extent_height: vk_rect.height() as u32,
    }
}

/// Computes the stencil clear value for `onClearStencilClip()`.
#[inline]
pub const fn compute_stencil_clear_value(inside_stencil_mask: bool, stencil_bit_count: i32) -> u32 {
    if inside_stencil_mask && stencil_bit_count > 0 {
        1u32 << ((stencil_bit_count - 1) as u32)
    } else {
        0
    }
}

/// Plan for splitting an active render pass in `GrVkOpsRenderPass::addAdditionalRenderPass()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdditionalRenderPassPlan {
    pub color_load_op: u32,
    pub color_store_op: u32,
    pub resolve_load_op: u32,
    pub resolve_store_op: u32,
    pub stencil_load_op: u32,
    pub stencil_store_op: u32,
    pub load_from_resolve: u32,
    pub override_pipelines_for_resolve_load: bool,
    pub use_secondary_cb: bool,
}

#[inline]
pub const fn plan_additional_render_pass(
    with_resolve: bool,
    current_load_from_resolve: u32,
    prev_override_pipelines_for_resolve_load: bool,
    prefer_primary_over_secondary: bool,
    must_use_secondary_cb: bool,
) -> AdditionalRenderPassPlan {
    let override_pipelines_for_resolve_load = prev_override_pipelines_for_resolve_load
        || (with_resolve && current_load_from_resolve != LOAD_FROM_RESOLVE_LOAD);

    let (color_load_op, color_store_op, load_from_resolve) = if with_resolve {
        (
            VK_ATTACHMENT_LOAD_OP_DONT_CARE,
            VK_ATTACHMENT_STORE_OP_DONT_CARE,
            LOAD_FROM_RESOLVE_LOAD,
        )
    } else {
        (
            VK_ATTACHMENT_LOAD_OP_LOAD,
            VK_ATTACHMENT_STORE_OP_STORE,
            LOAD_FROM_RESOLVE_NO,
        )
    };

    AdditionalRenderPassPlan {
        color_load_op,
        color_store_op,
        resolve_load_op: VK_ATTACHMENT_LOAD_OP_LOAD,
        resolve_store_op: VK_ATTACHMENT_STORE_OP_STORE,
        stencil_load_op: VK_ATTACHMENT_LOAD_OP_LOAD,
        stencil_store_op: VK_ATTACHMENT_STORE_OP_STORE,
        load_from_resolve,
        override_pipelines_for_resolve_load,
        use_secondary_cb: !prefer_primary_over_secondary || must_use_secondary_cb,
    }
}

/// Computes `fCurrentPipelineBounds` for `GrVkOpsRenderPass::onBindPipeline()`.
///
/// Mirrors:
/// ```cpp
/// SkRect rtRect = SkRect::Make(fBounds);
/// if (rtRect.intersect(drawBounds)) { rtRect.roundOut(&fCurrentPipelineBounds); }
/// else { fCurrentPipelineBounds.setEmpty(); }
/// if (!fCurrentPipelineBounds.intersect(dstReadBounds)) { fCurrentPipelineBounds.setEmpty(); }
/// ```
pub fn compute_pipeline_bounds(
    rp_bounds: IRect,
    draw_left: f32,
    draw_top: f32,
    draw_right: f32,
    draw_bottom: f32,
    dst_read_bounds: IRect,
) -> IRect {
    let rl = rp_bounds.left as f32;
    let rt = rp_bounds.top as f32;
    let rr = rp_bounds.right as f32;
    let rb = rp_bounds.bottom as f32;

    if draw_left >= draw_right || draw_top >= draw_bottom || rl >= rr || rt >= rb {
        return IRect::default();
    }
    let il = rl.max(draw_left);
    let it = rt.max(draw_top);
    let ir = rr.min(draw_right);
    let ib = rb.min(draw_bottom);
    if !(il < ir && it < ib) {
        return IRect::default();
    }

    let rounded = IRect::new(
        il.floor() as i32,
        it.floor() as i32,
        ir.ceil() as i32,
        ib.ceil() as i32,
    );
    rounded.intersect(&dst_read_bounds).unwrap_or_default()
}

/// Computes the combined scissor rect in `GrVkOpsRenderPass::onSetScissorRect()`.
#[inline]
pub fn compute_combined_scissor(pipeline_bounds: IRect, scissor: IRect) -> IRect {
    pipeline_bounds.intersect(&scissor).unwrap_or_default()
}

/// 0-based vertex/instance buffer binding assignment matching `GrVkOpsRenderPass::onBindBuffers()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexInstanceBindings {
    pub has_vertex: bool,
    pub vertex_binding: u32,
    pub has_instance: bool,
    pub instance_binding: u32,
}

#[inline]
pub const fn compute_vertex_instance_bindings(
    has_vertex: bool,
    has_instance: bool,
) -> VertexInstanceBindings {
    let vertex_binding = 0;
    let instance_binding = if has_vertex { 1 } else { 0 };
    VertexInstanceBindings {
        has_vertex,
        vertex_binding,
        has_instance,
        instance_binding,
    }
}

/// Bitmask flags returned by [`plan_cmd_bind_buffers`].
pub const BIND_BUFFER_MASK_VERTEX: u32 = 1 << 0;
pub const BIND_BUFFER_MASK_INSTANCE: u32 = 1 << 1;
pub const BIND_BUFFER_MASK_INDEX: u32 = 1 << 2;

/// Coalesced Vulkan buffer bind plan for `GrVkOpsRenderPass::onBindBuffers()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CmdBindBuffersPlan {
    /// Bitmask of newly bound buffers (`BIND_BUFFER_MASK_*`).
    pub bound_mask: u32,
    /// First vertex buffer binding slot for `vkCmdBindVertexBuffers`.
    pub first_vertex_binding: u32,
    /// Number of vertex/instance buffers to bind in a single `vkCmdBindVertexBuffers` call (0, 1, or 2).
    pub vertex_binding_count: u32,
    /// Buffer handles to pass to `vkCmdBindVertexBuffers`.
    pub vertex_buffers: [u64; 2],
    /// Whether `vkCmdBindIndexBuffer` must be invoked.
    pub bind_index: bool,
}

/// Computes coalesced vertex/instance/index buffer bind commands against the cached command-buffer
/// bindings. When both vertex (binding 0) and instance (binding 1) change, they coalesce into a
/// single 2-binding `vkCmdBindVertexBuffers(cb, 0, 2, ...)` driver call.
#[inline]
pub const fn plan_cmd_bind_buffers(
    vertex_vk: u64,
    instance_vk: u64,
    index_vk: u64,
    cached_input_0: u64,
    cached_input_1: u64,
    cached_index: u64,
) -> CmdBindBuffersPlan {
    let bindings = compute_vertex_instance_bindings(vertex_vk != 0, instance_vk != 0);
    let bind_vertex = bindings.has_vertex && vertex_vk != cached_input_0;
    let inst_cached = if bindings.instance_binding == 0 {
        cached_input_0
    } else {
        cached_input_1
    };
    let bind_instance = bindings.has_instance && instance_vk != inst_cached;
    let bind_index = index_vk != 0 && index_vk != cached_index;

    let mut bound_mask = 0u32;
    if bind_vertex {
        bound_mask |= BIND_BUFFER_MASK_VERTEX;
    }
    if bind_instance {
        bound_mask |= BIND_BUFFER_MASK_INSTANCE;
    }
    if bind_index {
        bound_mask |= BIND_BUFFER_MASK_INDEX;
    }

    let (first_vertex_binding, vertex_binding_count, vertex_buffers) =
        if bind_vertex && bind_instance {
            // vertex_binding == 0, instance_binding == 1 -> coalesce into 1 driver call!
            (0, 2, [vertex_vk, instance_vk])
        } else if bind_vertex {
            (bindings.vertex_binding, 1, [vertex_vk, 0])
        } else if bind_instance {
            (bindings.instance_binding, 1, [instance_vk, 0])
        } else {
            (0, 0, [0, 0])
        };

    CmdBindBuffersPlan {
        bound_mask,
        first_vertex_binding,
        vertex_binding_count,
        vertex_buffers,
        bind_index,
    }
}

/// A single chunk of an indirect draw call constrained by `maxDrawIndirectDrawCount`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndirectDrawChunk {
    pub offset: usize,
    pub draw_count: u32,
    pub next_offset: usize,
    pub remaining_draws: u32,
}

/// Computes the next chunk of an indirect draw loop (`onDrawIndirect` / `onDrawIndexedIndirect`).
#[inline]
pub const fn next_indirect_draw_chunk(
    remaining_draws: u32,
    max_draw_count: u32,
    offset: usize,
    stride: usize,
) -> IndirectDrawChunk {
    if remaining_draws == 0 || max_draw_count == 0 {
        return IndirectDrawChunk {
            offset,
            draw_count: 0,
            next_offset: offset,
            remaining_draws: 0,
        };
    }
    let curr = if remaining_draws < max_draw_count {
        remaining_draws
    } else {
        max_draw_count
    };
    IndirectDrawChunk {
        offset,
        draw_count: curr,
        next_offset: offset + stride * (curr as usize),
        remaining_draws: remaining_draws - curr,
    }
}

/// Plans all chunks for an indirect draw call.
pub fn plan_indirect_draw_chunks(
    draw_count: u32,
    max_draw_count: u32,
    initial_offset: usize,
    stride: usize,
) -> Vec<IndirectDrawChunk> {
    let mut chunks = Vec::new();
    let mut rem = draw_count;
    let mut off = initial_offset;
    while rem >= 1 && max_draw_count >= 1 {
        let c = next_indirect_draw_chunk(rem, max_draw_count, off, stride);
        chunks.push(c);
        rem = c.remaining_draws;
        off = c.next_offset;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_store_ops_mapping() {
        assert_eq!(gr_load_op_to_vk(GR_LOAD_OP_LOAD), VK_ATTACHMENT_LOAD_OP_LOAD);
        assert_eq!(gr_load_op_to_vk(GR_LOAD_OP_CLEAR), VK_ATTACHMENT_LOAD_OP_CLEAR);
        assert_eq!(
            gr_load_op_to_vk(GR_LOAD_OP_DISCARD),
            VK_ATTACHMENT_LOAD_OP_DONT_CARE
        );
        assert_eq!(
            gr_store_op_to_vk(GR_STORE_OP_STORE),
            VK_ATTACHMENT_STORE_OP_STORE
        );
        assert_eq!(
            gr_store_op_to_vk(GR_STORE_OP_DISCARD),
            VK_ATTACHMENT_STORE_OP_DONT_CARE
        );
    }

    #[test]
    fn granularity_snapping_edge_cases() {
        // Granularity 1x1 leaves bounds untouched
        let r = IRect::new(3, 5, 19, 27);
        assert_eq!(adjust_bounds_to_granularity(r, 1, 1, 100, 100), r);
        assert_eq!(adjust_bounds_to_granularity(r, 0, 0, 100, 100), r);

        // Granularity 16x16 normal expansion
        assert_eq!(
            adjust_bounds_to_granularity(IRect::new(17, 33, 40, 50), 16, 16, 100, 100),
            IRect::new(16, 32, 48, 64)
        );

        // Right/bottom overflowing maxWidth/maxHeight resets left/top to 0 and clamps to max
        assert_eq!(
            adjust_bounds_to_granularity(IRect::new(17, 33, 99, 98), 16, 16, 100, 100),
            IRect::new(0, 0, 100, 100)
        );
    }

    #[test]
    fn attachment_layout_planning() {
        let p = plan_attachment_layouts(
            SELF_DEP_FLAG_FOR_INPUT_ATTACHMENT,
            true,
            true,
            LOAD_FROM_RESOLVE_LOAD,
        );
        assert_eq!(p.color.layout, VK_IMAGE_LAYOUT_GENERAL);
        assert_eq!(p.resolve.layout, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        assert_eq!(
            p.stencil.layout,
            VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL
        );

        let p2 = plan_attachment_layouts(SELF_DEP_FLAG_NONE, true, false, LOAD_FROM_RESOLVE_NO);
        assert_eq!(p2.color.layout, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
        assert_eq!(p2.resolve.layout, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
        assert!(!p2.stencil.enabled);
    }

    #[test]
    fn clear_rects_and_stencil_mask() {
        assert_eq!(compute_stencil_clear_value(true, 8), 128);
        assert_eq!(compute_stencil_clear_value(false, 8), 0);

        let r_bl = compute_clear_rect(
            GR_SURFACE_ORIGIN_BOTTOM_LEFT,
            200,
            100,
            true,
            IRect::new(10, 20, 50, 60),
        );
        assert_eq!(r_bl.offset_x, 10);
        assert_eq!(r_bl.offset_y, 40);
        assert_eq!(r_bl.extent_width, 40);
        assert_eq!(r_bl.extent_height, 40);

        let r_full = compute_clear_rect(
            GR_SURFACE_ORIGIN_BOTTOM_LEFT,
            200,
            100,
            false,
            IRect::new(10, 20, 50, 60),
        );
        assert_eq!(r_full.offset_x, 0);
        assert_eq!(r_full.offset_y, 0);
        assert_eq!(r_full.extent_width, 200);
        assert_eq!(r_full.extent_height, 100);
    }

    #[test]
    fn additional_rp_and_indirect_chunks() {
        let plan = plan_additional_render_pass(true, LOAD_FROM_RESOLVE_NO, false, true, false);
        assert_eq!(plan.color_load_op, VK_ATTACHMENT_LOAD_OP_DONT_CARE);
        assert_eq!(plan.color_store_op, VK_ATTACHMENT_STORE_OP_DONT_CARE);
        assert_eq!(plan.load_from_resolve, LOAD_FROM_RESOLVE_LOAD);
        assert!(plan.override_pipelines_for_resolve_load);
        assert!(!plan.use_secondary_cb);

        let chunks = plan_indirect_draw_chunks(10, 4, 64, 16);
        assert_eq!(chunks.len(), 3);
        assert_eq!((chunks[0].offset, chunks[0].draw_count), (64, 4));
        assert_eq!((chunks[1].offset, chunks[1].draw_count), (128, 4));
        assert_eq!((chunks[2].offset, chunks[2].draw_count), (192, 2));
    }

    #[test]
    fn pipeline_bounds_and_vertex_bindings() {
        let pb = compute_pipeline_bounds(
            IRect::new(0, 0, 100, 100),
            10.2,
            20.7,
            50.1,
            80.9,
            IRect::new(15, 0, 45, 90),
        );
        assert_eq!(pb, IRect::new(15, 20, 45, 81));

        let b = compute_vertex_instance_bindings(false, true);
        assert_eq!(b.instance_binding, 0);
        let b2 = compute_vertex_instance_bindings(true, true);
        assert_eq!((b2.vertex_binding, b2.instance_binding), (0, 1));
    }

    #[test]
    fn coalesced_cmd_bind_buffers() {
        // Both vertex & instance change -> single 2-binding call starting at 0
        let p = plan_cmd_bind_buffers(100, 200, 300, 0, 0, 0);
        assert_eq!(
            p.bound_mask,
            BIND_BUFFER_MASK_VERTEX | BIND_BUFFER_MASK_INSTANCE | BIND_BUFFER_MASK_INDEX
        );
        assert_eq!(p.first_vertex_binding, 0);
        assert_eq!(p.vertex_binding_count, 2);
        assert_eq!(p.vertex_buffers, [100, 200]);
        assert!(p.bind_index);

        // All already cached -> zero binds
        let p_cached = plan_cmd_bind_buffers(100, 200, 300, 100, 200, 300);
        assert_eq!(p_cached.bound_mask, 0);
        assert_eq!(p_cached.vertex_binding_count, 0);
        assert!(!p_cached.bind_index);

        // Only instance changes when vertex is also present -> binding 1
        let p_inst1 = plan_cmd_bind_buffers(100, 201, 300, 100, 200, 300);
        assert_eq!(p_inst1.bound_mask, BIND_BUFFER_MASK_INSTANCE);
        assert_eq!(p_inst1.first_vertex_binding, 1);
        assert_eq!(p_inst1.vertex_binding_count, 1);
        assert_eq!(p_inst1.vertex_buffers[0], 201);

        // Instance only (no vertex) -> binding 0
        let p_inst0 = plan_cmd_bind_buffers(0, 201, 0, 100, 200, 300);
        assert_eq!(p_inst0.bound_mask, BIND_BUFFER_MASK_INSTANCE);
        assert_eq!(p_inst0.first_vertex_binding, 0);
        assert_eq!(p_inst0.vertex_binding_count, 1);
        assert_eq!(p_inst0.vertex_buffers[0], 201);
        assert!(!p_inst0.bind_index);
    }
}
