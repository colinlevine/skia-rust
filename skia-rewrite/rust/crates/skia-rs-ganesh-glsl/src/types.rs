//! Core Ganesh GLSL/SPIR-V/Processor enums and primitive data structures matching Skia C++.

/// Exact mirror of `enum class SkSLType : char` in `src/core/SkSLTypeShared.h` (41 variants).
#[repr(u8)]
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

impl SkSLType {
    pub const COUNT: usize = 41;

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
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

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Void => "void",
            Self::Bool => "bool",
            Self::Bool2 => "bool2",
            Self::Bool3 => "bool3",
            Self::Bool4 => "bool4",
            Self::Short => "short",
            Self::Short2 => "short2",
            Self::Short3 => "short3",
            Self::Short4 => "short4",
            Self::UShort => "ushort",
            Self::UShort2 => "ushort2",
            Self::UShort3 => "ushort3",
            Self::UShort4 => "ushort4",
            Self::Float => "float",
            Self::Float2 => "float2",
            Self::Float3 => "float3",
            Self::Float4 => "float4",
            Self::Float2x2 => "float2x2",
            Self::Float3x3 => "float3x3",
            Self::Float4x4 => "float4x4",
            Self::Half => "half",
            Self::Half2 => "half2",
            Self::Half3 => "half3",
            Self::Half4 => "half4",
            Self::Half2x2 => "half2x2",
            Self::Half3x3 => "half3x3",
            Self::Half4x4 => "half4x4",
            Self::Int => "int",
            Self::Int2 => "int2",
            Self::Int3 => "int3",
            Self::Int4 => "int4",
            Self::UInt => "uint",
            Self::UInt2 => "uint2",
            Self::UInt3 => "uint3",
            Self::UInt4 => "uint4",
            Self::Texture2DSampler => "sampler2D",
            Self::TextureExternalSampler => "samplerExternalOES",
            Self::Texture2DRectSampler => "sampler2DRect",
            Self::Texture2D => "texture2D",
            Self::Sampler => "sampler",
            Self::Input => "subpassInput",
        }
    }

    #[inline]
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

    #[inline]
    pub const fn is_half_float_type(self) -> bool {
        matches!(
            self,
            Self::Half
                | Self::Half2
                | Self::Half3
                | Self::Half4
                | Self::Half2x2
                | Self::Half3x3
                | Self::Half4x4
        )
    }

    #[inline]
    pub const fn is_short_int_type(self) -> bool {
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
        )
    }

    #[inline]
    pub const fn vec_length(self) -> i32 {
        match self {
            Self::Float | Self::Half | Self::Bool | Self::Short | Self::UShort | Self::Int | Self::UInt => 1,
            Self::Float2 | Self::Half2 | Self::Bool2 | Self::Short2 | Self::UShort2 | Self::Int2 | Self::UInt2 => 2,
            Self::Float3 | Self::Half3 | Self::Bool3 | Self::Short3 | Self::UShort3 | Self::Int3 | Self::UInt3 => 3,
            Self::Float4 | Self::Half4 | Self::Bool4 | Self::Short4 | Self::UShort4 | Self::Int4 | Self::UInt4 => 4,
            _ => -1,
        }
    }

    #[inline]
    pub const fn combined_sampler_for_texture_type(tex_type: TextureType) -> Self {
        match tex_type {
            TextureType::K2D => Self::Texture2DSampler,
            TextureType::KRectangle => Self::Texture2DRectSampler,
            TextureType::KExternal => Self::TextureExternalSampler,
            TextureType::KNone => Self::Void,
        }
    }
}

/// Bitflags matching `enum GrShaderFlags`.
pub mod shader_flags {
    pub const NONE: u32 = 0;
    pub const VERTEX: u32 = 1 << 0;
    pub const FRAGMENT: u32 = 1 << 1;
}

/// Matches `enum GrShaderType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShaderType {
    Vertex = 0,
    Fragment = 1,
}

impl ShaderType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Vertex),
            1 => Some(Self::Fragment),
            _ => None,
        }
    }
}

/// Exact mirror of `enum class GrTextureType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureType {
    KNone = 0,
    K2D = 1,
    KRectangle = 2,
    KExternal = 3,
}

