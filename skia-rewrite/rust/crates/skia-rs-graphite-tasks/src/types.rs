//! Shared value types and C++-discriminant-matched enums for Graphite tasks, command buffers,
//! compute dispatch groups, and draw pass recording.

use skia_rs_geometry::{IRect, ISize};

/// Mirror of `skgpu::graphite::LoadOp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum LoadOp {
    Load = 0,
    Clear = 1,
    #[default]
    Discard = 2,
}

impl LoadOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Load),
            1 => Some(Self::Clear),
            2 => Some(Self::Discard),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Clear => "clear",
            Self::Discard => "discard",
        }
    }
}

/// Mirror of `skgpu::graphite::StoreOp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum StoreOp {
    Store = 0,
    #[default]
    Discard = 1,
}

impl StoreOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Store),
            1 => Some(Self::Discard),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Store => "store",
            Self::Discard => "discard",
        }
    }
}

/// Mirror of `skgpu::graphite::SampleCount`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SampleCount {
    #[default]
    S1 = 1,
    S2 = 2,
    S4 = 4,
    S8 = 8,
    S16 = 16,
}

impl SampleCount {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::S1),
            2 => Some(Self::S2),
            4 => Some(Self::S4),
            8 => Some(Self::S8),
            16 => Some(Self::S16),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Mirror of `skgpu::graphite::DepthStencilFlags` bitmask constants.
pub mod depth_stencil_flags {
    pub const NONE: u32 = 0b000;
    pub const DEPTH: u32 = 0b001;
    pub const STENCIL: u32 = 0b010;
    pub const DEPTH_STENCIL: u32 = DEPTH | STENCIL;
}

/// Mirror of `skgpu::graphite::DstReadStrategy`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum DstReadStrategy {
    #[default]
    NoneRequired = 0,
    TextureCopy = 1,
    TextureSample = 2,
    ReadFromInput = 3,
    FramebufferFetch = 4,
}

impl DstReadStrategy {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::NoneRequired),
            1 => Some(Self::TextureCopy),
            2 => Some(Self::TextureSample),
            3 => Some(Self::ReadFromInput),
            4 => Some(Self::FramebufferFetch),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::BarrierType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum BarrierType {
    #[default]
    None = 0,
    AdvancedNoncoherentBlend = 1,
    ReadDstFromInput = 2,
}

impl BarrierType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::AdvancedNoncoherentBlend),
            2 => Some(Self::ReadDstFromInput),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::DstUsage` bitmask constants.
pub mod dst_usage {
    pub const NONE: u8 = 0;
    pub const DEPENDS_ON_DST: u8 = 0b0001;
    pub const DST_READ_REQUIRED: u8 = 0b0010;
    pub const ADVANCED_BLEND: u8 = 0b0100;
    pub const DST_ONLY_USED_BY_RENDERER: u8 = 0b1000;
}

/// Mirror of `skgpu::graphite::RenderStateFlags` bitmask constants.
pub mod render_state_flags {
    pub const NONE: u8 = 0b0000;
    pub const FIXED: u8 = 0b0001;
    pub const APPEND_VERTICES: u8 = 0b0010;
    pub const APPEND_INSTANCES: u8 = 0b0100;
    pub const APPEND_DYNAMIC_INSTANCES: u8 = 0b1000;
}

/// Mirror of `skgpu::graphite::PrimitiveType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum PrimitiveType {
    #[default]
    Triangles = 0,
    TriangleStrip = 1,
    Points = 2,
}

impl PrimitiveType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Triangles),
            1 => Some(Self::TriangleStrip),
            2 => Some(Self::Points),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::Caps::AttachmentSizePolicy`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum AttachmentSizePolicy {
    #[default]
    Exact = 0,
    Approx = 1,
    MsaaRenderArea = 2,
}

impl AttachmentSizePolicy {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Exact),
            1 => Some(Self::Approx),
            2 => Some(Self::MsaaRenderArea),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::Task::Status`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TaskStatus {
    Success = 0,
    Discard = 1,
    Fail = 2,
}

impl TaskStatus {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Success),
            1 => Some(Self::Discard),
            2 => Some(Self::Fail),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::InsertStatus::V`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum InsertStatusCode {
    #[default]
    Success = 0,
    InvalidRecording = 1,
    PromiseImageInstantiationFailed = 2,
    AddCommandsFailed = 3,
    AsyncShaderCompilesFailed = 4,
    OutOfOrderRecording = 5,
}

impl InsertStatusCode {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Success),
            1 => Some(Self::InvalidRecording),
            2 => Some(Self::PromiseImageInstantiationFailed),
            3 => Some(Self::AddCommandsFailed),
            4 => Some(Self::AsyncShaderCompilesFailed),
            5 => Some(Self::OutOfOrderRecording),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::TextureFormat::kUnsupported`.
