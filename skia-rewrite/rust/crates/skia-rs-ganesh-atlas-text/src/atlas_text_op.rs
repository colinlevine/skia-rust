//! Safe Rust port of `src/gpu/ganesh/ops/AtlasTextOp.cpp` and `src/gpu/ganesh/ops/AtlasTextOp.h`.

use skia_rs_geometry::{scalar_round_to_int, IRect, Matrix, Point, Rect, SK_SCALAR_NEARLY_ZERO};
use skia_rs_gpu_text::GpuMaskFormat;

pub const VERTICES_PER_GLYPH: i32 = 4;
pub const INDICES_PER_GLYPH: i32 = 6;
pub const DISTANCE_FIELD_INSET: i32 = 2;

/// Distance field effect flags (`GrDistanceFieldEffectFlags` in `GrDistanceFieldGeoProc.h`).
pub const DF_SIMILARITY_FLAG: u32 = 0x001;
pub const DF_SCALE_ONLY_FLAG: u32 = 0x002;
pub const DF_PERSPECTIVE_FLAG: u32 = 0x004;
pub const DF_USE_LCD_FLAG: u32 = 0x008;
pub const DF_BGR_FLAG: u32 = 0x010;
pub const DF_PORTRAIT_FLAG: u32 = 0x020;
pub const DF_GAMMA_CORRECT_FLAG: u32 = 0x040;
pub const DF_ALIASED_FLAG: u32 = 0x080;

/// Mirrors `SkPixelGeometry` (`include/core/SkSurfaceProps.h`).
pub const PIXEL_GEO_UNKNOWN: i32 = 0;
pub const PIXEL_GEO_RGB_H: i32 = 1;
pub const PIXEL_GEO_BGR_H: i32 = 2;
pub const PIXEL_GEO_RGB_V: i32 = 3;
pub const PIXEL_GEO_BGR_V: i32 = 4;

/// Mirrors `GrClip::kBoundsTolerance`.
pub const CLIP_BOUNDS_TOLERANCE: f32 = 1e-3;

/// Mirrors `skgpu::ganesh::AtlasTextOp::MaskType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MaskType {
    GrayscaleCoverage = 0,
    LcdCoverage = 1,
    ColorBitmap = 2,
    AliasedDistanceField = 3,
    GrayscaleDistanceField = 4,
    LcdDistanceField = 5,
}

impl MaskType {
    pub const COUNT: usize = 6;

    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::GrayscaleCoverage),
            1 => Some(Self::LcdCoverage),
            2 => Some(Self::ColorBitmap),
            3 => Some(Self::AliasedDistanceField),
            4 => Some(Self::GrayscaleDistanceField),
            5 => Some(Self::LcdDistanceField),
            _ => None,
        }
    }

    /// Mirrors `op_mask_type(MaskFormat)`.
    #[inline]
    pub const fn from_mask_format(mf: GpuMaskFormat) -> Self {
        match mf {
            GpuMaskFormat::A8 => Self::GrayscaleCoverage,
            GpuMaskFormat::A565 => Self::LcdCoverage,
            GpuMaskFormat::Argb => Self::ColorBitmap,
        }
    }

    /// Mirrors `AtlasTextOp::maskFormat()`.
    #[inline]
    pub const fn mask_format(self) -> GpuMaskFormat {
        match self {
            Self::LcdCoverage => GpuMaskFormat::A565,
            Self::ColorBitmap => GpuMaskFormat::Argb,
            Self::GrayscaleCoverage
            | Self::AliasedDistanceField
            | Self::GrayscaleDistanceField
            | Self::LcdDistanceField => GpuMaskFormat::A8,
        }
    }

    #[inline]
    pub const fn uses_distance_fields(self) -> bool {
        matches!(
            self,
            Self::AliasedDistanceField | Self::GrayscaleDistanceField | Self::LcdDistanceField
        )
    }

    #[inline]
    pub const fn is_lcd(self) -> bool {
        matches!(self, Self::LcdCoverage | Self::LcdDistanceField)
    }
}

/// Mirrors `ClipMethod` in `AtlasTextOp.cpp`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipMethod {
    ClippedOut = 0,
    Unclipped = 1,
    GpuClipped = 2,
    GeometryClipped = 3,
}

/// Mirrors `GrClip::Effect`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PreClipEffect {
    Clipped = 0,
    Unclipped = 1,
    ClippedOut = 2,
}

/// Input summarizing `GrClip::preApply` for `calculate_clip`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct PreClipSummary {
    pub has_clip: bool,
    pub effect: PreClipEffect,
    pub is_rect: bool,
    pub is_aa: bool,
    pub rect: Rect,
}

