//! Safe Rust port of `src/gpu/graphite/ShaderInfo.cpp`.
//!
//! Provides exact SkSL code generation for vertex and fragment shaders, uniform/SSBO/storage-buffer/
//! storage-fallback-texture layouts, sampler descriptor extraction, varying declarations, blend
//! info & coverage output emission, depth settings, and pipeline/shader labels.

use skia_rs_gpu_shared::blend::{blend_modifies_dst, BlendCoeff, BlendEquation, BlendMode};
use skia_rs_gpu_shared::blend_formula::{
    get_blend_formula, get_lcd_blend_formula, BlendFormula, OutputType,
};
use skia_rs_sksl_core::type_shared::SkSLType;

use crate::shader_code_dict::{CodegenNode, SnippetArgs};
use crate::types::{
    snippet_flags, texture_format_has_depth, AttributeSpec, BackendApi, CompareOp, Coverage,
    DstReadStrategy, Interpolation, Layout, ResourceBindingRequirements, SamplerDesc,
    UniformOffsetCalculator, UniformSpec, VaryingSpec, BUILTIN_CODE_SNIPPET_ID_COUNT,
    FIXED_BLEND_ID_OFFSET,
};

/// Exact equivalent of `skgpu::BlendInfo`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlendInfo {
    pub equation: BlendEquation,
    pub src_coeff: BlendCoeff,
    pub dst_coeff: BlendCoeff,
    pub blend_constant: [f32; 4],
    pub writes_color: bool,
}

impl Default for BlendInfo {
    fn default() -> Self {
        Self {
            equation: BlendEquation::Add,
            src_coeff: BlendCoeff::One,
            dst_coeff: BlendCoeff::Zero,
            blend_constant: [0.0, 0.0, 0.0, 0.0],
            writes_color: true,
        }
    }
}

const fn make_simple_blend_info(src_coeff: BlendCoeff, dst_coeff: BlendCoeff) -> BlendInfo {
    BlendInfo {
        equation: BlendEquation::Add,
        src_coeff,
        dst_coeff,
        blend_constant: [0.0, 0.0, 0.0, 0.0],
        writes_color: blend_modifies_dst(BlendEquation::Add, src_coeff, dst_coeff),
    }
}

/// Exact port of `get_advanced_blend_equation` in `ShaderInfo.cpp`.
pub const fn get_advanced_blend_equation(mode: BlendMode) -> BlendEquation {
    match mode {
        BlendMode::Overlay => BlendEquation::Overlay,
        BlendMode::Darken => BlendEquation::Darken,
        BlendMode::Lighten => BlendEquation::Lighten,
        BlendMode::ColorDodge => BlendEquation::ColorDodge,
        BlendMode::ColorBurn => BlendEquation::ColorBurn,
        BlendMode::HardLight => BlendEquation::HardLight,
        BlendMode::SoftLight => BlendEquation::SoftLight,
        BlendMode::Difference => BlendEquation::Difference,
        BlendMode::Exclusion => BlendEquation::Exclusion,
        BlendMode::Multiply => BlendEquation::Multiply,
        BlendMode::Hue => BlendEquation::HSLHue,
        BlendMode::Saturation => BlendEquation::HSLSaturation,
        BlendMode::Color => BlendEquation::HSLColor,
        BlendMode::Luminosity => BlendEquation::HSLLuminosity,
        _ => BlendEquation::Illegal,
    }
}

const fn make_hardware_advanced_blend_info(mode: BlendMode) -> BlendInfo {
    BlendInfo {
        equation: get_advanced_blend_equation(mode),
        src_coeff: BlendCoeff::One,
        dst_coeff: BlendCoeff::Zero,
        blend_constant: [0.0, 0.0, 0.0, 0.0],
        writes_color: true,
    }
}

