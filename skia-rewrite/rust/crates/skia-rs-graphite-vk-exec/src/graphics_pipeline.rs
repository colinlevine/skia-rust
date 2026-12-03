//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanGraphicsPipeline.cpp`.

use skia_rs_gpu_shared::blend::{blend_should_disable, BlendCoeff, BlendEquation};

use crate::descriptor_pool::{
    DescriptorDataDesc, DescriptorType, PIPELINE_STAGE_FRAGMENT_SHADER,
    PIPELINE_STAGE_VERTEX_SHADER,
};
use crate::vk_constants::*;

// ============================================================================
// Pipeline slot & descriptor set index constants
// ============================================================================

pub const COMBINED_UNIFORM_INDEX: u32 = 0;
pub const STORAGE_BUFFER_INDEX: u32 = 1;
pub const MAX_NUM_UNIFORM_BUFFERS: usize = 2;

pub const DST_AS_INPUT_DESC_SET_INDEX: u32 = 0;
pub const UNIFORM_BUFFER_DESC_SET_INDEX: u32 = 1;
pub const TEXTURE_BIND_DESC_SET_INDEX: u32 = 2;
pub const LOAD_MSAA_FROM_RESOLVE_INPUT_DESC_SET_INDEX: u32 = 3;
pub const MAX_NUM_DESC_SETS: usize = 4;

pub const STATIC_DATA_BUFFER_INDEX: u32 = 0;
pub const APPEND_DATA_BUFFER_INDEX: u32 = 1;
pub const NUM_INPUT_BUFFERS: usize = 2;

pub const MAX_DYNAMIC_STATES: usize = 22;

// ============================================================================
// Vertex attributes & input state
// ============================================================================

/// Matches `skgpu::graphite::VertexAttribType` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VertexAttribType {
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Half = 4,
    Half2 = 5,
    Half4 = 6,
    Int2 = 7,
    Int3 = 8,
    Int4 = 9,
    UInt2 = 10,
    Byte = 11,
    Byte2 = 12,
    Byte4 = 13,
    UByte = 14,
    UByte2 = 15,
    UByte4 = 16,
    UByteNorm = 17,
    UByte4Norm = 18,
    Short2 = 19,
    Short4 = 20,
    UShort2 = 21,
    UShort2Norm = 22,
    Int = 23,
    UInt = 24,
    UShortNorm = 25,
    UShort4Norm = 26,
}

impl VertexAttribType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::Half),
            5 => Some(Self::Half2),
            6 => Some(Self::Half4),
            7 => Some(Self::Int2),
            8 => Some(Self::Int3),
            9 => Some(Self::Int4),
            10 => Some(Self::UInt2),
            11 => Some(Self::Byte),
            12 => Some(Self::Byte2),
            13 => Some(Self::Byte4),
            14 => Some(Self::UByte),
            15 => Some(Self::UByte2),
            16 => Some(Self::UByte4),
            17 => Some(Self::UByteNorm),
            18 => Some(Self::UByte4Norm),
            19 => Some(Self::Short2),
            20 => Some(Self::Short4),
            21 => Some(Self::UShort2),
            22 => Some(Self::UShort2Norm),
            23 => Some(Self::Int),
            24 => Some(Self::UInt),
            25 => Some(Self::UShortNorm),
            26 => Some(Self::UShort4Norm),
            _ => None,
        }
    }

    #[inline]
    pub const fn size(self) -> u32 {
        match self {
            Self::Float | Self::Int | Self::UInt => 4,
            Self::Float2 | Self::Int2 | Self::UInt2 => 8,
            Self::Float3 | Self::Int3 => 12,
            Self::Float4 | Self::Int4 => 16,
            Self::Half | Self::UShortNorm => 2,
            Self::Half2 | Self::Short2 | Self::UShort2 | Self::UShort2Norm => 4,
            Self::Half4 | Self::Short4 | Self::UShort4Norm => 8,
            Self::Byte | Self::UByte | Self::UByteNorm => 1,
            Self::Byte2 | Self::UByte2 => 2,
            Self::Byte4 | Self::UByte4 | Self::UByte4Norm => 4,
        }
    }

    #[inline]
    pub const fn size_align4(self) -> u32 {
        (self.size() + 3) & !3
    }
}

