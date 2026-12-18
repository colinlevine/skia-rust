//! Direct3D 12 / DXGI execution constants and Skia Ganesh enum mappings.
//!
//! All numeric discriminants match Windows SDK `<d3d12.h>`, `<dxgiformat.h>`,
//! `<d3dcompiler.h>`, and Skia Ganesh C++ headers, verified by `static_assert`
//! in `GaneshD3dGpu_rust.cpp`.

pub use skia_rs_ganesh_d3d_core::types::{
    D3D12_COMPARISON_FUNC_ALWAYS, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
    D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
    D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_FLAG_NONE,
    D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_DEPTH_WRITE,
    D3D12_RESOURCE_STATE_INDEX_BUFFER, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_PRESENT,
    D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_DEST,
    D3D12_RESOURCE_STATE_RESOLVE_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER, D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
    D3D12_TEXTURE_DATA_PITCH_ALIGNMENT, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT,
    D3D12_TEXTURE_LAYOUT_UNKNOWN, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R16G16B16A16_UNORM, DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R16G16_UNORM,
    DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8_UNORM,
    DXGI_FORMAT_UNKNOWN, DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
};

// ============================================================================
// Additional DXGI_FORMAT values for vertex attributes / index buffers
// ============================================================================

pub const DXGI_FORMAT_R32G32B32A32_SINT: u32 = 4;
pub const DXGI_FORMAT_R32G32B32_FLOAT: u32 = 6;
pub const DXGI_FORMAT_R32G32B32_SINT: u32 = 8;
pub const DXGI_FORMAT_R16G16B16A16_SINT: u32 = 14;
pub const DXGI_FORMAT_R32G32_FLOAT: u32 = 16;
pub const DXGI_FORMAT_R32G32_SINT: u32 = 18;
pub const DXGI_FORMAT_R8G8B8A8_UINT: u32 = 30;
pub const DXGI_FORMAT_R8G8B8A8_SINT: u32 = 32;
pub const DXGI_FORMAT_R16G16_UINT: u32 = 36;
pub const DXGI_FORMAT_R16G16_SINT: u32 = 38;
pub const DXGI_FORMAT_R32_FLOAT: u32 = 41;
pub const DXGI_FORMAT_R32_UINT: u32 = 42;
pub const DXGI_FORMAT_R32_SINT: u32 = 43;
pub const DXGI_FORMAT_R8G8_UINT: u32 = 50;
pub const DXGI_FORMAT_R8G8_SINT: u32 = 52;
pub const DXGI_FORMAT_R16_UINT: u32 = 57;
pub const DXGI_FORMAT_R8_UINT: u32 = 62;
pub const DXGI_FORMAT_R8_SINT: u32 = 64;

// ============================================================================
// D3D12 Pipeline, Command List, Command Signature & Compiler Constants
// ============================================================================

pub const D3D12_CONSTANT_BUFFER_ALIGNMENT: usize = 256;
pub const D3D12_CONSTANTS_RING_BUFFER_SIZE: usize = 128 * 1024;

// D3D12_INDIRECT_ARGUMENT_TYPE
pub const D3D12_INDIRECT_ARGUMENT_TYPE_DRAW: u32 = 0;
pub const D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED: u32 = 1;

// sizeof(D3D12_DRAW_ARGUMENTS) = 4 * 4 = 16; sizeof(D3D12_DRAW_INDEXED_ARGUMENTS) = 5 * 4 = 20
pub const D3D12_DRAW_ARGUMENTS_BYTE_STRIDE: u32 = 16;
pub const D3D12_DRAW_INDEXED_ARGUMENTS_BYTE_STRIDE: u32 = 20;

// D3D12_INPUT_CLASSIFICATION
pub const D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA: u32 = 0;
pub const D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA: u32 = 1;

// D3D12_BLEND
pub const D3D12_BLEND_ZERO: u32 = 1;
pub const D3D12_BLEND_ONE: u32 = 2;
pub const D3D12_BLEND_SRC_COLOR: u32 = 3;
pub const D3D12_BLEND_INV_SRC_COLOR: u32 = 4;
pub const D3D12_BLEND_SRC_ALPHA: u32 = 5;
pub const D3D12_BLEND_INV_SRC_ALPHA: u32 = 6;
pub const D3D12_BLEND_DEST_ALPHA: u32 = 7;
pub const D3D12_BLEND_INV_DEST_ALPHA: u32 = 8;
pub const D3D12_BLEND_DEST_COLOR: u32 = 9;
pub const D3D12_BLEND_INV_DEST_COLOR: u32 = 10;
pub const D3D12_BLEND_BLEND_FACTOR: u32 = 14;
pub const D3D12_BLEND_INV_BLEND_FACTOR: u32 = 15;
pub const D3D12_BLEND_SRC1_COLOR: u32 = 16;
pub const D3D12_BLEND_INV_SRC1_COLOR: u32 = 17;
pub const D3D12_BLEND_SRC1_ALPHA: u32 = 18;
pub const D3D12_BLEND_INV_SRC1_ALPHA: u32 = 19;