/// Exact port of `gBlendTable[kSkBlendModeCount]` in `ShaderInfo.cpp`.
pub const BLEND_TABLE: [BlendInfo; BlendMode::COUNT] = [
    make_simple_blend_info(BlendCoeff::Zero, BlendCoeff::Zero), // Clear
    make_simple_blend_info(BlendCoeff::One, BlendCoeff::Zero),  // Src
    make_simple_blend_info(BlendCoeff::Zero, BlendCoeff::One),  // Dst
    make_simple_blend_info(BlendCoeff::One, BlendCoeff::ISA),   // SrcOver
    make_simple_blend_info(BlendCoeff::IDA, BlendCoeff::One),   // DstOver
    make_simple_blend_info(BlendCoeff::DA, BlendCoeff::Zero),   // SrcIn
    make_simple_blend_info(BlendCoeff::Zero, BlendCoeff::SA),   // DstIn
    make_simple_blend_info(BlendCoeff::IDA, BlendCoeff::Zero),  // SrcOut
    make_simple_blend_info(BlendCoeff::Zero, BlendCoeff::ISA),  // DstOut
    make_simple_blend_info(BlendCoeff::DA, BlendCoeff::ISA),    // SrcATop
    make_simple_blend_info(BlendCoeff::IDA, BlendCoeff::SA),    // DstATop
    make_simple_blend_info(BlendCoeff::IDA, BlendCoeff::ISA),   // Xor
    make_simple_blend_info(BlendCoeff::One, BlendCoeff::One),   // Plus
    make_simple_blend_info(BlendCoeff::Zero, BlendCoeff::SC),   // Modulate
    make_simple_blend_info(BlendCoeff::One, BlendCoeff::ISC),   // Screen
    make_hardware_advanced_blend_info(BlendMode::Overlay),
    make_hardware_advanced_blend_info(BlendMode::Darken),
    make_hardware_advanced_blend_info(BlendMode::Lighten),
    make_hardware_advanced_blend_info(BlendMode::ColorDodge),
    make_hardware_advanced_blend_info(BlendMode::ColorBurn),
    make_hardware_advanced_blend_info(BlendMode::HardLight),
    make_hardware_advanced_blend_info(BlendMode::SoftLight),
    make_hardware_advanced_blend_info(BlendMode::Difference),
    make_hardware_advanced_blend_info(BlendMode::Exclusion),
    make_hardware_advanced_blend_info(BlendMode::Multiply),
    make_hardware_advanced_blend_info(BlendMode::Hue),
    make_hardware_advanced_blend_info(BlendMode::Saturation),
    make_hardware_advanced_blend_info(BlendMode::Color),
    make_hardware_advanced_blend_info(BlendMode::Luminosity),
];

pub const fn blend_info_for_mode(mode: BlendMode) -> BlendInfo {
    BLEND_TABLE[mode as usize]
}

/// Depth settings computed in `ShaderInfo::Make`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DepthSettings {
    pub compare_op: CompareOp,
    pub write_enabled: bool,
}

impl Default for DepthSettings {
    fn default() -> Self {
        Self {
            compare_op: CompareOp::Always,
            write_enabled: false,
        }
    }
}

/// Exact port of depth settings calculation in `ShaderInfo::Make`.
pub const fn compute_depth_settings(
    depth_stencil_format: u8,
    step_requires_depth: bool,
    step_performs_shading: bool,
) -> DepthSettings {
    if texture_format_has_depth(depth_stencil_format) {
        if step_requires_depth {
            DepthSettings {
                compare_op: CompareOp::Less,
                write_enabled: true,
            }
        } else {
            DepthSettings {
                compare_op: CompareOp::LEqual,
                write_enabled: step_performs_shading,
            }
        }
    } else {
        DepthSettings {
            compare_op: CompareOp::Always,
            write_enabled: false,
        }
    }
}

/// Determines the final `SkBlendMode` and effective `DstReadStrategy` in `generateFragmentSkSL`.
pub const fn resolve_final_blend_and_dst_read(
    final_blend_snippet_id: i32,
    can_use_hw_blending: bool,
    initial_dst_read_strategy: DstReadStrategy,
) -> (BlendMode, DstReadStrategy) {
    let fixed_mode = if final_blend_snippet_id < BUILTIN_CODE_SNIPPET_ID_COUNT as i32
        && final_blend_snippet_id >= FIXED_BLEND_ID_OFFSET
    {
        BlendMode::from_i32(final_blend_snippet_id - FIXED_BLEND_ID_OFFSET)
    } else {
        None
    };

    if let Some(bm) = fixed_mode {
        if can_use_hw_blending {
            return (bm, DstReadStrategy::NoneRequired);
        }
    }
    (BlendMode::Src, initial_dst_read_strategy)
}

