//! Shared enums, constants, and path-stream types for Ganesh path renderers and path ops.

use skia_rs_geometry::Point;

/// Matches `skgpu::ganesh::PathRenderer::kMaxGPUPathRendererVerbs`.
pub const MAX_GPU_PATH_RENDERER_VERBS: i32 = 1 << 14;

/// Matches `GrAAType` (`include/private/gpu/ganesh/GrTypesPriv.h`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum AaType {
    None = 0,
    Coverage = 1,
    Msaa = 2,
}

impl AaType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Coverage,
            2 => Self::Msaa,
            _ => Self::None,
        }
    }
}

/// Matches `skgpu::ganesh::PathRenderer::StencilSupport`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum StencilSupport {
    NoSupport = 0,
    StencilOnly = 1,
    NoRestriction = 2,
}

impl StencilSupport {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::StencilOnly,
            2 => Self::NoRestriction,
            _ => Self::NoSupport,
        }
    }
}

/// Matches `skgpu::ganesh::PathRenderer::CanDrawPath`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum CanDrawPath {
    No = 0,
    AsBackup = 1,
    Yes = 2,
}

impl CanDrawPath {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::AsBackup,
            2 => Self::Yes,
            _ => Self::No,
        }
    }
}

/// Matches `skgpu::ganesh::PathRendererChain::DrawType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum DrawType {
    Color = 0,
    Stencil = 1,
    StencilAndColor = 2,
}

impl DrawType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Stencil,
            2 => Self::StencilAndColor,
            _ => Self::Color,
        }
    }
}

/// Matches `GrFillRule` (`kNonzero = 0`, `kEvenOdd = 1`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum FillRule {
    Nonzero = 0,
    EvenOdd = 1,
}

/// Matches `SkPathFillType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PathFillType {
    Winding = 0,
    EvenOdd = 1,
    InverseWinding = 2,
    InverseEvenOdd = 3,
}

impl PathFillType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::EvenOdd,
            2 => Self::InverseWinding,
            3 => Self::InverseEvenOdd,
            _ => Self::Winding,
        }
    }

    #[inline]
    pub const fn is_inverse(self) -> bool {
        matches!(self, Self::InverseWinding | Self::InverseEvenOdd)
    }

    #[inline]
    pub const fn fill_rule(self) -> FillRule {
        match self {
            Self::Winding | Self::InverseWinding => FillRule::Nonzero,
            Self::EvenOdd | Self::InverseEvenOdd => FillRule::EvenOdd,
        }
    }
}

/// Matches `SkStrokeRec::Style`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum StrokeStyle {
    Hairline = 0,
    Fill = 1,
    Stroke = 2,
    StrokeAndFill = 3,
}

impl StrokeStyle {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Hairline,
            2 => Self::Stroke,
            3 => Self::StrokeAndFill,
            _ => Self::Fill,
        }
    }
}

/// Matches `SkPaint::Join`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PaintJoin {
    Miter = 0,
    Round = 1,
    Bevel = 2,
}

impl PaintJoin {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Round,
            2 => Self::Bevel,
            _ => Self::Miter,
        }
    }

    #[inline]
    pub const fn to_path_join(self) -> skia_rs_path::types::Join {
        match self {
            Self::Miter => skia_rs_path::types::Join::Miter,
            Self::Round => skia_rs_path::types::Join::Round,
            Self::Bevel => skia_rs_path::types::Join::Bevel,
        }
    }
}

/// Matches `SkPaint::Cap`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PaintCap {
    Butt = 0,
    Round = 1,
    Square = 2,
}

impl PaintCap {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Round,
            2 => Self::Square,
            _ => Self::Butt,
        }
    }

    #[inline]
    pub const fn to_path_cap(self) -> skia_rs_path::types::Cap {
        match self {
            Self::Butt => skia_rs_path::types::Cap::Butt,
            Self::Round => skia_rs_path::types::Cap::Round,
            Self::Square => skia_rs_path::types::Cap::Square,
        }
    }
}

/// Matches `SkPathVerb`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PathVerb {
    Move = 0,
    Line = 1,
    Quad = 2,
    Conic = 3,
    Cubic = 4,
    Close = 5,
}

