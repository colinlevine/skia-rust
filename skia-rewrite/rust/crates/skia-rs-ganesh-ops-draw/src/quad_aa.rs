//! Safe Rust port of `src/gpu/ganesh/ops/QuadPerEdgeAA.cpp`.
//!
//! Includes `VertexSpec`, `CoverageMode`, `ColorType`, `IndexBufferOption`,
//! `calc_index_buffer_option`, `min_color_type`, `quad_limit`, `issue_draw_plan`,
//! full `Tessellator` vertex emission (all fast-path and generic layouts), and
//! `QuadPerEdgeAAGeometryProcessor` key & GLSL VS/FS shader code generation.

use crate::{
    rect_outset, PMColor4f, VertexSink, MAX_NUM_AA_QUADS, MAX_NUM_NON_AA_QUADS,
    NUM_INDICES_PER_AA_QUAD, NUM_INDICES_PER_NON_AA_QUAD, NUM_VERTS_PER_AA_QUAD,
    NUM_VERTS_PER_NON_AA_QUAD,
};
use skia_rs_ganesh_geom::quad::{
    AAType, Quad, QuadType, TessellationHelper, QUAD_AA_ALL, QUAD_AA_BOTTOM, QUAD_AA_LEFT,
    QUAD_AA_NONE, QUAD_AA_RIGHT, QUAD_AA_TOP,
};
use skia_rs_geometry::Rect;

/// Matches `QuadPerEdgeAA::CoverageMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum CoverageMode {
    None = 0,
    WithPosition = 1,
    WithColor = 2,
}

impl CoverageMode {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::WithPosition,
            _ => Self::WithColor,
        }
    }
}

/// Matches `QuadPerEdgeAA::ColorType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u32)]
pub enum ColorType {
    None = 0,
    Byte = 1,
    Float = 2,
}

impl ColorType {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Byte,
            _ => Self::Float,
        }
    }
}

/// Matches `QuadPerEdgeAA::IndexBufferOption`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum IndexBufferOption {
    PictureFramed = 0,
    IndexedRects = 1,
    TriStrips = 2,
}

impl IndexBufferOption {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::PictureFramed,
            1 => Self::IndexedRects,
            _ => Self::TriStrips,
        }
    }
}

/// Matches `QuadPerEdgeAA::CalcIndexBufferOption(aa, numQuads)`.
#[inline]
pub fn calc_index_buffer_option(aa: AAType, num_quads: i32) -> IndexBufferOption {
    if aa == AAType::Coverage {
        IndexBufferOption::PictureFramed
    } else if num_quads > 1 {
        IndexBufferOption::IndexedRects
    } else {
        IndexBufferOption::TriStrips
    }
}

/// Matches `QuadPerEdgeAA::MinColorType(SkPMColor4f)`.
#[inline]
pub fn min_color_type(color: PMColor4f) -> ColorType {
    if color == PMColor4f::WHITE {
        ColorType::None
    } else if color.fits_in_bytes() {
        ColorType::Byte
    } else {
        ColorType::Float
    }
}

/// Matches `QuadPerEdgeAA::QuadLimit(option)`.
#[inline]
pub fn quad_limit(option: IndexBufferOption) -> i32 {
    match option {
        IndexBufferOption::PictureFramed => MAX_NUM_AA_QUADS,
        IndexBufferOption::IndexedRects => MAX_NUM_NON_AA_QUADS,
        IndexBufferOption::TriStrips => i32::MAX,
    }
}

/// Matches `QuadPerEdgeAA::VertexSpec`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexSpec {
    pub device_quad_type: QuadType,
    pub local_quad_type: QuadType,
    pub index_buffer_option: IndexBufferOption,
    pub has_local_coords: bool,
    pub color_type: ColorType,
    pub has_subset: bool,
    pub uses_coverage_aa: bool,
    pub compatible_with_coverage_as_alpha: bool,
    pub requires_geometry_subset: bool,
}

