//! Safe Rust port of:
//! - `src/gpu/ganesh/GrGeometryProcessor.cpp`
//! - `src/gpu/ganesh/GrDefaultGeoProcFactory.cpp`

use skia_rs_geometry::Matrix;

use crate::types::{SampleUsageKind, ShaderType, SkSLType};

/// 4-byte alignment matching `GrGeometryProcessor::Attribute::AlignOffset`.
#[inline]
pub const fn align_attr_offset(offset: usize) -> usize {
    (offset + 3) & !3
}

/// Description of one attribute passed to `compute_implicit_attribute_layout` or `add_to_key`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AttributeLayoutInput {
    pub initialized: bool,
    pub cpu_type: u32,
    pub gpu_type: u8,
    pub has_explicit_offset: bool,
    pub explicit_offset: u32,
    pub size: usize,
}

/// Exact port of `GrGeometryProcessor::AttributeSet::initImplicit`.
/// Returns `(initialized_count, total_stride)`.
pub fn compute_implicit_attribute_layout(attrs: &[AttributeLayoutInput]) -> (i32, usize) {
    let mut count = 0i32;
    let mut stride = 0usize;
    for attr in attrs {
        if attr.initialized {
            count += 1;
            stride += align_attr_offset(attr.size);
        }
    }
    (count, stride)
}

/// Computes the exact key entry `(cpu_type_byte, gpu_type_byte, offset_u16)` for every raw
/// attribute in `GrGeometryProcessor::AttributeSet::addToKey`.
pub fn compute_attribute_key_entries(attrs: &[AttributeLayoutInput]) -> Vec<(u8, u8, u16)> {
    let mut out = Vec::with_capacity(attrs.len());
    let mut implicit_offset = 0usize;
    for attr in attrs {
        if attr.initialized {
            let off: i16 = if attr.has_explicit_offset {
                attr.explicit_offset as i16
            } else {
                let o = implicit_offset as i16;
                implicit_offset += align_attr_offset(attr.size);
                o
            };
            out.push((attr.cpu_type as u8, attr.gpu_type, off as u16));
        } else {
            out.push((0xff, 0xff, (-1i16) as u16));
        }
    }
    out
}

/// Exact port of `GrGeometryProcessor::ProgramImpl::setupUniformColor`.
pub fn emit_setup_uniform_color(
    output_name: &str,
    staged_local_var_name: &str,
    must_obfuscate_uniform_color: bool,
) -> String {
    let mut out = format!("{output_name} = {staged_local_var_name};");
    if must_obfuscate_uniform_color {
        out.push_str(&format!("{output_name} = max({output_name}, half4(0));"));
    }
    out
}

/// Decision returned by `plan_set_transform`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum SetTransformPlan {
    NoOp,
    Set4fv([f32; 4]),
    SetSkMatrix,
}

/// Exact port of `SkMatrixPriv::CheapEqual`.
#[inline]
pub fn cheap_matrix_equal(a: &[f32; 9], b: &[f32; 9]) -> bool {
    a == b
}

/// Exact port of `GrGeometryProcessor::ProgramImpl::SetTransform`.
pub fn plan_set_transform(
    uniform_valid: bool,
    prev_state: Option<&[f32; 9]>,
    matrix_9: &[f32; 9],
    is_scale_translate: bool,
    reduced_shader_mode: bool,
) -> SetTransformPlan {
    if !uniform_valid {
        return SetTransformPlan::NoOp;
    }
    if let Some(prev) = prev_state {
        if cheap_matrix_equal(prev, matrix_9) {
            return SetTransformPlan::NoOp;
        }
    }
    if is_scale_translate && !reduced_shader_mode {
        // SkMatrix indices: kMScaleX=0, kMTransX=2, kMScaleY=4, kMTransY=5
        SetTransformPlan::Set4fv([matrix_9[0], matrix_9[2], matrix_9[4], matrix_9[5]])
    } else {
        SetTransformPlan::SetSkMatrix
    }
}