impl PathVerb {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Move,
            1 => Self::Line,
            2 => Self::Quad,
            3 => Self::Conic,
            4 => Self::Cubic,
            _ => Self::Close,
        }
    }
}

/// Matches `SkPath::SegmentMask`.
pub const SEGMENT_MASK_LINE: u32 = 1 << 0;
pub const SEGMENT_MASK_QUAD: u32 = 1 << 1;
pub const SEGMENT_MASK_CONIC: u32 = 1 << 2;
pub const SEGMENT_MASK_CUBIC: u32 = 1 << 3;

/// Matches `skgpu::ganesh::FillPathFlags`.
pub const FILL_PATH_FLAG_NONE: u32 = 0;
pub const FILL_PATH_FLAG_STENCIL_ONLY: u32 = 1 << 0;
pub const FILL_PATH_FLAG_WIREFRAME: u32 = 1 << 1;

/// Matches `GpuPathRenderers` bitflags in `GrTypesPriv.h`.
pub const GPU_PATH_RENDERER_NONE: u32 = 0;
pub const GPU_PATH_RENDERER_DASH_LINE: u32 = 1 << 0;
pub const GPU_PATH_RENDERER_ATLAS: u32 = 1 << 1;
pub const GPU_PATH_RENDERER_TESSELLATION: u32 = 1 << 2;
pub const GPU_PATH_RENDERER_COVERAGE_COUNTING: u32 = 1 << 3;
pub const GPU_PATH_RENDERER_AA_HAIRLINE: u32 = 1 << 4;
pub const GPU_PATH_RENDERER_AA_CONVEX: u32 = 1 << 5;
pub const GPU_PATH_RENDERER_AA_LINEARIZING: u32 = 1 << 6;
pub const GPU_PATH_RENDERER_SMALL: u32 = 1 << 7;
pub const GPU_PATH_RENDERER_TRIANGULATING: u32 = 1 << 8;

/// Flat path iteration record matching `SkPath::Iter::next()`.
/// Each record carries its verb, up to 4 points (`fPoints`), and conic weight (when `verb == Conic`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct IterPathRecord {
    pub verb: u8,
    pub _pad: [u8; 3],
    pub conic_weight: f32,
    pub pts: [Point; 4],
}

impl IterPathRecord {
    #[inline]
    pub const fn path_verb(&self) -> PathVerb {
        PathVerb::from_u8(self.verb)
    }

    #[inline]
    pub fn point_count(&self) -> usize {
        match self.path_verb() {
            PathVerb::Move => 1,
            PathVerb::Line | PathVerb::Close => 2,
            PathVerb::Quad | PathVerb::Conic => 3,
            PathVerb::Cubic => 4,
        }
    }
}

/// Checks if all points in `pts` are equal (`SkPathPriv::AllPointsEq`).
#[inline]
pub fn all_points_eq(pts: &[Point]) -> bool {
    if pts.len() <= 1 {
        return true;
    }
    let first = pts[0];
    for &p in &pts[1..] {
        if p != first {
            return false;
        }
    }
    true
}

/// Matches `SkAutoConicToQuads::computeQuads(pts, weight, tol)`.
/// Returns `(quad_points, quad_count)` where quad `i` uses `quad_points[2*i .. 2*i + 3]`.
pub fn conic_to_quads(pts: [Point; 3], weight: f32, tol: f32) -> (Vec<Point>, usize) {
    if weight <= 0.0 {
        let mid = Point::new(
            (pts[0].x + pts[2].x) * 0.5_f32,
            (pts[0].y + pts[2].y) * 0.5_f32,
        );
        return (vec![pts[0], mid, pts[2]], 1);
    }
    let conic = skia_rs_geometry::geometry::Conic { pts, w: weight };
    let pow2 = conic.compute_quad_pow2(tol);
    let max_quads = 1usize << (pow2.max(0) as u32);
    let mut storage = vec![Point::ZERO; 1 + 2 * max_quads];
    let quad_count = conic.chop_into_quads_pow2(&mut storage, pow2).max(0) as usize;
    storage.truncate(1 + 2 * quad_count);
    (storage, quad_count)
}