impl VertexSpec {
    pub fn new(
        device_quad_type: QuadType,
        color_type: ColorType,
        local_quad_type: QuadType,
        has_local_coords: bool,
        has_subset: bool,
        aa: AAType,
        coverage_as_alpha: bool,
        index_buffer_option: IndexBufferOption,
    ) -> Self {
        let uses_coverage_aa = aa == AAType::Coverage;
        let requires_geometry_subset =
            uses_coverage_aa && device_quad_type > QuadType::Rectilinear;
        Self {
            device_quad_type,
            local_quad_type,
            index_buffer_option,
            has_local_coords,
            color_type,
            has_subset,
            uses_coverage_aa,
            compatible_with_coverage_as_alpha: coverage_as_alpha,
            requires_geometry_subset,
        }
    }

    #[inline]
    pub fn has_vertex_colors(&self) -> bool {
        self.color_type != ColorType::None
    }

    /// Matches `VertexSpec::deviceDimensionality()`.
    #[inline]
    pub fn device_dimensionality(&self) -> i32 {
        if self.device_quad_type == QuadType::Perspective { 3 } else { 2 }
    }

    /// Matches `VertexSpec::localDimensionality()`.
    #[inline]
    pub fn local_dimensionality(&self) -> i32 {
        if self.has_local_coords {
            if self.local_quad_type == QuadType::Perspective { 3 } else { 2 }
        } else {
            0
        }
    }

    #[inline]
    pub fn vertices_per_quad(&self) -> i32 {
        if self.uses_coverage_aa { 8 } else { 4 }
    }

    /// Matches `VertexSpec::coverageMode()`.
    #[inline]
    pub fn coverage_mode(&self) -> CoverageMode {
        if self.uses_coverage_aa {
            if self.compatible_with_coverage_as_alpha
                && self.has_vertex_colors()
                && !self.requires_geometry_subset
            {
                CoverageMode::WithColor
            } else {
                CoverageMode::WithPosition
            }
        } else {
            CoverageMode::None
        }
    }

    /// Matches `VertexSpec::vertexSize()`.
    #[inline]
    pub fn vertex_size(&self) -> usize {
        let needs_perspective = self.device_dimensionality() == 3;
        let mode = self.coverage_mode();
        let mut count: usize = 0;

        if mode == CoverageMode::WithPosition {
            if needs_perspective {
                count += 16; // float4
            } else {
                count += 8 + 4; // float2 + float
            }
        } else if needs_perspective {
            count += 12; // float3
        } else {
            count += 8; // float2
        }

        if self.requires_geometry_subset {
            count += 16; // float4
        }

        count += (self.local_dimensionality() as usize) * 4;

        match self.color_type {
            ColorType::Byte => count += 4,
            ColorType::Float => count += 16,
            ColorType::None => {}
        }

        if self.has_subset {
            count += 16; // float4
        }

        count
    }

    #[inline]
    pub fn needs_index_buffer(&self) -> bool {
        self.index_buffer_option != IndexBufferOption::TriStrips
    }
}

/// Dispatch result for `QuadPerEdgeAA::IssueDraw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawCommand {
    /// `renderPass->draw(vertex_count, base_vertex)`
    Draw { vertex_count: i32, base_vertex: i32 },
    /// `renderPass->drawIndexPattern(...)`
    DrawIndexPattern {
        index_count: i32,
        repeat_count: i32,
        max_repetitions: i32,
        pattern_vertex_count: i32,
        base_vertex: i32,
    },
    /// `renderPass->drawIndexed(...)`
    DrawIndexed {
        index_count: i32,
        base_index: i32,
        min_index_value: i32,
        max_index_value: i32,
        base_vertex: i32,
    },
}