/// Exact port of `attrib_type_to_vkformat`.
#[inline]
pub const fn attrib_type_to_vk_format(t: VertexAttribType) -> u32 {
    match t {
        VertexAttribType::Float => VK_FORMAT_R32_SFLOAT,
        VertexAttribType::Float2 => VK_FORMAT_R32G32_SFLOAT,
        VertexAttribType::Float3 => VK_FORMAT_R32G32B32_SFLOAT,
        VertexAttribType::Float4 => VK_FORMAT_R32G32B32A32_SFLOAT,
        VertexAttribType::Half => VK_FORMAT_R16_SFLOAT,
        VertexAttribType::Half2 => VK_FORMAT_R16G16_SFLOAT,
        VertexAttribType::Half4 => VK_FORMAT_R16G16B16A16_SFLOAT,
        VertexAttribType::Int2 => VK_FORMAT_R32G32_SINT,
        VertexAttribType::Int3 => VK_FORMAT_R32G32B32_SINT,
        VertexAttribType::Int4 => VK_FORMAT_R32G32B32A32_SINT,
        VertexAttribType::UInt2 => VK_FORMAT_R32G32_UINT,
        VertexAttribType::Byte => VK_FORMAT_R8_SINT,
        VertexAttribType::Byte2 => VK_FORMAT_R8G8_SINT,
        VertexAttribType::Byte4 => VK_FORMAT_R8G8B8A8_SINT,
        VertexAttribType::UByte => VK_FORMAT_R8_UINT,
        VertexAttribType::UByte2 => VK_FORMAT_R8G8_UINT,
        VertexAttribType::UByte4 => VK_FORMAT_R8G8B8A8_UINT,
        VertexAttribType::UByteNorm => VK_FORMAT_R8_UNORM,
        VertexAttribType::UByte4Norm => VK_FORMAT_R8G8B8A8_UNORM,
        VertexAttribType::Short2 => VK_FORMAT_R16G16_SINT,
        VertexAttribType::Short4 => VK_FORMAT_R16G16B16A16_SINT,
        VertexAttribType::UShort2 => VK_FORMAT_R16G16_UINT,
        VertexAttribType::UShort2Norm => VK_FORMAT_R16G16_UNORM,
        VertexAttribType::Int => VK_FORMAT_R32_SINT,
        VertexAttribType::UInt => VK_FORMAT_R32_UINT,
        VertexAttribType::UShortNorm => VK_FORMAT_R16_UNORM,
        VertexAttribType::UShort4Norm => VK_FORMAT_R16G16B16A16_UNORM,
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VertexBindingDesc {
    pub binding: u32,
    pub stride: u32,
    pub input_rate: u32,
    pub divisor: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VertexAttributeDesc {
    pub location: u32,
    pub binding: u32,
    pub vk_format: u32,
    pub offset: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VertexInputStatePlan {
    pub bindings: Vec<VertexBindingDesc>,
    pub attributes: Vec<VertexAttributeDesc>,
}

/// Exact port of `get_vertex_input_state` for both v1 and v2EXT Vulkan vertex input structs.
pub fn compute_vertex_input_state(
    append_input_rate: u32,
    static_attrs: &[VertexAttribType],
    append_attrs: &[VertexAttribType],
) -> VertexInputStatePlan {
    let mut attributes = Vec::with_capacity(static_attrs.len() + append_attrs.len());
    let mut bindings = Vec::with_capacity(2);

    let mut attrib_index: u32 = 0;
    let mut static_offset: u32 = 0;
    for &t in static_attrs {
        attributes.push(VertexAttributeDesc {
            location: attrib_index,
            binding: STATIC_DATA_BUFFER_INDEX,
            vk_format: attrib_type_to_vk_format(t),
            offset: static_offset,
        });
        attrib_index += 1;
        static_offset += t.size_align4();
    }

    let mut append_offset: u32 = 0;
    for &t in append_attrs {
        attributes.push(VertexAttributeDesc {
            location: attrib_index,
            binding: APPEND_DATA_BUFFER_INDEX,
            vk_format: attrib_type_to_vk_format(t),
            offset: append_offset,
        });
        attrib_index += 1;
        append_offset += t.size_align4();
    }

    if !static_attrs.is_empty() {
        bindings.push(VertexBindingDesc {
            binding: STATIC_DATA_BUFFER_INDEX,
            stride: static_offset,
            input_rate: VK_VERTEX_INPUT_RATE_VERTEX,
            divisor: 1,
        });
    }
    if !append_attrs.is_empty() {
        bindings.push(VertexBindingDesc {
            binding: APPEND_DATA_BUFFER_INDEX,
            stride: append_offset,
            input_rate: append_input_rate,
            divisor: 1,
        });
    }

    VertexInputStatePlan {
        bindings,
        attributes,
    }
}

// ============================================================================
// Primitive topology & input assembly
// ============================================================================

/// Matches `skgpu::graphite::PrimitiveType` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrimitiveType {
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

/// Exact port of `primitive_type_to_vk_topology`.
#[inline]
pub const fn primitive_type_to_vk_topology(pt: PrimitiveType) -> u32 {
    match pt {
        PrimitiveType::Triangles => VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
        PrimitiveType::TriangleStrip => VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP,
        PrimitiveType::Points => VK_PRIMITIVE_TOPOLOGY_POINT_LIST,
    }
}

/// Exact port of `setup_input_assembly_state` topology selection.
#[inline]
pub const fn input_assembly_topology(
    use_basic_dynamic_state: bool,
    primitive_type: PrimitiveType,
) -> u32 {
    if use_basic_dynamic_state {
        match primitive_type {
            PrimitiveType::Points => VK_PRIMITIVE_TOPOLOGY_POINT_LIST,
            PrimitiveType::Triangles | PrimitiveType::TriangleStrip => {
                VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST
            }
        }
    } else {
        primitive_type_to_vk_topology(primitive_type)
    }
}

// ============================================================================
// Stencil & depth state
// ============================================================================

/// Matches `skgpu::graphite::StencilOp` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StencilOp {
    Keep = 0,
    Zero = 1,
    Replace = 2,
    Invert = 3,
    IncWrap = 4,
    DecWrap = 5,
    IncClamp = 6,
    DecClamp = 7,
}

impl StencilOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Keep),
            1 => Some(Self::Zero),
            2 => Some(Self::Replace),
            3 => Some(Self::Invert),
            4 => Some(Self::IncWrap),
            5 => Some(Self::DecWrap),
            6 => Some(Self::IncClamp),
            7 => Some(Self::DecClamp),
            _ => None,
        }
    }
}

