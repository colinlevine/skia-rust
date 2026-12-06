//! Exact OpenGL/GLES constants, Ganesh GL enum reprs, and conversion helpers matching
//! `src/gpu/ganesh/gl/GrGLDefines.h`, `GrGLTypes.h`, `GrGLCaps.h`, and `GrTypesPriv.h`.

use skia_rs_gpu_shared::blend::{BlendCoeff, BlendEquation};

// ============================================================================
// OpenGL / GLES Enum Constants (exact match to GrGLDefines.h)
// ============================================================================

pub const GR_GL_NO_ERROR: u32 = 0x0000;
pub const GR_GL_OUT_OF_MEMORY: u32 = 0x0505;

pub const GR_GL_FALSE: u32 = 0;
pub const GR_GL_TRUE: u32 = 1;
pub const GR_GL_NONE: u32 = 0;
pub const GR_GL_ZERO: u32 = 0;
pub const GR_GL_ONE: u32 = 1;

// Primitives
pub const GR_GL_POINTS: u32 = 0x0000;
pub const GR_GL_LINES: u32 = 0x0001;
pub const GR_GL_LINE_STRIP: u32 = 0x0003;
pub const GR_GL_TRIANGLES: u32 = 0x0004;
pub const GR_GL_TRIANGLE_STRIP: u32 = 0x0005;

// Blend equations
pub const GR_GL_FUNC_ADD: u32 = 0x8006;
pub const GR_GL_FUNC_SUBTRACT: u32 = 0x800A;
pub const GR_GL_FUNC_REVERSE_SUBTRACT: u32 = 0x800B;
pub const GR_GL_MULTIPLY: u32 = 0x9294;
pub const GR_GL_SCREEN: u32 = 0x9295;
pub const GR_GL_OVERLAY: u32 = 0x9296;
pub const GR_GL_DARKEN: u32 = 0x9297;
pub const GR_GL_LIGHTEN: u32 = 0x9298;
pub const GR_GL_COLORDODGE: u32 = 0x9299;
pub const GR_GL_COLORBURN: u32 = 0x929A;
pub const GR_GL_HARDLIGHT: u32 = 0x929B;
pub const GR_GL_SOFTLIGHT: u32 = 0x929C;
pub const GR_GL_DIFFERENCE: u32 = 0x929E;
pub const GR_GL_EXCLUSION: u32 = 0x92A0;
pub const GR_GL_HSL_HUE: u32 = 0x92AD;
pub const GR_GL_HSL_SATURATION: u32 = 0x92AE;
pub const GR_GL_HSL_COLOR: u32 = 0x92AF;
pub const GR_GL_HSL_LUMINOSITY: u32 = 0x92B0;

// Blend factors
pub const GR_GL_SRC_COLOR: u32 = 0x0300;
pub const GR_GL_ONE_MINUS_SRC_COLOR: u32 = 0x0301;
pub const GR_GL_SRC_ALPHA: u32 = 0x0302;
pub const GR_GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
pub const GR_GL_DST_ALPHA: u32 = 0x0304;
pub const GR_GL_ONE_MINUS_DST_ALPHA: u32 = 0x0305;
pub const GR_GL_DST_COLOR: u32 = 0x0306;
pub const GR_GL_ONE_MINUS_DST_COLOR: u32 = 0x0307;
pub const GR_GL_CONSTANT_COLOR: u32 = 0x8001;
pub const GR_GL_ONE_MINUS_CONSTANT_COLOR: u32 = 0x8002;
pub const GR_GL_SRC1_COLOR: u32 = 0x88F9;
pub const GR_GL_ONE_MINUS_SRC1_COLOR: u32 = 0x88FA;
pub const GR_GL_SRC1_ALPHA: u32 = 0x8589;
pub const GR_GL_ONE_MINUS_SRC1_ALPHA: u32 = 0x88FB;

// Buffer targets
pub const GR_GL_ARRAY_BUFFER: u32 = 0x8892;
pub const GR_GL_ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
pub const GR_GL_DRAW_INDIRECT_BUFFER: u32 = 0x8F3F;
pub const GR_GL_PIXEL_PACK_BUFFER: u32 = 0x88EB;
pub const GR_GL_PIXEL_UNPACK_BUFFER: u32 = 0x88EC;
pub const GR_GL_PIXEL_UNPACK_TRANSFER_BUFFER_CHROMIUM: u32 = 0x78EC;
pub const GR_GL_PIXEL_PACK_TRANSFER_BUFFER_CHROMIUM: u32 = 0x78ED;