/// Exact port of `write_passthrough_vertex_position` in `GrGeometryProcessor.cpp`.
pub fn emit_passthrough_vertex_position(
    in_pos_type: SkSLType,
    in_pos_name: &str,
    out_name: &str,
) -> String {
    let vec_len = in_pos_type.vec_length();
    debug_assert!(vec_len == 2 || vec_len == 3);
    format!("float{vec_len} {out_name} = {in_pos_name};")
}

/// Plan & generated code for `write_vertex_position` in `GrGeometryProcessor.cpp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteVertexPositionResult {
    pub needs_uniform: bool,
    pub uniform_type: SkSLType,
    pub out_type: SkSLType,
    pub code: String,
}

/// Determines whether `write_vertex_position` needs a uniform and what type it has.
pub fn plan_vertex_position_uniform(
    is_identity: bool,
    is_scale_translate: bool,
    reduced_shader_mode: bool,
) -> Option<SkSLType> {
    if is_identity && !reduced_shader_mode {
        None
    } else if is_scale_translate && !reduced_shader_mode {
        Some(SkSLType::Float4)
    } else {
        Some(SkSLType::Float3x3)
    }
}

/// Exact port of `write_vertex_position` GLSL emission after the uniform name is resolved.
pub fn emit_vertex_position_code(
    in_pos_type: SkSLType,
    in_pos_name: &str,
    out_name: &str,
    mangled_matrix_name: Option<&str>,
    is_identity: bool,
    is_scale_translate: bool,
    has_perspective: bool,
    reduced_shader_mode: bool,
    nonsquare_matrix_support: bool,
) -> WriteVertexPositionResult {
    if is_identity && !reduced_shader_mode {
        return WriteVertexPositionResult {
            needs_uniform: false,
            uniform_type: SkSLType::Void,
            out_type: in_pos_type,
            code: emit_passthrough_vertex_position(in_pos_type, in_pos_name, out_name),
        };
    }

    let use_compact = is_scale_translate && !reduced_shader_mode;
    let uniform_type = if use_compact {
        SkSLType::Float4
    } else {
        SkSLType::Float3x3
    };
    let mat = mangled_matrix_name.unwrap_or("");

    if in_pos_type == SkSLType::Float3 {
        let code = if use_compact {
            format!("float3 {out_name} = {mat}.xz1 * {in_pos_name} + {mat}.yw0;\n")
        } else {
            format!("float3 {out_name} = {mat} * {in_pos_name};\n")
        };
        return WriteVertexPositionResult {
            needs_uniform: true,
            uniform_type,
            out_type: SkSLType::Float3,
            code,
        };
    }

    if has_perspective {
        debug_assert!(!use_compact);
        return WriteVertexPositionResult {
            needs_uniform: true,
            uniform_type,
            out_type: SkSLType::Float3,
            code: format!("float3 {out_name} = ({mat} * {in_pos_name}.xy1);"),
        };
    }

    let code = if use_compact {
        format!("float2 {out_name} = {mat}.xz * {in_pos_name} + {mat}.yw;\n")
    } else if nonsquare_matrix_support {
        format!("float2 {out_name} = float3x2({mat}) * {in_pos_name}.xy1;\n")
    } else {
        format!("float2 {out_name} = ({mat} * {in_pos_name}.xy1).xy;\n")
    };
    WriteVertexPositionResult {
        needs_uniform: true,
        uniform_type,
        out_type: SkSLType::Float2,
        code,
    }
}

// ============================================================================
// collectTransforms + emitTransformCode graph solver
// ============================================================================