/// Result of `calculate_clip`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ClipCalcResult {
    pub method: ClipMethod,
    pub clip_rect: IRect,
}

/// Mirrors `GrClip::IsPixelAligned(const SkRect&)`.
#[inline]
pub fn is_pixel_aligned(rect: Rect) -> bool {
    let round_f = |v: f32| (v + 0.5_f32).floor();
    (round_f(rect.left) - rect.left).abs() <= CLIP_BOUNDS_TOLERANCE
        && (round_f(rect.top) - rect.top).abs() <= CLIP_BOUNDS_TOLERANCE
        && (round_f(rect.right) - rect.right).abs() <= CLIP_BOUNDS_TOLERANCE
        && (round_f(rect.bottom) - rect.bottom).abs() <= CLIP_BOUNDS_TOLERANCE
}

/// Mirrors `SkIRect::contains(const SkRect&)`.
#[inline]
fn irect_contains_rect(ir: IRect, r: Rect) -> bool {
    !r.is_empty()
        && !ir.is_empty()
        && (ir.left as f32) <= r.left
        && (ir.top as f32) <= r.top
        && (ir.right as f32) >= r.right
        && (ir.bottom as f32) >= r.bottom
}

/// Mirrors `calculate_clip` in `AtlasTextOp.cpp`.
pub fn calculate_clip(
    pre_clip: PreClipSummary,
    device_bounds: Rect,
    glyph_bounds: Rect,
) -> ClipCalcResult {
    if !pre_clip.has_clip && !Rect::intersects(device_bounds, glyph_bounds) {
        return ClipCalcResult {
            method: ClipMethod::ClippedOut,
            clip_rect: IRect::make_empty(),
        };
    }

    if pre_clip.has_clip {
        match pre_clip.effect {
            PreClipEffect::ClippedOut => {
                return ClipCalcResult {
                    method: ClipMethod::ClippedOut,
                    clip_rect: IRect::make_empty(),
                };
            }
            PreClipEffect::Unclipped => {
                return ClipCalcResult {
                    method: ClipMethod::Unclipped,
                    clip_rect: IRect::make_empty(),
                };
            }
            PreClipEffect::Clipped => {
                if pre_clip.is_rect && (!pre_clip.is_aa || is_pixel_aligned(pre_clip.rect)) {
                    let clip_rect = IRect {
                        left: scalar_round_to_int(pre_clip.rect.left),
                        top: scalar_round_to_int(pre_clip.rect.top),
                        right: scalar_round_to_int(pre_clip.rect.right),
                        bottom: scalar_round_to_int(pre_clip.rect.bottom),
                    };
                    if irect_contains_rect(clip_rect, glyph_bounds) {
                        return ClipCalcResult {
                            method: ClipMethod::Unclipped,
                            clip_rect: IRect::make_empty(),
                        };
                    }
                    return ClipCalcResult {
                        method: ClipMethod::GeometryClipped,
                        clip_rect,
                    };
                }
            }
        }
    }

    ClipCalcResult {
        method: ClipMethod::GpuClipped,
        clip_rect: IRect::make_empty(),
    }
}

/// Mirrors `position_matrix(drawMatrix, drawOrigin)` in `AtlasTextOp.cpp`.
#[inline]
pub fn position_matrix(draw_matrix: &Matrix, draw_origin: Point) -> Matrix {
    let mut m = *draw_matrix;
    m.pre_translate(draw_origin.x, draw_origin.y);
    m
}

/// Result of `calculate_sdf_parameters`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SdfParameters {
    pub mask_type: MaskType,
    pub dfgp_flags: u32,
    pub use_gamma_correct_distance_table: bool,
}

