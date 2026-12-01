//! Safe Rust port of `GrVkPipeline.cpp`.
//!
//! Translates Ganesh vertex/instance attributes, primitive topologies, stencil settings,
//! multisample state, blend equations/factors, rasterizer & conservative rasterizer state,
//! dynamic viewport/scissor/blend-constant states, and pipeline creation cache-control retries
//! into exact Vulkan state descriptors.

use crate::vk_constants::*;
use skia_rs_gpu_shared::blend::{blend_should_disable, BlendCoeff, BlendEquation};
use skia_rs_gpu_shared::swizzle::Swizzle;

/// Maps `GrVertexAttribType` (0..=25) to its exact `VkFormat`.
/// Matches `attrib_type_to_vkformat()` in `GrVkPipeline.cpp`.
#[inline]
pub const fn attrib_type_to_vk_format(attrib_type: u32) -> Option<u32> {
    match attrib_type {
        0 => Some(VK_FORMAT_R32_SFLOAT),           // kFloat
        1 => Some(VK_FORMAT_R32G32_SFLOAT),        // kFloat2
        2 => Some(VK_FORMAT_R32G32B32_SFLOAT),     // kFloat3
        3 => Some(VK_FORMAT_R32G32B32A32_SFLOAT),  // kFloat4
        4 => Some(VK_FORMAT_R16_SFLOAT),           // kHalf
        5 => Some(VK_FORMAT_R16G16_SFLOAT),        // kHalf2
        6 => Some(VK_FORMAT_R16G16B16A16_SFLOAT),  // kHalf4
        7 => Some(VK_FORMAT_R32G32_SINT),          // kInt2
        8 => Some(VK_FORMAT_R32G32B32_SINT),       // kInt3
        9 => Some(VK_FORMAT_R32G32B32A32_SINT),    // kInt4
        10 => Some(VK_FORMAT_R8_SINT),             // kByte
        11 => Some(VK_FORMAT_R8G8_SINT),           // kByte2
        12 => Some(VK_FORMAT_R8G8B8A8_SINT),       // kByte4
        13 => Some(VK_FORMAT_R8_UINT),             // kUByte
        14 => Some(VK_FORMAT_R8G8_UINT),           // kUByte2
        15 => Some(VK_FORMAT_R8G8B8A8_UINT),       // kUByte4
        16 => Some(VK_FORMAT_R8_UNORM),            // kUByte_norm
        17 => Some(VK_FORMAT_R8G8B8A8_UNORM),      // kUByte4_norm
        18 => Some(VK_FORMAT_R16G16_SINT),         // kShort2
        19 => Some(VK_FORMAT_R16G16B16A16_SINT),   // kShort4
        20 => Some(VK_FORMAT_R16G16_UINT),         // kUShort2
        21 => Some(VK_FORMAT_R16G16_UNORM),        // kUShort2_norm
        22 => Some(VK_FORMAT_R32_SINT),            // kInt
        23 => Some(VK_FORMAT_R32_UINT),            // kUInt
        24 => Some(VK_FORMAT_R16_UNORM),           // kUShort_norm
        25 => Some(VK_FORMAT_R16G16B16A16_UNORM),  // kUShort4_norm
        _ => None,
    }
}

/// Input specification for a single vertex or instance attribute.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexAttribInput {
    pub cpu_type: u32,
    pub offset: u32,
}

/// Planned `VkVertexInputBindingDescription`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlannedVertexBinding {
    pub binding: u32,
    pub stride: u32,
    pub input_rate: u32,
}

/// Planned `VkVertexInputAttributeDescription`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlannedVertexAttrib {
    pub location: u32,
    pub binding: u32,
    pub format: u32,
    pub offset: u32,
}

