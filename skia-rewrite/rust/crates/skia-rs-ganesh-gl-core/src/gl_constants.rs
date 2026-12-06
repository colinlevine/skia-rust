//! OpenGL / EGL enum constants, version packing helpers, and core Ganesh GL enums
//! matching `include/gpu/ganesh/gl/GrGLTypes.h`, `src/gpu/ganesh/gl/GrGLDefines.h`,
//! `src/gpu/ganesh/gl/GrGLUtil.h`, and `src/sksl/SkSLGLSL.h`.

// ============================================================================
// Version packing helpers (GrGLUtil.h)
// ============================================================================

pub type GrGLVersion = u32;
pub type GrGLSLVersion = u32;
pub type GrGLDriverVersion = u64;

#[inline]
pub const fn gl_ver(major: u32, minor: u32) -> GrGLVersion {
    (major << 16) | (minor & 0xFFFF)
}

#[inline]
pub const fn glsl_ver(major: u32, minor: u32) -> GrGLSLVersion {
    (major << 16) | (minor & 0xFFFF)
}

#[inline]
pub const fn gl_driver_ver(major: u64, minor: u64, point: u64) -> GrGLDriverVersion {
    (major << 32) | (minor << 16) | point
}

#[inline]
pub const fn gl_major_ver(version: GrGLVersion) -> u32 {
    version >> 16
}

#[inline]
pub const fn gl_minor_ver(version: GrGLVersion) -> u32 {
    version & 0xFFFF
}

pub const GR_GL_INVALID_VER: GrGLVersion = gl_ver(0, 0);
pub const GR_GLSL_INVALID_VER: GrGLSLVersion = glsl_ver(0, 0);
pub const GR_GL_DRIVER_UNKNOWN_VER: GrGLDriverVersion = gl_driver_ver(0, 0, 0);

// ============================================================================
// Core GL/EGL Constants (GrGLDefines.h)
// ============================================================================

pub const GR_GL_FALSE: u32 = 0;
pub const GR_GL_TRUE: u32 = 1;

// Errors
pub const GR_GL_NO_ERROR: u32 = 0;
pub const GR_GL_INVALID_ENUM: u32 = 0x0500;
pub const GR_GL_INVALID_VALUE: u32 = 0x0501;
pub const GR_GL_INVALID_OPERATION: u32 = 0x0502;
pub const GR_GL_OUT_OF_MEMORY: u32 = 0x0505;
pub const GR_GL_CONTEXT_LOST: u32 = 0x300E;

// String queries
pub const GR_GL_VENDOR: u32 = 0x1F00;
pub const GR_GL_RENDERER: u32 = 0x1F01;
pub const GR_GL_VERSION: u32 = 0x1F02;
pub const GR_GL_EXTENSIONS: u32 = 0x1F03;
pub const GR_GL_NUM_EXTENSIONS: u32 = 0x821D;
pub const GR_GL_SHADING_LANGUAGE_VERSION: u32 = 0x8B8C;
pub const GR_UNMASKED_VENDOR_WEBGL: u32 = 0x9245;
pub const GR_UNMASKED_RENDERER_WEBGL: u32 = 0x9246;

// EGL constants
pub const GR_EGL_EXTENSIONS: i32 = 0x3055;

// Texture targets
pub const GR_GL_TEXTURE_NONE: u32 = 0x0000;
pub const GR_GL_TEXTURE_2D: u32 = 0x0DE1;
pub const GR_GL_TEXTURE_RECTANGLE: u32 = 0x84F5;
pub const GR_GL_TEXTURE_EXTERNAL: u32 = 0x8D65;

// Texture filter / wrap defaults (GrGLTypesPriv.cpp)
pub const GR_GL_LINEAR: u32 = 0x2601;
pub const GR_GL_NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
pub const GR_GL_REPEAT: u32 = 0x2901;

// Stencil test functions (GrGLUtil.cpp)
pub const GR_GL_NEVER: u32 = 0x0200;
pub const GR_GL_LESS: u32 = 0x0201;
pub const GR_GL_EQUAL: u32 = 0x0202;
pub const GR_GL_LEQUAL: u32 = 0x0203;
pub const GR_GL_GREATER: u32 = 0x0204;
pub const GR_GL_NOTEQUAL: u32 = 0x0205;
pub const GR_GL_GEQUAL: u32 = 0x0206;
pub const GR_GL_ALWAYS: u32 = 0x0207;