pub const TEXTURE_FORMAT_UNSUPPORTED: u8 = 0;

/// Mirror of `skgpu::graphite::kMaxComputeDataFlowSlots`.
pub const MAX_COMPUTE_DATA_FLOW_SLOTS: usize = 28;

/// Mirror of `skgpu::graphite::DrawListBase::kMaxRenderSteps`.
pub const MAX_RENDER_STEPS: usize = 4096;

/// Mirror of `SK_InvalidGenID`.
pub const INVALID_GEN_ID: u32 = 0;

/// Mirror of `skgpu::graphite::WorkgroupSize`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct WorkgroupSize {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

impl Default for WorkgroupSize {
    #[inline]
    fn default() -> Self {
        Self {
            width: 1,
            height: 1,
            depth: 1,
        }
    }
}

impl WorkgroupSize {
    #[inline]
    pub const fn new(width: u32, height: u32, depth: u32) -> Self {
        Self {
            width,
            height,
            depth,
        }
    }

    #[inline]
    pub const fn scalar_size(self) -> u32 {
        self.width * self.height * self.depth
    }
}

/// Exact integer rectangle helpers matching `SkIRect` semantics (wrapping offset/join/intersect).
#[inline]
pub const fn irect_make_empty() -> IRect {
    IRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

#[inline]
pub const fn irect_make_size(size: ISize) -> IRect {
    IRect {
        left: 0,
        top: 0,
        right: size.width,
        bottom: size.height,
    }
}

#[inline]
pub const fn irect_make_xywh(x: i32, y: i32, w: i32, h: i32) -> IRect {
    IRect {
        left: x,
        top: y,
        right: x.saturating_add(w),
        bottom: y.saturating_add(h),
    }
}

#[inline]
pub const fn irect_is_empty(r: IRect) -> bool {
    r.left >= r.right || r.top >= r.bottom
}

#[inline]
pub const fn irect_width(r: IRect) -> i32 {
    r.right.wrapping_sub(r.left)
}

#[inline]
pub const fn irect_height(r: IRect) -> i32 {
    r.bottom.wrapping_sub(r.top)
}

#[inline]
pub const fn irect_size(r: IRect) -> ISize {
    ISize {
        width: irect_width(r),
        height: irect_height(r),
    }
}

#[inline]
pub const fn irect_offset(r: IRect, dx: i32, dy: i32) -> IRect {
    IRect {
        left: r.left.saturating_add(dx),
        top: r.top.saturating_add(dy),
        right: r.right.saturating_add(dx),
        bottom: r.bottom.saturating_add(dy),
    }
}

/// Matches `SkIRect::join(const SkIRect&)`.
#[inline]
pub const fn irect_join(a: IRect, b: IRect) -> IRect {
    if irect_is_empty(b) {
        return a;
    }
    if irect_is_empty(a) {
        return b;
    }
    IRect {
        left: if a.left < b.left { a.left } else { b.left },
        top: if a.top < b.top { a.top } else { b.top },
        right: if a.right > b.right { a.right } else { b.right },
        bottom: if a.bottom > b.bottom {
            a.bottom
        } else {
            b.bottom
        },
    }
}

/// Matches `SkIRect::intersect(const SkIRect&)`: returns `Some(intersection)` if non-empty,
/// otherwise `None`.
#[inline]
pub const fn irect_intersect(a: IRect, b: IRect) -> Option<IRect> {
    if irect_is_empty(a) || irect_is_empty(b) {
        return None;
    }
    let left = if a.left > b.left { a.left } else { b.left };
    let top = if a.top > b.top { a.top } else { b.top };
    let right = if a.right < b.right { a.right } else { b.right };
    let bottom = if a.bottom < b.bottom {
        a.bottom
    } else {
        b.bottom
    };
    let inter = IRect {
        left,
        top,
        right,
        bottom,
    };
    if irect_is_empty(inter) {
        None
    } else {
        Some(inter)
    }
}

/// Matches `SkIRect::contains(const SkIRect&)`.
#[inline]
pub const fn irect_contains(outer: IRect, inner: IRect) -> bool {
    !irect_is_empty(inner)
        && !irect_is_empty(outer)
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Exact port of `SkAlign4`.
#[inline]
pub const fn align4_u32(x: u32) -> u32 {
    (x + 3) & !3
}

/// Exact port of `SkAlignTo` for arbitrary positive alignment.
#[inline]
pub const fn align_to_i32(x: i32, align: i32) -> i32 {
    debug_assert!(align > 0);
    let rem = x % align;
    if rem == 0 {
        x
    } else {
        x + (align - rem)
    }
}

/// Exact port of `SkNextSizePow2` (`SkNextPow2` for `usize`).
#[inline]
pub const fn next_size_pow2(value: usize) -> usize {
    if value <= 1 {
        1
    } else {
        value.next_power_of_two()
    }
}