// Buffer usage / map access
pub const GR_GL_STREAM_DRAW: u32 = 0x88E0;
pub const GR_GL_STREAM_READ: u32 = 0x88E1;
pub const GR_GL_STATIC_DRAW: u32 = 0x88E4;
pub const GR_GL_STATIC_READ: u32 = 0x88E5;
pub const GR_GL_DYNAMIC_DRAW: u32 = 0x88E8;
pub const GR_GL_DYNAMIC_READ: u32 = 0x88E9;
pub const GR_GL_READ_ONLY: u32 = 0x88B8;
pub const GR_GL_WRITE_ONLY: u32 = 0x88B9;
pub const GR_GL_MAP_READ_BIT: u32 = 0x0001;
pub const GR_GL_MAP_WRITE_BIT: u32 = 0x0002;
pub const GR_GL_MAP_INVALIDATE_BUFFER_BIT: u32 = 0x0008;

// Data types
pub const GR_GL_BYTE: u16 = 0x1400;
pub const GR_GL_UNSIGNED_BYTE: u16 = 0x1401;
pub const GR_GL_SHORT: u16 = 0x1402;
pub const GR_GL_UNSIGNED_SHORT: u16 = 0x1403;
pub const GR_GL_INT: u16 = 0x1404;
pub const GR_GL_UNSIGNED_INT: u16 = 0x1405;
pub const GR_GL_FLOAT: u16 = 0x1406;
pub const GR_GL_HALF_FLOAT: u16 = 0x140B;

// Textures & Samplers
pub const GR_GL_TEXTURE_NONE: u32 = 0x0000;
pub const GR_GL_TEXTURE_2D: u32 = 0x0DE1;
pub const GR_GL_TEXTURE_RECTANGLE: u32 = 0x84F5;
pub const GR_GL_TEXTURE_EXTERNAL: u32 = 0x8D65;
pub const GR_GL_TEXTURE0: u32 = 0x84C0;
pub const GR_GL_NEAREST: u32 = 0x2600;
pub const GR_GL_LINEAR: u32 = 0x2601;
pub const GR_GL_NEAREST_MIPMAP_NEAREST: u32 = 0x2700;
pub const GR_GL_LINEAR_MIPMAP_NEAREST: u32 = 0x2701;
pub const GR_GL_NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
pub const GR_GL_LINEAR_MIPMAP_LINEAR: u32 = 0x2703;
pub const GR_GL_CLAMP_TO_EDGE: u32 = 0x812F;
pub const GR_GL_REPEAT: u32 = 0x2901;
pub const GR_GL_MIRRORED_REPEAT: u32 = 0x8370;
pub const GR_GL_CLAMP_TO_BORDER: u32 = 0x812D;
pub const GR_GL_RED: u32 = 0x1903;
pub const GR_GL_GREEN: u32 = 0x1904;
pub const GR_GL_BLUE: u32 = 0x1905;
pub const GR_GL_ALPHA: u32 = 0x1906;

// Framebuffers / Renderbuffers / Buffers / Cleared bits
pub const GR_GL_FRAMEBUFFER: u32 = 0x8D40;
pub const GR_GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
pub const GR_GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
pub const GR_GL_RENDERBUFFER: u32 = 0x8D41;
pub const GR_GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
pub const GR_GL_DEPTH_ATTACHMENT: u32 = 0x8D00;
pub const GR_GL_STENCIL_ATTACHMENT: u32 = 0x8D20;
pub const GR_GL_COLOR: u32 = 0x1800;
pub const GR_GL_STENCIL: u32 = 0x1802;
pub const GR_GL_COLOR_BUFFER_BIT: u32 = 0x0000_4000;
pub const GR_GL_STENCIL_BUFFER_BIT: u32 = 0x0000_0400;
pub const GR_GL_COLOR_BUFFER_BIT0: u32 = 0x0000_0001;
pub const GR_GL_RGBA4: u32 = 0x8056;
pub const GR_GL_RGBA8: u32 = 0x8058;
pub const GR_GL_BGRA8: u32 = 0x93A1;

// Stencil ops & Faces
pub const GR_GL_KEEP: u32 = 0x1E00;
pub const GR_GL_REPLACE: u32 = 0x1E01;
pub const GR_GL_INCR: u32 = 0x1E02;
pub const GR_GL_DECR: u32 = 0x1E03;
pub const GR_GL_INVERT: u32 = 0x150A;
pub const GR_GL_INCR_WRAP: u32 = 0x8507;
pub const GR_GL_DECR_WRAP: u32 = 0x8508;
pub const GR_GL_FRONT: u32 = 0x0404;
pub const GR_GL_BACK: u32 = 0x0405;
pub const GR_GL_FRONT_AND_BACK: u32 = 0x0408;

// Window rectangles & Polygon mode
pub const GR_GL_INCLUSIVE: u32 = 0x8F10;
pub const GR_GL_EXCLUSIVE: u32 = 0x8F11;
pub const GR_GL_LINE: u32 = 0x1B01;
pub const GR_GL_FILL: u32 = 0x1B02;