// Pixel data types
pub const GR_GL_BYTE: u32 = 0x1400;
pub const GR_GL_UNSIGNED_BYTE: u32 = 0x1401;
pub const GR_GL_SHORT: u32 = 0x1402;
pub const GR_GL_UNSIGNED_SHORT: u32 = 0x1403;
pub const GR_GL_INT: u32 = 0x1404;
pub const GR_GL_UNSIGNED_INT: u32 = 0x1405;
pub const GR_GL_FLOAT: u32 = 0x1406;
pub const GR_GL_HALF_FLOAT: u32 = 0x140B;
pub const GR_GL_HALF_FLOAT_OES: u32 = 0x8D61;
pub const GR_GL_UNSIGNED_SHORT_4_4_4_4: u32 = 0x8033;
pub const GR_GL_UNSIGNED_SHORT_5_5_5_1: u32 = 0x8034;
pub const GR_GL_UNSIGNED_SHORT_5_6_5: u32 = 0x8363;
pub const GR_GL_UNSIGNED_INT_2_10_10_10_REV: u32 = 0x8368;

// Base internal / external formats
pub const GR_GL_RED: u32 = 0x1903;
pub const GR_GL_ALPHA: u32 = 0x1906;
pub const GR_GL_RGB: u32 = 0x1907;
pub const GR_GL_RGBA: u32 = 0x1908;
pub const GR_GL_LUMINANCE: u32 = 0x1909;
pub const GR_GL_LUMINANCE_ALPHA: u32 = 0x190A;
pub const GR_GL_BGRA: u32 = 0x80E1;
pub const GR_GL_RG: u32 = 0x8227;
pub const GR_GL_SRGB_ALPHA: u32 = 0x8C42;

// Sized internal formats
pub const GR_GL_ALPHA8: u32 = 0x803C;
pub const GR_GL_LUMINANCE8: u32 = 0x8040;
pub const GR_GL_LUMINANCE8_ALPHA8: u32 = 0x8045;
pub const GR_GL_RGB8: u32 = 0x8051;
pub const GR_GL_RGBA4: u32 = 0x8056;
pub const GR_GL_RGBA8: u32 = 0x8058;
pub const GR_GL_RGB10_A2: u32 = 0x8059;
pub const GR_GL_RGBA16: u32 = 0x805B;
pub const GR_GL_R8: u32 = 0x8229;
pub const GR_GL_R16: u32 = 0x822A;
pub const GR_GL_RG8: u32 = 0x822B;
pub const GR_GL_RG16: u32 = 0x822C;
pub const GR_GL_R16F: u32 = 0x822D;
pub const GR_GL_RG16F: u32 = 0x822F;
pub const GR_GL_RGBA32F: u32 = 0x8814;
pub const GR_GL_RGBA16F: u32 = 0x881A;
pub const GR_GL_LUMINANCE16F: u32 = 0x881E;
pub const GR_GL_DEPTH24_STENCIL8: u32 = 0x88F0;
pub const GR_GL_SRGB8_ALPHA8: u32 = 0x8C43;
pub const GR_GL_STENCIL_INDEX8: u32 = 0x8D48;
pub const GR_GL_STENCIL_INDEX16: u32 = 0x8D49;
pub const GR_GL_RGB565: u32 = 0x8D62;
pub const GR_GL_COMPRESSED_ETC1_RGB8: u32 = 0x8D64;
pub const GR_GL_COMPRESSED_RGB8_ETC2: u32 = 0x9274;
pub const GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT: u32 = 0x83F0;
pub const GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT: u32 = 0x83F1;
pub const GR_GL_BGRA8: u32 = 0x93A1;
pub const GR_GL_RGBX8: u32 = 0x96BA;