/// Mirrors `calculate_sdf_parameters` in `AtlasTextOp.cpp`.
pub fn calculate_sdf_parameters(
    view_diff_matrix: &Matrix,
    pixel_geometry: i32,
    is_linearly_blended: bool,
    use_lcd_text: bool,
    is_anti_aliased: bool,
) -> SdfParameters {
    let mut is_lcd = use_lcd_text && pixel_geometry != PIXEL_GEO_UNKNOWN;
    if is_lcd {
        const LCD_OFFSET_LIMIT: f32 = 3.0 * ((DISTANCE_FIELD_INSET as f32) - 0.5);
        let min_scale = view_diff_matrix.get_min_scale();
        let max_lcd_offset = 1.0_f32 / min_scale;
        is_lcd &= max_lcd_offset > 0.0 && max_lcd_offset < LCD_OFFSET_LIMIT;
    }

    let mask_type = if !is_anti_aliased {
        MaskType::AliasedDistanceField
    } else if is_lcd {
        MaskType::LcdDistanceField
    } else {
        MaskType::GrayscaleDistanceField
    };

    let use_gamma_correct_distance_table = is_linearly_blended;
    let mut flags = 0u32;
    if view_diff_matrix.is_similarity(SK_SCALAR_NEARLY_ZERO) {
        flags |= DF_SIMILARITY_FLAG;
    }
    if view_diff_matrix.is_scale_translate() {
        flags |= DF_SCALE_ONLY_FLAG;
    }
    if use_gamma_correct_distance_table {
        flags |= DF_GAMMA_CORRECT_FLAG;
    }
    if mask_type == MaskType::AliasedDistanceField {
        flags |= DF_ALIASED_FLAG;
    }
    if view_diff_matrix.has_perspective() {
        flags |= DF_PERSPECTIVE_FLAG;
    }

    if is_lcd {
        let is_bgr = pixel_geometry == PIXEL_GEO_BGR_H || pixel_geometry == PIXEL_GEO_BGR_V;
        let is_vertical = pixel_geometry == PIXEL_GEO_RGB_V || pixel_geometry == PIXEL_GEO_BGR_V;
        flags |= DF_USE_LCD_FLAG;
        if is_bgr {
            flags |= DF_BGR_FLAG;
        }
        if is_vertical {
            flags |= DF_PORTRAIT_FLAG;
        }
    }

    SdfParameters {
        mask_type,
        dfgp_flags: flags,
        use_gamma_correct_distance_table,
    }
}

/// Coverage analysis kind returned for `AtlasTextOp::finalize`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProcessorCoverageKind {
    None = 0,
    SingleChannel = 1,
    Lcd = 2,
}

/// Finalize analysis setup for `AtlasTextOp::finalize`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FinalizeSetup {
    pub color_is_unknown: bool,
    pub coverage: ProcessorCoverageKind,
}

/// Mirrors the color/coverage classification in `AtlasTextOp::finalize`.
#[inline]
pub const fn compute_finalize_setup(mask_type: MaskType) -> FinalizeSetup {
    let color_is_unknown = matches!(mask_type, MaskType::ColorBitmap);
    let coverage = match mask_type {
        MaskType::GrayscaleCoverage
        | MaskType::AliasedDistanceField
        | MaskType::GrayscaleDistanceField => ProcessorCoverageKind::SingleChannel,
        MaskType::LcdCoverage | MaskType::LcdDistanceField => ProcessorCoverageKind::Lcd,
        MaskType::ColorBitmap => ProcessorCoverageKind::None,
    };
    FinalizeSetup {
        color_is_unknown,
        coverage,
    }
}

/// Inputs for `can_combine_ops` (`AtlasTextOp::onCombineIfPossible`).
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct CombineCheckInput {
    pub dfgp_flags_a: u32,
    pub dfgp_flags_b: u32,
    pub mask_type_a: u32,
    pub mask_type_b: u32,
    pub uses_local_coords_a: bool,
    pub uses_local_coords_b: bool,
    pub needs_glyph_transform_a: bool,
    pub needs_glyph_transform_b: bool,
    pub has_perspective_a: bool,
    pub has_perspective_b: bool,
    pub use_gamma_correct_a: bool,
    pub use_gamma_correct_b: bool,
    pub glyph_src_padding_a: i32,
    pub glyph_src_padding_b: i32,
    pub processors_equal: bool,
    pub draw_matrix_a: Matrix,
    pub draw_matrix_b: Matrix,
    pub luminance_color_a: u32,
    pub luminance_color_b: u32,
    pub head_color_a: [f32; 4],
    pub head_color_b: [f32; 4],
    pub num_glyphs_a: i32,
    pub num_glyphs_b: i32,
}

/// Matches `SkMatrixPriv::CheapEqual` (exact bit-pattern equality of the 9 matrix floats).
#[inline]
pub fn matrix_cheap_equal(a: &Matrix, b: &Matrix) -> bool {
    for i in 0..9 {
        if a.mat[i].to_bits() != b.mat[i].to_bits() {
            return false;
        }
    }
    true
}

