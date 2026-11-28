//! Safe Rust implementation of `SkSLType` metadata (`src/core/SkSLTypeShared.h` &
//! `src/core/SkSLTypeShared.cpp`).

/// Discriminants matching `enum class SkSLType : char` in `src/core/SkSLTypeShared.h`.
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SkSLType {
    Void = 0,
    Bool = 1,
    Bool2 = 2,
    Bool3 = 3,
    Bool4 = 4,
    Short = 5,
    Short2 = 6,
    Short3 = 7,
    Short4 = 8,
    UShort = 9,
    UShort2 = 10,
    UShort3 = 11,
    UShort4 = 12,
    Float = 13,
    Float2 = 14,
    Float3 = 15,
    Float4 = 16,
    Float2x2 = 17,
    Float3x3 = 18,
    Float4x4 = 19,
    Half = 20,
    Half2 = 21,
    Half3 = 22,
    Half4 = 23,
    Half2x2 = 24,
    Half3x3 = 25,
    Half4x4 = 26,
    Int = 27,
    Int2 = 28,
    Int3 = 29,
    Int4 = 30,
    UInt = 31,
    UInt2 = 32,
    UInt3 = 33,
    UInt4 = 34,
    Texture2DSampler = 35,
    TextureExternalSampler = 36,
    Texture2DRectSampler = 37,
    Texture2D = 38,
    Sampler = 39,
    Input = 40,
}

pub const SKSL_TYPE_COUNT: usize = 41;

