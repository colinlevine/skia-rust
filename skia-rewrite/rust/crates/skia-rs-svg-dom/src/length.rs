//! SVG length resolution, OBB transforms, viewBox matrix, `<svg>` viewport resolution,
//! and `<image>` destination rect computation.

use crate::types::{
    Length, LengthType, LengthUnit, Matrix3, ObjectBoundingBoxUnits, PreserveAspectRatio,
    PreserveAspectRatioAlign, PreserveAspectRatioScale, Rect, Size, SK_FLOAT_SQRT2,
};

// Multipliers for DPI-relative units matching `SkSVGRenderContext.cpp`.
const IN_MULTIPLIER: f32 = 1.00;
const PT_MULTIPLIER: f32 = IN_MULTIPLIER / 72.272;
const PC_MULTIPLIER: f32 = PT_MULTIPLIER * 12.0;
const MM_MULTIPLIER: f32 = IN_MULTIPLIER / 25.4;
const CM_MULTIPLIER: f32 = MM_MULTIPLIER * 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LengthContext {
    pub viewport: Size,
    pub dpi: f32,
}

impl LengthContext {
    #[inline]
    pub const fn new(viewport: Size, dpi: f32) -> Self {
        Self { viewport, dpi }
    }

    #[inline]
    pub fn with_default_dpi(viewport: Size) -> Self {
        Self { viewport, dpi: 90.0 }
    }

    #[inline]
    fn length_size_for_type(&self, t: LengthType) -> f32 {
        match t {
            LengthType::Horizontal => self.viewport.width,
            LengthType::Vertical => self.viewport.height,
            LengthType::Other => {
                // https://www.w3.org/TR/SVG11/coords.html#Units_viewport_percentage
                let rsqrt2: f32 = 1.0 / SK_FLOAT_SQRT2;
                let w = self.viewport.width;
                let h = self.viewport.height;
                rsqrt2 * (w * w + h * h).sqrt()
            }
        }
    }

    pub fn resolve(&self, l: Length, t: LengthType) -> f32 {
        match l.unit {
            LengthUnit::Number | LengthUnit::Px => l.value,
            LengthUnit::Percentage => l.value * self.length_size_for_type(t) / 100.0,
            LengthUnit::Cm => l.value * self.dpi * CM_MULTIPLIER,
            LengthUnit::Mm => l.value * self.dpi * MM_MULTIPLIER,
            LengthUnit::In => l.value * self.dpi * IN_MULTIPLIER,
            LengthUnit::Pt => l.value * self.dpi * PT_MULTIPLIER,
            LengthUnit::Pc => l.value * self.dpi * PC_MULTIPLIER,
            LengthUnit::Unknown | LengthUnit::Ems | LengthUnit::Exs => 0.0,
        }
    }