// D3D12_BLEND_OP
pub const D3D12_BLEND_OP_ADD: u32 = 1;
pub const D3D12_BLEND_OP_SUBTRACT: u32 = 2;
pub const D3D12_BLEND_OP_REV_SUBTRACT: u32 = 3;

// D3D12_COLOR_WRITE_ENABLE
pub const D3D12_COLOR_WRITE_ENABLE_ALL: u8 = 0xF;

// D3D12_FILL_MODE
pub const D3D12_FILL_MODE_WIREFRAME: u32 = 2;
pub const D3D12_FILL_MODE_SOLID: u32 = 3;

// D3D12_CULL_MODE
pub const D3D12_CULL_MODE_NONE: u32 = 1;

// D3D12_CONSERVATIVE_RASTERIZATION_MODE
pub const D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF: u32 = 0;

// D3D12_STENCIL_OP
pub const D3D12_STENCIL_OP_KEEP: u32 = 1;
pub const D3D12_STENCIL_OP_ZERO: u32 = 2;
pub const D3D12_STENCIL_OP_REPLACE: u32 = 3;
pub const D3D12_STENCIL_OP_INCR_SAT: u32 = 4;
pub const D3D12_STENCIL_OP_DECR_SAT: u32 = 5;
pub const D3D12_STENCIL_OP_INVERT: u32 = 6;
pub const D3D12_STENCIL_OP_INCR: u32 = 7;
pub const D3D12_STENCIL_OP_DECR: u32 = 8;

// D3D12_COMPARISON_FUNC
pub const D3D12_COMPARISON_FUNC_NEVER: u32 = 1;
pub const D3D12_COMPARISON_FUNC_LESS: u32 = 2;
pub const D3D12_COMPARISON_FUNC_EQUAL: u32 = 3;
pub const D3D12_COMPARISON_FUNC_LESS_EQUAL: u32 = 4;
pub const D3D12_COMPARISON_FUNC_GREATER: u32 = 5;
pub const D3D12_COMPARISON_FUNC_NOT_EQUAL: u32 = 6;
pub const D3D12_COMPARISON_FUNC_GREATER_EQUAL: u32 = 7;

// D3D12_DEPTH_WRITE_MASK
pub const D3D12_DEPTH_WRITE_MASK_ZERO: u32 = 0;

// D3D12_INDEX_BUFFER_STRIP_CUT_VALUE
pub const D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED: u32 = 0;

// D3D12_PRIMITIVE_TOPOLOGY_TYPE
pub const D3D12_PRIMITIVE_TOPOLOGY_TYPE_UNDEFINED: u32 = 0;
pub const D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT: u32 = 1;
pub const D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE: u32 = 2;
pub const D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE: u32 = 3;

// D3D_PRIMITIVE_TOPOLOGY (D3D12_PRIMITIVE_TOPOLOGY)
pub const D3D_PRIMITIVE_TOPOLOGY_UNDEFINED: u32 = 0;
pub const D3D_PRIMITIVE_TOPOLOGY_POINTLIST: u32 = 1;
pub const D3D_PRIMITIVE_TOPOLOGY_LINELIST: u32 = 2;
pub const D3D_PRIMITIVE_TOPOLOGY_LINESTRIP: u32 = 3;
pub const D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST: u32 = 4;
pub const D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP: u32 = 5;

// D3D12_TEXTURE_ADDRESS_MODE
pub const D3D12_TEXTURE_ADDRESS_MODE_WRAP: u32 = 1;
pub const D3D12_TEXTURE_ADDRESS_MODE_MIRROR: u32 = 2;
pub const D3D12_TEXTURE_ADDRESS_MODE_BORDER: u32 = 4;