/// Computes `BlendInfo` and coverage formula for a fragment shader's final output.
pub fn compute_coverage_blend_formula(
    final_coverage: Coverage,
    final_blend_mode: BlendMode,
) -> BlendFormula {
    if final_coverage == Coverage::LCD {
        get_lcd_blend_formula(final_blend_mode)
    } else {
        get_blend_formula(false, true, final_blend_mode)
    }
}

fn sksl_type_str(ty: SkSLType) -> &'static str {
    let cstr = ty.type_string_cstr();
    core::str::from_utf8(&cstr[..cstr.len() - 1]).unwrap_or("void")
}

/// Exact port of `get_uniform_header`.
pub fn get_uniform_header(set: i32, buffer_id: i32) -> String {
    format!(
        "layout (set={}, binding={}) uniform CombinedUniforms {{\n",
        set, buffer_id
    )
}

/// Exact port of `get_uniforms`.
pub fn get_uniforms(
    offsetter: &mut UniformOffsetCalculator,
    uniforms: &[UniformSpec],
    mangling_suffix: i32,
    mut wrote_paint_color: Option<&mut bool>,
    debug_comments: bool,
) -> String {
    let mut result = String::new();
    for u in uniforms {
        let mut uniform_name = u.name.clone();
        if u.is_paint_color {
            if let Some(ref mut wrote) = wrote_paint_color {
                if **wrote {
                    if debug_comments {
                        result.push_str(&format!("// deduplicated {}\n", u.name));
                    }
                    continue;
                }
                **wrote = true;
            }
        } else if mangling_suffix >= 0 {
            uniform_name.push('_');
            uniform_name.push_str(&mangling_suffix.to_string());
        }

        let offset = offsetter.advance_offset(u.ty, u.count);
        result.push_str(&format!(
            "layout(offset={}) {} {}",
            offset,
            sksl_type_str(u.ty),
            uniform_name
        ));
        if u.count != 0 {
            result.push('[');
            result.push_str(&u.count.to_string());
            result.push(']');
        }
        result.push_str(";\n");
    }
    result
}

/// Exact port of `get_ssbo_fields`.
pub fn get_ssbo_fields(
    uniforms: &[UniformSpec],
    mangling_suffix: i32,
    mut wrote_paint_color: Option<&mut bool>,
    debug_comments: bool,
) -> String {
    let mut result = String::new();
    for u in uniforms {
        let mut uniform_name = u.name.clone();
        if u.is_paint_color {
            if let Some(ref mut wrote) = wrote_paint_color {
                if **wrote {
                    if debug_comments {
                        result.push_str(&format!("// deduplicated {}\n", u.name));
                    }
                    continue;
                }
                **wrote = true;
            }
        } else if mangling_suffix >= 0 {
            uniform_name.push('_');
            uniform_name.push_str(&mangling_suffix.to_string());
        }

        result.push_str(&format!("{} {}", sksl_type_str(u.ty), uniform_name));
        if u.count != 0 {
            result.push_str(&format!("[{}]", u.count));
        }
        result.push_str(";\n");
    }
    result
}

/// Exact port of `emit_intrinsic_constants`.
pub fn emit_intrinsic_constants(binding_reqs: &ResourceBindingRequirements) -> String {
    let mut offsetter = UniformOffsetCalculator::for_top_level(binding_reqs.uniform_buffer_layout, 0);
    let mut result = if binding_reqs.use_push_constants_for_intrinsic_constants {
        let backend_kw = if binding_reqs.backend_api == BackendApi::Vulkan {
            "vulkan"
        } else {
            "webgpu"
        };
        format!(
            "layout ({}, push_constant) uniform IntrinsicUniforms {{\n",
            backend_kw
        )
    } else {
        format!(
            "layout (set={}, binding={}) uniform IntrinsicUniforms {{\n",
            binding_reqs.uniforms_set_idx, binding_reqs.intrinsic_buffer_binding
        )
    };
    let intrinsics = [
        UniformSpec::new("viewport", SkSLType::Float4, 0),
        UniformSpec::new("dstReadBounds", SkSLType::Float4, 0),
    ];
    result.push_str(&get_uniforms(&mut offsetter, &intrinsics, -1, None, false));
    result.push_str("};\n\n");
    result
}

