//! Safe Rust specification table of all SkSL built-in types (`src/sksl/SkSLBuiltinTypes.cpp`)
//! and root/private/public-alias symbol lists (`src/sksl/SkSLModuleLoader.cpp`).

/// Discriminants matching `SkSL::Type::TypeKind` (`int8_t`) in `src/sksl/ir/SkSLType.h`.
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    Array = 0,
    Atomic = 1,
    Generic = 2,
    Literal = 3,
    Matrix = 4,
    Other = 5,
    Sampler = 6,
    SeparateSampler = 7,
    Scalar = 8,
    Struct = 9,
    Texture = 10,
    Vector = 11,
    Void = 12,
    ColorFilter = 13,
    Shader = 14,
    Blender = 15,
}

/// Discriminants matching `SkSL::Type::NumberKind` (`int8_t`) in `src/sksl/ir/SkSLType.h`.
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum NumberKind {
    Float = 0,
    Signed = 1,
    Unsigned = 2,
    Boolean = 3,
    Nonnumeric = 4,
}

/// Discriminants matching `SkSL::Type::TextureAccess` (`int8_t`) in `src/sksl/ir/SkSLType.h`.
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureAccess {
    Sample = 0,
    Read = 1,
    Write = 2,
    ReadWrite = 3,
}

/// SPIR-V `SpvDim_` constants used by built-in texture types (`src/sksl/spirv.h`).
pub const SPV_DIM_2D: i32 = 1;
pub const SPV_DIM_RECT: i32 = 4;
pub const SPV_DIM_SUBPASS_DATA: i32 = 6;

/// Stable identifier for every initialized member of `SkSL::BuiltinTypes`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinTypeId {
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Half = 4,
    Half2 = 5,
    Half3 = 6,
    Half4 = 7,
    Int = 8,
    Int2 = 9,
    Int3 = 10,
    Int4 = 11,
    UInt = 12,
    UInt2 = 13,
    UInt3 = 14,
    UInt4 = 15,
    Short = 16,
    Short2 = 17,
    Short3 = 18,
    Short4 = 19,
    UShort = 20,
    UShort2 = 21,
    UShort3 = 22,
    UShort4 = 23,
    Bool = 24,
    Bool2 = 25,
    Bool3 = 26,
    Bool4 = 27,
    Invalid = 28,
    Poison = 29,
    Void = 30,
    FloatLiteral = 31,
    IntLiteral = 32,
    Float2x2 = 33,
    Float2x3 = 34,
    Float2x4 = 35,
    Float3x2 = 36,
    Float3x3 = 37,
    Float3x4 = 38,
    Float4x2 = 39,
    Float4x3 = 40,
    Float4x4 = 41,
    Half2x2 = 42,
    Half2x3 = 43,
    Half2x4 = 44,
    Half3x2 = 45,
    Half3x3 = 46,
    Half3x4 = 47,
    Half4x2 = 48,
    Half4x3 = 49,
    Half4x4 = 50,
    Vec2 = 51,
    Vec3 = 52,
    Vec4 = 53,
    IVec2 = 54,
    IVec3 = 55,
    IVec4 = 56,
    UVec2 = 57,
    UVec3 = 58,
    UVec4 = 59,
    BVec2 = 60,
    BVec3 = 61,
    BVec4 = 62,
    Mat2 = 63,
    Mat3 = 64,
    Mat4 = 65,
    Mat2x2 = 66,
    Mat2x3 = 67,
    Mat2x4 = 68,
    Mat3x2 = 69,
    Mat3x3 = 70,
    Mat3x4 = 71,
    Mat4x2 = 72,
    Mat4x3 = 73,
    Mat4x4 = 74,
    Texture2DSample = 75,
    TextureExternalOES = 76,
    Texture2DRect = 77,
    Texture2D = 78,
    ReadOnlyTexture2D = 79,
    WriteOnlyTexture2D = 80,
    GenTexture2D = 81,
    ReadableTexture2D = 82,
    WritableTexture2D = 83,
    Sampler2D = 84,
    SamplerExternalOES = 85,
    Sampler2DRect = 86,
    Sampler = 87,
    SubpassInput = 88,
    SubpassInputMS = 89,
    GenType = 90,
    GenHType = 91,
    GenIType = 92,
    GenUType = 93,
    GenBType = 94,
    Mat = 95,
    HMat = 96,
    SquareMat = 97,
    SquareHMat = 98,
    Vec = 99,
    HVec = 100,
    IVec = 101,
    UVec = 102,
    SVec = 103,
    USVec = 104,
    BVec = 105,
    SkCaps = 106,
    ColorFilter = 107,
    Shader = 108,
    Blender = 109,
    AtomicUInt = 110,
    AtomicUnderscoreUInt = 111,
}

pub const BUILTIN_TYPE_COUNT: usize = 112;