/// Plans vertex input bindings and attribute descriptions matching `setup_vertex_input_state()`.
pub fn plan_vertex_input_state(
    vertex_attribs: &[VertexAttribInput],
    vertex_stride: u32,
    instance_attribs: &[VertexAttribInput],
    instance_stride: u32,
) -> Option<(Vec<PlannedVertexBinding>, Vec<PlannedVertexAttrib>)> {
    let va_count = vertex_attribs.len();
    let ia_count = instance_attribs.len();

    let mut next_binding = 0u32;
    let mut vertex_binding = 0u32;
    let mut instance_binding = 0u32;
    if va_count > 0 {
        vertex_binding = next_binding;
        next_binding += 1;
    }
    if ia_count > 0 {
        instance_binding = next_binding;
    }

    let mut out_attribs = Vec::with_capacity(va_count + ia_count);
    let mut loc = 0u32;
    for a in vertex_attribs {
        let format = attrib_type_to_vk_format(a.cpu_type)?;
        out_attribs.push(PlannedVertexAttrib {
            location: loc,
            binding: vertex_binding,
            format,
            offset: a.offset,
        });
        loc += 1;
    }
    for a in instance_attribs {
        let format = attrib_type_to_vk_format(a.cpu_type)?;
        out_attribs.push(PlannedVertexAttrib {
            location: loc,
            binding: instance_binding,
            format,
            offset: a.offset,
        });
        loc += 1;
    }

    let mut out_bindings = Vec::with_capacity(2);
    if va_count > 0 {
        out_bindings.push(PlannedVertexBinding {
            binding: vertex_binding,
            stride: vertex_stride,
            input_rate: VK_VERTEX_INPUT_RATE_VERTEX,
        });
    }
    if ia_count > 0 {
        out_bindings.push(PlannedVertexBinding {
            binding: instance_binding,
            stride: instance_stride,
            input_rate: VK_VERTEX_INPUT_RATE_INSTANCE,
        });
    }

    Some((out_bindings, out_attribs))
}

/// Maps `GrPrimitiveType` (0..=4) to `VkPrimitiveTopology`.
#[inline]
pub const fn gr_primitive_type_to_vk_topology(prim_type: u8) -> Option<u32> {
    match prim_type {
        0 => Some(VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST),
        1 => Some(VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP),
        2 => Some(VK_PRIMITIVE_TOPOLOGY_POINT_LIST),
        3 => Some(VK_PRIMITIVE_TOPOLOGY_LINE_LIST),
        4 => Some(VK_PRIMITIVE_TOPOLOGY_LINE_STRIP),
        _ => None,
    }
}

/// Maps `GrStencilOp` (0..=7) to `VkStencilOp`.
#[inline]
pub const fn stencil_op_to_vk(op: u16) -> Option<u32> {
    const TABLE: [u32; 8] = [
        VK_STENCIL_OP_KEEP,
        VK_STENCIL_OP_ZERO,
        VK_STENCIL_OP_REPLACE,
        VK_STENCIL_OP_INVERT,
        VK_STENCIL_OP_INCREMENT_AND_WRAP,
        VK_STENCIL_OP_DECREMENT_AND_WRAP,
        VK_STENCIL_OP_INCREMENT_AND_CLAMP,
        VK_STENCIL_OP_DECREMENT_AND_CLAMP,
    ];
    if (op as usize) < TABLE.len() {
        Some(TABLE[op as usize])
    } else {
        None
    }
}

/// Maps `GrStencilTest` (0..=7) to `VkCompareOp`.
#[inline]
pub const fn stencil_test_to_vk_compare(test: u16) -> Option<u32> {
    const TABLE: [u32; 8] = [
        VK_COMPARE_OP_ALWAYS,
        VK_COMPARE_OP_NEVER,
        VK_COMPARE_OP_GREATER,
        VK_COMPARE_OP_GREATER_OR_EQUAL,
        VK_COMPARE_OP_LESS,
        VK_COMPARE_OP_LESS_OR_EQUAL,
        VK_COMPARE_OP_EQUAL,
        VK_COMPARE_OP_NOT_EQUAL,
    ];
    if (test as usize) < TABLE.len() {
        Some(TABLE[test as usize])
    } else {
        None
    }
}

/// Input parameters for one face of `GrStencilSettings`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StencilFaceInput {
    pub ref_val: u16,
    pub test: u16,
    pub test_mask: u16,
    pub pass_op: u16,
    pub fail_op: u16,
    pub write_mask: u16,
}

/// Planned `VkStencilOpState`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlannedStencilOpState {
    pub fail_op: u32,
    pub pass_op: u32,
    pub depth_fail_op: u32,
    pub compare_op: u32,
    pub compare_mask: u32,
    pub write_mask: u32,
    pub reference: u32,
}

/// Planned `VkPipelineDepthStencilStateCreateInfo`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthStencilStatePlan {
    pub depth_test_enable: u32,
    pub depth_write_enable: u32,
    pub depth_compare_op: u32,
    pub depth_bounds_test_enable: u32,
    pub stencil_test_enable: u32,
    pub front: PlannedStencilOpState,
    pub back: PlannedStencilOpState,
    pub min_depth_bounds: f32,
    pub max_depth_bounds: f32,
}