/// Exact port of `emit_uniforms_from_storage_buffer`.
pub fn emit_uniforms_from_storage_buffer(
    index_var_name: &str,
    uniforms: &[UniformSpec],
) -> String {
    let mut result = String::new();
    for u in uniforms {
        result.push_str(&format!("{} {}", sksl_type_str(u.ty), u.name));
        if u.count != 0 {
            result.push_str(&format!("[{}]", u.count));
        }
        result.push_str(&format!(
            " = combinedUniformData[{}].{};\n",
            index_var_name, u.name
        ));
    }
    result
}

/// Exact port of `emit_step_storage_buffer`.
pub fn emit_step_storage_buffer(
    binding_reqs: &ResourceBindingRequirements,
    storage_uniforms: &[UniformSpec],
) -> String {
    let mut fields = String::new();
    for a in storage_uniforms {
        fields.push_str(&format!("{} {}", sksl_type_str(a.ty), a.name));
        if a.count != 0 {
            fields.push('[');
            fields.push_str(&a.count.to_string());
            fields.push(']');
        }
        fields.push_str(";\n");
    }
    format!(
        "struct StepStorageData {{\n{}}};\n\
         layout (set={}, binding={}) readonly buffer StepStorageBuffer {{\n\
         \x20   StepStorageData stepStorageData[];\n\
         }};\n\
         inline StepStorageData readStepStorageData(int idx) {{\n\
         \x20   return stepStorageData[idx];\n\
         }}\n\
         inline StepStorageData readStepStorageData(uint idx) {{\n\
         \x20   return stepStorageData[idx];\n\
         }}\n",
        fields, binding_reqs.uniforms_set_idx, binding_reqs.storage_buffer_binding
    )
}