/// Flattened FP node input for `solve_collect_transforms`.
/// Nodes MUST be ordered in pre-order (root-first), matching pipeline FP tree traversal.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FpTreeNode {
    /// Index of parent node, or `-1` if this is a root FP in the pipeline.
    pub parent_index: i32,
    /// `SkSL::SampleUsage::Kind` discriminant.
    pub sample_kind: i32,
    /// `fp.sampleUsage().hasPerspective()`.
    pub has_perspective: bool,
    /// `fp.usesSampleCoordsDirectly()`.
    pub uses_sample_coords_directly: bool,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BaseCoordKind {
    None = 0,
    Local = 1,
    Position = 2,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CoordsSourceKind {
    /// No varying assigned (`SkSLType::kVoid`).
    None = 0,
    /// Uses `baseLocalCoordFSVar` (either the GP's FS var or the `LocalCoord` varying).
    BaseLocalCoord = 1,
    /// Uses a lifted transform varying at `lifted_varying_index`.
    LiftedVarying = 2,
}

/// Output per FP node from `solve_collect_transforms`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FpCoordsDecision {
    pub source_kind: i32,
    /// Valid iff `source_kind == CoordsSourceKind::LiftedVarying`.
    pub lifted_varying_index: i32,
    pub has_coords_param: bool,
}

/// One lifted transform varying created during `collectTransforms`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LiftedVaryingPlan {
    /// Index into the input `nodes` slice identifying `lastMatrixFP`.
    pub matrix_fp_index: i32,
    /// `lastMatrixTraversalIndex` used to format `"TransformedCoords_%d"`.
    pub traversal_index: i32,
    /// `SkSLType::Float2` or `SkSLType::Float3`.
    pub varying_type: u8,
    /// Whether `inputCoords` is `localCoordsVar` (`Local`) or `positionVar` (`Position`).
    pub input_base_coord: i32,
}

/// Complete result of `solve_collect_transforms`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectTransformsPlan {
    pub needs_base_local_coord_varying: bool,
    pub decisions: Vec<FpCoordsDecision>,
    pub lifted_varyings: Vec<LiftedVaryingPlan>,
}