#[inline]
pub const fn plan_stencil_face(face: StencilFaceInput) -> PlannedStencilOpState {
    let fail_op = match stencil_op_to_vk(face.fail_op) {
        Some(v) => v,
        None => VK_STENCIL_OP_KEEP,
    };
    let pass_op = match stencil_op_to_vk(face.pass_op) {
        Some(v) => v,
        None => VK_STENCIL_OP_KEEP,
    };
    let compare_op = match stencil_test_to_vk_compare(face.test) {
        Some(v) => v,
        None => VK_COMPARE_OP_ALWAYS,
    };
    PlannedStencilOpState {
        fail_op,
        pass_op,
        depth_fail_op: fail_op,
        compare_op,
        compare_mask: face.test_mask as u32,
        write_mask: face.write_mask as u32,
        reference: face.ref_val as u32,
    }
}

/// Plans `VkPipelineDepthStencilStateCreateInfo` matching `setup_depth_stencil_state()`.
#[inline]
pub const fn plan_depth_stencil_state(
    stencil_disabled: bool,
    is_two_sided: bool,
    front_face: StencilFaceInput,
    back_face: StencilFaceInput,
) -> DepthStencilStatePlan {
    let zero_face = PlannedStencilOpState {
        fail_op: 0,
        pass_op: 0,
        depth_fail_op: 0,
        compare_op: 0,
        compare_mask: 0,
        write_mask: 0,
        reference: 0,
    };
    let (front, back) = if stencil_disabled {
        (zero_face, zero_face)
    } else if !is_two_sided {
        let f = plan_stencil_face(front_face);
        (f, f)
    } else {
        (plan_stencil_face(front_face), plan_stencil_face(back_face))
    };

    DepthStencilStatePlan {
        depth_test_enable: VK_FALSE,
        depth_write_enable: VK_FALSE,
        depth_compare_op: VK_COMPARE_OP_ALWAYS,
        depth_bounds_test_enable: VK_FALSE,
        stencil_test_enable: if stencil_disabled { VK_FALSE } else { VK_TRUE },
        front,
        back,
        min_depth_bounds: 0.0,
        max_depth_bounds: 1.0,
    }
}

/// Maps `skgpu::BlendCoeff` to `VkBlendFactor`.
#[inline]
pub const fn blend_coeff_to_vk(coeff: BlendCoeff) -> u32 {
    match coeff {
        BlendCoeff::Zero => VK_BLEND_FACTOR_ZERO,
        BlendCoeff::One => VK_BLEND_FACTOR_ONE,
        BlendCoeff::SC => VK_BLEND_FACTOR_SRC_COLOR,
        BlendCoeff::ISC => VK_BLEND_FACTOR_ONE_MINUS_SRC_COLOR,
        BlendCoeff::DC => VK_BLEND_FACTOR_DST_COLOR,
        BlendCoeff::IDC => VK_BLEND_FACTOR_ONE_MINUS_DST_COLOR,
        BlendCoeff::SA => VK_BLEND_FACTOR_SRC_ALPHA,
        BlendCoeff::ISA => VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
        BlendCoeff::DA => VK_BLEND_FACTOR_DST_ALPHA,
        BlendCoeff::IDA => VK_BLEND_FACTOR_ONE_MINUS_DST_ALPHA,
        BlendCoeff::ConstC => VK_BLEND_FACTOR_CONSTANT_COLOR,
        BlendCoeff::IConstC => VK_BLEND_FACTOR_ONE_MINUS_CONSTANT_COLOR,
        BlendCoeff::S2C => VK_BLEND_FACTOR_SRC1_COLOR,
        BlendCoeff::IS2C => VK_BLEND_FACTOR_ONE_MINUS_SRC1_COLOR,
        BlendCoeff::S2A => VK_BLEND_FACTOR_SRC1_ALPHA,
        BlendCoeff::IS2A => VK_BLEND_FACTOR_ONE_MINUS_SRC1_ALPHA,
        BlendCoeff::Illegal => VK_BLEND_FACTOR_ZERO,
    }
}