/// Exact port of `emit_storage_fallback_texture` (`ShaderInfo::EmitStorageFallbackTexture`).
pub fn emit_storage_fallback_texture(
    binding_reqs: &ResourceBindingRequirements,
    storage_uniforms: &[UniformSpec],
) -> String {
    if storage_uniforms.is_empty() {
        return String::new();
    }

    let mut fields = String::new();
    for a in storage_uniforms {
        fields.push_str(&format!("    {} {};\n", sksl_type_str(a.ty), a.name));
    }

    const SWIZZLES: [&str; 4] = ["x", "y", "z", "w"];
    let mut field_assignments = String::new();
    let mut calculator = UniformOffsetCalculator::for_struct(Layout::Std430);

    for a in storage_uniforms {
        let byte_offset = calculator.advance_offset(a.ty, a.count);
        let float_offset = byte_offset / 4;
        let start_texel = float_offset / 4;
        let start_comp = (float_offset % 4) as usize;

        let mat = a.ty.matrix_size();
        let vec = a.ty.vec_length();

        let mut expr = if mat == 2 {
            if start_comp == 0 {
                format!("float2x2(t{}.xy, t{}.zw)", start_texel, start_texel)
            } else {
                format!("float2x2(t{}.zw, t{}.xy)", start_texel, start_texel + 1)
            }
        } else if mat == 3 {
            format!(
                "float3x3(t{}.xyz, t{}.xyz, t{}.xyz)",
                start_texel,
                start_texel + 1,
                start_texel + 2
            )
        } else if mat == 4 {
            format!(
                "float4x4(t{}, t{}, t{}, t{})",
                start_texel,
                start_texel + 1,
                start_texel + 2,
                start_texel + 3
            )
        } else if vec == 4 {
            format!("t{}", start_texel)
        } else if vec == 3 {
            format!(
                "t{}.{}{}{}",
                start_texel,
                SWIZZLES[start_comp],
                SWIZZLES[start_comp + 1],
                SWIZZLES[start_comp + 2]
            )
        } else if vec == 2 {
            format!(
                "t{}.{}{}",
                start_texel,
                SWIZZLES[start_comp],
                SWIZZLES[start_comp + 1]
            )
        } else {
            format!("t{}.{}", start_texel, SWIZZLES[start_comp])
        };

        match a.ty {
            SkSLType::Int | SkSLType::Int2 | SkSLType::Int3 | SkSLType::Int4 => {
                expr = format!("floatBitsToInt({})", expr);
            }
            SkSLType::UInt | SkSLType::UInt2 | SkSLType::UInt3 | SkSLType::UInt4 => {
                expr = format!("floatBitsToUint({})", expr);
            }
            _ => {}
        }

        field_assignments.push_str(&format!("    data.{} = {};\n", a.name, expr));
    }

    let n_texels = (calculator.size() + 15) / 16;
    let mut texel_loads = format!(
        "    const int texWidth = {};\n",
        binding_reqs.max_fallback_texture_size
    );
    for i in 0..n_texels {
        texel_loads.push_str(&format!(
            "    int linearIdx{} = index * {} + {};\n\
             \x20   int2 coords{} = int2(linearIdx{} % texWidth, linearIdx{} / texWidth);\n\
             \x20   float4 t{} = float4(textureRead(storageFallbackTexture, uint2(coords{})));\n",
            i, n_texels, i, i, i, i, i, i
        ));
    }

    format!(
        "layout(set={}, binding={}) readonly texture2D storageFallbackTexture;\n\
         struct StepStorageData {{\n{}}};\n\
         StepStorageData readStepStorageData(int index) {{\n\
         {}\
         \x20   StepStorageData data;\n\
         {}\
         \x20   return data;\n\
         }}\n\
         inline StepStorageData readStepStorageData(uint index) {{\n\
         \x20   return readStepStorageData(int(index));\n\
         }}\n",
        binding_reqs.uniforms_set_idx,
        binding_reqs.storage_buffer_binding,
        fields,
        texel_loads,
        field_assignments
    )
}

/// Exact port of `append_sampler_descs` in `ShaderInfo.cpp`.
pub fn append_sampler_descs(sampler_data: &[u32], out_descs: &mut Vec<SamplerDesc>) {
    let mut i = 0usize;
    while i < sampler_data.len() {
        let mut desc = SamplerDesc::default();
        let mut sampler_desc_length = 1usize;

        let immutable_info = sampler_data[i] >> SamplerDesc::IMMUTABLE_SAMPLER_INFO_SHIFT;
        if immutable_info != 0 {
            let uses_ext = (immutable_info & 0b1) != 0;
            sampler_desc_length = if uses_ext {
                SamplerDesc::INT32S_NEEDED_EXTERNAL_FORMAT
            } else {
                SamplerDesc::INT32S_NEEDED_KNOWN_FORMAT
            };
            desc.desc = sampler_data[i];
            if i + 1 < sampler_data.len() {
                desc.format = sampler_data[i + 1];
            }
            if uses_ext && i + 2 < sampler_data.len() {
                desc.external_format_msbs = sampler_data[i + 2];
            }
        }
        out_descs.push(desc);
        i += sampler_desc_length;
    }
}

/// Exact port of `emit_color_output` in `ShaderInfo.cpp`.
pub fn emit_color_output(output_type: OutputType, out_color: &str, in_color: &str) -> String {
    match output_type {
        OutputType::None => format!("{} = half4(0.0);", out_color),
        OutputType::Coverage => format!("{} = outputCoverage;", out_color),
        OutputType::Modulate => format!("{} = {} * outputCoverage;", out_color, in_color),
        OutputType::SAModulate => format!("{} = {}.a * outputCoverage;", out_color, in_color),
        OutputType::ISAModulate => {
            format!("{} = (1.0 - {}.a) * outputCoverage;", out_color, in_color)
        }
        OutputType::ISCModulate => {
            format!(
                "{} = (half4(1.0) - {}) * outputCoverage;",
                out_color, in_color
            )
        }
    }
}