    pub fn resolve_rect(&self, x: Length, y: Length, w: Length, h: Length) -> Rect {
        Rect::from_xywh(
            self.resolve(x, LengthType::Horizontal),
            self.resolve(y, LengthType::Vertical),
            self.resolve(w, LengthType::Horizontal),
            self.resolve(h, LengthType::Vertical),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObbTransform {
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

impl ObbTransform {
    #[inline]
    pub const fn identity() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
        }
    }

    #[inline]
    pub fn from_obb(obb: Rect, units: ObjectBoundingBoxUnits) -> Self {
        match units {
            ObjectBoundingBoxUnits::UserSpaceOnUse => Self::identity(),
            ObjectBoundingBoxUnits::ObjectBoundingBox => Self {
                offset_x: obb.x(),
                offset_y: obb.y(),
                scale_x: obb.width(),
                scale_y: obb.height(),
            },
        }
    }

    #[inline]
    pub fn to_matrix(&self) -> Matrix3 {
        Matrix3::translate(self.offset_x, self.offset_y)
            .concat(&Matrix3::scale(self.scale_x, self.scale_y))
    }
}

/// Resolves an OBB-aware rect matching `SkSVGRenderContext::resolveOBBRect`.
pub fn resolve_obb_rect(
    x: Length,
    y: Length,
    w: Length,
    h: Length,
    units: ObjectBoundingBoxUnits,
    base_lctx: LengthContext,
    obbt: ObbTransform,
) -> Rect {
    let lctx = match units {
        ObjectBoundingBoxUnits::ObjectBoundingBox => {
            LengthContext::with_default_dpi(Size::new(1.0, 1.0))
        }
        ObjectBoundingBoxUnits::UserSpaceOnUse => base_lctx,
    };
    let r = lctx.resolve_rect(x, y, w, h);
    Rect::from_xywh(
        obbt.scale_x * r.x() + obbt.offset_x,
        obbt.scale_y * r.y() + obbt.offset_y,
        obbt.scale_x * r.width(),
        obbt.scale_y * r.height(),
    )
}

/// Computes the viewBox-to-viewPort matrix matching `SkSVGNode::ComputeViewboxMatrix`.
pub fn compute_viewbox_matrix(
    view_box: Rect,
    view_port: Rect,
    par: PreserveAspectRatio,
) -> Matrix3 {
    if view_box.is_empty() || view_port.is_empty() {
        return Matrix3::scale(0.0, 0.0);
    }

    let sx = view_port.width() / view_box.width();
    let sy = view_port.height() / view_box.height();
    let (scale_x, scale_y) = if par.align == PreserveAspectRatioAlign::None {
        (sx, sy)
    } else {
        let s = match par.scale {
            PreserveAspectRatioScale::Meet => sx.min(sy),
            PreserveAspectRatioScale::Slice => sx.max(sy),
        };
        (s, s)
    };

    const ALIGN_COEFFS: [f32; 3] = [0.0, 0.5, 1.0];
    let align_bits = par.align as u8;
    let x_coeff = (align_bits & 0x03) as usize;
    let y_coeff = ((align_bits >> 2) & 0x03) as usize;

    let tx = -view_box.x() * scale_x;
    let ty = -view_box.y() * scale_y;
    let dx = view_port.width() - view_box.width() * scale_x;
    let dy = view_port.height() - view_box.height() * scale_y;

    let trans_x = tx + dx * ALIGN_COEFFS[x_coeff.min(2)];
    let trans_y = ty + dy * ALIGN_COEFFS[y_coeff.min(2)];

    Matrix3::translate(trans_x, trans_y).concat(&Matrix3::scale(scale_x, scale_y))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SvgViewportResult {
    pub should_render: bool,
    pub content_matrix: Matrix3,
    pub new_viewport: Size,
}

/// Resolves `<svg>` viewport, viewBox matrix, and inner viewport matching
/// `SkSVGSVG::onPrepareToRender`.
pub fn resolve_svg_viewport(
    is_inner: bool,
    x: Length,
    y: Length,
    width: Length,
    height: Length,
    view_box: Option<Rect>,
    par: PreserveAspectRatio,
    lctx: LengthContext,
) -> SvgViewportResult {
    let eff_x = if is_inner { x } else { Length::number(0.0) };
    let eff_y = if is_inner { y } else { Length::number(0.0) };

    let view_port_rect = lctx.resolve_rect(eff_x, eff_y, width, height);
    let mut content_matrix = Matrix3::translate(view_port_rect.x(), view_port_rect.y());
    let mut view_port = Size::new(view_port_rect.width(), view_port_rect.height());

    if let Some(vb) = view_box {
        if vb.is_empty() {
            return SvgViewportResult {
                should_render: false,
                content_matrix: Matrix3::identity(),
                new_viewport: view_port,
            };
        }
        view_port = Size::new(vb.width(), vb.height());
        let vb_mat = compute_viewbox_matrix(vb, view_port_rect, par);
        content_matrix = content_matrix.concat(&vb_mat);
    }

    SvgViewportResult {
        should_render: true,
        content_matrix,
        new_viewport: view_port,
    }
}

/// Computes `<svg>` intrinsic size matching `SkSVGSVG::intrinsicSize`.
pub fn resolve_svg_intrinsic_size(
    width: Length,
    height: Length,
    lctx: LengthContext,
) -> Size {
    if width.unit == LengthUnit::Percentage || height.unit == LengthUnit::Percentage {
        return Size::new(0.0, 0.0);
    }
    Size::new(
        lctx.resolve(width, LengthType::Horizontal),
        lctx.resolve(height, LengthType::Vertical),
    )
}

/// Computes destination rect for `<image>` given raster bounds, resolved viewport, and PAR,
/// matching `SkSVGImage::LoadImage`.
pub fn resolve_image_dst_rect(
    image_bounds: Rect,
    view_port: Rect,
    par: PreserveAspectRatio,
) -> Rect {
    let m = compute_viewbox_matrix(image_bounds, view_port, par);
    m.map_rect_scale_translate(image_bounds)
        .make_offset(view_port.left, view_port.top)
}