/// Construction recipe for a built-in type.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BuiltinTypeRecipe {
    Scalar {
        name: &'static [u8],
        abbrev: &'static [u8],
        number_kind: NumberKind,
        priority: i8,
        bit_width: i8,
    },
    Vector {
        name: &'static [u8],
        abbrev: &'static [u8],
        component: BuiltinTypeId,
        columns: i8,
    },
    Matrix {
        name: &'static [u8],
        abbrev: &'static [u8],
        component: BuiltinTypeId,
        columns: i8,
        rows: i8,
    },
    Special {
        name: &'static [u8],
        abbrev: &'static [u8],
        type_kind: TypeKind,
    },
    Literal {
        name: &'static [u8],
        scalar: BuiltinTypeId,
        priority: i8,
    },
    Alias {
        name: &'static [u8],
        target: BuiltinTypeId,
    },
    Texture {
        name: &'static [u8],
        spv_dim: i32,
        is_depth: bool,
        is_arrayed: bool,
        is_multisampled: bool,
        access: TextureAccess,
    },
    Sampler {
        name: &'static [u8],
        texture: BuiltinTypeId,
    },
    Generic {
        name: &'static [u8],
        types: &'static [BuiltinTypeId],
        slot_type: BuiltinTypeId,
    },
    Atomic {
        name: &'static [u8],
        abbrev: &'static [u8],
    },
}