/// Computes the exact draw command for `QuadPerEdgeAA::IssueDraw`.
pub fn plan_issue_draw(
    avoid_large_index_buffer_draws: bool,
    option: IndexBufferOption,
    running_quad_count: i32,
    quads_in_draw: i32,
    abs_vert_buffer_offset: i32,
) -> DrawCommand {
    if option == IndexBufferOption::TriStrips {
        let offset = abs_vert_buffer_offset + running_quad_count * NUM_VERTS_PER_NON_AA_QUAD;
        return DrawCommand::Draw { vertex_count: 4, base_vertex: offset };
    }

    let (max_num_quads, num_indices_per_quad, num_verts_per_quad) =
        if option == IndexBufferOption::PictureFramed {
            (MAX_NUM_AA_QUADS, NUM_INDICES_PER_AA_QUAD, NUM_VERTS_PER_AA_QUAD)
        } else {
            (MAX_NUM_NON_AA_QUADS, NUM_INDICES_PER_NON_AA_QUAD, NUM_VERTS_PER_NON_AA_QUAD)
        };

    if avoid_large_index_buffer_draws {
        let offset = abs_vert_buffer_offset + running_quad_count * num_verts_per_quad;
        DrawCommand::DrawIndexPattern {
            index_count: num_indices_per_quad,
            repeat_count: quads_in_draw,
            max_repetitions: max_num_quads,
            pattern_vertex_count: num_verts_per_quad,
            base_vertex: offset,
        }
    } else {
        let base_index = running_quad_count * num_indices_per_quad;
        let num_indices_to_draw = quads_in_draw * num_indices_per_quad;
        let min_vertex = running_quad_count * num_verts_per_quad;
        let max_vertex = (running_quad_count + quads_in_draw) * num_verts_per_quad - 1;
        DrawCommand::DrawIndexed {
            index_count: num_indices_to_draw,
            base_index,
            min_index_value: min_vertex,
            max_index_value: max_vertex,
            base_vertex: abs_vert_buffer_offset,
        }
    }
}

/// Specialized fast-path enum matching `Tessellator::GetWriteQuadProc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum WriteQuadProcKind {
    Generic = 0,
    Pos2DColor = 1,
    Pos2DUv = 2,
    Pos2DColorUv = 3,
    Pos2DCovUv = 4,
    Pos2DUvStrict = 5,
    Pos2DColorUvStrict = 6,
    Pos2DCovUvStrict = 7,
}

/// Matches `QuadPerEdgeAA::Tessellator::GetWriteQuadProc`.
pub fn select_write_quad_proc(spec: &VertexSpec) -> WriteQuadProcKind {
    if spec.device_quad_type != QuadType::Perspective && !spec.requires_geometry_subset {
        let mode = spec.coverage_mode();
        if spec.has_vertex_colors() {
            if mode != CoverageMode::WithPosition {
                if !spec.has_local_coords {
                    return WriteQuadProcKind::Pos2DColor;
                } else if spec.local_quad_type != QuadType::Perspective {
                    return if spec.has_subset {
                        WriteQuadProcKind::Pos2DColorUvStrict
                    } else {
                        WriteQuadProcKind::Pos2DColorUv
                    };
                }
            }
        } else if spec.has_local_coords && spec.local_quad_type != QuadType::Perspective {
            if mode == CoverageMode::WithPosition {
                return if spec.has_subset {
                    WriteQuadProcKind::Pos2DCovUvStrict
                } else {
                    WriteQuadProcKind::Pos2DCovUv
                };
            } else {
                return if spec.has_subset {
                    WriteQuadProcKind::Pos2DUvStrict
                } else {
                    WriteQuadProcKind::Pos2DUv
                };
            }
        }
    }
    WriteQuadProcKind::Generic
}

/// Writes 4 vertices for a quad into `out` according to `spec`.
/// Matches the exact attribute order in `QuadPerEdgeAA.cpp` (`write_quad_generic` and all
/// specialized `write_2d_*` functions).
pub fn write_quad_vertices<W: VertexSink>(
    out: &mut W,
    spec: &VertexSpec,
    device_quad: &Quad,
    local_quad: Option<&Quad>,
    coverage: &[f32; 4],
    color: PMColor4f,
    geom_subset: Rect,
    tex_subset: Rect,
) {
    let mode = spec.coverage_mode();
    let wide = spec.color_type == ColorType::Float;
    let dev_persp = spec.device_quad_type == QuadType::Perspective;
    let loc_persp = spec.local_quad_type == QuadType::Perspective;

    for i in 0..4 {
        // 1. position (+ optional w + optional coverage)
        out.write_f32(device_quad.x[i]);
        out.write_f32(device_quad.y[i]);
        if dev_persp {
            out.write_f32(device_quad.w[i]);
        }
        if mode == CoverageMode::WithPosition {
            out.write_f32(coverage[i]);
        }

        // 2. color
        if spec.has_vertex_colors() {
            let c = if mode == CoverageMode::WithColor {
                color.scale(coverage[i])
            } else {
                color
            };
            out.write_color(c, wide);
        }

        // 3. local position
        if spec.has_local_coords {
            let lq = local_quad.expect("local_quad required when spec.has_local_coords");
            out.write_f32(lq.x[i]);
            out.write_f32(lq.y[i]);
            if loc_persp {
                out.write_f32(lq.w[i]);
            }
        }

        // 4. geometry subset
        if spec.requires_geometry_subset {
            out.write_rect(geom_subset);
        }

        // 5. texture subset
        if spec.has_subset {
            out.write_rect(tex_subset);
        }
    }
}