// D3D12_FILTER
pub const D3D12_FILTER_MIN_MAG_MIP_POINT: u32 = 0x00;
pub const D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR: u32 = 0x01;
pub const D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT: u32 = 0x14;
pub const D3D12_FILTER_MIN_MAG_MIP_LINEAR: u32 = 0x15;
pub const D3D12_FILTER_ANISOTROPIC: u32 = 0x55;

// D3D12_RESOURCE_BARRIER_TYPE & FLAGS
pub const D3D12_RESOURCE_BARRIER_TYPE_TRANSITION: u32 = 0;
pub const D3D12_RESOURCE_BARRIER_TYPE_ALIASING: u32 = 1;
pub const D3D12_RESOURCE_BARRIER_TYPE_UAV: u32 = 2;
pub const D3D12_RESOURCE_BARRIER_FLAG_NONE: u32 = 0;

// D3D12_COMMAND_LIST_TYPE
pub const D3D12_COMMAND_LIST_TYPE_DIRECT: u32 = 0;
pub const D3D12_COMMAND_LIST_TYPE_COPY: u32 = 3;

// D3D12_CLEAR_FLAGS
pub const D3D12_CLEAR_FLAG_STENCIL: u32 = 0x2;

// D3D12_RESOLVE_MODE
pub const D3D12_RESOLVE_MODE_AVERAGE: u32 = 3;

// D3D12_TEXTURE_LAYOUT
pub const D3D12_TEXTURE_LAYOUT_64KB_STANDARD_SWIZZLE: u32 = 3;

// D3D12_RESOURCE_FLAGS
pub const D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE: u32 = 0x8;

// D3D12_FENCE_FLAGS
pub const D3D12_FENCE_FLAG_NONE: u32 = 0;

// D3D12_PIPELINE_STATE_FLAGS
pub const D3D12_PIPELINE_STATE_FLAG_NONE: u32 = 0;

// D3DCOMPILE_* flags (matching <d3dcompiler.h>)
pub const D3DCOMPILE_DEBUG: u32 = 1 << 0;
pub const D3DCOMPILE_SKIP_OPTIMIZATION: u32 = 1 << 2;
pub const D3DCOMPILE_PACK_MATRIX_ROW_MAJOR: u32 = 1 << 3;

// Persistent shader cache four-byte tags (`SkSetFourByteTag`)
pub const HLSL_CACHE_TAG: u32 =
    ((b'H' as u32) << 24) | ((b'L' as u32) << 16) | ((b'S' as u32) << 8) | (b'L' as u32);
pub const SKSL_CACHE_TAG: u32 =
    ((b'S' as u32) << 24) | ((b'K' as u32) << 16) | ((b'S' as u32) << 8) | (b'L' as u32);

// ============================================================================
// Skia Ganesh Enums (matching exact C++ discriminants)
// ============================================================================

/// Matches `GrVertexAttribType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrVertexAttribType {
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
    Byte = 10,
    Byte2 = 11,
    Byte4 = 12,
    UByte = 13,
    UByte2 = 14,
    UByte4 = 15,
    UByteNorm = 16,
    UByte4Norm = 17,
    Short2 = 18,
    Short4 = 19,
    UShort2 = 20,
    UShort2Norm = 21,
    Int = 22,
    UInt = 23,
    UShortNorm = 24,
    UShort4Norm = 25,
}

impl GrVertexAttribType {
    pub const fn from_i32(v: i32) -> Option<Self> {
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
            10 => Some(Self::Byte),
            11 => Some(Self::Byte2),
            12 => Some(Self::Byte4),
            13 => Some(Self::UByte),
            14 => Some(Self::UByte2),
            15 => Some(Self::UByte4),
            16 => Some(Self::UByteNorm),
            17 => Some(Self::UByte4Norm),
            18 => Some(Self::Short2),
            19 => Some(Self::Short4),
            20 => Some(Self::UShort2),
            21 => Some(Self::UShort2Norm),
            22 => Some(Self::Int),
            23 => Some(Self::UInt),
            24 => Some(Self::UShortNorm),
            25 => Some(Self::UShort4Norm),
            _ => None,
        }
    }
}

/// Matches `skgpu::BlendCoeff` in `src/gpu/Blend.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BlendCoeff {
    Zero = 0,
    One = 1,
    SC = 2,
    ISC = 3,
    DC = 4,
    IDC = 5,
    SA = 6,
    ISA = 7,
    DA = 8,
    IDA = 9,
    ConstC = 10,
    IConstC = 11,
    S2C = 12,
    IS2C = 13,
    S2A = 14,
    IS2A = 15,
    Illegal = 16,
}