// Caps query enums
pub const GR_GL_CONTEXT_CORE_PROFILE_BIT: i32 = 0x0000_0001;
pub const GR_GL_CONTEXT_FLAG_PROTECTED_CONTENT_BIT_EXT: i32 = 0x0000_0010;
pub const GR_GL_HIGH_FLOAT: u32 = 0x8DF2;
pub const GR_GL_MEDIUM_FLOAT: u32 = 0x8DF1;
pub const GR_GL_FRAGMENT_SHADER: u32 = 0x8B30;
pub const GR_GL_VERTEX_SHADER: u32 = 0x8B31;
pub const GR_GL_MAX_TEXTURE_SIZE: u32 = 0x0D33;
pub const GR_GL_MAX_RENDERBUFFER_SIZE: u32 = 0x84E8;
pub const GR_GL_MAX_TEXTURE_MAX_ANISOTROPY: u32 = 0x84FF;
pub const GR_GL_NUM_PROGRAM_BINARY_FORMATS: u32 = 0x87FE;
pub const GR_GL_PROGRAM_BINARY_FORMATS: u32 = 0x87FF;
pub const GR_GL_MAX_VERTEX_ATTRIBS: u32 = 0x8869;
pub const GR_GL_MAX_TEXTURE_IMAGE_UNITS: u32 = 0x8872;
pub const GR_GL_MAX_FRAGMENT_UNIFORM_COMPONENTS: u32 = 0x8B49;
pub const GR_GL_MAX_FRAGMENT_UNIFORM_VECTORS: u32 = 0x8DFD;
pub const GR_GL_CONTEXT_FLAGS: u32 = 0x821E;
pub const GR_GL_CONTEXT_PROFILE_MASK: u32 = 0x9126;
pub const GR_GL_MAX_WINDOW_RECTANGLES: u32 = 0x8F14;
pub const GR_GL_CLIENT_ARRAYS_ANGLE: u32 = 0x93AA;
pub const GR_GL_RENDERBUFFER: u32 = 0x8D41;
pub const GR_GL_MAX_SAMPLES: u32 = 0x8D57;
pub const GR_GL_MAX_SAMPLES_IMG: u32 = 0x9135;
pub const GR_GL_NUM_SAMPLE_COUNTS: u32 = 0x9380;
pub const GR_GL_SAMPLES: u32 = 0x80A9;

// GrCaps / GrShaderCaps shared constants
pub const GR_CAPS_BLEND_EQUATION_BASIC: u32 = 0;
pub const GR_CAPS_BLEND_EQUATION_ADVANCED: u32 = 1;
pub const GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT: u32 = 2;

pub const GR_CAPS_MAP_NONE: u32 = 0x0;
pub const GR_CAPS_MAP_CAN_MAP: u32 = 0x1;
pub const GR_CAPS_MAP_SUBSET: u32 = 0x2;

pub const GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED: u32 = 0;
pub const GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC: u32 = 1;
pub const GR_SHADER_CAPS_ADV_BLEND_GENERAL_ENABLE: u32 = 2;

pub const GR_DST_SAMPLE_FLAG_NONE: u32 = 0;
pub const GR_DST_SAMPLE_FLAG_REQUIRES_TEXTURE_BARRIER: u32 = 1 << 0;

pub const GPU_STATS_FLAG_NONE: u32 = 0;
pub const GPU_STATS_FLAG_ELAPSED_TIME: u32 = 1 << 0;

// BlendEquation enum bit positions (src/gpu/Blend.h)
pub const BLEND_EQUATION_COLOR_DODGE_BIT: u32 = 1 << 7;
pub const BLEND_EQUATION_COLOR_BURN_BIT: u32 = 1 << 8;

// ============================================================================
// Core Ganesh GL Enums (exact discriminant parity with C++)
// ============================================================================

/// Matches `GrGLStandard` in `include/gpu/ganesh/gl/GrGLTypes.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrGLStandard {
    None = 0,
    Gl = 1,
    Gles = 2,
    WebGl = 3,
}

impl GrGLStandard {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Gl,
            2 => Self::Gles,
            3 => Self::WebGl,
            _ => Self::None,
        }
    }

    #[inline]
    pub const fn is_gl(self) -> bool {
        matches!(self, Self::Gl)
    }

    #[inline]
    pub const fn is_gles(self) -> bool {
        matches!(self, Self::Gles)
    }

    #[inline]
    pub const fn is_webgl(self) -> bool {
        matches!(self, Self::WebGl)
    }
}