// Sync / Fence / Queries / State / Texture params / Shaders
pub const GR_GL_ALREADY_SIGNALED: u32 = 0x911A;
pub const GR_GL_CONDITION_SATISFIED: u32 = 0x911C;
pub const GR_GL_SYNC_GPU_COMMANDS_COMPLETE: u32 = 0x9117;
pub const GR_GL_SYNC_FLUSH_COMMANDS_BIT: u32 = 0x0000_0001;
pub const GR_GL_TIMEOUT_IGNORED: u64 = 0xFFFF_FFFF_FFFF_FFFF;
pub const GR_GL_ALL_COMPLETED: u32 = 0x84F2;
pub const GR_GL_TIME_ELAPSED: u32 = 0x88BF;
pub const GR_GL_QUERY_RESULT: u32 = 0x8866;
pub const GR_GL_QUERY_RESULT_AVAILABLE: u32 = 0x8867;
pub const GR_GL_GPU_DISJOINT: u32 = 0x8FBB;

pub const GR_GL_CULL_FACE: u32 = 0x0B44;
pub const GR_GL_BLEND: u32 = 0x0BE2;
pub const GR_GL_DITHER: u32 = 0x0BD0;
pub const GR_GL_STENCIL_TEST: u32 = 0x0B90;
pub const GR_GL_DEPTH_TEST: u32 = 0x0B71;
pub const GR_GL_SCISSOR_TEST: u32 = 0x0C11;
pub const GR_GL_POLYGON_OFFSET_FILL: u32 = 0x8037;
pub const GR_GL_POLYGON_SMOOTH: u32 = 0x0B41;
pub const GR_GL_POLYGON_STIPPLE: u32 = 0x0B42;
pub const GR_GL_COLOR_LOGIC_OP: u32 = 0x0BF2;
pub const GR_GL_COLOR_TABLE: u32 = 0x80D0;
pub const GR_GL_INDEX_LOGIC_OP: u32 = 0x0BF1;
pub const GR_GL_VERTEX_PROGRAM_POINT_SIZE: u32 = 0x8642;
pub const GR_GL_FRAMEBUFFER_SRGB: u32 = 0x8DB9;
pub const GR_GL_CCW: u32 = 0x0901;
pub const GR_GL_MULTISAMPLE: u32 = 0x809D;
pub const GR_GL_POINT_SMOOTH: u32 = 0x0B10;
pub const GR_GL_LINE_SMOOTH: u32 = 0x0B20;
pub const GR_GL_FETCH_PER_SAMPLE: u32 = 0x8F65;
pub const GR_GL_CONSERVATIVE_RASTERIZATION: u32 = 0x9346;
pub const GR_GL_PRIMITIVE_RESTART_FIXED_INDEX: u32 = 0x8D69;

pub const GR_GL_UNPACK_ROW_LENGTH: u32 = 0x0CF2;
pub const GR_GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;
pub const GR_GL_PACK_ROW_LENGTH: u32 = 0x0D02;
pub const GR_GL_PACK_ALIGNMENT: u32 = 0x0D05;
pub const GR_GL_PACK_REVERSE_ROW_ORDER: u32 = 0x93A4;

pub const GR_GL_TEXTURE: u32 = 0x1702;
pub const GR_GL_BUFFER: u32 = 0x82E0;
pub const GR_GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
pub const GR_GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
pub const GR_GL_TEXTURE_WRAP_S: u32 = 0x2802;
pub const GR_GL_TEXTURE_WRAP_T: u32 = 0x2803;
pub const GR_GL_TEXTURE_BORDER_COLOR: u32 = 0x1004;
pub const GR_GL_TEXTURE_MIN_LOD: u32 = 0x813A;
pub const GR_GL_TEXTURE_MAX_LOD: u32 = 0x813B;
pub const GR_GL_TEXTURE_BASE_LEVEL: u32 = 0x813C;
pub const GR_GL_TEXTURE_MAX_LEVEL: u32 = 0x813D;
pub const GR_GL_TEXTURE_MAX_ANISOTROPY: u32 = 0x84FE;
pub const GR_GL_TEXTURE_SWIZZLE_R: u32 = 0x8E42;
pub const GR_GL_TEXTURE_SWIZZLE_G: u32 = 0x8E43;
pub const GR_GL_TEXTURE_SWIZZLE_B: u32 = 0x8E44;
pub const GR_GL_TEXTURE_SWIZZLE_A: u32 = 0x8E45;
pub const GR_GL_TEXTURE_SWIZZLE_RGBA: u32 = 0x8E46;
pub const GR_GL_TEXTURE_USAGE: u32 = 0x93A2;
pub const GR_GL_FRAMEBUFFER_ATTACHMENT: u32 = 0x93A3;
pub const GR_GL_TEXTURE_PROTECTED_EXT: u32 = 0x8BFA;

