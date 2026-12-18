//! Safe Rust Ganesh Metal ops render pass state & geometry planning (`GrMtlOpsRenderPass.mm`).

use crate::command_buffer::{MtlLoadAction, MtlStoreAction};
use crate::uniform_handler::LAST_UNIFORM_BINDING;

/// Mirrors `GrPrimitiveType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrPrimitiveType {
    Triangles = 0,
    TriangleStrip = 1,
    Points = 2,
    Lines = 3,
    LineStrip = 4,
}

impl GrPrimitiveType {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Triangles),
            1 => Some(Self::TriangleStrip),
            2 => Some(Self::Points),
            3 => Some(Self::Lines),
            4 => Some(Self::LineStrip),
            _ => None,
        }
    }
}

/// Apple `MTLPrimitiveType` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlPrimitiveType {
    Point = 0,
    Line = 1,
    LineStrip = 2,
    Triangle = 3,
    TriangleStrip = 4,
}

/// Mirrors `gr_to_mtl_primitive` in `GrMtlOpsRenderPass.mm`.
pub const fn gr_to_mtl_primitive(ty: GrPrimitiveType) -> MtlPrimitiveType {
    match ty {
        GrPrimitiveType::Triangles => MtlPrimitiveType::Triangle,
        GrPrimitiveType::TriangleStrip => MtlPrimitiveType::TriangleStrip,
        GrPrimitiveType::Points => MtlPrimitiveType::Point,
        GrPrimitiveType::Lines => MtlPrimitiveType::Line,
        GrPrimitiveType::LineStrip => MtlPrimitiveType::LineStrip,
    }
}

/// Mirrors `GrLoadOp` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrLoadOp {
    Load = 0,
    Clear = 1,
    Discard = 2,
}

impl GrLoadOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Load),
            1 => Some(Self::Clear),
            2 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// Mirrors `GrStoreOp` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrStoreOp {
    Store = 0,
    Discard = 1,
}

impl GrStoreOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Store),
            1 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// Mirrors `mtlLoadAction[]` in `GrMtlOpsRenderPass::setupRenderPass`.
pub const fn gr_to_mtl_load_action(op: GrLoadOp) -> MtlLoadAction {
    match op {
        GrLoadOp::Load => MtlLoadAction::Load,
        GrLoadOp::Clear => MtlLoadAction::Clear,
        GrLoadOp::Discard => MtlLoadAction::DontCare,
    }
}

/// Mirrors `mtlStoreAction[]` in `GrMtlOpsRenderPass::setupRenderPass`.
pub const fn gr_to_mtl_store_action(op: GrStoreOp) -> MtlStoreAction {
    match op {
        GrStoreOp::Store => MtlStoreAction::Store,
        GrStoreOp::Discard => MtlStoreAction::DontCare,
    }
}

/// Apple `MTLTriangleFillMode` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlTriangleFillMode {
    Fill = 0,
    Lines = 1,
}

/// Selects triangle fill mode matching `GrMtlOpsRenderPass::onBindPipeline`.
pub const fn triangle_fill_mode(
    caps_wireframe: bool,
    pipeline_wireframe: bool,
) -> MtlTriangleFillMode {
    if caps_wireframe || pipeline_wireframe {
        MtlTriangleFillMode::Lines
    } else {
        MtlTriangleFillMode::Fill
    }
}

/// Axis-aligned integer rectangle.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const fn make_wh(w: i32, h: i32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }

    pub const fn empty() -> Self {
        Self {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        }
    }

    pub const fn intersect(self, other: Self) -> Self {
        let l = if self.left > other.left {
            self.left
        } else {
            other.left
        };
        let t = if self.top > other.top {
            self.top
        } else {
            other.top
        };
        let r = if self.right < other.right {
            self.right
        } else {
            other.right
        };
        let b = if self.bottom < other.bottom {
            self.bottom
        } else {
            other.bottom
        };
        if l < r && t < b {
            Self {
                left: l,
                top: t,
                right: r,
                bottom: b,
            }
        } else {
            Self::empty()
        }
    }

    pub const fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
}

/// Computes `GrNativeRect::MakeIRectRelativeTo(origin, height, rect)`.
pub const fn make_native_rect(is_top_left: bool, surface_height: i32, rect: IRect) -> IRect {
    if is_top_left {
        rect
    } else {
        IRect {
            left: rect.left,
            top: surface_height - rect.bottom,
            right: rect.right,
            bottom: surface_height - rect.top,
        }
    }
}

/// Complete setup plan for `GrMtlOpsRenderPass::setupRenderPass`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OpsRenderPassSetupPlan {
    pub color_load_action: MtlLoadAction,
    pub color_store_action: MtlStoreAction,
    pub stencil_load_action: MtlLoadAction,
    pub stencil_store_action: MtlStoreAction,
    pub eager_clear_encoder: bool,
    pub initial_bounds_full: bool,
}