/// Matches `GrGLFormat` in `include/gpu/ganesh/gl/GrGLTypes.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrGLFormat {
    Unknown = 0,
    Rgba8 = 1,
    R8 = 2,
    Alpha8 = 3,
    Luminance8 = 4,
    Luminance8Alpha8 = 5,
    Bgra8 = 6,
    Rgb565 = 7,
    Rgba16F = 8,
    R16F = 9,
    Rgb8 = 10,
    Rgbx8 = 11,
    Rg8 = 12,
    Rgb10A2 = 13,
    Rgba4 = 14,
    Srgb8Alpha8 = 15,
    CompressedEtc1Rgb8 = 16,
    CompressedRgb8Etc2 = 17,
    CompressedRgb8Bc1 = 18,
    CompressedRgba8Bc1 = 19,
    R16 = 20,
    Rg16 = 21,
    Rgba16 = 22,
    Rg16F = 23,
    Luminance16F = 24,
    // Depth/Stencil formats
    StencilIndex8 = 25,
    StencilIndex16 = 26,
    Depth24Stencil8 = 27,
}

/// Matches `kGrGLColorFormatCount = static_cast<int>(GrGLFormat::kLastColorFormat) + 1`.
pub const GR_GL_COLOR_FORMAT_COUNT: usize = 25;
pub const GR_GL_FORMAT_COUNT: usize = 28;

impl GrGLFormat {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Rgba8,
            2 => Self::R8,
            3 => Self::Alpha8,
            4 => Self::Luminance8,
            5 => Self::Luminance8Alpha8,
            6 => Self::Bgra8,
            7 => Self::Rgb565,
            8 => Self::Rgba16F,
            9 => Self::R16F,
            10 => Self::Rgb8,
            11 => Self::Rgbx8,
            12 => Self::Rg8,
            13 => Self::Rgb10A2,
            14 => Self::Rgba4,
            15 => Self::Srgb8Alpha8,
            16 => Self::CompressedEtc1Rgb8,
            17 => Self::CompressedRgb8Etc2,
            18 => Self::CompressedRgb8Bc1,
            19 => Self::CompressedRgba8Bc1,
            20 => Self::R16,
            21 => Self::Rg16,
            22 => Self::Rgba16,
            23 => Self::Rg16F,
            24 => Self::Luminance16F,
            25 => Self::StencilIndex8,
            26 => Self::StencilIndex16,
            27 => Self::Depth24Stencil8,
            _ => Self::Unknown,
        }
    }
}

/// Matches `GrGLVendor` in `src/gpu/ganesh/gl/GrGLUtil.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrGLVendor {
    Arm = 0,
    Google = 1,
    Imagination = 2,
    Intel = 3,
    Qualcomm = 4,
    Nvidia = 5,
    Ati = 6,
    Apple = 7,
    Other = 8,
}

impl GrGLVendor {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Arm,
            1 => Self::Google,
            2 => Self::Imagination,
            3 => Self::Intel,
            4 => Self::Qualcomm,
            5 => Self::Nvidia,
            6 => Self::Ati,
            7 => Self::Apple,
            _ => Self::Other,
        }
    }
}

/// Matches `GrGLRenderer` in `src/gpu/ganesh/gl/GrGLUtil.h` (order matters for `>=` checks!).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrGLRenderer {
    TegraPreK1 = 0,
    Tegra = 1,

    PowerVR54x = 2,
    PowerVRBSeries = 3,
    PowerVRRogue = 4,

    Adreno3xx = 5,
    Adreno430 = 6,
    Adreno4xxOther = 7,
    Adreno530 = 8,
    Adreno5xxOther = 9,
    Adreno615 = 10,
    Adreno620 = 11,
    Adreno621 = 12,
    Adreno630 = 13,
    Adreno640 = 14,
    Adreno6xxOther = 15,

    // Intel GPU families, ordered by generation
    IntelSandyBridge = 16,
    IntelIvyBridge = 17,
    IntelValleyView = 18,
    IntelHaswell = 19,
    IntelCherryView = 20,
    IntelBroadwell = 21,
    IntelApolloLake = 22,
    IntelSkyLake = 23,
    IntelGeminiLake = 24,
    IntelKabyLake = 25,
    IntelCoffeeLake = 26,
    IntelIceLake = 27,
    IntelRocketLake = 28,
    IntelTigerLake = 29,
    IntelAlderLake = 30,

    GalliumLlvm = 31,
    AndroidEmulator = 32,

    Mali4xx = 33,
    MaliG = 34,
    MaliT = 35,

    AmdRadeonHD7xxx = 36,
    AmdRadeonR9M3xx = 37,
    AmdRadeonR9M4xx = 38,
    AmdRadeonPro5xxx = 39,
    AmdRadeonProVegaxx = 40,

    Apple = 41,
    WebGl = 42,
    Other = 43,
}