/// Exact port of `emit_advanced_blend_color_output` in `ShaderInfo.cpp`.
pub fn emit_advanced_blend_color_output(out_color: &str, in_color: &str) -> String {
    emit_color_output(OutputType::Modulate, out_color, in_color)
}

/// Exact port of `emit_varyings` in `ShaderInfo.cpp`.
pub fn emit_varyings(direction: &str, varyings: &[(VaryingSpec, &str)]) -> String {
    let mut result = String::new();
    for (location, (v, mangle_suffix)) in varyings.iter().enumerate() {
        result.push_str(&format!(
            "layout(location={}) {} {}{} {}{};\n",
            location,
            direction,
            v.interpolation.qualifier_prefix(),
            sksl_type_str(v.gpu_type),
            v.name,
            mangle_suffix
        ));
    }
    result
}

/// Exact port of vertex attribute declaration loop in `ShaderInfo::generateVertexSkSL`.
pub fn emit_vertex_attributes(
    static_attrs: &[AttributeSpec],
    append_attrs: &[AttributeSpec],
    debug_comments: bool,
) -> String {
    let mut out = String::new();
    let mut location = 0usize;
    if !static_attrs.is_empty() {
        if debug_comments {
            out.push_str("// static attrs\n");
        }
        for a in static_attrs {
            out.push_str(&format!(
                "layout(location={}) in {} {};\n",
                location,
                sksl_type_str(a.gpu_type),
                a.name
            ));
            location += 1;
        }
    }
    if !append_attrs.is_empty() {
        if debug_comments {
            out.push_str("// append attrs\n");
        }
        for a in append_attrs {
            out.push_str(&format!(
                "layout(location={}) in {} {};\n",
                location,
                sksl_type_str(a.gpu_type),
                a.name
            ));
            location += 1;
        }
    }
    out
}

/// Lifted expression entry collected from the root `CodegenNode` forest.
#[derive(Clone, Debug)]
pub struct LiftedExprInfo {
    pub key_index: i32,
    pub snippet_name: String,
    pub varying_name: String,
    pub args: SnippetArgs,
    pub emit_varying: bool,
    pub expr_type: crate::types::LiftableExpressionType,
    pub interpolation: Interpolation,
}

fn collect_lifted_rec(nodes: &[CodegenNode], args: &SnippetArgs, lifted: &mut Vec<LiftedExprInfo>) {
    for node in nodes {
        let emit_varying_in_fs = (node.required_flags & snippet_flags::LIFT_EXPRESSION) != 0;
        let emit_expression_in_vs =
            emit_varying_in_fs || (node.required_flags & snippet_flags::OMIT_EXPRESSION) != 0;

        let mut child_args = args.clone();
        if emit_expression_in_vs
            && node.snippet.liftable_expr_kind != crate::shader_code_dict::LiftableExprKind::None
        {
            let var_name = node.expression_varying_name();
            lifted.push(LiftedExprInfo {
                key_index: node.key_index,
                snippet_name: node.snippet.name.clone(),
                varying_name: var_name.clone(),
                args: args.clone(),
                emit_varying: emit_varying_in_fs,
                expr_type: node.snippet.liftable_expr_type,
                interpolation: node.snippet.liftable_expr_interpolation,
            });
            match node.snippet.liftable_expr_type {
                crate::types::LiftableExpressionType::LocalCoords => {
                    child_args.frag_coord = var_name;
                }
                crate::types::LiftableExpressionType::PriorStageOutput => {
                    child_args.prior_stage_output = var_name;
                }
                crate::types::LiftableExpressionType::None => {}
            }
        }
        collect_lifted_rec(&node.children, &child_args, lifted);
    }
}

/// Exact port of `collect_lifted_expressions`.
pub fn collect_lifted_expressions(nodes: &[CodegenNode]) -> Vec<LiftedExprInfo> {
    let mut lifted = Vec::new();
    let mut args = SnippetArgs::default();
    args.frag_coord = "stepLocalCoords".to_string();
    collect_lifted_rec(nodes, &args, &mut lifted);
    lifted
}