/// Exact port of `stencil_op_to_vk_stencil_op`.
#[inline]
pub const fn stencil_op_to_vk(op: StencilOp) -> u32 {
    match op {
        StencilOp::Keep => VK_STENCIL_OP_KEEP,
        StencilOp::Zero => VK_STENCIL_OP_ZERO,
        StencilOp::Replace => VK_STENCIL_OP_REPLACE,
        StencilOp::Invert => VK_STENCIL_OP_INVERT,
        StencilOp::IncWrap => VK_STENCIL_OP_INCREMENT_AND_WRAP,
        StencilOp::DecWrap => VK_STENCIL_OP_DECREMENT_AND_WRAP,
        StencilOp::IncClamp => VK_STENCIL_OP_INCREMENT_AND_CLAMP,
        StencilOp::DecClamp => VK_STENCIL_OP_DECREMENT_AND_CLAMP,
    }
}

/// Matches `skgpu::graphite::CompareOp` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CompareOp {
    Always = 0,
    Never = 1,
    Greater = 2,
    GEqual = 3,
    Less = 4,
    LEqual = 5,
    Equal = 6,
    NotEqual = 7,
}

impl CompareOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Always),
            1 => Some(Self::Never),
            2 => Some(Self::Greater),
            3 => Some(Self::GEqual),
            4 => Some(Self::Less),
            5 => Some(Self::LEqual),
            6 => Some(Self::Equal),
            7 => Some(Self::NotEqual),
            _ => None,
        }
    }
}