impl GrGLRenderer {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::TegraPreK1,
            1 => Self::Tegra,
            2 => Self::PowerVR54x,
            3 => Self::PowerVRBSeries,
            4 => Self::PowerVRRogue,
            5 => Self::Adreno3xx,
            6 => Self::Adreno430,
            7 => Self::Adreno4xxOther,
            8 => Self::Adreno530,
            9 => Self::Adreno5xxOther,
            10 => Self::Adreno615,
            11 => Self::Adreno620,
            12 => Self::Adreno621,
            13 => Self::Adreno630,
            14 => Self::Adreno640,
            15 => Self::Adreno6xxOther,
            16 => Self::IntelSandyBridge,
            17 => Self::IntelIvyBridge,
            18 => Self::IntelValleyView,
            19 => Self::IntelHaswell,
            20 => Self::IntelCherryView,
            21 => Self::IntelBroadwell,
            22 => Self::IntelApolloLake,
            23 => Self::IntelSkyLake,
            24 => Self::IntelGeminiLake,
            25 => Self::IntelKabyLake,
            26 => Self::IntelCoffeeLake,
            27 => Self::IntelIceLake,
            28 => Self::IntelRocketLake,
            29 => Self::IntelTigerLake,
            30 => Self::IntelAlderLake,
            31 => Self::GalliumLlvm,
            32 => Self::AndroidEmulator,
            33 => Self::Mali4xx,
            34 => Self::MaliG,
            35 => Self::MaliT,
            36 => Self::AmdRadeonHD7xxx,
            37 => Self::AmdRadeonR9M3xx,
            38 => Self::AmdRadeonR9M4xx,
            39 => Self::AmdRadeonPro5xxx,
            40 => Self::AmdRadeonProVegaxx,
            41 => Self::Apple,
            42 => Self::WebGl,
            _ => Self::Other,
        }
    }
}

/// Matches `GrGLDriver` in `src/gpu/ganesh/gl/GrGLUtil.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrGLDriver {
    Mesa = 0,
    Nvidia = 1,
    Intel = 2,
    Qualcomm = 3,
    Freedreno = 4,
    AndroidEmulator = 5,
    Imagination = 6,
    Arm = 7,
    Apple = 8,
    Unknown = 9,
}

impl GrGLDriver {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Mesa,
            1 => Self::Nvidia,
            2 => Self::Intel,
            3 => Self::Qualcomm,
            4 => Self::Freedreno,
            5 => Self::AndroidEmulator,
            6 => Self::Imagination,
            7 => Self::Arm,
            8 => Self::Apple,
            _ => Self::Unknown,
        }
    }
}

/// Matches `GrGLANGLEBackend` in `src/gpu/ganesh/gl/GrGLUtil.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrGLAngleBackend {
    Unknown = 0,
    D3D9 = 1,
    D3D11 = 2,
    Metal = 3,
    OpenGL = 4,
    Vulkan = 5,
}

impl GrGLAngleBackend {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::D3D9,
            2 => Self::D3D11,
            3 => Self::Metal,
            4 => Self::OpenGL,
            5 => Self::Vulkan,
            _ => Self::Unknown,
        }
    }

    #[inline]
    pub const fn is_d3d(self) -> bool {
        matches!(self, Self::D3D9 | Self::D3D11)
    }

    #[inline]
    pub const fn is_metal(self) -> bool {
        matches!(self, Self::Metal)
    }
}

/// Matches `SkSL::GLSLGeneration` in `src/sksl/SkSLGLSL.h`.
/// Note: `k100es == k110` (0) and `k300es == k330` (4).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GlslGeneration {
    G110 = 0,   // also 100es
    G130 = 1,
    G140 = 2,
    G150 = 3,
    G330 = 4,   // also 300es
    G400 = 5,
    G420 = 6,
    G310Es = 7,
    G320Es = 8,
}

impl GlslGeneration {
    pub const G100ES: Self = Self::G110;
    pub const G300ES: Self = Self::G330;

    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::G110,
            1 => Self::G130,
            2 => Self::G140,
            3 => Self::G150,
            4 => Self::G330,
            5 => Self::G400,
            6 => Self::G420,
            7 => Self::G310Es,
            8 => Self::G320Es,
            _ => Self::G110,
        }
    }
}