/// Exact port of `GrGeometryProcessor::ProgramImpl::collectTransforms(...)` tree traversal
/// and varying-lifting solver.
///
/// `roots` lists the indices of top-level pipeline FPs in order; `children[i]` lists the
/// child indices of node `i` in order.
pub fn solve_collect_transforms(
    nodes: &[FpTreeNode],
    roots: &[usize],
    children: &[Vec<usize>],
    local_coords_shader: ShaderType,
    local_coords_type: SkSLType,
    position_type: SkSLType,
) -> CollectTransformsPlan {
    let n = nodes.len();
    let can_use_position = position_type != SkSLType::Void;
    let init_has_perspective = local_coords_type.vec_length() == 3;

    let mut decisions = vec![
        FpCoordsDecision {
            source_kind: CoordsSourceKind::None as i32,
            lifted_varying_index: -1,
            has_coords_param: false,
        };
        n
    ];
    let mut needs_base_local_coord_varying = false;
    let mut lifted_varyings: Vec<LiftedVaryingPlan> = Vec::new();
    // Map from matrix_fp_index -> index in lifted_varyings
    let mut matrix_fp_to_varying: Vec<i32> = vec![-1; n];

    let mut traversal_index: i32 = 0;

    #[allow(clippy::too_many_arguments)]
    fn visit(
        node_idx: usize,
        nodes: &[FpTreeNode],
        children: &[Vec<usize>],
        local_coords_shader: ShaderType,
        position_type: SkSLType,
        can_use_position: bool,
        mut has_perspective: bool,
        mut last_matrix_fp: Option<usize>,
        mut last_matrix_traversal_index: i32,
        mut base_coord: BaseCoordKind,
        traversal_index: &mut i32,
        needs_base_local_coord_varying: &mut bool,
        decisions: &mut [FpCoordsDecision],
        lifted_varyings: &mut Vec<LiftedVaryingPlan>,
        matrix_fp_to_varying: &mut [i32],
    ) {
        *traversal_index += 1;
        let node = nodes[node_idx];
        let kind = SampleUsageKind::from_i32(node.sample_kind).unwrap_or(SampleUsageKind::None);

        if local_coords_shader == ShaderType::Vertex {
            match kind {
                SampleUsageKind::None => {
                    debug_assert_eq!(node.parent_index, -1);
                }
                SampleUsageKind::PassThrough => {}
                SampleUsageKind::UniformMatrix => {
                    has_perspective |= node.has_perspective;
                    last_matrix_fp = Some(node_idx);
                    last_matrix_traversal_index = *traversal_index;
                }
                SampleUsageKind::FragCoord => {
                    has_perspective = position_type == SkSLType::Float3;
                    last_matrix_fp = None;
                    last_matrix_traversal_index = -1;
                    base_coord = BaseCoordKind::Position;
                }
                SampleUsageKind::Explicit => {
                    base_coord = BaseCoordKind::None;
                }
            }
        } else {
            base_coord = BaseCoordKind::None;
        }

        let mut source_kind = CoordsSourceKind::None;
        let mut lifted_varying_index = -1i32;
        let mut has_coords_param = node.uses_sample_coords_directly;

        if node.uses_sample_coords_directly
            && (base_coord == BaseCoordKind::Local
                || (base_coord == BaseCoordKind::Position
                    && last_matrix_fp.is_some()
                    && can_use_position))
        {
            match last_matrix_fp {
                None => {
                    if local_coords_shader == ShaderType::Vertex {
                        *needs_base_local_coord_varying = true;
                    }
                    source_kind = CoordsSourceKind::BaseLocalCoord;
                }
                Some(mfp_idx) => {
                    let v_idx = if matrix_fp_to_varying[mfp_idx] >= 0 {
                        matrix_fp_to_varying[mfp_idx]
                    } else {
                        let new_idx = lifted_varyings.len() as i32;
                        lifted_varyings.push(LiftedVaryingPlan {
                            matrix_fp_index: mfp_idx as i32,
                            traversal_index: last_matrix_traversal_index,
                            varying_type: if has_perspective {
                                SkSLType::Float3 as u8
                            } else {
                                SkSLType::Float2 as u8
                            },
                            input_base_coord: base_coord as i32,
                        });
                        matrix_fp_to_varying[mfp_idx] = new_idx;
                        new_idx
                    };
                    source_kind = CoordsSourceKind::LiftedVarying;
                    lifted_varying_index = v_idx;
                }
            }
            has_coords_param = false;
        }

        decisions[node_idx] = FpCoordsDecision {
            source_kind: source_kind as i32,
            lifted_varying_index,
            has_coords_param,
        };

        for &child_idx in &children[node_idx] {
            visit(
                child_idx,
                nodes,
                children,
                local_coords_shader,
                position_type,
                can_use_position,
                has_perspective,
                last_matrix_fp,
                last_matrix_traversal_index,
                base_coord,
                traversal_index,
                needs_base_local_coord_varying,
                decisions,
                lifted_varyings,
                matrix_fp_to_varying,
            );
            let child_kind =
                SampleUsageKind::from_i32(nodes[child_idx].sample_kind).unwrap_or(SampleUsageKind::None);
            if source_kind == CoordsSourceKind::None
                && child_kind != SampleUsageKind::Explicit
                && child_kind != SampleUsageKind::FragCoord
                && decisions[child_idx].has_coords_param
            {
                decisions[node_idx].has_coords_param = true;
            }
        }
    }

    for &root_idx in roots {
        visit(
            root_idx,
            nodes,
            children,
            local_coords_shader,
            position_type,
            can_use_position,
            init_has_perspective,
            None,
            -1,
            BaseCoordKind::Local,
            &mut traversal_index,
            &mut needs_base_local_coord_varying,
            &mut decisions,
            &mut lifted_varyings,
            &mut matrix_fp_to_varying,
        );
    }

    CollectTransformsPlan {
        needs_base_local_coord_varying,
        decisions,
        lifted_varyings,
    }
}