/// Safe Rust equivalent of `QuadPerEdgeAA::Tessellator`.
pub struct QuadTessellator {
    pub aa_helper: TessellationHelper,
    pub spec: VertexSpec,
}

impl QuadTessellator {
    pub fn new(spec: VertexSpec) -> Self {
        Self { aa_helper: TessellationHelper::default(), spec }
    }

    /// Matches `QuadPerEdgeAA::Tessellator::append(...)`, writing either 4 or 8 vertices into `out`.
    pub fn append<W: VertexSink>(
        &mut self,
        out: &mut W,
        device_quad: &mut Quad,
        mut local_quad: Option<&mut Quad>,
        color: PMColor4f,
        uv_subset: Rect,
        aa_flags: u32,
    ) {
        const FULL_COVERAGE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
        const ZERO_COVERAGE: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
        let empty_rect = Rect::EMPTY;

        if self.spec.uses_coverage_aa {
            let geom_subset = if self.spec.requires_geometry_subset {
                let outset = if aa_flags == QUAD_AA_ALL { 0.5 } else { 1.0 };
                rect_outset(device_quad.bounds(), outset, outset)
            } else {
                empty_rect
            };

            if aa_flags == QUAD_AA_NONE {
                let lq_ref = local_quad.as_deref();
                write_quad_vertices(
                    out,
                    &self.spec,
                    device_quad,
                    lq_ref,
                    &FULL_COVERAGE,
                    color,
                    geom_subset,
                    uv_subset,
                );
                write_quad_vertices(
                    out,
                    &self.spec,
                    device_quad,
                    lq_ref,
                    &ZERO_COVERAGE,
                    color,
                    geom_subset,
                    uv_subset,
                );
            } else {
                self.aa_helper.reset(device_quad, local_quad.as_deref());

                let mut edge_distances = if aa_flags == QUAD_AA_ALL {
                    [0.5_f32; 4]
                } else {
                    [
                        if (aa_flags & QUAD_AA_LEFT) != 0 { 0.5 } else { 0.0 },
                        if (aa_flags & QUAD_AA_BOTTOM) != 0 { 0.5 } else { 0.0 },
                        if (aa_flags & QUAD_AA_TOP) != 0 { 0.5 } else { 0.0 },
                        if (aa_flags & QUAD_AA_RIGHT) != 0 { 0.5 } else { 0.0 },
                    ]
                };

                // Inner vertices
                let coverage =
                    self.aa_helper.inset(edge_distances, device_quad, local_quad.as_deref_mut());
                write_quad_vertices(
                    out,
                    &self.spec,
                    device_quad,
                    local_quad.as_deref(),
                    &coverage,
                    color,
                    geom_subset,
                    uv_subset,
                );

                // Hairline adjustment for outer vertices
                let hairline = aa_flags == QUAD_AA_ALL
                    && coverage[0] < 1.0
                    && coverage[1] < 1.0
                    && coverage[2] < 1.0
                    && coverage[3] < 1.0;
                if hairline {
                    let len = self.aa_helper.get_edge_lengths();
                    let s1 = [len[1], len[0], len[3], len[2]];
                    let s2 = [len[2], len[3], len[0], len[1]];
                    for k in 0..4 {
                        let max_wh = s1[k].max(s2[k]);
                        edge_distances[k] *= 1.0_f32.max(2.0 - max_wh);
                    }
                }
                self.aa_helper.outset(edge_distances, device_quad, local_quad.as_deref_mut());
                write_quad_vertices(
                    out,
                    &self.spec,
                    device_quad,
                    local_quad.as_deref(),
                    &ZERO_COVERAGE,
                    color,
                    geom_subset,
                    uv_subset,
                );
            }
        } else {
            write_quad_vertices(
                out,
                &self.spec,
                device_quad,
                local_quad.as_deref(),
                &FULL_COVERAGE,
                color,
                empty_rect,
                uv_subset,
            );
        }
    }
}