/// Formats `ShaderInfo::fVSLabel`, `fFSLabel`, and `fPipelineLabel`.
pub fn format_shader_labels(
    step_name: &str,
    paint_label: &str,
    rp_label: &str,
    needs_local_coords: bool,
    write_swizzle: &str,
    dst_read_strategy: DstReadStrategy,
) -> (String, String, String) {
    let vs_label = if needs_local_coords {
        format!("{} (w/ local coords)", step_name)
    } else {
        step_name.to_string()
    };

    let mut fs_label = format!("{} + {}", step_name, paint_label);
    if write_swizzle != "rgba" || dst_read_strategy != DstReadStrategy::NoneRequired {
        fs_label.push('(');
        fs_label.push_str(write_swizzle);
        if dst_read_strategy != DstReadStrategy::NoneRequired {
            fs_label.push_str(", ");
            fs_label.push_str(dst_read_strategy.as_str());
        }
        fs_label.push(')');
    }

    let pipeline_label = format!("{} + {} + {}", rp_label, step_name, paint_label);
    (vs_label, fs_label, pipeline_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_table_and_advanced_equations() {
        assert_eq!(blend_info_for_mode(BlendMode::SrcOver).src_coeff, BlendCoeff::One);
        assert_eq!(blend_info_for_mode(BlendMode::SrcOver).dst_coeff, BlendCoeff::ISA);
        assert!(blend_info_for_mode(BlendMode::SrcOver).writes_color);
        assert!(!blend_info_for_mode(BlendMode::Dst).writes_color);
        assert_eq!(get_advanced_blend_equation(BlendMode::Overlay), BlendEquation::Overlay);
        assert_eq!(get_advanced_blend_equation(BlendMode::Luminosity), BlendEquation::HSLLuminosity);
    }

    #[test]
    fn storage_fallback_texture_emission() {
        let mut reqs = ResourceBindingRequirements::default();
        reqs.uniforms_set_idx = 0;
        reqs.storage_buffer_binding = 2;
        reqs.max_fallback_texture_size = 2048;

        let uniforms = vec![
            UniformSpec::new("a", SkSLType::Float4, 0),
            UniformSpec::new("b", SkSLType::Int2, 0),
            UniformSpec::new("c", SkSLType::UInt, 0),
        ];
        let sksl = emit_storage_fallback_texture(&reqs, &uniforms);
        assert!(sksl.contains("layout(set=0, binding=2) readonly texture2D storageFallbackTexture;"));
        assert!(sksl.contains("const int texWidth = 2048;"));
        assert!(sksl.contains("data.a = t0;"));
        assert!(sksl.contains("data.b = floatBitsToInt(t1.xy);"));
        assert!(sksl.contains("data.c = floatBitsToUint(t1.z);"));
    }

    #[test]
    fn append_sampler_descs_mixed() {
        let dyn_word = 0u32;
        let known_word0 = 0b10u32 << SamplerDesc::IMMUTABLE_SAMPLER_INFO_SHIFT;
        let known_word1 = 0xAAu32;
        let ext_word0 = 0b11u32 << SamplerDesc::IMMUTABLE_SAMPLER_INFO_SHIFT;
        let ext_word1 = 0x11u32;
        let ext_word2 = 0x22u32;

        let data = [dyn_word, known_word0, known_word1, ext_word0, ext_word1, ext_word2];
        let mut out = Vec::new();
        append_sampler_descs(&data, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], SamplerDesc::default());
        assert_eq!(out[1], SamplerDesc::new(known_word0, known_word1, 0));
        assert_eq!(out[2], SamplerDesc::new(ext_word0, ext_word1, ext_word2));
    }

    #[test]
    fn labels_formatting() {
        let (vs, fs, pipe) = format_shader_labels(
            "CoverBounds",
            "SolidColor SrcOver ",
            "RP(RGBA8)",
            true,
            "bgra",
            DstReadStrategy::TextureCopy,
        );
        assert_eq!(vs, "CoverBounds (w/ local coords)");
        assert_eq!(fs, "CoverBounds + SolidColor SrcOver (bgra, TextureCopy)");
        assert_eq!(pipe, "RP(RGBA8) + CoverBounds + SolidColor SrcOver ");
    }
}