/// Formats one vertex-shader transform assignment block in
/// `GrGeometryProcessor::ProgramImpl::emitTransformCode`.
pub fn emit_single_transform_code(
    varying_vs_out: &str,
    varying_type: SkSLType,
    transform_expr: &str,
    input_coords_name: &str,
    input_coords_type: SkSLType,
    nonsquare_matrix_support: bool,
) -> String {
    let input_str = if input_coords_type == SkSLType::Float2 {
        format!("{input_coords_name}.xy1")
    } else {
        debug_assert_eq!(input_coords_type, SkSLType::Float3);
        input_coords_name.to_string()
    };

    let assign = if varying_type == SkSLType::Float2 {
        if nonsquare_matrix_support {
            format!("{varying_vs_out} = float3x2({transform_expr}) * {input_str}")
        } else {
            format!("{varying_vs_out} = ({transform_expr} * {input_str}).xy")
        }
    } else {
        debug_assert_eq!(varying_type, SkSLType::Float3);
        format!("{varying_vs_out} = {transform_expr} * {input_str}")
    };

    format!("{{\n{assign};\n}}\n")
}

// ============================================================================
// GrDefaultGeoProcFactory
// ============================================================================

/// Exact mirror of `GPFlag` in `GrDefaultGeoProcFactory.cpp`.
pub mod default_gp_flags {
    pub const COLOR_ATTRIBUTE: u32 = 0x1;
    pub const COLOR_ATTRIBUTE_IS_WIDE: u32 = 0x2;
    pub const LOCAL_COORD_ATTRIBUTE: u32 = 0x4;
    pub const COVERAGE_ATTRIBUTE: u32 = 0x8;
    pub const COVERAGE_ATTRIBUTE_TWEAK: u32 = 0x10;
    pub const COVERAGE_ATTRIBUTE_UNCLAMPED: u32 = 0x20;
}

/// Exact mirror of `GrDefaultGeoProcFactory::Color::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DefaultGPColorType {
    PremulGrColorUniform = 0,
    PremulGrColorAttribute = 1,
    PremulWideColorAttribute = 2,
}

/// Exact mirror of `GrDefaultGeoProcFactory::Coverage::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DefaultGPCoverageType {
    Solid = 0,
    Uniform = 1,
    Attribute = 2,
    AttributeTweakAlpha = 3,
    AttributeUnclamped = 4,
}

/// Exact mirror of `GrDefaultGeoProcFactory::LocalCoords::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DefaultGPLocalCoordsType {
    Unused = 0,
    UsePosition = 1,
    HasExplicit = 2,
}

/// Exact port of `GrDefaultGeoProcFactory::Make` flag & local-coords derivation.
/// Returns `(gp_flags, local_coords_will_be_read)`.
pub fn compute_default_gp_flags(
    color_type: i32,
    coverage_type: i32,
    local_coords_type: i32,
) -> (u32, bool) {
    let mut flags = 0u32;
    if color_type == DefaultGPColorType::PremulGrColorAttribute as i32 {
        flags |= default_gp_flags::COLOR_ATTRIBUTE;
    } else if color_type == DefaultGPColorType::PremulWideColorAttribute as i32 {
        flags |= default_gp_flags::COLOR_ATTRIBUTE | default_gp_flags::COLOR_ATTRIBUTE_IS_WIDE;
    }

    if coverage_type == DefaultGPCoverageType::Attribute as i32 {
        flags |= default_gp_flags::COVERAGE_ATTRIBUTE;
    } else if coverage_type == DefaultGPCoverageType::AttributeTweakAlpha as i32 {
        flags |= default_gp_flags::COVERAGE_ATTRIBUTE | default_gp_flags::COVERAGE_ATTRIBUTE_TWEAK;
    } else if coverage_type == DefaultGPCoverageType::AttributeUnclamped as i32 {
        flags |=
            default_gp_flags::COVERAGE_ATTRIBUTE | default_gp_flags::COVERAGE_ATTRIBUTE_UNCLAMPED;
    }

    if local_coords_type == DefaultGPLocalCoordsType::HasExplicit as i32 {
        flags |= default_gp_flags::LOCAL_COORD_ATTRIBUTE;
    }

    let local_coords_will_be_read = local_coords_type != DefaultGPLocalCoordsType::Unused as i32;
    (flags, local_coords_will_be_read)
}