/// Exact port of `compare_op_to_vk_compare_op`.
#[inline]
pub const fn compare_op_to_vk(op: CompareOp) -> u32 {
    match op {
        CompareOp::Always => VK_COMPARE_OP_ALWAYS,
        CompareOp::Never => VK_COMPARE_OP_NEVER,
        CompareOp::Greater => VK_COMPARE_OP_GREATER,
        CompareOp::GEqual => VK_COMPARE_OP_GREATER_OR_EQUAL,
        CompareOp::Less => VK_COMPARE_OP_LESS,
        CompareOp::LEqual => VK_COMPARE_OP_LESS_OR_EQUAL,
        CompareOp::Equal => VK_COMPARE_OP_EQUAL,
        CompareOp::NotEqual => VK_COMPARE_OP_NOT_EQUAL,
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StencilFace {
    pub stencil_fail_op: StencilOp,
    pub depth_fail_op: StencilOp,
    pub depth_stencil_pass_op: StencilOp,
    pub compare_op: CompareOp,
}

impl Default for StencilFace {
    fn default() -> Self {
        Self {
            stencil_fail_op: StencilOp::Keep,
            depth_fail_op: StencilOp::Keep,
            depth_stencil_pass_op: StencilOp::Keep,
            compare_op: CompareOp::Always,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DepthStencilInput {
    pub depth_enabled: bool,
    pub depth_write_enabled: bool,
    pub depth_compare_op: CompareOp,
    pub stencil_enabled: bool,
    pub read_mask: u32,
    pub write_mask: u32,
    pub reference_value: u32,
    pub front_face: StencilFace,
    pub back_face: StencilFace,
}

impl Default for DepthStencilInput {
    fn default() -> Self {
        Self {
            depth_enabled: false,
            depth_write_enabled: false,
            depth_compare_op: CompareOp::Always,
            stencil_enabled: false,
            read_mask: 0xFFFF_FFFF,
            write_mask: 0xFFFF_FFFF,
            reference_value: 0,
            front_face: StencilFace::default(),
            back_face: StencilFace::default(),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VkStencilOpStateDesc {
    pub fail_op: u32,
    pub pass_op: u32,
    pub depth_fail_op: u32,
    pub compare_op: u32,
    pub compare_mask: u32,
    pub write_mask: u32,
    pub reference: u32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DepthStencilStateDesc {
    pub depth_test_enable: bool,
    pub depth_write_enable: bool,
    pub depth_compare_op: u32,
    pub depth_bounds_test_enable: bool,
    pub stencil_test_enable: bool,
    pub front: VkStencilOpStateDesc,
    pub back: VkStencilOpStateDesc,
    pub min_depth_bounds: f32,
    pub max_depth_bounds: f32,
}

#[inline]
pub const fn build_stencil_op_state(
    face: StencilFace,
    reference_value: u32,
    read_mask: u32,
    write_mask: u32,
) -> VkStencilOpStateDesc {
    VkStencilOpStateDesc {
        fail_op: stencil_op_to_vk(face.stencil_fail_op),
        pass_op: stencil_op_to_vk(face.depth_stencil_pass_op),
        depth_fail_op: stencil_op_to_vk(face.depth_fail_op),
        compare_op: compare_op_to_vk(face.compare_op),
        compare_mask: read_mask,
        write_mask,
        reference: reference_value,
    }
}

/// Exact port of `setup_depth_stencil_state`.
pub const fn build_depth_stencil_state(
    use_basic_dynamic_state: bool,
    input: DepthStencilInput,
) -> DepthStencilStateDesc {
    if use_basic_dynamic_state {
        return DepthStencilStateDesc {
            depth_test_enable: false,
            depth_write_enable: false,
            depth_compare_op: 0,
            depth_bounds_test_enable: false,
            stencil_test_enable: false,
            front: VkStencilOpStateDesc {
                fail_op: 0,
                pass_op: 0,
                depth_fail_op: 0,
                compare_op: 0,
                compare_mask: 0,
                write_mask: 0,
                reference: 0,
            },
            back: VkStencilOpStateDesc {
                fail_op: 0,
                pass_op: 0,
                depth_fail_op: 0,
                compare_op: 0,
                compare_mask: 0,
                write_mask: 0,
                reference: 0,
            },
            min_depth_bounds: 0.0,
            max_depth_bounds: 0.0,
        };
    }

    let (front, back) = if input.stencil_enabled {
        (
            build_stencil_op_state(
                input.front_face,
                input.reference_value,
                input.read_mask,
                input.write_mask,
            ),
            build_stencil_op_state(
                input.back_face,
                input.reference_value,
                input.read_mask,
                input.write_mask,
            ),
        )
    } else {
        let zero = VkStencilOpStateDesc {
            fail_op: 0,
            pass_op: 0,
            depth_fail_op: 0,
            compare_op: 0,
            compare_mask: 0,
            write_mask: 0,
            reference: 0,
        };
        (zero, zero)
    };

    DepthStencilStateDesc {
        depth_test_enable: input.depth_enabled,
        depth_write_enable: input.depth_write_enabled,
        depth_compare_op: compare_op_to_vk(input.depth_compare_op),
        depth_bounds_test_enable: false,
        stencil_test_enable: input.stencil_enabled,
        front,
        back,
        min_depth_bounds: 0.0,
        max_depth_bounds: 1.0,
    }
}

// ============================================================================
// Color blend state
// ============================================================================

/// Exact port of `blend_coeff_to_vk_blend`.
#[inline]
pub const fn blend_coeff_to_vk(coeff: BlendCoeff) -> u32 {
    match coeff {
        BlendCoeff::Zero | BlendCoeff::Illegal => VK_BLEND_FACTOR_ZERO,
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
    }
}

/// Exact port of `blend_equation_to_vk_blend_op`.
#[inline]
pub const fn blend_equation_to_vk(eq: BlendEquation) -> u32 {
    match eq {
        BlendEquation::Add | BlendEquation::Illegal => VK_BLEND_OP_ADD,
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
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ColorBlendStateDesc {
    pub blend_enable: bool,
    pub src_color_blend_factor: u32,
    pub dst_color_blend_factor: u32,
    pub color_blend_op: u32,
    pub src_alpha_blend_factor: u32,
    pub dst_alpha_blend_factor: u32,
    pub alpha_blend_op: u32,
    pub color_write_mask: u32,
    pub color_blend_create_flags: u32,
}

/// Exact port of `setup_color_blend_state`.
pub const fn build_color_blend_state(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
    writes_color: bool,
    supports_rasterization_order_color_access: bool,
) -> ColorBlendStateDesc {
    let blend_off = blend_should_disable(equation, src_coeff, dst_coeff);
    let (src_factor, dst_factor, blend_op) = if !blend_off {
        (
            blend_coeff_to_vk(src_coeff),
            blend_coeff_to_vk(dst_coeff),
            blend_equation_to_vk(equation),
        )
    } else {
        (0, 0, 0)
    };
    let color_write_mask = if writes_color {
        VK_COLOR_COMPONENT_RGBA_BITS
    } else {
        0
    };
    let color_blend_create_flags = if supports_rasterization_order_color_access {
        VK_PIPELINE_COLOR_BLEND_STATE_CREATE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_BIT_EXT
    } else {
        0
    };
    ColorBlendStateDesc {
        blend_enable: !blend_off,
        src_color_blend_factor: src_factor,
        dst_color_blend_factor: dst_factor,
        color_blend_op: blend_op,
        src_alpha_blend_factor: src_factor,
        dst_alpha_blend_factor: dst_factor,
        alpha_blend_op: blend_op,
        color_write_mask,
        color_blend_create_flags,
    }
}

// ============================================================================
// Rasterization & Dynamic State
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RasterizationStateDesc {
    pub polygon_mode: u32,
    pub cull_mode: u32,
    pub front_face: u32,
    pub line_width: f32,
}

/// Exact port of `setup_raster_state`.
#[inline]
pub const fn build_raster_state(is_wireframe: bool) -> RasterizationStateDesc {
    RasterizationStateDesc {
        polygon_mode: if is_wireframe {
            VK_POLYGON_MODE_LINE
        } else {
            VK_POLYGON_MODE_FILL
        },
        cull_mode: VK_CULL_MODE_NONE,
        front_face: VK_FRONT_FACE_COUNTER_CLOCKWISE,
        line_width: 1.0,
    }
}

/// Exact port of `setup_dynamic_state`.
/// Returns the exact ordered list of `VkDynamicState` values (up to 22 entries).
pub fn build_dynamic_states(
    use_basic_dynamic_state: bool,
    use_vertex_input_dynamic_state: bool,
) -> Vec<u32> {
    let mut states = Vec::with_capacity(MAX_DYNAMIC_STATES);
    states.push(VK_DYNAMIC_STATE_VIEWPORT);
    states.push(VK_DYNAMIC_STATE_SCISSOR);
    states.push(VK_DYNAMIC_STATE_BLEND_CONSTANTS);

    if use_basic_dynamic_state {
        states.push(VK_DYNAMIC_STATE_LINE_WIDTH);
        states.push(VK_DYNAMIC_STATE_DEPTH_BIAS);
        states.push(VK_DYNAMIC_STATE_DEPTH_BOUNDS);
        states.push(VK_DYNAMIC_STATE_STENCIL_COMPARE_MASK);
        states.push(VK_DYNAMIC_STATE_STENCIL_WRITE_MASK);
        states.push(VK_DYNAMIC_STATE_STENCIL_REFERENCE);

        states.push(VK_DYNAMIC_STATE_DEPTH_BOUNDS_TEST_ENABLE);
        states.push(VK_DYNAMIC_STATE_DEPTH_BIAS_ENABLE);
        states.push(VK_DYNAMIC_STATE_DEPTH_COMPARE_OP);
        states.push(VK_DYNAMIC_STATE_DEPTH_TEST_ENABLE);
        states.push(VK_DYNAMIC_STATE_DEPTH_WRITE_ENABLE);
        states.push(VK_DYNAMIC_STATE_STENCIL_OP);
        states.push(VK_DYNAMIC_STATE_STENCIL_TEST_ENABLE);

        states.push(VK_DYNAMIC_STATE_PRIMITIVE_RESTART_ENABLE);
        states.push(VK_DYNAMIC_STATE_PRIMITIVE_TOPOLOGY);

        states.push(VK_DYNAMIC_STATE_CULL_MODE);
        states.push(VK_DYNAMIC_STATE_FRONT_FACE);
        states.push(VK_DYNAMIC_STATE_RASTERIZER_DISCARD_ENABLE);
    }
    if use_vertex_input_dynamic_state {
        states.push(VK_DYNAMIC_STATE_VERTEX_INPUT_EXT);
    }

    states
}

// ============================================================================
// Descriptor set layout & Pipeline creation helpers
// ============================================================================

/// Exact port of `uniform_desc_set_layout` descriptor selection.
pub fn build_uniform_descriptor_plan(
    storage_buffer_support: bool,
    has_combined_uniforms: bool,
    storage_stage_flags: u8,
) -> Vec<DescriptorDataDesc> {
    let mut descs = Vec::with_capacity(MAX_NUM_UNIFORM_BUFFERS);
    let uniform_buffer_type = if storage_buffer_support {
        DescriptorType::StorageBufferDynamic
    } else {
        DescriptorType::UniformBufferDynamic
    };

    if has_combined_uniforms {
        descs.push(DescriptorDataDesc {
            desc_type: uniform_buffer_type,
            count: 1,
            binding_index: COMBINED_UNIFORM_INDEX as i32,
            stage_flags: PIPELINE_STAGE_VERTEX_SHADER | PIPELINE_STAGE_FRAGMENT_SHADER,
        });
    }

    if storage_stage_flags != 0 {
        let storage_type = if storage_buffer_support {
            DescriptorType::StorageBufferDynamic
        } else {
            DescriptorType::Texture
        };
        descs.push(DescriptorDataDesc {
            desc_type: storage_type,
            count: 1,
            binding_index: STORAGE_BUFFER_INDEX as i32,
            stage_flags: storage_stage_flags,
        });
    }

    descs
}

/// Computes protected access pipeline creation flags.
#[inline]
pub const fn pipeline_protected_access_flags(
    supports_pipeline_protected_access: bool,
    protected_support: bool,
) -> u32 {
    if supports_pipeline_protected_access {
        if protected_support {
            VK_PIPELINE_CREATE_PROTECTED_ACCESS_ONLY_BIT_EXT
        } else {
            VK_PIPELINE_CREATE_NO_PROTECTED_ACCESS_BIT_EXT
        }
    } else {
        0
    }
}

/// Returns the subpass index for regular graphics pipelines (`1` if LoadMSAA subpass exists, else `0`).
#[inline]
pub const fn main_subpass_index(will_load_msaa_from_resolve: bool) -> i32 {
    if will_load_msaa_from_resolve {
        1
    } else {
        0
    }
}

/// Exact SkSL source for `VulkanGraphicsPipeline::CreateLoadMSAAProgram` vertex shader.
pub const LOAD_MSAA_VERTEX_SKSL: &str = "void main() {\
float2 position = float2(sk_VertexID >> 1, sk_VertexID & 1);\
sk_Position = float4(2 * position - 1, 0, 1);\
}";

/// Exact SkSL source for `VulkanGraphicsPipeline::CreateLoadMSAAProgram` fragment shader.
/// Uses `kLoadMsaaFromResolveInputDescSetIndex = 3`.
pub const LOAD_MSAA_FRAGMENT_SKSL: &str =
    "layout(vulkan, input_attachment_index=0, set=3, binding=0) subpassInput uInput;\
void main() {\
sk_FragColor = subpassLoad(uInput);\
}";

// ============================================================================
// Dynamic state diffing (`VulkanGraphicsPipeline::updateDynamicState`)
// ============================================================================

/// Snapshot of a pipeline's dynamic state used for diffing against the previously bound pipeline.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PipelineDynamicSnapshot {
    pub primitive_type: PrimitiveType,
    pub depth_stencil: DepthStencilInput,
    pub render_step_id: u32,
    pub has_paint_param_attributes: bool,
}

/// Exact diff computed by `VulkanGraphicsPipeline::updateDynamicState`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DynamicStateDiff {
    pub set_primitive_topology: bool,
    pub vk_primitive_topology: u32,

    pub set_depth_test_enable: bool,
    pub depth_test_enable: bool,

    pub set_depth_compare_op: bool,
    pub vk_depth_compare_op: u32,

    pub set_depth_write_enable: bool,
    pub depth_write_enable: bool,

    pub set_stencil_test_enable: bool,
    pub stencil_test_enable: bool,

    pub set_stencil_compare_mask: bool,
    pub stencil_read_mask: u32,

    pub set_stencil_write_mask: bool,
    pub stencil_write_mask: u32,

    pub set_stencil_reference: bool,
    pub stencil_reference: u32,

    pub set_front_stencil_op: bool,
    pub front_fail_op: u32,
    pub front_pass_op: u32,
    pub front_depth_fail_op: u32,
    pub front_compare_op: u32,

    pub set_back_stencil_op: bool,
    pub back_fail_op: u32,
    pub back_pass_op: u32,
    pub back_depth_fail_op: u32,
    pub back_compare_op: u32,

    pub set_vertex_input: bool,
}

/// Exact port of `VulkanGraphicsPipeline::updateDynamicState` diffing logic.
pub fn compute_dynamic_state_diff(
    use_basic_dynamic_state: bool,
    use_vertex_input_dynamic_state: bool,
    current: &PipelineDynamicSnapshot,
    previous: Option<&PipelineDynamicSnapshot>,
) -> DynamicStateDiff {
    let mut diff = DynamicStateDiff::default();

    if use_basic_dynamic_state {
        let prev_ds = previous.map(|p| p.depth_stencil);
        let cur_ds = current.depth_stencil;

        let primitive_dirty = match previous {
            None => true,
            Some(p) => p.primitive_type != current.primitive_type,
        };
        if primitive_dirty {
            diff.set_primitive_topology = true;
            diff.vk_primitive_topology = primitive_type_to_vk_topology(current.primitive_type);
        }

        let depth_enabled_dirty = match prev_ds {
            None => true,
            Some(p) => p.depth_enabled != cur_ds.depth_enabled,
        };
        if depth_enabled_dirty {
            diff.set_depth_test_enable = true;
            diff.depth_test_enable = cur_ds.depth_enabled;
        }

        let depth_compare_dirty = match prev_ds {
            None => true,
            Some(p) => p.depth_compare_op != cur_ds.depth_compare_op,
        };
        if depth_compare_dirty {
            diff.set_depth_compare_op = true;
            diff.vk_depth_compare_op = compare_op_to_vk(cur_ds.depth_compare_op);
        }

        let depth_write_dirty = match prev_ds {
            None => true,
            Some(p) => p.depth_write_enabled != cur_ds.depth_write_enabled,
        };
        if depth_write_dirty {
            diff.set_depth_write_enable = true;
            diff.depth_write_enable = cur_ds.depth_write_enabled;
        }

        let stencil_enabled_dirty = match prev_ds {
            None => true,
            Some(p) => p.stencil_enabled != cur_ds.stencil_enabled,
        };
        if stencil_enabled_dirty {
            diff.set_stencil_test_enable = true;
            diff.stencil_test_enable = cur_ds.stencil_enabled;
        }

        if stencil_enabled_dirty || cur_ds.stencil_enabled {
            let read_mask_dirty = match prev_ds {
                None => true,
                Some(p) => p.read_mask != cur_ds.read_mask,
            };
            if read_mask_dirty {
                diff.set_stencil_compare_mask = true;
                diff.stencil_read_mask = cur_ds.read_mask;
            }

            let write_mask_dirty = match prev_ds {
                None => true,
                Some(p) => p.write_mask != cur_ds.write_mask,
            };
            if write_mask_dirty {
                diff.set_stencil_write_mask = true;
                diff.stencil_write_mask = cur_ds.write_mask;
            }

            let ref_dirty = match prev_ds {
                None => true,
                Some(p) => p.reference_value != cur_ds.reference_value,
            };
            if ref_dirty {
                diff.set_stencil_reference = true;
                diff.stencil_reference = cur_ds.reference_value;
            }

            let front_dirty = match prev_ds {
                None => true,
                Some(p) => p.front_face != cur_ds.front_face,
            };
            if front_dirty {
                diff.set_front_stencil_op = true;
                diff.front_fail_op = stencil_op_to_vk(cur_ds.front_face.stencil_fail_op);
                diff.front_pass_op = stencil_op_to_vk(cur_ds.front_face.depth_stencil_pass_op);
                diff.front_depth_fail_op = stencil_op_to_vk(cur_ds.front_face.depth_fail_op);
                diff.front_compare_op = compare_op_to_vk(cur_ds.front_face.compare_op);
            }

            let back_dirty = match prev_ds {
                None => true,
                Some(p) => p.back_face != cur_ds.back_face,
            };
            if back_dirty {
                diff.set_back_stencil_op = true;
                diff.back_fail_op = stencil_op_to_vk(cur_ds.back_face.stencil_fail_op);
                diff.back_pass_op = stencil_op_to_vk(cur_ds.back_face.depth_stencil_pass_op);
                diff.back_depth_fail_op = stencil_op_to_vk(cur_ds.back_face.depth_fail_op);
                diff.back_compare_op = compare_op_to_vk(cur_ds.back_face.compare_op);
            }
        }
    }

    if use_vertex_input_dynamic_state {
        let vertex_input_dirty = match previous {
            None => true,
            Some(p) => {
                p.render_step_id != current.render_step_id
                    || current.has_paint_param_attributes
                    || p.has_paint_param_attributes
            }
        };
        diff.set_vertex_input = vertex_input_dirty;
    }

    diff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vertex_input_state_alignment_and_bindings() {
        let static_attrs = [VertexAttribType::Float2, VertexAttribType::UByteNorm];
        let append_attrs = [VertexAttribType::Float4, VertexAttribType::Half];
        let plan = compute_vertex_input_state(
            VK_VERTEX_INPUT_RATE_INSTANCE,
            &static_attrs,
            &append_attrs,
        );

        assert_eq!(plan.bindings.len(), 2);
        // Float2 = 8, UByteNorm = 1 -> align4 = 4 => stride 12
        assert_eq!(plan.bindings[0].binding, STATIC_DATA_BUFFER_INDEX);
        assert_eq!(plan.bindings[0].stride, 12);
        assert_eq!(plan.bindings[0].input_rate, VK_VERTEX_INPUT_RATE_VERTEX);
        assert_eq!(plan.bindings[0].divisor, 1);

        // Float4 = 16, Half = 2 -> align4 = 4 => stride 20
        assert_eq!(plan.bindings[1].binding, APPEND_DATA_BUFFER_INDEX);
        assert_eq!(plan.bindings[1].stride, 20);
        assert_eq!(plan.bindings[1].input_rate, VK_VERTEX_INPUT_RATE_INSTANCE);

        assert_eq!(plan.attributes.len(), 4);
        assert_eq!(plan.attributes[0].location, 0);
        assert_eq!(plan.attributes[0].offset, 0);
        assert_eq!(plan.attributes[0].vk_format, VK_FORMAT_R32G32_SFLOAT);
        assert_eq!(plan.attributes[1].location, 1);
        assert_eq!(plan.attributes[1].offset, 8);
        assert_eq!(plan.attributes[1].vk_format, VK_FORMAT_R8_UNORM);
        assert_eq!(plan.attributes[2].location, 2);
        assert_eq!(plan.attributes[2].binding, APPEND_DATA_BUFFER_INDEX);
        assert_eq!(plan.attributes[2].offset, 0);
        assert_eq!(plan.attributes[3].location, 3);
        assert_eq!(plan.attributes[3].offset, 16);
        assert_eq!(plan.attributes[3].vk_format, VK_FORMAT_R16_SFLOAT);
    }

    #[test]
    fn test_dynamic_states_list_lengths() {
        assert_eq!(build_dynamic_states(false, false).len(), 3);
        assert_eq!(build_dynamic_states(true, false).len(), 21);
        assert_eq!(build_dynamic_states(true, true).len(), 22);
        assert_eq!(build_dynamic_states(false, true).len(), 4);
    }

    #[test]
    fn test_color_blend_state_disabled_and_enabled() {
        let disabled = build_color_blend_state(
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::Zero,
            true,
            true,
        );
        assert!(!disabled.blend_enable);
        assert_eq!(disabled.color_write_mask, VK_COLOR_COMPONENT_RGBA_BITS);
        assert_eq!(
            disabled.color_blend_create_flags,
            VK_PIPELINE_COLOR_BLEND_STATE_CREATE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_BIT_EXT
        );

        let enabled = build_color_blend_state(
            BlendEquation::Multiply,
            BlendCoeff::SA,
            BlendCoeff::ISA,
            false,
            false,
        );
        assert!(enabled.blend_enable);
        assert_eq!(enabled.src_color_blend_factor, VK_BLEND_FACTOR_SRC_ALPHA);
        assert_eq!(
            enabled.dst_color_blend_factor,
            VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA
        );
        assert_eq!(enabled.color_blend_op, VK_BLEND_OP_MULTIPLY_EXT);
        assert_eq!(enabled.color_write_mask, 0);
        assert_eq!(enabled.color_blend_create_flags, 0);
    }

    #[test]
    fn test_dynamic_state_diff_identical_pipelines() {
        let snap = PipelineDynamicSnapshot {
            primitive_type: PrimitiveType::Triangles,
            depth_stencil: DepthStencilInput::default(),
            render_step_id: 7,
            has_paint_param_attributes: false,
        };

        // First bind (previous = None) dirties everything
        let first = compute_dynamic_state_diff(true, true, &snap, None);
        assert!(first.set_primitive_topology);
        assert!(first.set_depth_test_enable);
        assert!(first.set_stencil_test_enable);
        assert!(first.set_stencil_compare_mask);
        assert!(first.set_vertex_input);

        // Identical bind dirties nothing
        let second = compute_dynamic_state_diff(true, true, &snap, Some(&snap));
        assert!(!second.set_primitive_topology);
        assert!(!second.set_depth_test_enable);
        assert!(!second.set_stencil_test_enable);
        assert!(!second.set_stencil_compare_mask);
        assert!(!second.set_vertex_input);
    }

    #[test]
    fn test_input_assembly_topology_dynamic_vs_static() {
        assert_eq!(
            input_assembly_topology(true, PrimitiveType::TriangleStrip),
            VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST
        );
        assert_eq!(
            input_assembly_topology(true, PrimitiveType::Points),
            VK_PRIMITIVE_TOPOLOGY_POINT_LIST
        );
        assert_eq!(
            input_assembly_topology(false, PrimitiveType::TriangleStrip),
            VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP
        );
    }
}