/// Complete ordered table of all 112 initialized `SkSL::BuiltinTypes` entries.
pub const BUILTIN_TYPE_SPECS: [(BuiltinTypeId, BuiltinTypeRecipe); BUILTIN_TYPE_COUNT] = [
    (
        BuiltinTypeId::Float,
        BuiltinTypeRecipe::Scalar {
            name: b"float\0",
            abbrev: b"f\0",
            number_kind: NumberKind::Float,
            priority: 10,
            bit_width: 32,
        },
    ),
    (
        BuiltinTypeId::Float2,
        BuiltinTypeRecipe::Vector {
            name: b"float2\0",
            abbrev: b"f2\0",
            component: BuiltinTypeId::Float,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::Float3,
        BuiltinTypeRecipe::Vector {
            name: b"float3\0",
            abbrev: b"f3\0",
            component: BuiltinTypeId::Float,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::Float4,
        BuiltinTypeRecipe::Vector {
            name: b"float4\0",
            abbrev: b"f4\0",
            component: BuiltinTypeId::Float,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::Half,
        BuiltinTypeRecipe::Scalar {
            name: b"half\0",
            abbrev: b"h\0",
            number_kind: NumberKind::Float,
            priority: 9,
            bit_width: 16,
        },
    ),
    (
        BuiltinTypeId::Half2,
        BuiltinTypeRecipe::Vector {
            name: b"half2\0",
            abbrev: b"h2\0",
            component: BuiltinTypeId::Half,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::Half3,
        BuiltinTypeRecipe::Vector {
            name: b"half3\0",
            abbrev: b"h3\0",
            component: BuiltinTypeId::Half,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::Half4,
        BuiltinTypeRecipe::Vector {
            name: b"half4\0",
            abbrev: b"h4\0",
            component: BuiltinTypeId::Half,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::Int,
        BuiltinTypeRecipe::Scalar {
            name: b"int\0",
            abbrev: b"i\0",
            number_kind: NumberKind::Signed,
            priority: 7,
            bit_width: 32,
        },
    ),
    (
        BuiltinTypeId::Int2,
        BuiltinTypeRecipe::Vector {
            name: b"int2\0",
            abbrev: b"i2\0",
            component: BuiltinTypeId::Int,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::Int3,
        BuiltinTypeRecipe::Vector {
            name: b"int3\0",
            abbrev: b"i3\0",
            component: BuiltinTypeId::Int,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::Int4,
        BuiltinTypeRecipe::Vector {
            name: b"int4\0",
            abbrev: b"i4\0",
            component: BuiltinTypeId::Int,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::UInt,
        BuiltinTypeRecipe::Scalar {
            name: b"uint\0",
            abbrev: b"I\0",
            number_kind: NumberKind::Unsigned,
            priority: 6,
            bit_width: 32,
        },
    ),
    (
        BuiltinTypeId::UInt2,
        BuiltinTypeRecipe::Vector {
            name: b"uint2\0",
            abbrev: b"I2\0",
            component: BuiltinTypeId::UInt,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::UInt3,
        BuiltinTypeRecipe::Vector {
            name: b"uint3\0",
            abbrev: b"I3\0",
            component: BuiltinTypeId::UInt,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::UInt4,
        BuiltinTypeRecipe::Vector {
            name: b"uint4\0",
            abbrev: b"I4\0",
            component: BuiltinTypeId::UInt,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::Short,
        BuiltinTypeRecipe::Scalar {
            name: b"short\0",
            abbrev: b"s\0",
            number_kind: NumberKind::Signed,
            priority: 4,
            bit_width: 16,
        },
    ),
    (
        BuiltinTypeId::Short2,
        BuiltinTypeRecipe::Vector {
            name: b"short2\0",
            abbrev: b"s2\0",
            component: BuiltinTypeId::Short,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::Short3,
        BuiltinTypeRecipe::Vector {
            name: b"short3\0",
            abbrev: b"s3\0",
            component: BuiltinTypeId::Short,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::Short4,
        BuiltinTypeRecipe::Vector {
            name: b"short4\0",
            abbrev: b"s4\0",
            component: BuiltinTypeId::Short,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::UShort,
        BuiltinTypeRecipe::Scalar {
            name: b"ushort\0",
            abbrev: b"S\0",
            number_kind: NumberKind::Unsigned,
            priority: 3,
            bit_width: 16,
        },
    ),
    (
        BuiltinTypeId::UShort2,
        BuiltinTypeRecipe::Vector {
            name: b"ushort2\0",
            abbrev: b"S2\0",
            component: BuiltinTypeId::UShort,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::UShort3,
        BuiltinTypeRecipe::Vector {
            name: b"ushort3\0",
            abbrev: b"S3\0",
            component: BuiltinTypeId::UShort,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::UShort4,
        BuiltinTypeRecipe::Vector {
            name: b"ushort4\0",
            abbrev: b"S4\0",
            component: BuiltinTypeId::UShort,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::Bool,
        BuiltinTypeRecipe::Scalar {
            name: b"bool\0",
            abbrev: b"b\0",
            number_kind: NumberKind::Boolean,
            priority: 0,
            bit_width: 1,
        },
    ),
    (
        BuiltinTypeId::Bool2,
        BuiltinTypeRecipe::Vector {
            name: b"bool2\0",
            abbrev: b"b2\0",
            component: BuiltinTypeId::Bool,
            columns: 2,
        },
    ),
    (
        BuiltinTypeId::Bool3,
        BuiltinTypeRecipe::Vector {
            name: b"bool3\0",
            abbrev: b"b3\0",
            component: BuiltinTypeId::Bool,
            columns: 3,
        },
    ),
    (
        BuiltinTypeId::Bool4,
        BuiltinTypeRecipe::Vector {
            name: b"bool4\0",
            abbrev: b"b4\0",
            component: BuiltinTypeId::Bool,
            columns: 4,
        },
    ),
    (
        BuiltinTypeId::Invalid,
        BuiltinTypeRecipe::Special {
            name: b"<INVALID>\0",
            abbrev: b"O\0",
            type_kind: TypeKind::Other,
        },
    ),
    (
        BuiltinTypeId::Poison,
        BuiltinTypeRecipe::Special {
            name: b"<POISON>\0",
            abbrev: b"P\0",
            type_kind: TypeKind::Other,
        },
    ),
    (
        BuiltinTypeId::Void,
        BuiltinTypeRecipe::Special {
            name: b"void\0",
            abbrev: b"v\0",
            type_kind: TypeKind::Void,
        },
    ),
    (
        BuiltinTypeId::FloatLiteral,
        BuiltinTypeRecipe::Literal {
            name: b"$floatLiteral\0",
            scalar: BuiltinTypeId::Float,
            priority: 8,
        },
    ),
    (
        BuiltinTypeId::IntLiteral,
        BuiltinTypeRecipe::Literal {
            name: b"$intLiteral\0",
            scalar: BuiltinTypeId::Int,
            priority: 5,
        },
    ),
    (
        BuiltinTypeId::Float2x2,
        BuiltinTypeRecipe::Matrix {
            name: b"float2x2\0",
            abbrev: b"f22\0",
            component: BuiltinTypeId::Float,
            columns: 2,
            rows: 2,
        },
    ),
    (
        BuiltinTypeId::Float2x3,
        BuiltinTypeRecipe::Matrix {
            name: b"float2x3\0",
            abbrev: b"f23\0",
            component: BuiltinTypeId::Float,
            columns: 2,
            rows: 3,
        },
    ),
    (
        BuiltinTypeId::Float2x4,
        BuiltinTypeRecipe::Matrix {
            name: b"float2x4\0",
            abbrev: b"f24\0",
            component: BuiltinTypeId::Float,
            columns: 2,
            rows: 4,
        },
    ),
    (
        BuiltinTypeId::Float3x2,
        BuiltinTypeRecipe::Matrix {
            name: b"float3x2\0",
            abbrev: b"f32\0",
            component: BuiltinTypeId::Float,
            columns: 3,
            rows: 2,
        },
    ),
    (
        BuiltinTypeId::Float3x3,
        BuiltinTypeRecipe::Matrix {
            name: b"float3x3\0",
            abbrev: b"f33\0",
            component: BuiltinTypeId::Float,
            columns: 3,
            rows: 3,
        },
    ),
    (
        BuiltinTypeId::Float3x4,
        BuiltinTypeRecipe::Matrix {
            name: b"float3x4\0",
            abbrev: b"f34\0",
            component: BuiltinTypeId::Float,
            columns: 3,
            rows: 4,
        },
    ),
    (
        BuiltinTypeId::Float4x2,
        BuiltinTypeRecipe::Matrix {
            name: b"float4x2\0",
            abbrev: b"f42\0",
            component: BuiltinTypeId::Float,
            columns: 4,
            rows: 2,
        },
    ),
    (
        BuiltinTypeId::Float4x3,
        BuiltinTypeRecipe::Matrix {
            name: b"float4x3\0",
            abbrev: b"f43\0",
            component: BuiltinTypeId::Float,
            columns: 4,
            rows: 3,
        },
    ),
    (
        BuiltinTypeId::Float4x4,
        BuiltinTypeRecipe::Matrix {
            name: b"float4x4\0",
            abbrev: b"f44\0",
            component: BuiltinTypeId::Float,
            columns: 4,
            rows: 4,
        },
    ),
    (
        BuiltinTypeId::Half2x2,
        BuiltinTypeRecipe::Matrix {
            name: b"half2x2\0",
            abbrev: b"h22\0",
            component: BuiltinTypeId::Half,
            columns: 2,
            rows: 2,
        },
    ),
    (
        BuiltinTypeId::Half2x3,
        BuiltinTypeRecipe::Matrix {
            name: b"half2x3\0",
            abbrev: b"h23\0",
            component: BuiltinTypeId::Half,
            columns: 2,
            rows: 3,
        },
    ),
    (
        BuiltinTypeId::Half2x4,
        BuiltinTypeRecipe::Matrix {
            name: b"half2x4\0",
            abbrev: b"h24\0",
            component: BuiltinTypeId::Half,
            columns: 2,
            rows: 4,
        },
    ),
    (
        BuiltinTypeId::Half3x2,
        BuiltinTypeRecipe::Matrix {
            name: b"half3x2\0",
            abbrev: b"h32\0",
            component: BuiltinTypeId::Half,
            columns: 3,
            rows: 2,
        },
    ),
    (
        BuiltinTypeId::Half3x3,
        BuiltinTypeRecipe::Matrix {
            name: b"half3x3\0",
            abbrev: b"h33\0",
            component: BuiltinTypeId::Half,
            columns: 3,
            rows: 3,
        },
    ),
    (
        BuiltinTypeId::Half3x4,
        BuiltinTypeRecipe::Matrix {
            name: b"half3x4\0",
            abbrev: b"h34\0",
            component: BuiltinTypeId::Half,
            columns: 3,
            rows: 4,
        },
    ),
    (
        BuiltinTypeId::Half4x2,
        BuiltinTypeRecipe::Matrix {
            name: b"half4x2\0",
            abbrev: b"h42\0",
            component: BuiltinTypeId::Half,
            columns: 4,
            rows: 2,
        },
    ),
    (
        BuiltinTypeId::Half4x3,
        BuiltinTypeRecipe::Matrix {
            name: b"half4x3\0",
            abbrev: b"h43\0",
            component: BuiltinTypeId::Half,
            columns: 4,
            rows: 3,
        },
    ),
    (
        BuiltinTypeId::Half4x4,
        BuiltinTypeRecipe::Matrix {
            name: b"half4x4\0",
            abbrev: b"h44\0",
            component: BuiltinTypeId::Half,
            columns: 4,
            rows: 4,
        },
    ),
    (
        BuiltinTypeId::Vec2,
        BuiltinTypeRecipe::Alias {
            name: b"vec2\0",
            target: BuiltinTypeId::Float2,
        },
    ),
    (
        BuiltinTypeId::Vec3,
        BuiltinTypeRecipe::Alias {
            name: b"vec3\0",
            target: BuiltinTypeId::Float3,
        },
    ),
    (
        BuiltinTypeId::Vec4,
        BuiltinTypeRecipe::Alias {
            name: b"vec4\0",
            target: BuiltinTypeId::Float4,
        },
    ),
    (
        BuiltinTypeId::IVec2,
        BuiltinTypeRecipe::Alias {
            name: b"ivec2\0",
            target: BuiltinTypeId::Int2,
        },
    ),
    (
        BuiltinTypeId::IVec3,
        BuiltinTypeRecipe::Alias {
            name: b"ivec3\0",
            target: BuiltinTypeId::Int3,
        },
    ),
    (
        BuiltinTypeId::IVec4,
        BuiltinTypeRecipe::Alias {
            name: b"ivec4\0",
            target: BuiltinTypeId::Int4,
        },
    ),
    (
        BuiltinTypeId::UVec2,
        BuiltinTypeRecipe::Alias {
            name: b"uvec2\0",
            target: BuiltinTypeId::UInt2,
        },
    ),
    (
        BuiltinTypeId::UVec3,
        BuiltinTypeRecipe::Alias {
            name: b"uvec3\0",
            target: BuiltinTypeId::UInt3,
        },
    ),
    (
        BuiltinTypeId::UVec4,
        BuiltinTypeRecipe::Alias {
            name: b"uvec4\0",
            target: BuiltinTypeId::UInt4,
        },
    ),
    (
        BuiltinTypeId::BVec2,
        BuiltinTypeRecipe::Alias {
            name: b"bvec2\0",
            target: BuiltinTypeId::Bool2,
        },
    ),
    (
        BuiltinTypeId::BVec3,
        BuiltinTypeRecipe::Alias {
            name: b"bvec3\0",
            target: BuiltinTypeId::Bool3,
        },
    ),
    (
        BuiltinTypeId::BVec4,
        BuiltinTypeRecipe::Alias {
            name: b"bvec4\0",
            target: BuiltinTypeId::Bool4,
        },
    ),
    (
        BuiltinTypeId::Mat2,
        BuiltinTypeRecipe::Alias {
            name: b"mat2\0",
            target: BuiltinTypeId::Float2x2,
        },
    ),
    (
        BuiltinTypeId::Mat3,
        BuiltinTypeRecipe::Alias {
            name: b"mat3\0",
            target: BuiltinTypeId::Float3x3,
        },
    ),
    (
        BuiltinTypeId::Mat4,
        BuiltinTypeRecipe::Alias {
            name: b"mat4\0",
            target: BuiltinTypeId::Float4x4,
        },
    ),
    (
        BuiltinTypeId::Mat2x2,
        BuiltinTypeRecipe::Alias {
            name: b"mat2x2\0",
            target: BuiltinTypeId::Float2x2,
        },
    ),
    (
        BuiltinTypeId::Mat2x3,
        BuiltinTypeRecipe::Alias {
            name: b"mat2x3\0",
            target: BuiltinTypeId::Float2x3,
        },
    ),
    (
        BuiltinTypeId::Mat2x4,
        BuiltinTypeRecipe::Alias {
            name: b"mat2x4\0",
            target: BuiltinTypeId::Float2x4,
        },
    ),
    (
        BuiltinTypeId::Mat3x2,
        BuiltinTypeRecipe::Alias {
            name: b"mat3x2\0",
            target: BuiltinTypeId::Float3x2,
        },
    ),
    (
        BuiltinTypeId::Mat3x3,
        BuiltinTypeRecipe::Alias {
            name: b"mat3x3\0",
            target: BuiltinTypeId::Float3x3,
        },
    ),
    (
        BuiltinTypeId::Mat3x4,
        BuiltinTypeRecipe::Alias {
            name: b"mat3x4\0",
            target: BuiltinTypeId::Float3x4,
        },
    ),
    (
        BuiltinTypeId::Mat4x2,
        BuiltinTypeRecipe::Alias {
            name: b"mat4x2\0",
            target: BuiltinTypeId::Float4x2,
        },
    ),
    (
        BuiltinTypeId::Mat4x3,
        BuiltinTypeRecipe::Alias {
            name: b"mat4x3\0",
            target: BuiltinTypeId::Float4x3,
        },
    ),
    (
        BuiltinTypeId::Mat4x4,
        BuiltinTypeRecipe::Alias {
            name: b"mat4x4\0",
            target: BuiltinTypeId::Float4x4,
        },
    ),
    (
        BuiltinTypeId::Texture2DSample,
        BuiltinTypeRecipe::Texture {
            name: b"$texture2D_sample\0",
            spv_dim: SPV_DIM_2D,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::Sample,
        },
    ),
    (
        BuiltinTypeId::TextureExternalOES,
        BuiltinTypeRecipe::Texture {
            name: b"textureExternalOES\0",
            spv_dim: SPV_DIM_2D,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::Sample,
        },
    ),
    (
        BuiltinTypeId::Texture2DRect,
        BuiltinTypeRecipe::Texture {
            name: b"texture2DRect\0",
            spv_dim: SPV_DIM_RECT,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::Sample,
        },
    ),
    (
        BuiltinTypeId::Texture2D,
        BuiltinTypeRecipe::Texture {
            name: b"texture2D\0",
            spv_dim: SPV_DIM_2D,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::ReadWrite,
        },
    ),
    (
        BuiltinTypeId::ReadOnlyTexture2D,
        BuiltinTypeRecipe::Texture {
            name: b"readonlyTexture2D\0",
            spv_dim: SPV_DIM_2D,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::Read,
        },
    ),
    (
        BuiltinTypeId::WriteOnlyTexture2D,
        BuiltinTypeRecipe::Texture {
            name: b"writeonlyTexture2D\0",
            spv_dim: SPV_DIM_2D,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::Write,
        },
    ),
    (
        BuiltinTypeId::GenTexture2D,
        BuiltinTypeRecipe::Generic {
            name: b"$genTexture2D\0",
            types: &[
                BuiltinTypeId::ReadOnlyTexture2D,
                BuiltinTypeId::WriteOnlyTexture2D,
                BuiltinTypeId::Texture2D,
            ],
            slot_type: BuiltinTypeId::Texture2D,
        },
    ),
    (
        BuiltinTypeId::ReadableTexture2D,
        BuiltinTypeRecipe::Generic {
            name: b"$readableTexture2D\0",
            types: &[
                BuiltinTypeId::ReadOnlyTexture2D,
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Texture2D,
            ],
            slot_type: BuiltinTypeId::Texture2D,
        },
    ),
    (
        BuiltinTypeId::WritableTexture2D,
        BuiltinTypeRecipe::Generic {
            name: b"$writableTexture2D\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::WriteOnlyTexture2D,
                BuiltinTypeId::Texture2D,
            ],
            slot_type: BuiltinTypeId::Texture2D,
        },
    ),
    (
        BuiltinTypeId::Sampler2D,
        BuiltinTypeRecipe::Sampler {
            name: b"sampler2D\0",
            texture: BuiltinTypeId::Texture2DSample,
        },
    ),
    (
        BuiltinTypeId::SamplerExternalOES,
        BuiltinTypeRecipe::Sampler {
            name: b"samplerExternalOES\0",
            texture: BuiltinTypeId::TextureExternalOES,
        },
    ),
    (
        BuiltinTypeId::Sampler2DRect,
        BuiltinTypeRecipe::Sampler {
            name: b"sampler2DRect\0",
            texture: BuiltinTypeId::Texture2DRect,
        },
    ),
    (
        BuiltinTypeId::Sampler,
        BuiltinTypeRecipe::Special {
            name: b"sampler\0",
            abbrev: b"ss\0",
            type_kind: TypeKind::SeparateSampler,
        },
    ),
    (
        BuiltinTypeId::SubpassInput,
        BuiltinTypeRecipe::Texture {
            name: b"subpassInput\0",
            spv_dim: SPV_DIM_SUBPASS_DATA,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: false,
            access: TextureAccess::Read,
        },
    ),
    (
        BuiltinTypeId::SubpassInputMS,
        BuiltinTypeRecipe::Texture {
            name: b"subpassInputMS\0",
            spv_dim: SPV_DIM_SUBPASS_DATA,
            is_depth: false,
            is_arrayed: false,
            is_multisampled: true,
            access: TextureAccess::Read,
        },
    ),
    (
        BuiltinTypeId::GenType,
        BuiltinTypeRecipe::Generic {
            name: b"$genType\0",
            types: &[
                BuiltinTypeId::Float,
                BuiltinTypeId::Float2,
                BuiltinTypeId::Float3,
                BuiltinTypeId::Float4,
            ],
            slot_type: BuiltinTypeId::Float,
        },
    ),
    (
        BuiltinTypeId::GenHType,
        BuiltinTypeRecipe::Generic {
            name: b"$genHType\0",
            types: &[
                BuiltinTypeId::Half,
                BuiltinTypeId::Half2,
                BuiltinTypeId::Half3,
                BuiltinTypeId::Half4,
            ],
            slot_type: BuiltinTypeId::Half,
        },
    ),
    (
        BuiltinTypeId::GenIType,
        BuiltinTypeRecipe::Generic {
            name: b"$genIType\0",
            types: &[
                BuiltinTypeId::Int,
                BuiltinTypeId::Int2,
                BuiltinTypeId::Int3,
                BuiltinTypeId::Int4,
            ],
            slot_type: BuiltinTypeId::Int,
        },
    ),
    (
        BuiltinTypeId::GenUType,
        BuiltinTypeRecipe::Generic {
            name: b"$genUType\0",
            types: &[
                BuiltinTypeId::UInt,
                BuiltinTypeId::UInt2,
                BuiltinTypeId::UInt3,
                BuiltinTypeId::UInt4,
            ],
            slot_type: BuiltinTypeId::UInt,
        },
    ),
    (
        BuiltinTypeId::GenBType,
        BuiltinTypeRecipe::Generic {
            name: b"$genBType\0",
            types: &[
                BuiltinTypeId::Bool,
                BuiltinTypeId::Bool2,
                BuiltinTypeId::Bool3,
                BuiltinTypeId::Bool4,
            ],
            slot_type: BuiltinTypeId::Bool,
        },
    ),
    (
        BuiltinTypeId::Mat,
        BuiltinTypeRecipe::Generic {
            name: b"$mat\0",
            types: &[
                BuiltinTypeId::Float2x2,
                BuiltinTypeId::Float2x3,
                BuiltinTypeId::Float2x4,
                BuiltinTypeId::Float3x2,
                BuiltinTypeId::Float3x3,
                BuiltinTypeId::Float3x4,
                BuiltinTypeId::Float4x2,
                BuiltinTypeId::Float4x3,
                BuiltinTypeId::Float4x4,
            ],
            slot_type: BuiltinTypeId::Float,
        },
    ),
    (
        BuiltinTypeId::HMat,
        BuiltinTypeRecipe::Generic {
            name: b"$hmat\0",
            types: &[
                BuiltinTypeId::Half2x2,
                BuiltinTypeId::Half2x3,
                BuiltinTypeId::Half2x4,
                BuiltinTypeId::Half3x2,
                BuiltinTypeId::Half3x3,
                BuiltinTypeId::Half3x4,
                BuiltinTypeId::Half4x2,
                BuiltinTypeId::Half4x3,
                BuiltinTypeId::Half4x4,
            ],
            slot_type: BuiltinTypeId::Half,
        },
    ),
    (
        BuiltinTypeId::SquareMat,
        BuiltinTypeRecipe::Generic {
            name: b"$squareMat\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Float2x2,
                BuiltinTypeId::Float3x3,
                BuiltinTypeId::Float4x4,
            ],
            slot_type: BuiltinTypeId::Float,
        },
    ),
    (
        BuiltinTypeId::SquareHMat,
        BuiltinTypeRecipe::Generic {
            name: b"$squareHMat\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Half2x2,
                BuiltinTypeId::Half3x3,
                BuiltinTypeId::Half4x4,
            ],
            slot_type: BuiltinTypeId::Half,
        },
    ),
    (
        BuiltinTypeId::Vec,
        BuiltinTypeRecipe::Generic {
            name: b"$vec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Float2,
                BuiltinTypeId::Float3,
                BuiltinTypeId::Float4,
            ],
            slot_type: BuiltinTypeId::Float,
        },
    ),
    (
        BuiltinTypeId::HVec,
        BuiltinTypeRecipe::Generic {
            name: b"$hvec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Half2,
                BuiltinTypeId::Half3,
                BuiltinTypeId::Half4,
            ],
            slot_type: BuiltinTypeId::Half,
        },
    ),
    (
        BuiltinTypeId::IVec,
        BuiltinTypeRecipe::Generic {
            name: b"$ivec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Int2,
                BuiltinTypeId::Int3,
                BuiltinTypeId::Int4,
            ],
            slot_type: BuiltinTypeId::Int,
        },
    ),
    (
        BuiltinTypeId::UVec,
        BuiltinTypeRecipe::Generic {
            name: b"$uvec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::UInt2,
                BuiltinTypeId::UInt3,
                BuiltinTypeId::UInt4,
            ],
            slot_type: BuiltinTypeId::UInt,
        },
    ),
    (
        BuiltinTypeId::SVec,
        BuiltinTypeRecipe::Generic {
            name: b"$svec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Short2,
                BuiltinTypeId::Short3,
                BuiltinTypeId::Short4,
            ],
            slot_type: BuiltinTypeId::Short,
        },
    ),
    (
        BuiltinTypeId::USVec,
        BuiltinTypeRecipe::Generic {
            name: b"$usvec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::UShort2,
                BuiltinTypeId::UShort3,
                BuiltinTypeId::UShort4,
            ],
            slot_type: BuiltinTypeId::UShort,
        },
    ),
    (
        BuiltinTypeId::BVec,
        BuiltinTypeRecipe::Generic {
            name: b"$bvec\0",
            types: &[
                BuiltinTypeId::Invalid,
                BuiltinTypeId::Bool2,
                BuiltinTypeId::Bool3,
                BuiltinTypeId::Bool4,
            ],
            slot_type: BuiltinTypeId::Bool,
        },
    ),
    (
        BuiltinTypeId::SkCaps,
        BuiltinTypeRecipe::Special {
            name: b"$sk_Caps\0",
            abbrev: b"O\0",
            type_kind: TypeKind::Other,
        },
    ),
    (
        BuiltinTypeId::ColorFilter,
        BuiltinTypeRecipe::Special {
            name: b"colorFilter\0",
            abbrev: b"CF\0",
            type_kind: TypeKind::ColorFilter,
        },
    ),
    (
        BuiltinTypeId::Shader,
        BuiltinTypeRecipe::Special {
            name: b"shader\0",
            abbrev: b"SH\0",
            type_kind: TypeKind::Shader,
        },
    ),
    (
        BuiltinTypeId::Blender,
        BuiltinTypeRecipe::Special {
            name: b"blender\0",
            abbrev: b"B\0",
            type_kind: TypeKind::Blender,
        },
    ),
    (
        BuiltinTypeId::AtomicUInt,
        BuiltinTypeRecipe::Atomic {
            name: b"atomicUint\0",
            abbrev: b"au\0",
        },
    ),
    (
        BuiltinTypeId::AtomicUnderscoreUInt,
        BuiltinTypeRecipe::Alias {
            name: b"atomic_uint\0",
            target: BuiltinTypeId::AtomicUInt,
        },
    ),
];

/// Exact list matching `kRootTypes` in `src/sksl/SkSLModuleLoader.cpp`.
pub const ROOT_TYPES: &[BuiltinTypeId] = &[
    BuiltinTypeId::Void,
    BuiltinTypeId::Float,
    BuiltinTypeId::Float2,
    BuiltinTypeId::Float3,
    BuiltinTypeId::Float4,
    BuiltinTypeId::Half,
    BuiltinTypeId::Half2,
    BuiltinTypeId::Half3,
    BuiltinTypeId::Half4,
    BuiltinTypeId::Int,
    BuiltinTypeId::Int2,
    BuiltinTypeId::Int3,
    BuiltinTypeId::Int4,
    BuiltinTypeId::UInt,
    BuiltinTypeId::UInt2,
    BuiltinTypeId::UInt3,
    BuiltinTypeId::UInt4,
    BuiltinTypeId::Short,
    BuiltinTypeId::Short2,
    BuiltinTypeId::Short3,
    BuiltinTypeId::Short4,
    BuiltinTypeId::UShort,
    BuiltinTypeId::UShort2,
    BuiltinTypeId::UShort3,
    BuiltinTypeId::UShort4,
    BuiltinTypeId::Bool,
    BuiltinTypeId::Bool2,
    BuiltinTypeId::Bool3,
    BuiltinTypeId::Bool4,
    BuiltinTypeId::Float2x2,
    BuiltinTypeId::Float2x3,
    BuiltinTypeId::Float2x4,
    BuiltinTypeId::Float3x2,
    BuiltinTypeId::Float3x3,
    BuiltinTypeId::Float3x4,
    BuiltinTypeId::Float4x2,
    BuiltinTypeId::Float4x3,
    BuiltinTypeId::Float4x4,
    BuiltinTypeId::Half2x2,
    BuiltinTypeId::Half2x3,
    BuiltinTypeId::Half2x4,
    BuiltinTypeId::Half3x2,
    BuiltinTypeId::Half3x3,
    BuiltinTypeId::Half3x4,
    BuiltinTypeId::Half4x2,
    BuiltinTypeId::Half4x3,
    BuiltinTypeId::Half4x4,
    BuiltinTypeId::SquareMat,
    BuiltinTypeId::SquareHMat,
    BuiltinTypeId::Mat,
    BuiltinTypeId::HMat,
    BuiltinTypeId::GenType,
    BuiltinTypeId::GenIType,
    BuiltinTypeId::GenUType,
    BuiltinTypeId::GenHType,
    BuiltinTypeId::GenBType,
    BuiltinTypeId::IntLiteral,
    BuiltinTypeId::FloatLiteral,
    BuiltinTypeId::Vec,
    BuiltinTypeId::IVec,
    BuiltinTypeId::UVec,
    BuiltinTypeId::HVec,
    BuiltinTypeId::SVec,
    BuiltinTypeId::USVec,
    BuiltinTypeId::BVec,
    BuiltinTypeId::ColorFilter,
    BuiltinTypeId::Shader,
    BuiltinTypeId::Blender,
];

/// Exact list matching `kPrivateTypes` in `src/sksl/SkSLModuleLoader.cpp`.
pub const PRIVATE_TYPES: &[BuiltinTypeId] = &[
    BuiltinTypeId::Sampler2D,
    BuiltinTypeId::SamplerExternalOES,
    BuiltinTypeId::Sampler2DRect,
    BuiltinTypeId::SubpassInput,
    BuiltinTypeId::SubpassInputMS,
    BuiltinTypeId::Sampler,
    BuiltinTypeId::Texture2DSample,
    BuiltinTypeId::Texture2D,
    BuiltinTypeId::ReadOnlyTexture2D,
    BuiltinTypeId::WriteOnlyTexture2D,
    BuiltinTypeId::GenTexture2D,
    BuiltinTypeId::ReadableTexture2D,
    BuiltinTypeId::WritableTexture2D,
    BuiltinTypeId::AtomicUInt,
    BuiltinTypeId::AtomicUnderscoreUInt,
];

/// Exact list matching `ModuleLoader::addPublicTypeAliases` in `src/sksl/SkSLModuleLoader.cpp`.
pub const PUBLIC_TYPE_ALIASES: &[BuiltinTypeId] = &[
    BuiltinTypeId::Vec2,
    BuiltinTypeId::Vec3,
    BuiltinTypeId::Vec4,
    BuiltinTypeId::IVec2,
    BuiltinTypeId::IVec3,
    BuiltinTypeId::IVec4,
    BuiltinTypeId::UVec2,
    BuiltinTypeId::UVec3,
    BuiltinTypeId::UVec4,
    BuiltinTypeId::BVec2,
    BuiltinTypeId::BVec3,
    BuiltinTypeId::BVec4,
    BuiltinTypeId::Mat2,
    BuiltinTypeId::Mat3,
    BuiltinTypeId::Mat4,
    BuiltinTypeId::Mat2x2,
    BuiltinTypeId::Mat2x3,
    BuiltinTypeId::Mat2x4,
    BuiltinTypeId::Mat3x2,
    BuiltinTypeId::Mat3x3,
    BuiltinTypeId::Mat3x4,
    BuiltinTypeId::Mat4x2,
    BuiltinTypeId::Mat4x3,
    BuiltinTypeId::Mat4x4,
];