/// Exact port of `DefaultGeoProc::addToKey` base key calculation (before `AddMatrixKeys`).
/// Returns `(base_key, uses_local_matrix)`.
#[inline]
pub const fn default_gp_key_base(
    flags: u32,
    coverage: u8,
    local_coords_will_be_read: bool,
    has_explicit_local_coords: bool,
) -> (u32, bool) {
    let mut key = flags;
    if coverage == 0xff {
        key |= 0x80;
    }
    if local_coords_will_be_read {
        key |= 0x100;
    }
    let uses_local_matrix = local_coords_will_be_read && !has_explicit_local_coords;
    (key, uses_local_matrix)
}

/// Exact port of `GrDefaultGeoProcFactory::MakeForDeviceSpace` inverse local matrix computation.
/// Returns `None` if `view_matrix` is not invertible when local coords are used.
pub fn compute_device_space_local_matrix(
    local_coords_type: i32,
    view_matrix_9: &[f32; 9],
    local_matrix_9: Option<&[f32; 9]>,
) -> Option<[f32; 9]> {
    let mut inverse = Matrix::identity();
    if local_coords_type != DefaultGPLocalCoordsType::Unused as i32 {
        let mut vm = Matrix::identity();
        vm.set9(view_matrix_9);
        inverse = vm.invert()?;
        if let Some(lm9) = local_matrix_9 {
            let mut lm = Matrix::identity();
            lm.set9(lm9);
            inverse.post_concat(&lm);
        }
    }
    Some(inverse.mat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_layout_and_key_entries() {
        let attrs = [
            AttributeLayoutInput {
                initialized: true,
                cpu_type: 1,
                gpu_type: SkSLType::Float2 as u8,
                has_explicit_offset: false,
                explicit_offset: 0,
                size: 8,
            },
            AttributeLayoutInput {
                initialized: false,
                cpu_type: 0,
                gpu_type: 0,
                has_explicit_offset: false,
                explicit_offset: 0,
                size: 0,
            },
            AttributeLayoutInput {
                initialized: true,
                cpu_type: 4,
                gpu_type: SkSLType::Half4 as u8,
                has_explicit_offset: false,
                explicit_offset: 0,
                size: 4,
            },
        ];
        let (cnt, stride) = compute_implicit_attribute_layout(&attrs);
        assert_eq!(cnt, 2);
        assert_eq!(stride, 12);

        let keys = compute_attribute_key_entries(&attrs);
        assert_eq!(keys[0], (1, SkSLType::Float2 as u8, 0));
        assert_eq!(keys[1], (0xff, 0xff, 0xffff));
        assert_eq!(keys[2], (4, SkSLType::Half4 as u8, 8));
    }

    #[test]
    fn vertex_position_codegen_variants() {
        let id = emit_vertex_position_code(
            SkSLType::Float2,
            "inPos",
            "_tmp_0_inPos",
            None,
            true,
            true,
            false,
            false,
            true,
        );
        assert!(!id.needs_uniform);
        assert_eq!(id.code, "float2 _tmp_0_inPos = inPos;");

        let st = emit_vertex_position_code(
            SkSLType::Float2,
            "inPos",
            "_tmp_0_inPos",
            Some("uView"),
            false,
            true,
            false,
            false,
            true,
        );
        assert!(st.needs_uniform);
        assert_eq!(st.uniform_type, SkSLType::Float4);
        assert_eq!(
            st.code,
            "float2 _tmp_0_inPos = uView.xz * inPos + uView.yw;\n"
        );

        let persp = emit_vertex_position_code(
            SkSLType::Float2,
            "inPos",
            "_tmp_0_inPos",
            Some("uView"),
            false,
            false,
            true,
            false,
            true,
        );
        assert_eq!(persp.out_type, SkSLType::Float3);
        assert_eq!(
            persp.code,
            "float3 _tmp_0_inPos = (uView * inPos.xy1);"
        );
    }

    #[test]
    fn collect_transforms_lifts_matrix_chains() {
        // Root (0) -> child (1, UniformMatrix, affine) -> grandchild (2, PassThrough, uses coords)
        let nodes = [
            FpTreeNode {
                parent_index: -1,
                sample_kind: SampleUsageKind::None as i32,
                has_perspective: false,
                uses_sample_coords_directly: false,
            },
            FpTreeNode {
                parent_index: 0,
                sample_kind: SampleUsageKind::UniformMatrix as i32,
                has_perspective: false,
                uses_sample_coords_directly: false,
            },
            FpTreeNode {
                parent_index: 1,
                sample_kind: SampleUsageKind::PassThrough as i32,
                has_perspective: false,
                uses_sample_coords_directly: true,
            },
        ];
        let children = vec![vec![1], vec![2], vec![]];
        let plan = solve_collect_transforms(
            &nodes,
            &[0],
            &children,
            ShaderType::Vertex,
            SkSLType::Float2,
            SkSLType::Float2,
        );
        assert!(!plan.needs_base_local_coord_varying);
        assert_eq!(plan.lifted_varyings.len(), 1);
        assert_eq!(plan.lifted_varyings[0].matrix_fp_index, 1);
        assert_eq!(plan.lifted_varyings[0].traversal_index, 2);
        assert_eq!(plan.lifted_varyings[0].varying_type, SkSLType::Float2 as u8);
        assert_eq!(
            plan.decisions[2].source_kind,
            CoordsSourceKind::LiftedVarying as i32
        );
        assert!(!plan.decisions[2].has_coords_param);
        assert!(!plan.decisions[0].has_coords_param);
    }

    #[test]
    fn default_gp_flags_and_device_space_matrix() {
        let (flags, reads_lc) = compute_default_gp_flags(
            DefaultGPColorType::PremulWideColorAttribute as i32,
            DefaultGPCoverageType::AttributeTweakAlpha as i32,
            DefaultGPLocalCoordsType::UsePosition as i32,
        );
        assert_eq!(
            flags,
            default_gp_flags::COLOR_ATTRIBUTE
                | default_gp_flags::COLOR_ATTRIBUTE_IS_WIDE
                | default_gp_flags::COVERAGE_ATTRIBUTE
                | default_gp_flags::COVERAGE_ATTRIBUTE_TWEAK
        );
        assert!(reads_lc);

        let (key, uses_lm) = default_gp_key_base(flags, 0xff, true, false);
        assert_eq!(key, flags | 0x80 | 0x100);
        assert!(uses_lm);

        let scale2 = [2.0, 0.0, 10.0, 0.0, 2.0, 20.0, 0.0, 0.0, 1.0];
        let inv = compute_device_space_local_matrix(
            DefaultGPLocalCoordsType::UsePosition as i32,
            &scale2,
            None,
        )
        .expect("invertible");
        assert!((inv[0] - 0.5).abs() < 1e-6);
        assert!((inv[2] - (-5.0)).abs() < 1e-6);

        // Singular matrix returns None
        let singular = [0.0; 9];
        assert!(compute_device_space_local_matrix(
            DefaultGPLocalCoordsType::UsePosition as i32,
            &singular,
            None,
        )
        .is_none());
    }
}