/// Maps `skgpu::BlendEquation` to `VkBlendOp`.
#[inline]
pub const fn blend_equation_to_vk(eq: BlendEquation) -> u32 {
    match eq {
        BlendEquation::Add => VK_BLEND_OP_ADD,
        BlendEquation::Subtract => VK_BLEND_OP_SUBTRACT,
        BlendEquation::ReverseSubtract => VK_BLEND_OP_REVERSE_SUBTRACT,
        BlendEquation::Screen => VK_BLEND_OP_SCREEN_EXT,
        BlendEquation::Overlay => VK_BLEND_OP_OVERLAY_EXT,
        BlendEquation::Darken => VK_BLEND_OP_DARKEN_EXT,
        BlendEquation::Lighten => VK_BLEND_OP_LIGHTEN_EXT,
        BlendEquation::ColorDodge => VK_BLEND_OP_COLORDODGE_EXT,
        BlendEquation::ColorBurn => VK_BLEND_OP_COLORBURN_EXT,
        BlendEquation::HardLight => VK_BLEND_OP_HARDLIGHT_EXT,
        BlendEquation::SoftLight => VK_BLEND_OP_SOFTLIGHT_EXT,
        BlendEquation::Difference => VK_BLEND_OP_DIFFERENCE_EXT,
        BlendEquation::Exclusion => VK_BLEND_OP_EXCLUSION_EXT,
        BlendEquation::Multiply => VK_BLEND_OP_MULTIPLY_EXT,
        BlendEquation::HSLHue => VK_BLEND_OP_HSL_HUE_EXT,
        BlendEquation::HSLSaturation => VK_BLEND_OP_HSL_SATURATION_EXT,
        BlendEquation::HSLColor => VK_BLEND_OP_HSL_COLOR_EXT,
        BlendEquation::HSLLuminosity => VK_BLEND_OP_HSL_LUMINOSITY_EXT,
        BlendEquation::Illegal => VK_BLEND_OP_ADD,
    }
}

/// Planned `VkPipelineColorBlendAttachmentState`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorBlendStatePlan {
    pub blend_enable: u32,
    pub src_color_blend_factor: u32,
    pub dst_color_blend_factor: u32,
    pub color_blend_op: u32,
    pub src_alpha_blend_factor: u32,
    pub dst_alpha_blend_factor: u32,
    pub alpha_blend_op: u32,
    pub color_write_mask: u32,
}

/// Plans `VkPipelineColorBlendAttachmentState` matching `setup_color_blend_state()`.
#[inline]
pub const fn plan_color_blend_state(
    equation_code: u8,
    src_coeff_code: u8,
    dst_coeff_code: u8,
    writes_color: bool,
) -> ColorBlendStatePlan {
    let eq = match BlendEquation::from_u8(equation_code) {
        Some(v) => v,
        None => BlendEquation::Illegal,
    };
    let src = match BlendCoeff::from_u8(src_coeff_code) {
        Some(v) => v,
        None => BlendCoeff::Illegal,
    };
    let dst = match BlendCoeff::from_u8(dst_coeff_code) {
        Some(v) => v,
        None => BlendCoeff::Illegal,
    };
    let blend_off = blend_should_disable(eq, src, dst);
    let color_write_mask = if writes_color {
        VK_COLOR_COMPONENT_ALL_RGBA
    } else {
        0
    };
    if blend_off {
        ColorBlendStatePlan {
            blend_enable: VK_FALSE,
            src_color_blend_factor: 0,
            dst_color_blend_factor: 0,
            color_blend_op: 0,
            src_alpha_blend_factor: 0,
            dst_alpha_blend_factor: 0,
            alpha_blend_op: 0,
            color_write_mask,
        }
    } else {
        let vk_src = blend_coeff_to_vk(src);
        let vk_dst = blend_coeff_to_vk(dst);
        let vk_op = blend_equation_to_vk(eq);
        ColorBlendStatePlan {
            blend_enable: VK_TRUE,
            src_color_blend_factor: vk_src,
            dst_color_blend_factor: vk_dst,
            color_blend_op: vk_op,
            src_alpha_blend_factor: vk_src,
            dst_alpha_blend_factor: vk_dst,
            alpha_blend_op: vk_op,
            color_write_mask,
        }
    }
}

/// Planned `VkPipelineRasterizationStateCreateInfo` (+ optional conservative rasterization).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterStatePlan {
    pub polygon_mode: u32,
    pub cull_mode: u32,
    pub front_face: u32,
    pub line_width: f32,
    pub use_conservative_raster: bool,
    pub conservative_mode: u32,
}

#[inline]
pub const fn plan_raster_state(
    is_wireframe: bool,
    caps_wireframe_mode: bool,
    use_conservative_raster: bool,
) -> RasterStatePlan {
    RasterStatePlan {
        polygon_mode: if caps_wireframe_mode || is_wireframe {
            VK_POLYGON_MODE_LINE
        } else {
            VK_POLYGON_MODE_FILL
        },
        cull_mode: VK_CULL_MODE_NONE,
        front_face: VK_FRONT_FACE_COUNTER_CLOCKWISE,
        line_width: 1.0,
        use_conservative_raster,
        conservative_mode: VK_CONSERVATIVE_RASTERIZATION_MODE_OVERESTIMATE_EXT,
    }
}