impl SkSLType {
    pub const fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Void),
            1 => Some(Self::Bool),
            2 => Some(Self::Bool2),
            3 => Some(Self::Bool3),
            4 => Some(Self::Bool4),
            5 => Some(Self::Short),
            6 => Some(Self::Short2),
            7 => Some(Self::Short3),
            8 => Some(Self::Short4),
            9 => Some(Self::UShort),
            10 => Some(Self::UShort2),
            11 => Some(Self::UShort3),
            12 => Some(Self::UShort4),
            13 => Some(Self::Float),
            14 => Some(Self::Float2),
            15 => Some(Self::Float3),
            16 => Some(Self::Float4),
            17 => Some(Self::Float2x2),
            18 => Some(Self::Float3x3),
            19 => Some(Self::Float4x4),
            20 => Some(Self::Half),
            21 => Some(Self::Half2),
            22 => Some(Self::Half3),
            23 => Some(Self::Half4),
            24 => Some(Self::Half2x2),
            25 => Some(Self::Half3x3),
            26 => Some(Self::Half4x4),
            27 => Some(Self::Int),
            28 => Some(Self::Int2),
            29 => Some(Self::Int3),
            30 => Some(Self::Int4),
            31 => Some(Self::UInt),
            32 => Some(Self::UInt2),
            33 => Some(Self::UInt3),
            34 => Some(Self::UInt4),
            35 => Some(Self::Texture2DSampler),
            36 => Some(Self::TextureExternalSampler),
            37 => Some(Self::Texture2DRectSampler),
            38 => Some(Self::Texture2D),
            39 => Some(Self::Sampler),
            40 => Some(Self::Input),
            _ => None,
        }
    }

    /// Null-terminated SkSL type name matching `SkSLTypeString`.
    pub const fn type_string_cstr(self) -> &'static [u8] {
        match self {
            Self::Void => b"void\0",
            Self::Bool => b"bool\0",
            Self::Bool2 => b"bool2\0",
            Self::Bool3 => b"bool3\0",
            Self::Bool4 => b"bool4\0",
            Self::Short => b"short\0",
            Self::Short2 => b"short2\0",
            Self::Short3 => b"short3\0",
            Self::Short4 => b"short4\0",
            Self::UShort => b"ushort\0",
            Self::UShort2 => b"ushort2\0",
            Self::UShort3 => b"ushort3\0",
            Self::UShort4 => b"ushort4\0",
            Self::Float => b"float\0",
            Self::Float2 => b"float2\0",
            Self::Float3 => b"float3\0",
            Self::Float4 => b"float4\0",
            Self::Float2x2 => b"float2x2\0",
            Self::Float3x3 => b"float3x3\0",
            Self::Float4x4 => b"float4x4\0",
            Self::Half => b"half\0",
            Self::Half2 => b"half2\0",
            Self::Half3 => b"half3\0",
            Self::Half4 => b"half4\0",
            Self::Half2x2 => b"half2x2\0",
            Self::Half3x3 => b"half3x3\0",
            Self::Half4x4 => b"half4x4\0",
            Self::Int => b"int\0",
            Self::Int2 => b"int2\0",
            Self::Int3 => b"int3\0",
            Self::Int4 => b"int4\0",
            Self::UInt => b"uint\0",
            Self::UInt2 => b"uint2\0",
            Self::UInt3 => b"uint3\0",
            Self::UInt4 => b"uint4\0",
            Self::Texture2DSampler => b"sampler2D\0",
            Self::TextureExternalSampler => b"samplerExternalOES\0",
            Self::Texture2DRectSampler => b"sampler2DRect\0",
            Self::Texture2D => b"texture2D\0",
            Self::Sampler => b"sampler\0",
            Self::Input => b"subpassInput\0",
        }
    }

    pub fn type_string(self) -> &'static str {
        let bytes = self.type_string_cstr();
        core::str::from_utf8(&bytes[..bytes.len() - 1]).unwrap()
    }

    pub const fn is_float_type(self) -> bool {
        matches!(
            self,
            Self::Float
                | Self::Float2
                | Self::Float3
                | Self::Float4
                | Self::Float2x2
                | Self::Float3x3
                | Self::Float4x4
                | Self::Half
                | Self::Half2
                | Self::Half3
                | Self::Half4
                | Self::Half2x2
                | Self::Half3x3
                | Self::Half4x4
        )
    }

    pub const fn is_integral_type(self) -> bool {
        matches!(
            self,
            Self::Short
                | Self::Short2
                | Self::Short3
                | Self::Short4
                | Self::UShort
                | Self::UShort2
                | Self::UShort3
                | Self::UShort4
                | Self::Int
                | Self::Int2
                | Self::Int3
                | Self::Int4
                | Self::UInt
                | Self::UInt2
                | Self::UInt3
                | Self::UInt4
        )
    }

    pub const fn is_signed_type(self) -> bool {
        matches!(
            self,
            Self::Short
                | Self::Short2
                | Self::Short3
                | Self::Short4
                | Self::Int
                | Self::Int2
                | Self::Int3
                | Self::Int4
        )
    }

    pub const fn is_unsigned_type(self) -> bool {
        matches!(
            self,
            Self::UShort
                | Self::UShort2
                | Self::UShort3
                | Self::UShort4
                | Self::UInt
                | Self::UInt2
                | Self::UInt3
                | Self::UInt4
        )
    }

    pub const fn vec_length(self) -> i32 {
        match self {
            Self::Float
            | Self::Half
            | Self::Bool
            | Self::Short
            | Self::UShort
            | Self::Int
            | Self::UInt => 1,

            Self::Float2
            | Self::Half2
            | Self::Bool2
            | Self::Short2
            | Self::UShort2
            | Self::Int2
            | Self::UInt2 => 2,

            Self::Float3
            | Self::Half3
            | Self::Bool3
            | Self::Short3
            | Self::UShort3
            | Self::Int3
            | Self::UInt3 => 3,

            Self::Float4
            | Self::Half4
            | Self::Bool4
            | Self::Short4
            | Self::UShort4
            | Self::Int4
            | Self::UInt4 => 4,

            Self::Float2x2
            | Self::Float3x3
            | Self::Float4x4
            | Self::Half2x2
            | Self::Half3x3
            | Self::Half4x4
            | Self::Void
            | Self::Texture2DSampler
            | Self::TextureExternalSampler
            | Self::Texture2DRectSampler
            | Self::Texture2D
            | Self::Sampler
            | Self::Input => -1,
        }
    }

    pub const fn can_be_uniform_value(self) -> bool {
        matches!(
            self,
            Self::Float
                | Self::Float2
                | Self::Float3
                | Self::Float4
                | Self::Float2x2
                | Self::Float3x3
                | Self::Float4x4
                | Self::Half
                | Self::Half2
                | Self::Half3
                | Self::Half4
                | Self::Half2x2
                | Self::Half3x3
                | Self::Half4x4
                | Self::Int
                | Self::Int2
                | Self::Int3
                | Self::Int4
                | Self::UInt
                | Self::UInt2
                | Self::UInt3
                | Self::UInt4
        )
    }

    /// Exact port of `SkSLTypeIsFullPrecisionNumericType`.
    pub const fn is_full_precision_numeric_type(self) -> bool {
        matches!(
            self,
            Self::Int
                | Self::Int2
                | Self::Int3
                | Self::Int4
                | Self::UInt
                | Self::UInt2
                | Self::UInt3
                | Self::UInt4
                | Self::Float
                | Self::Float2
                | Self::Float3
                | Self::Float4
                | Self::Float2x2
                | Self::Float3x3
                | Self::Float4x4
        )
    }

    /// Exact port of `SkSLTypeMatrixSize`.
    pub const fn matrix_size(self) -> i32 {
        match self {
            Self::Float2x2 | Self::Half2x2 => 2,
            Self::Float3x3 | Self::Half3x3 => 3,
            Self::Float4x4 | Self::Half4x4 => 4,
            _ => -1,
        }
    }

    /// Exact port of `SkSLTypeIsCombinedSamplerType`.
    pub const fn is_combined_sampler_type(self) -> bool {
        matches!(
            self,
            Self::Texture2DRectSampler | Self::Texture2DSampler | Self::TextureExternalSampler
        )
    }
}