impl BlendCoeff {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Zero,
            1 => Self::One,
            2 => Self::SC,
            3 => Self::ISC,
            4 => Self::DC,
            5 => Self::IDC,
            6 => Self::SA,
            7 => Self::ISA,
            8 => Self::DA,
            9 => Self::IDA,
            10 => Self::ConstC,
            11 => Self::IConstC,
            12 => Self::S2C,
            13 => Self::IS2C,
            14 => Self::S2A,
            15 => Self::IS2A,
            _ => Self::Illegal,
        }
    }

    pub const fn refs_constant(self) -> bool {
        matches!(self, Self::ConstC | Self::IConstC)
    }
}

/// Matches `skgpu::BlendEquation` in `src/gpu/Blend.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BlendEquation {
    Add = 0,
    Subtract = 1,
    ReverseSubtract = 2,
    Illegal = 18,
}

impl BlendEquation {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Add,
            1 => Self::Subtract,
            2 => Self::ReverseSubtract,
            _ => Self::Illegal,
        }
    }
}

/// Matches `GrStencilOp` in `src/gpu/ganesh/GrStencilSettings.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GrStencilOp {
    Keep = 0,
    Zero = 1,
    Replace = 2,
    Invert = 3,
    IncWrap = 4,
    DecWrap = 5,
    IncClamp = 6,
    DecClamp = 7,
}

impl GrStencilOp {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Keep,
            1 => Self::Zero,
            2 => Self::Replace,
            3 => Self::Invert,
            4 => Self::IncWrap,
            5 => Self::DecWrap,
            6 => Self::IncClamp,
            7 => Self::DecClamp,
            _ => Self::Keep,
        }
    }
}

/// Matches `GrStencilTest` in `src/gpu/ganesh/GrStencilSettings.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum GrStencilTest {
    Always = 0,
    Never = 1,
    Greater = 2,
    GEqual = 3,
    Less = 4,
    LEqual = 5,
    Equal = 6,
    NotEqual = 7,
}

impl GrStencilTest {
    pub const fn from_u16(v: u16) -> Self {
        match v {
            0 => Self::Always,
            1 => Self::Never,
            2 => Self::Greater,
            3 => Self::GEqual,
            4 => Self::Less,
            5 => Self::LEqual,
            6 => Self::Equal,
            7 => Self::NotEqual,
            _ => Self::Always,
        }
    }
}

/// Matches `GrPrimitiveType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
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

/// Matches `GrSurfaceOrigin` in `include/gpu/ganesh/GrTypes.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrSurfaceOrigin {
    TopLeft = 0,
    BottomLeft = 1,
}

impl GrSurfaceOrigin {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::BottomLeft,
            _ => Self::TopLeft,
        }
    }
}

/// Matches `GrLoadOp` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrLoadOp {
    Load = 0,
    Clear = 1,
    Discard = 2,
}

impl GrLoadOp {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Clear,
            2 => Self::Discard,
            _ => Self::Load,
        }
    }
}

/// Matches `GrSamplerState::WrapMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SamplerWrapMode {
    Clamp = 0,
    Repeat = 1,
    MirrorRepeat = 2,
    ClampToBorder = 3,
}

impl SamplerWrapMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Repeat,
            2 => Self::MirrorRepeat,
            3 => Self::ClampToBorder,
            _ => Self::Clamp,
        }
    }
}

/// Matches `SkFilterMode` / `GrSamplerState::Filter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum SamplerFilter {
    Nearest = 0,
    Linear = 1,
}

impl SamplerFilter {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Linear,
            _ => Self::Nearest,
        }
    }
}

/// Matches `SkMipmapMode` / `GrSamplerState::MipmapMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum SamplerMipmapMode {
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl SamplerMipmapMode {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Nearest,
            2 => Self::Linear,
            _ => Self::None,
        }
    }
}

/// Matches `SkSL::ProgramKind` subset used by D3D12 shader compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i8)]
pub enum ShaderProgramKind {
    Fragment = 0,
    Vertex = 1,
    Compute = 2,
}

impl ShaderProgramKind {
    pub const fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Fragment),
            1 => Some(Self::Vertex),
            2 => Some(Self::Compute),
            _ => None,
        }
    }
}

/// Matches `GrD3DCommandList::SubmitResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum CommandListSubmitResult {
    NoWork = 0,
    Success = 1,
    Failure = 2,
}

impl CommandListSubmitResult {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Success,
            2 => Self::Failure,
            _ => Self::NoWork,
        }
    }
}