/// Key inputs for `QuadPerEdgeAAGeometryProcessor::addToKey`.
#[derive(Clone, Copy, Debug)]
pub struct QuadGPKeyParams {
    pub has_tex_subset: bool,
    pub has_sampler: bool,
    pub needs_perspective: bool,
    pub saturate: bool,
    pub has_local_coord: bool,
    pub local_coord_is_3d: bool,
    pub has_color: bool,
    pub color_is_float: bool,
    pub coverage_mode: CoverageMode,
    pub has_geom_subset: bool,
}

/// Computes the 2-bit coverage key matching `QuadPerEdgeAAGeometryProcessor::addToKey`.
#[inline]
pub fn quad_gp_coverage_key(coverage_mode: CoverageMode, has_geom_subset: bool) -> u32 {
    if coverage_mode == CoverageMode::None {
        0
    } else if has_geom_subset {
        0x3
    } else if coverage_mode == CoverageMode::WithPosition {
        0x1
    } else {
        0x2
    }
}

/// Emits the vertex-position extraction GLSL snippet when `coverageMode == kWithPosition`.
pub fn quad_gp_emit_pos_vs(needs_perspective: bool, pos_attr_name: &str) -> String {
    if needs_perspective {
        format!("float3 position = {pos_attr_name}.xyz;")
    } else {
        format!("float2 position = {pos_attr_name}.xy;")
    }
}

/// Emits the vertex-shader coverage varying assignment for `CoverageMode::WithPosition`.
pub fn quad_gp_emit_coverage_vs(
    needs_perspective: bool,
    vs_out: &str,
    pos_attr_name: &str,
    cov_attr_name: &str,
) -> String {
    if needs_perspective {
        format!("{vs_out} = {pos_attr_name}.w * {pos_attr_name}.z;")
    } else {
        format!("{vs_out} = {cov_attr_name};")
    }
}