pub const GR_GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
pub const GR_GL_IMPLEMENTATION_COLOR_READ_TYPE: u32 = 0x8B9A;
pub const GR_GL_IMPLEMENTATION_COLOR_READ_FORMAT: u32 = 0x8B9B;

pub const GR_GL_COMPILE_STATUS: u32 = 0x8B81;
pub const GR_GL_LINK_STATUS: u32 = 0x8B82;
pub const GR_GL_INFO_LOG_LENGTH: u32 = 0x8B84;
pub const GR_GL_PROGRAM_BINARY_RETRIEVABLE_HINT: u32 = 0x8257;
pub const GR_GL_PROGRAM_BINARY_LENGTH: u32 = 0x8741;

pub const GR_GL_NEVER: u32 = 0x0200;
pub const GR_GL_LESS: u32 = 0x0201;
pub const GR_GL_EQUAL: u32 = 0x0202;
pub const GR_GL_LEQUAL: u32 = 0x0203;
pub const GR_GL_GREATER: u32 = 0x0204;
pub const GR_GL_NOTEQUAL: u32 = 0x0205;
pub const GR_GL_GEQUAL: u32 = 0x0206;
pub const GR_GL_ALWAYS: u32 = 0x0207;

#[inline]
pub const fn stencil_test_to_gl(test: u16) -> u32 {
    match test {
        0 => GR_GL_ALWAYS,
        1 => GR_GL_NEVER,
        2 => GR_GL_GREATER,
        3 => GR_GL_GEQUAL,
        4 => GR_GL_LESS,
        5 => GR_GL_LEQUAL,
        6 => GR_GL_EQUAL,
        7 => GR_GL_NOTEQUAL,
        _ => GR_GL_ALWAYS,
    }
}

// BackendState bits (exact match to GrGLBackendState)
pub const GR_GL_BACKEND_STATE_RENDER_TARGET: u32 = 1 << 0;
pub const GR_GL_BACKEND_STATE_TEXTURE_BINDING: u32 = 1 << 1;
pub const GR_GL_BACKEND_STATE_VIEW: u32 = 1 << 2;
pub const GR_GL_BACKEND_STATE_BLEND: u32 = 1 << 3;
pub const GR_GL_BACKEND_STATE_MSAA_ENABLE: u32 = 1 << 4;
pub const GR_GL_BACKEND_STATE_VERTEX: u32 = 1 << 5;
pub const GR_GL_BACKEND_STATE_STENCIL: u32 = 1 << 6;
pub const GR_GL_BACKEND_STATE_PIXEL_STORE: u32 = 1 << 7;
pub const GR_GL_BACKEND_STATE_PROGRAM: u32 = 1 << 8;
pub const GR_GL_BACKEND_STATE_FIXED_FUNCTION: u32 = 1 << 9;
pub const GR_GL_BACKEND_STATE_MISC: u32 = 1 << 10;