/// Converts sample count (1, 2, 4, 8, 16) to `VkSampleCountFlagBits`.
#[inline]
pub const fn sample_count_to_vk_bits(num_samples: i32) -> Option<u32> {
    match num_samples {
        1 => Some(0x01),
        2 => Some(0x02),
        4 => Some(0x04),
        8 => Some(0x08),
        16 => Some(0x10),
        _ => None,
    }
}

/// The three dynamic states enabled on every Ganesh Vulkan graphics pipeline.
pub const PIPELINE_DYNAMIC_STATES: [u32; 3] = [
    VK_DYNAMIC_STATE_VIEWPORT,
    VK_DYNAMIC_STATE_SCISSOR,
    VK_DYNAMIC_STATE_BLEND_CONSTANTS,
];

/// Computes the dynamic `VkRect2D` scissor for `GrVkPipeline::SetDynamicScissorRectState()`.
#[inline]
pub const fn compute_dynamic_scissor(
    dims_w: i32,
    dims_h: i32,
    origin: i32,
    scissor_rect: IRect,
) -> VkRect2DData {
    let _ = dims_w;
    let offset_y = if origin == GR_SURFACE_ORIGIN_TOP_LEFT {
        scissor_rect.top
    } else {
        dims_h - scissor_rect.bottom
    };
    VkRect2DData {
        offset_x: scissor_rect.left,
        offset_y,
        extent_width: scissor_rect.width() as u32,
        extent_height: scissor_rect.height() as u32,
    }
}

/// Computes the dynamic `VkViewport` for `GrVkPipeline::SetDynamicViewportState()`.
#[inline]
pub const fn compute_dynamic_viewport(dims_w: i32, dims_h: i32) -> VkViewportData {
    VkViewportData {
        x: 0.0,
        y: 0.0,
        width: dims_w as f32,
        height: dims_h as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    }
}

/// Result of `compute_dynamic_blend_constants()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicBlendConstantsResult {
    pub should_set: bool,
    pub constants: [f32; 4],
}

/// Computes swizzled dynamic blend constants if either blend coefficient references the constant.
/// Matches `GrVkPipeline::SetDynamicBlendConstantState()`.
#[inline]
pub const fn compute_dynamic_blend_constants(
    src_coeff_code: u8,
    dst_coeff_code: u8,
    swizzle_key: u16,
    blend_const: [f32; 4],
) -> DynamicBlendConstantsResult {
    let src = match BlendCoeff::from_u8(src_coeff_code) {
        Some(v) => v,
        None => BlendCoeff::Illegal,
    };
    let dst = match BlendCoeff::from_u8(dst_coeff_code) {
        Some(v) => v,
        None => BlendCoeff::Illegal,
    };
    if src.refs_constant() || dst.refs_constant() {
        let swizzled = Swizzle::from_key(swizzle_key).apply_to(blend_const);
        DynamicBlendConstantsResult {
            should_set: true,
            constants: swizzled,
        }
    } else {
        DynamicBlendConstantsResult {
            should_set: false,
            constants: [0.0; 4],
        }
    }
}