/// Emits the fragment-shader coverage computation (with optional `geoSubset` clipping).
pub fn quad_gp_emit_coverage_fs(
    needs_perspective: bool,
    cov_fs_in: &str,
    has_geom_subset: bool,
    output_coverage: &str,
) -> (String, String) {
    let pre_subset = if needs_perspective {
        format!("float coverage = {cov_fs_in} * sk_FragCoord.w;")
    } else {
        format!("float coverage = {cov_fs_in};")
    };
    let mut post_subset = String::new();
    if has_geom_subset {
        post_subset.push_str(
            "float4 dists4 = saturate(float4(1, 1, -1, -1) * (sk_FragCoord.xyxy - geoSubset));\
             float2 dists2 = dists4.xy + dists4.zw - 1;\
             coverage = min(coverage, dists2.x * dists2.y);",
        );
    }
    post_subset.push_str(&format!("half4 {output_coverage} = half4(coverage);"));
    (pre_subset, post_subset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VertexBufWriter;

    #[test]
    fn test_vertex_spec_sizes_and_modes() {
        let spec_2d_color = VertexSpec::new(
            QuadType::AxisAligned,
            ColorType::Byte,
            QuadType::AxisAligned,
            false,
            false,
            AAType::Coverage,
            true,
            IndexBufferOption::PictureFramed,
        );
        assert_eq!(spec_2d_color.coverage_mode(), CoverageMode::WithColor);
        assert_eq!(spec_2d_color.vertex_size(), 8 + 4);
        assert_eq!(select_write_quad_proc(&spec_2d_color), WriteQuadProcKind::Pos2DColor);

        let spec_persp_aa = VertexSpec::new(
            QuadType::Perspective,
            ColorType::Float,
            QuadType::Perspective,
            true,
            true,
            AAType::Coverage,
            true,
            IndexBufferOption::PictureFramed,
        );
        // Perspective requires geom subset -> forces WithPosition
        assert!(spec_persp_aa.requires_geometry_subset);
        assert_eq!(spec_persp_aa.coverage_mode(), CoverageMode::WithPosition);
        // float4 pos+cov (16) + float4 geomSubset (16) + float3 local (12) + float4 color (16) + float4 texSubset (16) = 76
        assert_eq!(spec_persp_aa.vertex_size(), 76);
        assert_eq!(select_write_quad_proc(&spec_persp_aa), WriteQuadProcKind::Generic);
    }

    #[test]
    fn test_tessellator_non_aa_and_aa_byte_lengths() {
        let spec_non_aa = VertexSpec::new(
            QuadType::AxisAligned,
            ColorType::Byte,
            QuadType::AxisAligned,
            true,
            false,
            AAType::None,
            true,
            IndexBufferOption::TriStrips,
        );
        let mut tess = QuadTessellator::new(spec_non_aa);
        let mut dev = Quad::from_rect(&Rect::from_ltrb(10.0, 20.0, 50.0, 60.0));
        let mut loc = Quad::from_rect(&Rect::from_ltrb(0.0, 0.0, 1.0, 1.0));
        let mut out = VertexBufWriter::new();
        tess.append(
            &mut out,
            &mut dev,
            Some(&mut loc),
            PMColor4f::new(1.0, 0.5, 0.25, 1.0),
            Rect::EMPTY,
            QUAD_AA_NONE,
        );
        assert_eq!(out.len(), 4 * spec_non_aa.vertex_size());

        let spec_aa = VertexSpec::new(
            QuadType::AxisAligned,
            ColorType::None,
            QuadType::AxisAligned,
            true,
            true,
            AAType::Coverage,
            false,
            IndexBufferOption::PictureFramed,
        );
        let mut tess_aa = QuadTessellator::new(spec_aa);
        let mut dev2 = Quad::from_rect(&Rect::from_ltrb(10.0, 20.0, 50.0, 60.0));
        let mut loc2 = Quad::from_rect(&Rect::from_ltrb(0.0, 0.0, 1.0, 1.0));
        let mut out2 = VertexBufWriter::new();
        tess_aa.append(
            &mut out2,
            &mut dev2,
            Some(&mut loc2),
            PMColor4f::WHITE,
            Rect::from_ltrb(0.1, 0.1, 0.9, 0.9),
            QUAD_AA_ALL,
        );
        assert_eq!(out2.len(), 8 * spec_aa.vertex_size());
    }

    #[test]
    fn test_issue_draw_plans() {
        assert_eq!(
            plan_issue_draw(false, IndexBufferOption::TriStrips, 3, 1, 100),
            DrawCommand::Draw { vertex_count: 4, base_vertex: 112 }
        );
        assert_eq!(
            plan_issue_draw(false, IndexBufferOption::PictureFramed, 2, 5, 10),
            DrawCommand::DrawIndexed {
                index_count: 150,
                base_index: 60,
                min_index_value: 16,
                max_index_value: 55,
                base_vertex: 10,
            }
        );
        assert_eq!(
            plan_issue_draw(true, IndexBufferOption::IndexedRects, 4, 3, 20),
            DrawCommand::DrawIndexPattern {
                index_count: 6,
                repeat_count: 3,
                max_repetitions: 4096,
                pattern_vertex_count: 4,
                base_vertex: 36,
            }
        );
    }

    #[test]
    fn test_min_color_type() {
        assert_eq!(min_color_type(PMColor4f::WHITE), ColorType::None);
        assert_eq!(min_color_type(PMColor4f::new(0.5, 0.25, 0.0, 1.0)), ColorType::Byte);
        assert_eq!(min_color_type(PMColor4f::new(1.5, 0.0, 0.0, 1.0)), ColorType::Float);
    }
}