/// Mirrors `AtlasTextOp::onCombineIfPossible`.
pub fn can_combine_ops(input: &CombineCheckInput) -> bool {
    if input.dfgp_flags_a != input.dfgp_flags_b
        || input.mask_type_a != input.mask_type_b
        || input.uses_local_coords_a != input.uses_local_coords_b
        || input.needs_glyph_transform_a != input.needs_glyph_transform_b
        || input.has_perspective_a != input.has_perspective_b
        || input.use_gamma_correct_a != input.use_gamma_correct_b
    {
        return false;
    }

    if input.glyph_src_padding_a != input.glyph_src_padding_b {
        return false;
    }

    if !input.processors_equal {
        return false;
    }

    if input.uses_local_coords_a && !matrix_cheap_equal(&input.draw_matrix_a, &input.draw_matrix_b) {
        return false;
    }

    let Some(mask_type) = MaskType::from_u32(input.mask_type_a) else {
        return false;
    };

    if mask_type.uses_distance_fields() {
        if input.luminance_color_a != input.luminance_color_b {
            return false;
        }
    } else if mask_type == MaskType::ColorBitmap && input.head_color_a != input.head_color_b {
        return false;
    }

    if i32::MAX - input.num_glyphs_a < input.num_glyphs_b {
        return false;
    }

    true
}

/// Determines whether bitmap text should use linear filtering vs nearest filtering.
#[inline]
pub const fn bitmap_text_use_linear_filter(
    needs_glyph_transform: bool,
    atlas_supports_bilerp: bool,
    glyph_src_padding: i32,
) -> bool {
    needs_glyph_transform && (atlas_supports_bilerp || glyph_src_padding > 0)
}

/// Vertex buffer chunking metrics computed in `AtlasTextOp::onPrepareDraws`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VertexBatchLimits {
    pub quad_size: i32,
    pub max_quads_per_buffer: i32,
}

#[inline]
pub const fn compute_vertex_batch_limits(
    vertex_stride: i32,
    default_buffer_size: i32,
) -> VertexBatchLimits {
    let quad_size = vertex_stride * VERTICES_PER_GLYPH;
    let max_quads_per_buffer = if quad_size > 0 {
        default_buffer_size / quad_size
    } else {
        0
    };
    VertexBatchLimits {
        quad_size,
        max_quads_per_buffer,
    }
}

/// Computes `maxGlyphsPerDraw` from the index buffer size in bytes.
#[inline]
pub const fn compute_max_glyphs_per_draw(index_buffer_bytes: usize) -> i32 {
    (index_buffer_bytes / core::mem::size_of::<u16>() / (INDICES_PER_GLYPH as usize)) as i32
}