/// Computes whether the second pipeline-creation pass (allowing compilation) is needed and
/// whether `pipelineCompileWasRequired()` should be signaled.
#[inline]
pub const fn needs_compile_pass_after_cache_lookup(first_pass_err: i32) -> bool {
    first_pass_err == VK_PIPELINE_COMPILE_REQUIRED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_attrib_formats_and_bindings() {
        for i in 0..=25u32 {
            assert!(attrib_type_to_vk_format(i).is_some(), "missing format for {i}");
        }
        assert!(attrib_type_to_vk_format(26).is_none());
        assert_eq!(attrib_type_to_vk_format(0), Some(VK_FORMAT_R32_SFLOAT));
        assert_eq!(attrib_type_to_vk_format(17), Some(VK_FORMAT_R8G8B8A8_UNORM));
        assert_eq!(attrib_type_to_vk_format(25), Some(VK_FORMAT_R16G16B16A16_UNORM));

        let va = [
            VertexAttribInput { cpu_type: 1, offset: 0 },
            VertexAttribInput { cpu_type: 17, offset: 8 },
        ];
        let ia = [VertexAttribInput { cpu_type: 3, offset: 0 }];
        let (bindings, attribs) = plan_vertex_input_state(&va, 12, &ia, 16).unwrap();
        assert_eq!(bindings.len(), 2);
        assert_eq!(bindings[0], PlannedVertexBinding { binding: 0, stride: 12, input_rate: VK_VERTEX_INPUT_RATE_VERTEX });
        assert_eq!(bindings[1], PlannedVertexBinding { binding: 1, stride: 16, input_rate: VK_VERTEX_INPUT_RATE_INSTANCE });
        assert_eq!(attribs.len(), 3);
        assert_eq!(attribs[2].location, 2);
        assert_eq!(attribs[2].binding, 1);
        assert_eq!(attribs[2].format, VK_FORMAT_R32G32B32A32_SFLOAT);

        // Instance-only gets binding 0
        let (b_only_i, a_only_i) = plan_vertex_input_state(&[], 0, &ia, 16).unwrap();
        assert_eq!(b_only_i.len(), 1);
        assert_eq!(b_only_i[0].binding, 0);
        assert_eq!(a_only_i[0].binding, 0);
    }

    #[test]
    fn stencil_and_blend_states() {
        let face = StencilFaceInput {
            ref_val: 1,
            test: 6, // kEqual
            test_mask: 0xff,
            pass_op: 2, // kReplace
            fail_op: 0, // kKeep
            write_mask: 0xff,
        };
        let ds = plan_depth_stencil_state(false, false, face, StencilFaceInput::default());
        assert_eq!(ds.stencil_test_enable, VK_TRUE);
        assert_eq!(ds.front.compare_op, VK_COMPARE_OP_EQUAL);
        assert_eq!(ds.front.pass_op, VK_STENCIL_OP_REPLACE);
        assert_eq!(ds.front.depth_fail_op, VK_STENCIL_OP_KEEP);
        assert_eq!(ds.front, ds.back);

        // Src-over (Add, One, ISA) -> blend enabled
        let cb = plan_color_blend_state(
            BlendEquation::Add as u8,
            BlendCoeff::One as u8,
            BlendCoeff::ISA as u8,
            true,
        );
        assert_eq!(cb.blend_enable, VK_TRUE);
        assert_eq!(cb.src_color_blend_factor, VK_BLEND_FACTOR_ONE);
        assert_eq!(cb.dst_color_blend_factor, VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA);
        assert_eq!(cb.color_write_mask, VK_COLOR_COMPONENT_ALL_RGBA);

        // Src (Add, One, Zero) -> blend disabled
        let cb_off = plan_color_blend_state(
            BlendEquation::Add as u8,
            BlendCoeff::One as u8,
            BlendCoeff::Zero as u8,
            false,
        );
        assert_eq!(cb_off.blend_enable, VK_FALSE);
        assert_eq!(cb_off.color_write_mask, 0);

        // Advanced blend equation
        assert_eq!(blend_equation_to_vk(BlendEquation::Multiply), VK_BLEND_OP_MULTIPLY_EXT);
        assert_eq!(blend_equation_to_vk(BlendEquation::HSLLuminosity), VK_BLEND_OP_HSL_LUMINOSITY_EXT);
    }

    #[test]
    fn dynamic_states_and_swizzled_blend_constants() {
        let sc = compute_dynamic_scissor(200, 100, GR_SURFACE_ORIGIN_BOTTOM_LEFT, IRect::new(5, 10, 45, 70));
        assert_eq!(sc.offset_x, 5);
        assert_eq!(sc.offset_y, 30);
        assert_eq!(sc.extent_width, 40);
        assert_eq!(sc.extent_height, 60);

        let vp = compute_dynamic_viewport(640, 480);
        assert_eq!(vp.width, 640.0);
        assert_eq!(vp.height, 480.0);
        assert_eq!(vp.max_depth, 1.0);

        let bgra = Swizzle::BGRA().as_key();
        let res = compute_dynamic_blend_constants(
            BlendCoeff::ConstC as u8,
            BlendCoeff::Zero as u8,
            bgra,
            [0.1, 0.2, 0.3, 0.4],
        );
        assert!(res.should_set);
        assert_eq!(res.constants, [0.3, 0.2, 0.1, 0.4]);

        let no_res = compute_dynamic_blend_constants(
            BlendCoeff::One as u8,
            BlendCoeff::ISA as u8,
            bgra,
            [0.1, 0.2, 0.3, 0.4],
        );
        assert!(!no_res.should_set);
    }
}