impl TextureType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::KNone),
            1 => Some(Self::K2D),
            2 => Some(Self::KRectangle),
            3 => Some(Self::KExternal),
            _ => None,
        }
    }

    #[inline]
    pub const fn has_restricted_sampling(self) -> bool {
        matches!(self, Self::KRectangle | Self::KExternal)
    }
}

/// Exact mirror of `enum GrSurfaceOrigin : int`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceOrigin {
    TopLeft = 0,
    BottomLeft = 1,
}

impl SurfaceOrigin {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::TopLeft),
            1 => Some(Self::BottomLeft),
            _ => None,
        }
    }
}

/// Exact mirror of `enum class GrClipEdgeType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClipEdgeType {
    FillBW = 0,
    FillAA = 1,
    InverseFillBW = 2,
    InverseFillAA = 3,
}

impl ClipEdgeType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::FillBW),
            1 => Some(Self::FillAA),
            2 => Some(Self::InverseFillBW),
            3 => Some(Self::InverseFillAA),
            _ => None,
        }
    }

    #[inline]
    pub const fn is_aa(self) -> bool {
        matches!(self, Self::FillAA | Self::InverseFillAA)
    }

    #[inline]
    pub const fn is_inverse_fill(self) -> bool {
        matches!(self, Self::InverseFillBW | Self::InverseFillAA)
    }
}

/// Exact mirror of `SkSL::SampleUsage::Kind`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SampleUsageKind {
    None = 0,
    PassThrough = 1,
    UniformMatrix = 2,
    FragCoord = 3,
    Explicit = 4,
}

impl SampleUsageKind {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::PassThrough),
            2 => Some(Self::UniformMatrix),
            3 => Some(Self::FragCoord),
            4 => Some(Self::Explicit),
            _ => None,
        }
    }
}

/// Exact mirror of `SkRuntimeEffect::Uniform::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeUniformType {
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Float2x2 = 4,
    Float3x3 = 5,
    Float4x4 = 6,
    Int = 7,
    Int2 = 8,
    Int3 = 9,
    Int4 = 10,
}

impl RuntimeUniformType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::Float2x2),
            5 => Some(Self::Float3x3),
            6 => Some(Self::Float4x4),
            7 => Some(Self::Int),
            8 => Some(Self::Int2),
            9 => Some(Self::Int3),
            10 => Some(Self::Int4),
            _ => None,
        }
    }
}

/// Premultiplied RGBA4f color matching `SkPMColor4f`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PMColor4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl PMColor4f {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    pub const ILLEGAL: Self = Self {
        r: f32::NEG_INFINITY,
        g: f32::NEG_INFINITY,
        b: f32::NEG_INFINITY,
        a: f32::NEG_INFINITY,
    };

    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub fn is_opaque(self) -> bool {
        self.a == 1.0
    }

    #[inline]
    pub const fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sksl_type_roundtrip_and_props() {
        for i in 0..SkSLType::COUNT as u8 {
            let t = SkSLType::from_u8(i).expect("valid SkSLType");
            assert_eq!(t as u8, i);
            assert!(!t.as_str().is_empty());
        }
        assert!(SkSLType::from_u8(41).is_none());
        assert!(SkSLType::Float3.is_float_type());
        assert!(SkSLType::Half4x4.is_float_type());
        assert!(!SkSLType::Int4.is_float_type());
        assert_eq!(SkSLType::Float3.vec_length(), 3);
        assert_eq!(SkSLType::Float3x3.vec_length(), -1);
    }

    #[test]
    fn clip_edge_and_texture_props() {
        assert!(!ClipEdgeType::FillBW.is_aa());
        assert!(ClipEdgeType::FillAA.is_aa());
        assert!(ClipEdgeType::InverseFillBW.is_inverse_fill());
        assert!(ClipEdgeType::InverseFillAA.is_aa());
        assert!(ClipEdgeType::InverseFillAA.is_inverse_fill());

        assert!(!TextureType::K2D.has_restricted_sampling());
        assert!(TextureType::KRectangle.has_restricted_sampling());
        assert!(TextureType::KExternal.has_restricted_sampling());
    }
}