/// Plans `GrMtlOpsRenderPass::setupRenderPass` initial descriptor actions and clear handling.
pub const fn plan_ops_render_pass_setup(
    color_load: GrLoadOp,
    color_store: GrStoreOp,
    stencil_load: GrLoadOp,
    stencil_store: GrStoreOp,
) -> OpsRenderPassSetupPlan {
    let eager_clear =
        matches!(color_load, GrLoadOp::Clear) || matches!(stencil_load, GrLoadOp::Clear);
    OpsRenderPassSetupPlan {
        color_load_action: gr_to_mtl_load_action(color_load),
        color_store_action: gr_to_mtl_store_action(color_store),
        stencil_load_action: gr_to_mtl_load_action(stencil_load),
        stencil_store_action: gr_to_mtl_store_action(stencil_store),
        eager_clear_encoder: eager_clear,
        initial_bounds_full: eager_clear,
    }
}

/// Plans `GrMtlOpsRenderPass::setupResolve`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ResolveSetupPlan {
    pub has_resolve: bool,
    pub store_action: MtlStoreAction,
    pub needs_load_msaa_from_resolve: bool,
    pub native_bounds: IRect,
}

pub const fn plan_resolve_setup(
    has_resolve: bool,
    current_color_load_action: MtlLoadAction,
    width: i32,
    height: i32,
    is_top_left: bool,
) -> ResolveSetupPlan {
    if !has_resolve {
        return ResolveSetupPlan {
            has_resolve: false,
            store_action: MtlStoreAction::Store,
            needs_load_msaa_from_resolve: false,
            native_bounds: IRect::empty(),
        };
    }
    let needs_load = matches!(current_color_load_action, MtlLoadAction::Load);
    let native_bounds = make_native_rect(is_top_left, height, IRect::make_wh(width, height));
    ResolveSetupPlan {
        has_resolve: true,
        store_action: MtlStoreAction::MultisampleResolve,
        needs_load_msaa_from_resolve: needs_load,
        native_bounds,
    }
}

/// Computes `fCurrentPipelineBounds` in `GrMtlOpsRenderPass::onBindPipeline`.
pub const fn compute_pipeline_bounds(
    rt_width: i32,
    rt_height: i32,
    has_dst_read_bounds: bool,
    dst_read_bounds: IRect,
) -> IRect {
    let full = IRect::make_wh(rt_width, rt_height);
    if has_dst_read_bounds {
        full.intersect(dst_read_bounds)
    } else {
        full
    }
}

/// Computes combined scissor rect in `GrMtlOpsRenderPass::onSetScissorRect`.
pub const fn compute_combined_scissor(pipeline_bounds: IRect, scissor: IRect) -> IRect {
    pipeline_bounds.intersect(scissor)
}

/// Computes stencil clear value in `GrMtlOpsRenderPass::onClearStencilClip`.
pub const fn clear_stencil_value(stencil_bit_count: i32, inside_stencil_mask: bool) -> u32 {
    if inside_stencil_mask && stencil_bit_count > 0 && stencil_bit_count <= 32 {
        1u32 << ((stencil_bit_count - 1) as u32)
    } else {
        0
    }
}

/// First vertex buffer binding index after uniforms (`kFirstBufferBindingIdx`).
pub const FIRST_VERTEX_BUFFER_BINDING: usize = LAST_UNIFORM_BINDING + 1;
pub const MAX_VERTEX_BUFFER_BINDINGS: usize = 4;

/// Computes Metal vertex buffer slot index (`GrMtlOpsRenderPass::setVertexBuffer`).
pub const fn vertex_buffer_binding_index(input_buffer_index: usize) -> Option<usize> {
    let index = input_buffer_index + FIRST_VERTEX_BUFFER_BINDING;
    if index < MAX_VERTEX_BUFFER_BINDINGS {
        Some(index)
    } else {
        None
    }
}

/// Computed buffer offsets for `onDrawIndexed` and `onDrawIndexedInstanced`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawIndexedOffsets {
    pub vertex_offset: usize,
    pub index_offset: usize,
}

/// Computes vertex and index byte offsets for non-instanced indexed draws.
pub const fn compute_draw_indexed_offsets(
    vertex_stride: usize,
    base_vertex: i32,
    base_index: i32,
) -> DrawIndexedOffsets {
    DrawIndexedOffsets {
        vertex_offset: vertex_stride.wrapping_mul(base_vertex as usize),
        index_offset: core::mem::size_of::<u16>().wrapping_mul(base_index as usize),
    }
}

/// Computes index byte offset for instanced indexed draws (vertex offset is 0 since
/// `baseVertex` is passed directly to Metal).
pub const fn compute_draw_indexed_instanced_offset(base_index: i32) -> usize {
    core::mem::size_of::<u16>().wrapping_mul(base_index as usize)
}

/// Viewport specification matching `GrMtlOpsRenderPass::initRenderState`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MtlViewportSpec {
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: f64,
    pub height: f64,
    pub znear: f64,
    pub zfar: f64,
}

pub const fn viewport_from_dimensions(width: i32, height: i32) -> MtlViewportSpec {
    MtlViewportSpec {
        origin_x: 0.0,
        origin_y: 0.0,
        width: width as f64,
        height: height as f64,
        znear: 0.0,
        zfar: 1.0,
    }
}