/// Formats one geometry line of `AtlasTextOp::onDumpInfo()`.
pub fn format_dump_info_line(index: i32, rgba_bytes: u32, origin_x: f32, origin_y: f32) -> String {
    format!(
        "{index}: Color: 0x{rgba_bytes:08x} Trans: {origin_x:.2},{origin_y:.2}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_type_format_roundtrip() {
        assert_eq!(MaskType::from_mask_format(GpuMaskFormat::A8), MaskType::GrayscaleCoverage);
        assert_eq!(MaskType::from_mask_format(GpuMaskFormat::A565), MaskType::LcdCoverage);
        assert_eq!(MaskType::from_mask_format(GpuMaskFormat::Argb), MaskType::ColorBitmap);
        assert_eq!(MaskType::LcdDistanceField.mask_format(), GpuMaskFormat::A8);
        assert!(MaskType::LcdDistanceField.is_lcd());
        assert!(MaskType::LcdDistanceField.uses_distance_fields());
        assert!(!MaskType::ColorBitmap.uses_distance_fields());
    }

    #[test]
    fn calculate_clip_all_branches() {
        let dev = Rect::from_ltrb(0.0, 0.0, 100.0, 100.0);
        let outside = Rect::from_ltrb(200.0, 200.0, 210.0, 210.0);
        let inside = Rect::from_ltrb(10.0, 10.0, 30.0, 30.0);

        let no_clip = PreClipSummary {
            has_clip: false,
            effect: PreClipEffect::Unclipped,
            is_rect: false,
            is_aa: false,
            rect: Rect::from_ltrb(0.0, 0.0, 0.0, 0.0),
        };
        assert_eq!(calculate_clip(no_clip, dev, outside).method, ClipMethod::ClippedOut);
        assert_eq!(calculate_clip(no_clip, dev, inside).method, ClipMethod::GpuClipped);

        // Rect clip containing glyph bounds -> Unclipped
        let rect_clip_large = PreClipSummary {
            has_clip: true,
            effect: PreClipEffect::Clipped,
            is_rect: true,
            is_aa: false,
            rect: Rect::from_ltrb(0.0, 0.0, 50.0, 50.0),
        };
        assert_eq!(calculate_clip(rect_clip_large, dev, inside).method, ClipMethod::Unclipped);

        // Rect clip partially overlapping glyph bounds -> GeometryClipped
        let rect_clip_partial = PreClipSummary {
            has_clip: true,
            effect: PreClipEffect::Clipped,
            is_rect: true,
            is_aa: false,
            rect: Rect::from_ltrb(15.0, 15.0, 50.0, 50.0),
        };
        let res = calculate_clip(rect_clip_partial, dev, inside);
        assert_eq!(res.method, ClipMethod::GeometryClipped);
        assert_eq!(res.clip_rect, IRect { left: 15, top: 15, right: 50, bottom: 50 });

        // Non-pixel-aligned AA clip -> GPU clipped
        let aa_subpixel = PreClipSummary {
            has_clip: true,
            effect: PreClipEffect::Clipped,
            is_rect: true,
            is_aa: true,
            rect: Rect::from_ltrb(15.25, 15.0, 50.0, 50.0),
        };
        assert_eq!(calculate_clip(aa_subpixel, dev, inside).method, ClipMethod::GpuClipped);
    }

    #[test]
    fn calculate_sdf_parameters_lcd_and_limits() {
        let id = Matrix::identity();
        let params = calculate_sdf_parameters(&id, PIXEL_GEO_BGR_V, true, true, true);
        assert_eq!(params.mask_type, MaskType::LcdDistanceField);
        assert!(params.use_gamma_correct_distance_table);
        assert_ne!(params.dfgp_flags & DF_SIMILARITY_FLAG, 0);
        assert_ne!(params.dfgp_flags & DF_SCALE_ONLY_FLAG, 0);
        assert_ne!(params.dfgp_flags & DF_GAMMA_CORRECT_FLAG, 0);
        assert_ne!(params.dfgp_flags & DF_USE_LCD_FLAG, 0);
        assert_ne!(params.dfgp_flags & DF_BGR_FLAG, 0);
        assert_ne!(params.dfgp_flags & DF_PORTRAIT_FLAG, 0);

        // Tiny scale (0.1 -> maxLCDOffset = 10.0 >= 4.5) disables LCD
        let mut tiny = Matrix::identity();
        tiny.set_scale(0.1, 0.1);
        let params_tiny = calculate_sdf_parameters(&tiny, PIXEL_GEO_RGB_H, false, true, true);
        assert_eq!(params_tiny.mask_type, MaskType::GrayscaleDistanceField);
        assert_eq!(params_tiny.dfgp_flags & DF_USE_LCD_FLAG, 0);

        // Aliased overrides LCD
        let params_aliased = calculate_sdf_parameters(&id, PIXEL_GEO_RGB_H, false, true, false);
        assert_eq!(params_aliased.mask_type, MaskType::AliasedDistanceField);
        assert_ne!(params_aliased.dfgp_flags & DF_ALIASED_FLAG, 0);
    }

    #[test]
    fn combine_ops_checks_all_invariants() {
        let base = CombineCheckInput {
            dfgp_flags_a: 3,
            dfgp_flags_b: 3,
            mask_type_a: MaskType::GrayscaleCoverage as u32,
            mask_type_b: MaskType::GrayscaleCoverage as u32,
            uses_local_coords_a: true,
            uses_local_coords_b: true,
            needs_glyph_transform_a: false,
            needs_glyph_transform_b: false,
            has_perspective_a: false,
            has_perspective_b: false,
            use_gamma_correct_a: false,
            use_gamma_correct_b: false,
            glyph_src_padding_a: 1,
            glyph_src_padding_b: 1,
            processors_equal: true,
            draw_matrix_a: Matrix::identity(),
            draw_matrix_b: Matrix::identity(),
            luminance_color_a: 0,
            luminance_color_b: 0,
            head_color_a: [1.0, 0.0, 0.0, 1.0],
            head_color_b: [0.0, 1.0, 0.0, 1.0],
            num_glyphs_a: 10,
            num_glyphs_b: 20,
        };
        assert!(can_combine_ops(&base));

        let mut bad_padding = base;
        bad_padding.glyph_src_padding_b = 0;
        assert!(!can_combine_ops(&bad_padding));

        let mut bad_matrix = base;
        bad_matrix.draw_matrix_b = Matrix::translate(1.0, 0.0);
        assert!(!can_combine_ops(&bad_matrix));

        let mut bad_color_bitmap = base;
        bad_color_bitmap.mask_type_a = MaskType::ColorBitmap as u32;
        bad_color_bitmap.mask_type_b = MaskType::ColorBitmap as u32;
        assert!(!can_combine_ops(&bad_color_bitmap));

        let mut overflow = base;
        overflow.num_glyphs_a = i32::MAX - 5;
        overflow.num_glyphs_b = 6;
        assert!(!can_combine_ops(&overflow));
    }
}