// ============================================================================
// Common Geometry & State Types (C ABI compatible)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ISize {
    pub width: i32,
    pub height: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    #[inline]
    pub const fn make_wh(w: i32, h: i32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }

    #[inline]
    pub const fn make_xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        }
    }

    #[inline]
    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    #[inline]
    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    #[inline]
    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let l = self.left.max(other.left);
        let t = self.top.max(other.top);
        let r = self.right.min(other.right);
        let b = self.bottom.min(other.bottom);
        if l < r && t < b {
            Some(Self {
                left: l,
                top: t,
                right: r,
                bottom: b,
            })
        } else {
            None
        }
    }

    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NativeRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl NativeRect {
    #[inline]
    pub const fn invalidated() -> Self {
        Self {
            x: -1,
            y: -1,
            width: -1,
            height: -1,
        }
    }

    #[inline]
    pub const fn make_relative_to(origin: SurfaceOrigin, rt_height: i32, rect: IRect) -> Self {
        let width = rect.width();
        let height = rect.height();
        let y = match origin {
            SurfaceOrigin::TopLeft => rect.top,
            SurfaceOrigin::BottomLeft => rt_height - rect.top - height,
        };
        Self {
            x: rect.left,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub const fn as_irect(&self) -> IRect {
        IRect::make_xywh(self.x, self.y, self.width, self.height)
    }
}

// ============================================================================
// Ganesh GL Enums (matching C++ discriminants)
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TriState {
    No = 0,
    Yes = 1,
    Unknown = 2,
}

impl TriState {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::No,
            1 => Self::Yes,
            _ => Self::Unknown,
        }
    }
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SurfaceOrigin {
    TopLeft = 0,
    BottomLeft = 1,
}

impl SurfaceOrigin {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::BottomLeft,
            _ => Self::TopLeft,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GlStandard {
    None = 0,
    GL = 1,
    GLES = 2,
    WebGL = 3,
}

impl GlStandard {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::GL,
            2 => Self::GLES,
            3 => Self::WebGL,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GlVendor {
    ARM = 0,
    Google = 1,
    Imagination = 2,
    Intel = 3,
    Qualcomm = 4,
    NVIDIA = 5,
    ATI = 6,
    Apple = 7,
    Other = 8,
}

impl GlVendor {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::ARM,
            1 => Self::Google,
            2 => Self::Imagination,
            3 => Self::Intel,
            4 => Self::Qualcomm,
            5 => Self::NVIDIA,
            6 => Self::ATI,
            7 => Self::Apple,
            _ => Self::Other,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GlFormat {
    Unknown = 0,
    RGBA8 = 1,
    R8 = 2,
    ALPHA8 = 3,
    LUMINANCE8 = 4,
    Luminance8Alpha8 = 5,
    BGRA8 = 6,
    RGB565 = 7,
    RGBA16F = 8,
    R16F = 9,
    RGB8 = 10,
    RGBX8 = 11,
    RG8 = 12,
    Rgb10A2 = 13,
    RGBA4 = 14,
    Srgb8Alpha8 = 15,
    CompressedEtc1Rgb8 = 16,
    CompressedRgb8Etc2 = 17,
    CompressedRgb8Bc1 = 18,
    CompressedRgba8Bc1 = 19,
    R16 = 20,
    RG16 = 21,
    RGBA16 = 22,
    RG16F = 23,
    LUMINANCE16F = 24,
    StencilIndex8 = 25,
    StencilIndex16 = 26,
    Depth24Stencil8 = 27,
}

impl GlFormat {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::RGBA8,
            2 => Self::R8,
            3 => Self::ALPHA8,
            4 => Self::LUMINANCE8,
            5 => Self::Luminance8Alpha8,
            6 => Self::BGRA8,
            7 => Self::RGB565,
            8 => Self::RGBA16F,
            9 => Self::R16F,
            10 => Self::RGB8,
            11 => Self::RGBX8,
            12 => Self::RG8,
            13 => Self::Rgb10A2,
            14 => Self::RGBA4,
            15 => Self::Srgb8Alpha8,
            16 => Self::CompressedEtc1Rgb8,
            17 => Self::CompressedRgb8Etc2,
            18 => Self::CompressedRgb8Bc1,
            19 => Self::CompressedRgba8Bc1,
            20 => Self::R16,
            21 => Self::RG16,
            22 => Self::RGBA16,
            23 => Self::RG16F,
            24 => Self::LUMINANCE16F,
            25 => Self::StencilIndex8,
            26 => Self::StencilIndex16,
            27 => Self::Depth24Stencil8,
            _ => Self::Unknown,
        }
    }

    #[inline]
    pub const fn is_packed_depth_stencil(self) -> bool {
        matches!(self, Self::Depth24Stencil8)
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MsFboType {
    None = 0,
    Standard = 1,
    EsApple = 2,
    EsImgMsToTexture = 3,
    EsExtMsToTexture = 4,
}

impl MsFboType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Standard,
            2 => Self::EsApple,
            3 => Self::EsImgMsToTexture,
            4 => Self::EsExtMsToTexture,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InvalidateFbType {
    None = 0,
    Discard = 1,
    Invalidate = 2,
}

impl InvalidateFbType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Discard,
            2 => Self::Invalidate,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InvalidateBufferType {
    None = 0,
    NullData = 1,
    Invalidate = 2,
}

impl InvalidateBufferType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::NullData,
            2 => Self::Invalidate,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapBufferType {
    None = 0,
    MapBuffer = 1,
    MapBufferRange = 2,
    Chromium = 3,
}

impl MapBufferType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::MapBuffer,
            2 => Self::MapBufferRange,
            3 => Self::Chromium,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TransferBufferType {
    None = 0,
    NvPbo = 1,
    ArbPbo = 2,
    Chromium = 3,
}

impl TransferBufferType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::NvPbo,
            2 => Self::ArbPbo,
            3 => Self::Chromium,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceType {
    None = 0,
    SyncObject = 1,
    NvFence = 2,
}

impl FenceType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::SyncObject,
            2 => Self::NvFence,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MultiDrawType {
    None = 0,
    MultiDrawIndirect = 1,
    AngleOrWebGL = 2,
}

impl MultiDrawType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::MultiDrawIndirect,
            2 => Self::AngleOrWebGL,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RegenerateMipmapType {
    BaseLevel = 0,
    BasePlusMaxLevel = 1,
    BasePlusSync = 2,
}

impl RegenerateMipmapType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::BasePlusMaxLevel,
            2 => Self::BasePlusSync,
            _ => Self::BaseLevel,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TimerQueryType {
    None = 0,
    Regular = 1,
    Disjoint = 2,
}

impl TimerQueryType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Regular,
            2 => Self::Disjoint,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GpuBufferType {
    Vertex = 0,
    Index = 1,
    DrawIndirect = 2,
    XferCpuToGpu = 3,
    XferGpuToCpu = 4,
    Uniform = 5,
}

impl GpuBufferType {
    pub const COUNT: usize = 6;

    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Vertex),
            1 => Some(Self::Index),
            2 => Some(Self::DrawIndirect),
            3 => Some(Self::XferCpuToGpu),
            4 => Some(Self::XferGpuToCpu),
            5 => Some(Self::Uniform),
            _ => None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AccessPattern {
    Dynamic = 0,
    Static = 1,
    Stream = 2,
}

impl AccessPattern {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Dynamic),
            1 => Some(Self::Static),
            2 => Some(Self::Stream),
            _ => None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BufferMapType {
    Read = 0,
    WriteDiscard = 1,
}

impl BufferMapType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Read,
            _ => Self::WriteDiscard,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextureType {
    None = 0,
    Tex2D = 1,
    Rectangle = 2,
    External = 3,
}

impl TextureType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Tex2D,
            2 => Self::Rectangle,
            3 => Self::External,
            _ => Self::None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrimitiveType {
    Triangles = 0,
    TriangleStrip = 1,
    Points = 2,
    Lines = 3,
    LineStrip = 4,
}

impl PrimitiveType {
    #[inline]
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

    #[inline]
    pub const fn is_lines(self) -> bool {
        matches!(self, Self::Lines | Self::LineStrip)
    }
}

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

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LoadOp {
    Load = 0,
    Clear = 1,
    Discard = 2,
}

impl LoadOp {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Load,
            1 => Self::Clear,
            _ => Self::Discard,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StoreOp {
    Store = 0,
    Discard = 1,
}

impl StoreOp {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Store,
            _ => Self::Discard,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ResolveDirection {
    SingleToMsaa = 0,
    MsaaToSingle = 1,
}

impl ResolveDirection {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::SingleToMsaa,
            _ => Self::MsaaToSingle,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SamplerFilter {
    Nearest = 0,
    Linear = 1,
}

impl SamplerFilter {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Nearest,
            _ => Self::Linear,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SamplerMipmapMode {
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl SamplerMipmapMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Nearest,
            2 => Self::Linear,
            _ => Self::None,
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SamplerWrapMode {
    Clamp = 0,
    Repeat = 1,
    MirrorRepeat = 2,
    ClampToBorder = 3,
}

impl SamplerWrapMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Repeat,
            2 => Self::MirrorRepeat,
            3 => Self::ClampToBorder,
            _ => Self::Clamp,
        }
    }
}

// ============================================================================
// Enum Conversion Functions
// ============================================================================

/// Exact equivalent of `gXfermodeEquation2Blend` in `GrGLGpu.cpp`.
pub const fn blend_equation_to_gl(eq: BlendEquation) -> u32 {
    match eq {
        BlendEquation::Add => GR_GL_FUNC_ADD,
        BlendEquation::Subtract => GR_GL_FUNC_SUBTRACT,
        BlendEquation::ReverseSubtract => GR_GL_FUNC_REVERSE_SUBTRACT,
        BlendEquation::Screen => GR_GL_SCREEN,
        BlendEquation::Overlay => GR_GL_OVERLAY,
        BlendEquation::Darken => GR_GL_DARKEN,
        BlendEquation::Lighten => GR_GL_LIGHTEN,
        BlendEquation::ColorDodge => GR_GL_COLORDODGE,
        BlendEquation::ColorBurn => GR_GL_COLORBURN,
        BlendEquation::HardLight => GR_GL_HARDLIGHT,
        BlendEquation::SoftLight => GR_GL_SOFTLIGHT,
        BlendEquation::Difference => GR_GL_DIFFERENCE,
        BlendEquation::Exclusion => GR_GL_EXCLUSION,
        BlendEquation::Multiply => GR_GL_MULTIPLY,
        BlendEquation::HSLHue => GR_GL_HSL_HUE,
        BlendEquation::HSLSaturation => GR_GL_HSL_SATURATION,
        BlendEquation::HSLColor => GR_GL_HSL_COLOR,
        BlendEquation::HSLLuminosity => GR_GL_HSL_LUMINOSITY,
        BlendEquation::Illegal => GR_GL_FUNC_ADD,
    }
}

/// Exact equivalent of `gXfermodeCoeff2Blend` in `GrGLGpu.cpp`.
pub const fn blend_coeff_to_gl(coeff: BlendCoeff) -> u32 {
    match coeff {
        BlendCoeff::Zero => GR_GL_ZERO,
        BlendCoeff::One => GR_GL_ONE,
        BlendCoeff::SC => GR_GL_SRC_COLOR,
        BlendCoeff::ISC => GR_GL_ONE_MINUS_SRC_COLOR,
        BlendCoeff::DC => GR_GL_DST_COLOR,
        BlendCoeff::IDC => GR_GL_ONE_MINUS_DST_COLOR,
        BlendCoeff::SA => GR_GL_SRC_ALPHA,
        BlendCoeff::ISA => GR_GL_ONE_MINUS_SRC_ALPHA,
        BlendCoeff::DA => GR_GL_DST_ALPHA,
        BlendCoeff::IDA => GR_GL_ONE_MINUS_DST_ALPHA,
        BlendCoeff::ConstC => GR_GL_CONSTANT_COLOR,
        BlendCoeff::IConstC => GR_GL_ONE_MINUS_CONSTANT_COLOR,
        BlendCoeff::S2C => GR_GL_SRC1_COLOR,
        BlendCoeff::IS2C => GR_GL_ONE_MINUS_SRC1_COLOR,
        BlendCoeff::S2A => GR_GL_SRC1_ALPHA,
        BlendCoeff::IS2A => GR_GL_ONE_MINUS_SRC1_ALPHA,
        BlendCoeff::Illegal => GR_GL_ZERO,
    }
}

/// Exact equivalent of `gr_to_gl_stencil_op` in `GrGLGpu.cpp`.
pub const fn stencil_op_to_gl(op: StencilOp) -> u32 {
    match op {
        StencilOp::Keep => GR_GL_KEEP,
        StencilOp::Zero => GR_GL_ZERO,
        StencilOp::Replace => GR_GL_REPLACE,
        StencilOp::Invert => GR_GL_INVERT,
        StencilOp::IncWrap => GR_GL_INCR_WRAP,
        StencilOp::DecWrap => GR_GL_DECR_WRAP,
        StencilOp::IncClamp => GR_GL_INCR,
        StencilOp::DecClamp => GR_GL_DECR,
    }
}

/// Exact equivalent of `GrGLGpu::prepareToDraw` primitive switch.
pub const fn primitive_type_to_gl(prim: PrimitiveType) -> u32 {
    match prim {
        PrimitiveType::Triangles => GR_GL_TRIANGLES,
        PrimitiveType::TriangleStrip => GR_GL_TRIANGLE_STRIP,
        PrimitiveType::Points => GR_GL_POINTS,
        PrimitiveType::Lines => GR_GL_LINES,
        PrimitiveType::LineStrip => GR_GL_LINE_STRIP,
    }
}

/// Exact equivalent of `GrGLTexture::TextureTypeFromTarget`.
pub const fn texture_type_from_target(target: u32) -> Option<TextureType> {
    match target {
        GR_GL_TEXTURE_2D => Some(TextureType::Tex2D),
        GR_GL_TEXTURE_RECTANGLE => Some(TextureType::Rectangle),
        GR_GL_TEXTURE_EXTERNAL => Some(TextureType::External),
        _ => None,
    }
}

/// Exact equivalent of `target_from_texture_type` in `GrGLTexture.cpp`.
pub const fn target_from_texture_type(ty: TextureType) -> Option<u32> {
    match ty {
        TextureType::Tex2D => Some(GR_GL_TEXTURE_2D),
        TextureType::Rectangle => Some(GR_GL_TEXTURE_RECTANGLE),
        TextureType::External => Some(GR_GL_TEXTURE_EXTERNAL),
        TextureType::None => None,
    }
}

/// Exact equivalent of `gl_target_to_binding_index` in `GrGLGpu.cpp`.
pub const fn target_to_binding_index(target: u32) -> Option<usize> {
    match target {
        GR_GL_TEXTURE_2D => Some(0),
        GR_GL_TEXTURE_RECTANGLE => Some(1),
        GR_GL_TEXTURE_EXTERNAL => Some(2),
        _ => None,
    }
}

/// Exact equivalent of `filter_to_gl_mag_filter` in `GrGLGpu.cpp`.
pub const fn filter_to_gl_mag_filter(filter: SamplerFilter) -> u32 {
    match filter {
        SamplerFilter::Nearest => GR_GL_NEAREST,
        SamplerFilter::Linear => GR_GL_LINEAR,
    }
}

/// Exact equivalent of `filter_to_gl_min_filter` in `GrGLGpu.cpp`.
pub const fn filter_to_gl_min_filter(filter: SamplerFilter, mm: SamplerMipmapMode) -> u32 {
    match mm {
        SamplerMipmapMode::None => filter_to_gl_mag_filter(filter),
        SamplerMipmapMode::Nearest => match filter {
            SamplerFilter::Nearest => GR_GL_NEAREST_MIPMAP_NEAREST,
            SamplerFilter::Linear => GR_GL_LINEAR_MIPMAP_NEAREST,
        },
        SamplerMipmapMode::Linear => match filter {
            SamplerFilter::Nearest => GR_GL_NEAREST_MIPMAP_LINEAR,
            SamplerFilter::Linear => GR_GL_LINEAR_MIPMAP_LINEAR,
        },
    }
}

/// Exact equivalent of `wrap_mode_to_gl_wrap` in `GrGLGpu.cpp`.
pub const fn wrap_mode_to_gl_wrap(wrap: SamplerWrapMode) -> u32 {
    match wrap {
        SamplerWrapMode::Clamp => GR_GL_CLAMP_TO_EDGE,
        SamplerWrapMode::Repeat => GR_GL_REPEAT,
        SamplerWrapMode::MirrorRepeat => GR_GL_MIRRORED_REPEAT,
        SamplerWrapMode::ClampToBorder => GR_GL_CLAMP_TO_BORDER,
    }
}

/// Bit-exact IEEE-754 `nextafterf(1.0f, 2.0f)` (`0x3f80_0001`).
pub const SAFE_BOUNDARY_ALPHA_ONE: f32 = f32::from_bits(0x3f80_0001);

/// Bit-exact IEEE-754 `nextafterf(0.0f, -1.0f)` (`0x8000_0001`).
pub const SAFE_BOUNDARY_ALPHA_ZERO: f32 = f32::from_bits(0x8000_0001);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blend_equation_and_coeff_tables() {
        assert_eq!(blend_equation_to_gl(BlendEquation::Add), GR_GL_FUNC_ADD);
        assert_eq!(
            blend_equation_to_gl(BlendEquation::ReverseSubtract),
            GR_GL_FUNC_REVERSE_SUBTRACT
        );
        assert_eq!(blend_equation_to_gl(BlendEquation::Multiply), GR_GL_MULTIPLY);
        assert_eq!(
            blend_equation_to_gl(BlendEquation::HSLLuminosity),
            GR_GL_HSL_LUMINOSITY
        );
        assert_eq!(blend_equation_to_gl(BlendEquation::Illegal), GR_GL_FUNC_ADD);

        assert_eq!(blend_coeff_to_gl(BlendCoeff::Zero), GR_GL_ZERO);
        assert_eq!(blend_coeff_to_gl(BlendCoeff::ISA), GR_GL_ONE_MINUS_SRC_ALPHA);
        assert_eq!(blend_coeff_to_gl(BlendCoeff::S2A), GR_GL_SRC1_ALPHA);
        assert_eq!(
            blend_coeff_to_gl(BlendCoeff::IS2A),
            GR_GL_ONE_MINUS_SRC1_ALPHA
        );
        assert_eq!(blend_coeff_to_gl(BlendCoeff::Illegal), GR_GL_ZERO);
    }

    #[test]
    fn test_stencil_and_prim_and_sampler_conversions() {
        assert_eq!(stencil_op_to_gl(StencilOp::Keep), GR_GL_KEEP);
        assert_eq!(stencil_op_to_gl(StencilOp::IncWrap), GR_GL_INCR_WRAP);
        assert_eq!(stencil_op_to_gl(StencilOp::DecClamp), GR_GL_DECR);

        assert_eq!(primitive_type_to_gl(PrimitiveType::Triangles), GR_GL_TRIANGLES);
        assert!(PrimitiveType::Lines.is_lines());
        assert!(PrimitiveType::LineStrip.is_lines());
        assert!(!PrimitiveType::Triangles.is_lines());

        assert_eq!(
            filter_to_gl_min_filter(SamplerFilter::Linear, SamplerMipmapMode::Linear),
            GR_GL_LINEAR_MIPMAP_LINEAR
        );
        assert_eq!(
            filter_to_gl_min_filter(SamplerFilter::Nearest, SamplerMipmapMode::None),
            GR_GL_NEAREST
        );
        assert_eq!(
            wrap_mode_to_gl_wrap(SamplerWrapMode::ClampToBorder),
            GR_GL_CLAMP_TO_BORDER
        );
    }

    #[test]
    fn test_native_rect_origin_flip() {
        let r = IRect::make_xywh(10, 20, 30, 40);
        let tl = NativeRect::make_relative_to(SurfaceOrigin::TopLeft, 100, r);
        assert_eq!(
            tl,
            NativeRect {
                x: 10,
                y: 20,
                width: 30,
                height: 40
            }
        );
        let bl = NativeRect::make_relative_to(SurfaceOrigin::BottomLeft, 100, r);
        assert_eq!(
            bl,
            NativeRect {
                x: 10,
                y: 40,
                width: 30,
                height: 40
            }
        );
    }

    #[test]
    fn test_boundary_alpha_nextafter_bits() {
        assert!(SAFE_BOUNDARY_ALPHA_ONE > 1.0f32);
        assert_eq!(SAFE_BOUNDARY_ALPHA_ONE.to_bits(), 1.0f32.to_bits() + 1);
        assert!(SAFE_BOUNDARY_ALPHA_ZERO < 0.0f32);
        assert_eq!(SAFE_BOUNDARY_ALPHA_ZERO.to_bits(), 0x8000_0001);
    }
}
