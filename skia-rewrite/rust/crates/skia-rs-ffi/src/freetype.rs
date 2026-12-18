//! C++/Rust FFI bindings for `skia-rs-freetype` (`P6A.8`:
//! `src/ports/SkFontHost_FreeType.cpp` + `src/ports/SkFontHost_FreeType_common.cpp`).
//!
//! Invokes the bundled/system FreeType 2 C ABI (`FT_*`) directly from Rust
//! under `#[cfg(feature = "freetype")]`, delegating all pure font-host math,
//! flag selection, bitmap unpacking, outline decomposition, metrics, variation
//! axes, and COLRv1 paint preparation to `#![forbid(unsafe_code)]`
//! `skia-rs-freetype`.

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_freetype::bitmap;
use skia_rs_freetype::flags;
use skia_rs_freetype::variation::{self, AxisCoord, AxisDef, FontStyleValue};

// ============================================================================
// Exported #[repr(C)] FFI types (ALL prefixed `FreeType*`)
// ============================================================================

#[repr(C)]
pub struct FreeTypeFaceHandle {
    _private: [u8; 0],
}

#[repr(C)]
pub struct FreeTypeScalerHandle {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl FreeTypeBytes {
    #[allow(dead_code)]
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    const fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

pub type FreeTypeStreamReadFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    offset: usize,
    buf: *mut u8,
    count: usize,
) -> usize;

pub type FreeTypeStringCallback =
    unsafe extern "C" fn(ctx: *mut c_void, index: usize, s: *const c_char);

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeStreamDesc {
    pub memory_base: *const u8,
    pub length: usize,
    pub stream_ctx: *mut c_void,
    pub read_fn: Option<FreeTypeStreamReadFn>,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypePaletteOverride {
    pub index: u16,
    pub color: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeAxisDef {
    pub tag: u32,
    pub min: f32,
    pub def: f32,
    pub max: f32,
    pub hidden: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeAxisCoord {
    pub axis: u32,
    pub value: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeFilterRecResult {
    pub text_size: f32,
    pub hinting: u8,
    pub use_stroke_for_fake_bold: bool,
    pub ignore_pre_blend: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeAdvancedMetrics {
    pub postscript_name: FreeTypeBytes,
    pub style: u32,
    pub font_type: u8,
    pub flags: u8,
    pub italic_angle: i16,
    pub ascent: i16,
    pub descent: i16,
    pub cap_height: i16,
    pub bbox_left: i32,
    pub bbox_top: i32,
    pub bbox_right: i32,
    pub bbox_bottom: i32,
}

impl Default for FreeTypeAdvancedMetrics {
    fn default() -> Self {
        Self {
            postscript_name: FreeTypeBytes::empty(),
            style: 0,
            font_type: skia_rs_freetype::metrics::ADV_FONT_TYPE_OTHER,
            flags: 0,
            italic_angle: 0,
            ascent: 0,
            descent: 0,
            cap_height: 0,
            bbox_left: 0,
            bbox_top: 0,
            bbox_right: 0,
            bbox_bottom: 0,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeFontMetrics {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeGlyphMetricsResult {
    pub advance_x: f32,
    pub advance_y: f32,
    pub bounds_left: f32,
    pub bounds_top: f32,
    pub bounds_right: f32,
    pub bounds_bottom: f32,
    pub mask_format: u8,
    pub extra_bits: u16,
    pub never_request_path: bool,
    pub needs_svg_bounds: bool,
    pub ok: bool,
}

/// Status returned by `skia_rs_freetype_scaler_prepare_image` /
/// `skia_rs_freetype_utils_generate_glyph_image`:
/// - `0`: image fully written into `image_buf` (or zeroed on error/empty).
/// - `1`: caller should render COLRv0 into `image_buf` via `SkCanvas`.
/// - `2`: caller should render COLRv1 into `image_buf` via `SkCanvas`.
/// - `3`: caller should render SVG into `image_buf` via `SkCanvas`.
/// - `4`: caller should scale bitmap from `FT_Face` using `bitmap_transform`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeTypeGenerateImageResult {
    pub status: u8,
    pub bitmap_width: u32,
    pub bitmap_rows: u32,
    pub bitmap_pixel_mode: u8,
    pub bitmap_left: i32,
    pub bitmap_top: i32,
    pub bitmap_transform: [f32; 9],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypePathVerb {
    /// 0 = MoveTo(x,y), 1 = LineTo(x,y), 2 = QuadTo(cx,cy,x,y),
    /// 3 = CubicTo(c1x,c1y,c2x,c2y,x,y), 4 = Close
    pub kind: u8,
    pub coords: [f32; 6],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypePathCallbacks {
    pub ctx: *mut c_void,
    pub move_to: Option<unsafe extern "C" fn(ctx: *mut c_void, x: f32, y: f32)>,
    pub line_to: Option<unsafe extern "C" fn(ctx: *mut c_void, x: f32, y: f32)>,
    pub quad_to: Option<unsafe extern "C" fn(ctx: *mut c_void, cx: f32, cy: f32, x: f32, y: f32)>,
    pub cubic_to: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            c1x: f32,
            c1y: f32,
            c2x: f32,
            c2y: f32,
            x: f32,
            y: f32,
        ),
    >,
    pub close: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeColrPaintSpec {
    /// 0 = Solid, 1 = LinearGradient, 2 = RadialGradient, 3 = SweepGradient
    pub kind: u8,
    pub tile_mode: u8,
    pub color: [f32; 4],
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub r0: f32,
    pub r1: f32,
    pub start_angle: f32,
    pub end_angle: f32,
    pub stops: *const f32,
    pub colors: *const f32,
    pub stop_count: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeColrCanvasCallbacks {
    pub ctx: *mut c_void,
    pub save: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub restore: Option<unsafe extern "C" fn(ctx: *mut c_void)>,
    pub save_layer: Option<unsafe extern "C" fn(ctx: *mut c_void, has_blend: bool, blend_mode: u8)>,
    pub translate: Option<unsafe extern "C" fn(ctx: *mut c_void, dx: f32, dy: f32)>,
    pub concat_matrix: Option<unsafe extern "C" fn(ctx: *mut c_void, mat9: *const f32)>,
    pub clip_polygon: Option<unsafe extern "C" fn(ctx: *mut c_void, pts8: *const f32)>,
    pub clip_path:
        Option<unsafe extern "C" fn(ctx: *mut c_void, verbs: *const FreeTypePathVerb, count: usize)>,
    pub draw_paint: Option<unsafe extern "C" fn(ctx: *mut c_void, paint: *const FreeTypeColrPaintSpec)>,
    pub draw_path: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            verbs: *const FreeTypePathVerb,
            count: usize,
            paint: *const FreeTypeColrPaintSpec,
        ),
    >,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeColrV0Callbacks {
    pub ctx: *mut c_void,
    pub translate: Option<unsafe extern "C" fn(ctx: *mut c_void, dx: f32, dy: f32)>,
    pub draw_layer: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            color: u32,
            anti_alias: bool,
            verbs: *const FreeTypePathVerb,
            count: usize,
        ),
    >,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeSvgGlyphInfo {
    pub svg_document: *const u8,
    pub svg_document_length: usize,
    pub units_per_em: u16,
    pub matrix: [f32; 9],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FreeTypeScanInstanceResult {
    pub ok: bool,
    pub family_name: FreeTypeBytes,
    pub style: FreeTypeFontStyle,
    pub is_fixed_pitch: bool,
    pub axes_ptr: *mut FreeTypeAxisDef,
    pub axes_len: usize,
    pub axes_cap: usize,
    pub pos_ptr: *mut FreeTypeAxisCoord,
    pub pos_len: usize,
    pub pos_cap: usize,
}

impl Default for FreeTypeScanInstanceResult {
    fn default() -> Self {
        Self {
            ok: false,
            family_name: FreeTypeBytes::empty(),
            style: FreeTypeFontStyle::default(),
            is_fixed_pitch: false,
            axes_ptr: ptr::null_mut(),
            axes_len: 0,
            axes_cap: 0,
            pos_ptr: ptr::null_mut(),
            pos_len: 0,
            pos_cap: 0,
        }
    }
}

// ============================================================================
// Private FreeType 2 C ABI bindings (`#[cfg(feature = "freetype")]`)
// Hidden inside a private `mod` so `tools/gen_ffi_headers` ignores it.
// ============================================================================

#[cfg(feature = "freetype")]
#[allow(non_camel_case_types, non_snake_case, dead_code)]
mod ft_sys {
    use std::ffi::{c_char, c_int, c_long, c_short, c_uchar, c_uint, c_ulong, c_ushort, c_void};

    pub type FT_Bool = c_uchar;
    pub type FT_Byte = c_uchar;
    pub type FT_Char = c_char;
    pub type FT_Short = c_short;
    pub type FT_UShort = c_ushort;
    pub type FT_UInt16 = u16;
    pub type FT_Int = c_int;
    pub type FT_UInt = c_uint;
    pub type FT_Int32 = i32;
    pub type FT_Long = c_long;
    pub type FT_ULong = c_ulong;
    pub type FT_F2Dot14 = c_short;
    pub type FT_F26Dot6 = c_long;
    pub type FT_Fixed = c_long;
    pub type FT_Pos = c_long;
    pub type FT_Error = c_int;
    pub type FT_String = c_char;

    pub type FT_Render_Mode = c_uint;
    pub type FT_LcdFilter = c_uint;
    pub type FT_Kerning_Mode = c_uint;
    pub type FT_Encoding = c_uint;
    pub type FT_Glyph_Format = c_uint;
    pub type FT_Sfnt_Tag = c_uint;
    pub type FT_PaintFormat = c_uint;
    pub type FT_PaintExtend = c_uint;
    pub type FT_Composite_Mode = c_uint;
    pub type FT_Color_Root_Transform = c_uint;

    pub const FT_OPEN_MEMORY: FT_UInt = 0x1;
    pub const FT_OPEN_STREAM: FT_UInt = 0x2;

    pub const FT_LCD_FILTER_DEFAULT: FT_LcdFilter = 1;
    pub const FT_KERNING_UNSCALED: FT_Kerning_Mode = 2;
    pub const FT_ENCODING_MS_SYMBOL: FT_Encoding =
        ((b's' as u32) << 24) | ((b'y' as u32) << 16) | ((b'm' as u32) << 8) | (b'b' as u32);

    pub const FT_SFNT_HEAD: FT_Sfnt_Tag = 0;
    pub const FT_SFNT_OS2: FT_Sfnt_Tag = 2;
    pub const FT_SFNT_POST: FT_Sfnt_Tag = 5;
    pub const FT_SFNT_PCLT: FT_Sfnt_Tag = 6;

    pub const FT_VAR_AXIS_FLAG_HIDDEN: FT_UInt = 1;

    pub const FT_COLOR_INCLUDE_ROOT_TRANSFORM: FT_Color_Root_Transform = 0;
    pub const FT_COLOR_NO_ROOT_TRANSFORM: FT_Color_Root_Transform = 1;

    pub const FT_COLR_PAINTFORMAT_COLR_LAYERS: FT_PaintFormat = 1;
    pub const FT_COLR_PAINTFORMAT_SOLID: FT_PaintFormat = 2;
    pub const FT_COLR_PAINTFORMAT_LINEAR_GRADIENT: FT_PaintFormat = 4;
    pub const FT_COLR_PAINTFORMAT_RADIAL_GRADIENT: FT_PaintFormat = 6;
    pub const FT_COLR_PAINTFORMAT_SWEEP_GRADIENT: FT_PaintFormat = 8;
    pub const FT_COLR_PAINTFORMAT_GLYPH: FT_PaintFormat = 10;
    pub const FT_COLR_PAINTFORMAT_COLR_GLYPH: FT_PaintFormat = 11;
    pub const FT_COLR_PAINTFORMAT_TRANSFORM: FT_PaintFormat = 12;
    pub const FT_COLR_PAINTFORMAT_TRANSLATE: FT_PaintFormat = 14;
    pub const FT_COLR_PAINTFORMAT_SCALE: FT_PaintFormat = 16;
    pub const FT_COLR_PAINTFORMAT_ROTATE: FT_PaintFormat = 24;
    pub const FT_COLR_PAINTFORMAT_SKEW: FT_PaintFormat = 28;
    pub const FT_COLR_PAINTFORMAT_COMPOSITE: FT_PaintFormat = 32;

    #[repr(C)]
    pub struct FT_LibraryRec_ {
        _private: [u8; 0],
    }
    pub type FT_Library = *mut FT_LibraryRec_;
    pub type FT_Face = *mut FT_FaceRec_;
    pub type FT_Size = *mut FT_SizeRec_;
    pub type FT_GlyphSlot = *mut FT_GlyphSlotRec_;
    pub type FT_Stream = *mut FT_StreamRec_;

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct FT_Vector {
        pub x: FT_Pos,
        pub y: FT_Pos,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct FT_BBox {
        pub xMin: FT_Pos,
        pub yMin: FT_Pos,
        pub xMax: FT_Pos,
        pub yMax: FT_Pos,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default, PartialEq, Eq)]
    pub struct FT_Matrix {
        pub xx: FT_Fixed,
        pub xy: FT_Fixed,
        pub yx: FT_Fixed,
        pub yy: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Generic {
        pub data: *mut c_void,
        pub finalizer: Option<unsafe extern "C" fn(*mut c_void)>,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_ListRec {
        pub head: *mut c_void,
        pub tail: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Bitmap {
        pub rows: c_uint,
        pub width: c_uint,
        pub pitch: c_int,
        pub buffer: *mut c_uchar,
        pub num_grays: c_ushort,
        pub pixel_mode: c_uchar,
        pub palette_mode: c_uchar,
        pub palette: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Outline {
        pub n_contours: c_ushort,
        pub n_points: c_ushort,
        pub points: *mut FT_Vector,
        pub tags: *mut c_uchar,
        pub contours: *mut c_ushort,
        pub flags: c_int,
    }

    pub type FT_Outline_MoveToFunc =
        unsafe extern "C" fn(to: *const FT_Vector, user: *mut c_void) -> c_int;
    pub type FT_Outline_LineToFunc =
        unsafe extern "C" fn(to: *const FT_Vector, user: *mut c_void) -> c_int;
    pub type FT_Outline_ConicToFunc = unsafe extern "C" fn(
        control: *const FT_Vector,
        to: *const FT_Vector,
        user: *mut c_void,
    ) -> c_int;
    pub type FT_Outline_CubicToFunc = unsafe extern "C" fn(
        control1: *const FT_Vector,
        control2: *const FT_Vector,
        to: *const FT_Vector,
        user: *mut c_void,
    ) -> c_int;

    #[repr(C)]
    pub struct FT_Outline_Funcs {
        pub move_to: Option<FT_Outline_MoveToFunc>,
        pub line_to: Option<FT_Outline_LineToFunc>,
        pub conic_to: Option<FT_Outline_ConicToFunc>,
        pub cubic_to: Option<FT_Outline_CubicToFunc>,
        pub shift: c_int,
        pub delta: FT_Pos,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Glyph_Metrics {
        pub width: FT_Pos,
        pub height: FT_Pos,
        pub horiBearingX: FT_Pos,
        pub horiBearingY: FT_Pos,
        pub horiAdvance: FT_Pos,
        pub vertBearingX: FT_Pos,
        pub vertBearingY: FT_Pos,
        pub vertAdvance: FT_Pos,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Bitmap_Size {
        pub height: FT_Short,
        pub width: FT_Short,
        pub size: FT_Pos,
        pub x_ppem: FT_Pos,
        pub y_ppem: FT_Pos,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Size_Metrics {
        pub x_ppem: FT_UShort,
        pub y_ppem: FT_UShort,
        pub x_scale: FT_Fixed,
        pub y_scale: FT_Fixed,
        pub ascender: FT_Pos,
        pub descender: FT_Pos,
        pub height: FT_Pos,
        pub max_advance: FT_Pos,
    }

    #[repr(C)]
    pub struct FT_SizeRec_ {
        pub face: FT_Face,
        pub generic: FT_Generic,
        pub metrics: FT_Size_Metrics,
        pub internal: *mut c_void,
    }

    #[repr(C)]
    pub struct FT_GlyphSlotRec_ {
        pub library: FT_Library,
        pub face: FT_Face,
        pub next: FT_GlyphSlot,
        pub glyph_index: FT_UInt,
        pub generic: FT_Generic,
        pub metrics: FT_Glyph_Metrics,
        pub linearHoriAdvance: FT_Fixed,
        pub linearVertAdvance: FT_Fixed,
        pub advance: FT_Vector,
        pub format: FT_Glyph_Format,
        pub bitmap: FT_Bitmap,
        pub bitmap_left: FT_Int,
        pub bitmap_top: FT_Int,
        pub outline: FT_Outline,
        pub num_subglyphs: FT_UInt,
        pub subglyphs: *mut c_void,
        pub control_data: *mut c_void,
        pub control_len: c_long,
        pub lsb_delta: FT_Pos,
        pub rsb_delta: FT_Pos,
        pub other: *mut c_void,
        pub internal: *mut c_void,
    }

    #[repr(C)]
    pub struct FT_FaceRec_ {
        pub num_faces: FT_Long,
        pub face_index: FT_Long,
        pub face_flags: FT_Long,
        pub style_flags: FT_Long,
        pub num_glyphs: FT_Long,
        pub family_name: *mut FT_String,
        pub style_name: *mut FT_String,
        pub num_fixed_sizes: FT_Int,
        pub available_sizes: *mut FT_Bitmap_Size,
        pub num_charmaps: FT_Int,
        pub charmaps: *mut *mut c_void,
        pub generic: FT_Generic,
        pub bbox: FT_BBox,
        pub units_per_EM: FT_UShort,
        pub ascender: FT_Short,
        pub descender: FT_Short,
        pub height: FT_Short,
        pub max_advance_width: FT_Short,
        pub max_advance_height: FT_Short,
        pub underline_position: FT_Short,
        pub underline_thickness: FT_Short,
        pub glyph: FT_GlyphSlot,
        pub size: FT_Size,
        pub charmap: *mut c_void,
        pub driver: *mut c_void,
        pub memory: *mut c_void,
        pub stream: FT_Stream,
        pub sizes_list: FT_ListRec,
        pub autohint: FT_Generic,
        pub extensions: *mut c_void,
        pub internal: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub union FT_StreamDesc {
        pub value: c_long,
        pub pointer: *mut c_void,
    }

    pub type FT_Stream_IoFunc = unsafe extern "C" fn(
        stream: FT_Stream,
        offset: c_ulong,
        buffer: *mut c_uchar,
        count: c_ulong,
    ) -> c_ulong;
    pub type FT_Stream_CloseFunc = unsafe extern "C" fn(stream: FT_Stream);

    #[repr(C)]
    pub struct FT_StreamRec_ {
        pub base: *mut c_uchar,
        pub size: c_ulong,
        pub pos: c_ulong,
        pub descriptor: FT_StreamDesc,
        pub pathname: FT_StreamDesc,
        pub read: Option<FT_Stream_IoFunc>,
        pub close: Option<FT_Stream_CloseFunc>,
        pub memory: *mut c_void,
        pub cursor: *mut c_uchar,
        pub limit: *mut c_uchar,
    }

    #[repr(C)]
    pub struct FT_Open_Args {
        pub flags: FT_UInt,
        pub memory_base: *const FT_Byte,
        pub memory_size: FT_Long,
        pub pathname: *mut FT_String,
        pub stream: FT_Stream,
        pub driver: *mut c_void,
        pub num_params: FT_Int,
        pub params: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Var_Axis {
        pub name: *mut FT_String,
        pub minimum: FT_Fixed,
        pub def: FT_Fixed,
        pub maximum: FT_Fixed,
        pub tag: FT_ULong,
        pub strid: FT_UInt,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Var_Named_Style {
        pub coords: *mut FT_Fixed,
        pub strid: FT_UInt,
        pub psid: FT_UInt,
    }

    #[repr(C)]
    pub struct FT_MM_Var {
        pub num_axis: FT_UInt,
        pub num_designs: FT_UInt,
        pub num_namedstyles: FT_UInt,
        pub axis: *mut FT_Var_Axis,
        pub namedstyle: *mut FT_Var_Named_Style,
    }

    #[repr(C)]
    pub struct TT_Header {
        pub Table_Version: FT_Fixed,
        pub Font_Revision: FT_Fixed,
        pub CheckSum_Adjust: FT_Long,
        pub Magic_Number: FT_Long,
        pub Flags: FT_UShort,
        pub Units_Per_EM: FT_UShort,
        pub Created: [FT_ULong; 2],
        pub Modified: [FT_ULong; 2],
        pub xMin: FT_Short,
        pub yMin: FT_Short,
        pub xMax: FT_Short,
        pub yMax: FT_Short,
        pub Mac_Style: FT_UShort,
        pub Lowest_Rec_PPEM: FT_UShort,
        pub Font_Direction: FT_Short,
        pub Index_To_Loc_Format: FT_Short,
        pub Glyph_Data_Format: FT_Short,
    }

    #[repr(C)]
    pub struct TT_OS2 {
        pub version: FT_UShort,
        pub xAvgCharWidth: FT_Short,
        pub usWeightClass: FT_UShort,
        pub usWidthClass: FT_UShort,
        pub fsType: FT_UShort,
        pub ySubscriptXSize: FT_Short,
        pub ySubscriptYSize: FT_Short,
        pub ySubscriptXOffset: FT_Short,
        pub ySubscriptYOffset: FT_Short,
        pub ySuperscriptXSize: FT_Short,
        pub ySuperscriptYSize: FT_Short,
        pub ySuperscriptXOffset: FT_Short,
        pub ySuperscriptYOffset: FT_Short,
        pub yStrikeoutSize: FT_Short,
        pub yStrikeoutPosition: FT_Short,
        pub sFamilyClass: FT_Short,
        pub panose: [FT_Byte; 10],
        pub ulUnicodeRange1: FT_ULong,
        pub ulUnicodeRange2: FT_ULong,
        pub ulUnicodeRange3: FT_ULong,
        pub ulUnicodeRange4: FT_ULong,
        pub achVendID: [FT_Char; 4],
        pub fsSelection: FT_UShort,
        pub usFirstCharIndex: FT_UShort,
        pub usLastCharIndex: FT_UShort,
        pub sTypoAscender: FT_Short,
        pub sTypoDescender: FT_Short,
        pub sTypoLineGap: FT_Short,
        pub usWinAscent: FT_UShort,
        pub usWinDescent: FT_UShort,
        pub ulCodePageRange1: FT_ULong,
        pub ulCodePageRange2: FT_ULong,
        pub sxHeight: FT_Short,
        pub sCapHeight: FT_Short,
        pub usDefaultChar: FT_UShort,
        pub usBreakChar: FT_UShort,
        pub usMaxContext: FT_UShort,
        pub usLowerOpticalPointSize: FT_UShort,
        pub usUpperOpticalPointSize: FT_UShort,
    }

    #[repr(C)]
    pub struct TT_Postscript {
        pub FormatType: FT_Fixed,
        pub italicAngle: FT_Fixed,
        pub underlinePosition: FT_Short,
        pub underlineThickness: FT_Short,
        pub isFixedPitch: FT_ULong,
        pub minMemType42: FT_ULong,
        pub maxMemType42: FT_ULong,
        pub minMemType1: FT_ULong,
        pub maxMemType1: FT_ULong,
    }

    #[repr(C)]
    pub struct TT_PCLT {
        pub Version: FT_Fixed,
        pub FontNumber: FT_ULong,
        pub Pitch: FT_UShort,
        pub xHeight: FT_UShort,
        pub Style: FT_UShort,
        pub TypeFamily: FT_UShort,
        pub CapHeight: FT_UShort,
        pub SymbolSet: FT_UShort,
        pub TypeFace: [FT_Char; 16],
        pub CharacterComplement: [FT_Char; 8],
        pub FileName: [FT_Char; 6],
        pub StrokeWeight: FT_Char,
        pub WidthType: FT_Char,
        pub SerifStyle: FT_Byte,
        pub Reserved: FT_Byte,
    }

    #[repr(C)]
    pub struct PS_FontInfoRec {
        pub version: *mut FT_String,
        pub notice: *mut FT_String,
        pub full_name: *mut FT_String,
        pub family_name: *mut FT_String,
        pub weight: *mut FT_String,
        pub italic_angle: FT_Fixed,
        pub is_fixed_pitch: FT_Bool,
        pub underline_position: FT_Short,
        pub underline_thickness: FT_UShort,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct FT_Color {
        pub blue: FT_Byte,
        pub green: FT_Byte,
        pub red: FT_Byte,
        pub alpha: FT_Byte,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Palette_Data {
        pub num_palettes: FT_UShort,
        pub palette_name_ids: *const FT_UShort,
        pub palette_flags: *const FT_UShort,
        pub num_palette_entries: FT_UShort,
        pub palette_entry_name_ids: *const FT_UShort,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_LayerIterator {
        pub num_layers: FT_UInt,
        pub layer: FT_UInt,
        pub p: *mut FT_Byte,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_ColorStopIterator {
        pub num_color_stops: FT_UInt,
        pub current_color_stop: FT_UInt,
        pub p: *mut FT_Byte,
        pub read_variable: FT_Bool,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct FT_ColorIndex {
        pub palette_index: FT_UInt16,
        pub alpha: FT_F2Dot14,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct FT_ColorStop {
        pub stop_offset: FT_Fixed,
        pub color: FT_ColorIndex,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_ColorLine {
        pub extend: FT_PaintExtend,
        pub color_stop_iterator: FT_ColorStopIterator,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_Affine23 {
        pub xx: FT_Fixed,
        pub xy: FT_Fixed,
        pub dx: FT_Fixed,
        pub yx: FT_Fixed,
        pub yy: FT_Fixed,
        pub dy: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_OpaquePaint {
        pub p: *mut FT_Byte,
        pub insert_root_transform: FT_Bool,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintColrLayers {
        pub layer_iterator: FT_LayerIterator,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintSolid {
        pub color: FT_ColorIndex,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintLinearGradient {
        pub colorline: FT_ColorLine,
        pub p0: FT_Vector,
        pub p1: FT_Vector,
        pub p2: FT_Vector,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintRadialGradient {
        pub colorline: FT_ColorLine,
        pub c0: FT_Vector,
        pub r0: FT_Pos,
        pub c1: FT_Vector,
        pub r1: FT_Pos,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintSweepGradient {
        pub colorline: FT_ColorLine,
        pub center: FT_Vector,
        pub start_angle: FT_Fixed,
        pub end_angle: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintGlyph {
        pub paint: FT_OpaquePaint,
        pub glyphID: FT_UInt,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintColrGlyph {
        pub glyphID: FT_UInt,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintTransform {
        pub paint: FT_OpaquePaint,
        pub affine: FT_Affine23,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintTranslate {
        pub paint: FT_OpaquePaint,
        pub dx: FT_Fixed,
        pub dy: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintScale {
        pub paint: FT_OpaquePaint,
        pub scale_x: FT_Fixed,
        pub scale_y: FT_Fixed,
        pub center_x: FT_Fixed,
        pub center_y: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintRotate {
        pub paint: FT_OpaquePaint,
        pub angle: FT_Fixed,
        pub center_x: FT_Fixed,
        pub center_y: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintSkew {
        pub paint: FT_OpaquePaint,
        pub x_skew_angle: FT_Fixed,
        pub y_skew_angle: FT_Fixed,
        pub center_x: FT_Fixed,
        pub center_y: FT_Fixed,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_PaintComposite {
        pub source_paint: FT_OpaquePaint,
        pub composite_mode: FT_Composite_Mode,
        pub backdrop_paint: FT_OpaquePaint,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub union FT_COLR_Paint_Union {
        pub colr_layers: FT_PaintColrLayers,
        pub glyph: FT_PaintGlyph,
        pub solid: FT_PaintSolid,
        pub linear_gradient: FT_PaintLinearGradient,
        pub radial_gradient: FT_PaintRadialGradient,
        pub sweep_gradient: FT_PaintSweepGradient,
        pub transform: FT_PaintTransform,
        pub translate: FT_PaintTranslate,
        pub scale: FT_PaintScale,
        pub rotate: FT_PaintRotate,
        pub skew: FT_PaintSkew,
        pub composite: FT_PaintComposite,
        pub colr_glyph: FT_PaintColrGlyph,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct FT_COLR_Paint {
        pub format: FT_PaintFormat,
        pub u: FT_COLR_Paint_Union,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct FT_ClipBox {
        pub bottom_left: FT_Vector,
        pub top_left: FT_Vector,
        pub top_right: FT_Vector,
        pub bottom_right: FT_Vector,
    }

    #[repr(C)]
    pub struct FT_SVG_DocumentRec {
        pub svg_document: *mut FT_Byte,
        pub svg_document_length: FT_ULong,
        pub metrics: FT_Size_Metrics,
        pub units_per_EM: FT_UShort,
        pub start_glyph_id: FT_UShort,
        pub end_glyph_id: FT_UShort,
        pub transform: FT_Matrix,
        pub delta: FT_Vector,
    }

    extern "C" {
        pub fn FT_Init_FreeType(alibrary: *mut FT_Library) -> FT_Error;
        pub fn FT_Done_FreeType(library: FT_Library) -> FT_Error;
        pub fn FT_Library_SetLcdFilter(library: FT_Library, filter: FT_LcdFilter) -> FT_Error;
        pub fn FT_Error_String(error_code: FT_Error) -> *const c_char;

        pub fn FT_Open_Face(
            library: FT_Library,
            args: *const FT_Open_Args,
            face_index: FT_Long,
            aface: *mut FT_Face,
        ) -> FT_Error;
        pub fn FT_Done_Face(face: FT_Face) -> FT_Error;

        pub fn FT_New_Size(face: FT_Face, size: *mut FT_Size) -> FT_Error;
        pub fn FT_Done_Size(size: FT_Size) -> FT_Error;
        pub fn FT_Activate_Size(size: FT_Size) -> FT_Error;
        pub fn FT_Set_Char_Size(
            face: FT_Face,
            char_width: FT_F26Dot6,
            char_height: FT_F26Dot6,
            horz_resolution: FT_UInt,
            vert_resolution: FT_UInt,
        ) -> FT_Error;
        pub fn FT_Select_Size(face: FT_Face, strike_index: FT_Int) -> FT_Error;

        pub fn FT_Set_Transform(face: FT_Face, matrix: *mut FT_Matrix, delta: *mut FT_Vector);
        pub fn FT_Get_Transform(face: FT_Face, matrix: *mut FT_Matrix, delta: *mut FT_Vector);
        pub fn FT_Load_Glyph(face: FT_Face, glyph_index: FT_UInt, load_flags: FT_Int32)
            -> FT_Error;
        pub fn FT_Render_Glyph(slot: FT_GlyphSlot, render_mode: FT_Render_Mode) -> FT_Error;
        pub fn FT_Select_Charmap(face: FT_Face, encoding: FT_Encoding) -> FT_Error;

        pub fn FT_Get_Char_Index(face: FT_Face, charcode: FT_ULong) -> FT_UInt;
        pub fn FT_Get_First_Char(face: FT_Face, agindex: *mut FT_UInt) -> FT_ULong;
        pub fn FT_Get_Next_Char(
            face: FT_Face,
            char_code: FT_ULong,
            agindex: *mut FT_UInt,
        ) -> FT_ULong;
        pub fn FT_Get_Kerning(
            face: FT_Face,
            left_glyph: FT_UInt,
            right_glyph: FT_UInt,
            kern_mode: FT_UInt,
            akerning: *mut FT_Vector,
        ) -> FT_Error;

        pub fn FT_Get_Glyph_Name(
            face: FT_Face,
            glyph_index: FT_UInt,
            buffer: *mut c_void,
            buffer_max: FT_UInt,
        ) -> FT_Error;
        pub fn FT_Get_Postscript_Name(face: FT_Face) -> *const c_char;
        pub fn FT_Get_X11_Font_Format(face: FT_Face) -> *const c_char;
        pub fn FT_Get_FSType_Flags(face: FT_Face) -> FT_UShort;
        pub fn FT_Get_PS_Font_Info(face: FT_Face, afont_info: *mut PS_FontInfoRec) -> FT_Error;

        pub fn FT_Get_Sfnt_Table(face: FT_Face, tag: FT_Sfnt_Tag) -> *mut c_void;
        pub fn FT_Load_Sfnt_Table(
            face: FT_Face,
            tag: FT_ULong,
            offset: FT_Long,
            buffer: *mut FT_Byte,
            length: *mut FT_ULong,
        ) -> FT_Error;
        pub fn FT_Sfnt_Table_Info(
            face: FT_Face,
            table_index: FT_UInt,
            tag: *mut FT_ULong,
            length: *mut FT_ULong,
        ) -> FT_Error;

        pub fn FT_Get_MM_Var(face: FT_Face, amaster: *mut *mut FT_MM_Var) -> FT_Error;
        pub fn FT_Done_MM_Var(library: FT_Library, amaster: *mut FT_MM_Var) -> FT_Error;
        pub fn FT_Set_Var_Design_Coordinates(
            face: FT_Face,
            num_coords: FT_UInt,
            coords: *const FT_Fixed,
        ) -> FT_Error;
        pub fn FT_Get_Var_Design_Coordinates(
            face: FT_Face,
            num_coords: FT_UInt,
            coords: *mut FT_Fixed,
        ) -> FT_Error;
        pub fn FT_Get_Var_Axis_Flags(
            master: *mut FT_MM_Var,
            axis_index: FT_UInt,
            flags: *mut FT_UInt,
        ) -> FT_Error;

        pub fn FT_Outline_Get_CBox(outline: *const FT_Outline, acbox: *mut FT_BBox);
        pub fn FT_Outline_Translate(outline: *const FT_Outline, x_offset: FT_Pos, y_offset: FT_Pos);
        pub fn FT_Outline_Transform(outline: *const FT_Outline, matrix: *const FT_Matrix);
        pub fn FT_Outline_Embolden(outline: *mut FT_Outline, strength: FT_Pos) -> FT_Error;
        pub fn FT_Outline_Get_Bitmap(
            library: FT_Library,
            outline: *mut FT_Outline,
            abitmap: *const FT_Bitmap,
        ) -> FT_Error;
        pub fn FT_Outline_Decompose(
            outline: *mut FT_Outline,
            func_interface: *const FT_Outline_Funcs,
            user: *mut c_void,
        ) -> FT_Error;
        pub fn FT_Vector_Transform(vector: *mut FT_Vector, matrix: *const FT_Matrix);
        pub fn FT_MulFix(a: FT_Long, b: FT_Long) -> FT_Long;

        pub fn FT_GlyphSlot_Own_Bitmap(slot: FT_GlyphSlot) -> FT_Error;
        pub fn FT_Bitmap_Embolden(
            library: FT_Library,
            bitmap: *mut FT_Bitmap,
            x_strength: FT_Pos,
            y_strength: FT_Pos,
        ) -> FT_Error;

        pub fn FT_Palette_Data_Get(face: FT_Face, apalette: *mut FT_Palette_Data) -> FT_Error;
        pub fn FT_Palette_Select(
            face: FT_Face,
            palette_index: FT_UShort,
            apalette: *mut *mut FT_Color,
        ) -> FT_Error;
        pub fn FT_Get_Color_Glyph_Layer(
            face: FT_Face,
            base_glyph: FT_UInt,
            aglyph_index: *mut FT_UInt,
            acolor_index: *mut FT_UInt,
            iterator: *mut FT_LayerIterator,
        ) -> FT_Bool;
        pub fn FT_Get_Color_Glyph_Paint(
            face: FT_Face,
            base_glyph: FT_UInt,
            root_transform: FT_Color_Root_Transform,
            paint: *mut FT_OpaquePaint,
        ) -> FT_Bool;
        pub fn FT_Get_Color_Glyph_ClipBox(
            face: FT_Face,
            base_glyph: FT_UInt,
            clip_box: *mut FT_ClipBox,
        ) -> FT_Bool;
        pub fn FT_Get_Paint_Layers(
            face: FT_Face,
            iterator: *mut FT_LayerIterator,
            paint: *mut FT_OpaquePaint,
        ) -> FT_Bool;
        pub fn FT_Get_Colorline_Stops(
            face: FT_Face,
            color_stop: *mut FT_ColorStop,
            iterator: *mut FT_ColorStopIterator,
        ) -> FT_Bool;
        pub fn FT_Get_Paint(
            face: FT_Face,
            opaque_paint: FT_OpaquePaint,
            paint: *mut FT_COLR_Paint,
        ) -> FT_Bool;
    }
}

// ============================================================================
// Private FreeType runtime implementation (`#[cfg(feature = "freetype")]`)
// ============================================================================

#[cfg(feature = "freetype")]
mod ft_impl {
    use super::ft_sys::*;
    use super::*;
    use skia_rs_freetype::colr::{
        self, ColrTransform, PreparedColrPaint, RawColrStop, FOREGROUND_COLOR_PALETTE_INDEX,
    };
    use skia_rs_freetype::fixed::{
        fixed_floor_to_int, fixed_to_fdot6, fixed_to_scalar, ft_fixed_to_scalar,
        ft_pos_fdot6_floor, SK_FIXED_1,
    };
    use skia_rs_freetype::flags::{
        self, FT_BITMAP_EMBOLDEN_STRENGTH, FT_FACE_FLAG_FIXED_SIZES, FT_FACE_FLAG_FIXED_WIDTH,
        FT_FACE_FLAG_GLYPH_NAMES, FT_FACE_FLAG_KERNING, FT_FACE_FLAG_MULTIPLE_MASTERS,
        FT_FACE_FLAG_SCALABLE, FT_GLYPH_FORMAT_BITMAP, FT_GLYPH_FORMAT_OUTLINE,
        FT_GLYPH_FORMAT_SVG, FT_LOAD_BITMAP_METRICS_ONLY, FT_LOAD_COLOR, FT_LOAD_IGNORE_TRANSFORM,
        FT_LOAD_NO_AUTOHINT, FT_LOAD_NO_BITMAP, FT_LOAD_NO_HINTING, FT_LOAD_RENDER,
        FT_LOAD_TARGET_MONO, FT_OUTLINE_HIGH_PRECISION, FT_PIXEL_MODE_BGRA, FT_PIXEL_MODE_LCD_V,
        FT_PIXEL_MODE_MONO, FT_RENDER_MODE_LCD, FT_RENDER_MODE_LCD_V, FT_STYLE_FLAG_ITALIC,
        SCALER_CONTEXT_BITS_COLR_V0, SCALER_CONTEXT_BITS_COLR_V1, SCALER_CONTEXT_BITS_SVG,
        SK_MASK_FORMAT_A8, SK_MASK_FORMAT_ARGB32, SK_MASK_FORMAT_LCD16, SK_SCALER_FLAG_EMBOLDEN,
        SK_SCALER_FLAG_LCD_BGR_ORDER, SK_SCALER_FLAG_LCD_VERTICAL,
        SK_SCALER_FLAG_SUBPIXEL_POSITIONING,
    };
    use skia_rs_freetype::metrics::{
        self, BitmapStrikeMetricsInfo, FontMetricsInput, Os2MetricsInfo,
    };
    use skia_rs_freetype::outline::{GeometrySink, PathVerb};
    use skia_rs_freetype::variation::{self, AxisDef, ScanOs2Style};
    use skia_rs_geometry::{IRect, Matrix, Rect};
    use std::collections::HashSet;
    use std::ffi::{c_int, c_uchar, c_ulong, CStr};
    use std::mem;
    use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

    // Global refcounted FT_Library (caller always holds Skia's `f_t_mutex()`).
    static GLOBAL_FT_LIB: AtomicPtr<FT_LibraryRec_> = AtomicPtr::new(ptr::null_mut());
    static GLOBAL_FT_COUNT: AtomicUsize = AtomicUsize::new(0);

    pub unsafe fn library_new(set_lcd_filter: bool) -> FT_Library {
        let mut lib: FT_Library = ptr::null_mut();
        if FT_Init_FreeType(&mut lib) != 0 || lib.is_null() {
            return ptr::null_mut();
        }
        if set_lcd_filter {
            let _ = FT_Library_SetLcdFilter(lib, FT_LCD_FILTER_DEFAULT);
        }
        lib
    }

    pub unsafe fn library_destroy(lib: FT_Library) {
        if !lib.is_null() {
            let _ = FT_Done_FreeType(lib);
        }
    }

    unsafe fn ref_global_ft_library() -> FT_Library {
        let prev = GLOBAL_FT_COUNT.fetch_add(1, Ordering::SeqCst);
        if prev == 0 {
            let lib = library_new(true);
            GLOBAL_FT_LIB.store(lib, Ordering::SeqCst);
            lib
        } else {
            GLOBAL_FT_LIB.load(Ordering::SeqCst)
        }
    }

    unsafe fn unref_global_ft_library() {
        let prev = GLOBAL_FT_COUNT.fetch_sub(1, Ordering::SeqCst);
        if prev == 1 {
            let lib = GLOBAL_FT_LIB.swap(ptr::null_mut(), Ordering::SeqCst);
            library_destroy(lib);
        }
    }

    struct StreamAdapter {
        ctx: *mut c_void,
        read_fn: FreeTypeStreamReadFn,
    }

    unsafe extern "C" fn ft_stream_io(
        ft_stream: FT_Stream,
        offset: c_ulong,
        buffer: *mut c_uchar,
        count: c_ulong,
    ) -> c_ulong {
        if ft_stream.is_null() || count == 0 {
            return 0;
        }
        let adapter_ptr = (*ft_stream).descriptor.pointer as *const StreamAdapter;
        if adapter_ptr.is_null() {
            return 0;
        }
        let adapter = &*adapter_ptr;
        (adapter.read_fn)(adapter.ctx, offset as usize, buffer, count as usize) as c_ulong
    }

    unsafe extern "C" fn ft_stream_close(_ft_stream: FT_Stream) {}

    pub struct FaceRecInner {
        pub face: FT_Face,
        _ft_stream: Option<Box<FT_StreamRec_>>,
        _adapter: Option<Box<StreamAdapter>>,
        pub palette: Vec<u32>,
    }

    impl Drop for FaceRecInner {
        fn drop(&mut self) {
            unsafe {
                if !self.face.is_null() {
                    let _ = FT_Done_Face(self.face);
                    self.face = ptr::null_mut();
                }
                unref_global_ft_library();
            }
        }
    }

    unsafe fn open_face_with_stream(
        lib: FT_Library,
        stream: &FreeTypeStreamDesc,
        ttc_index: i32,
        ft_stream_slot: &mut Option<Box<FT_StreamRec_>>,
        adapter_slot: &mut Option<Box<StreamAdapter>>,
    ) -> FT_Face {
        if lib.is_null() {
            return ptr::null_mut();
        }
        let mut args: FT_Open_Args = mem::zeroed();
        if !stream.memory_base.is_null() {
            args.flags = FT_OPEN_MEMORY;
            args.memory_base = stream.memory_base;
            args.memory_size = stream.length as FT_Long;
        } else if let Some(read_fn) = stream.read_fn {
            let adapter = Box::new(StreamAdapter {
                ctx: stream.stream_ctx,
                read_fn,
            });
            let mut ft_stream: Box<FT_StreamRec_> = Box::new(mem::zeroed());
            ft_stream.size = stream.length as c_ulong;
            ft_stream.descriptor.pointer = (&*adapter as *const StreamAdapter) as *mut c_void;
            ft_stream.read = Some(ft_stream_io);
            ft_stream.close = Some(ft_stream_close);
            args.flags = FT_OPEN_STREAM;
            args.stream = &mut *ft_stream as *mut FT_StreamRec_;
            *adapter_slot = Some(adapter);
            *ft_stream_slot = Some(ft_stream);
        } else {
            return ptr::null_mut();
        }

        let mut raw_face: FT_Face = ptr::null_mut();
        if FT_Open_Face(lib, &args, ttc_index as FT_Long, &mut raw_face) != 0 {
            return ptr::null_mut();
        }
        raw_face
    }

    pub unsafe fn face_create(
        stream: &FreeTypeStreamDesc,
        ttc_index: i32,
        axes: &[i32],
        palette_index: i32,
        overrides: &[FreeTypePaletteOverride],
    ) -> *mut FreeTypeFaceHandle {
        let lib = ref_global_ft_library();
        if lib.is_null() {
            unref_global_ft_library();
            return ptr::null_mut();
        }

        let mut ft_stream = None;
        let mut adapter = None;
        let raw_face = open_face_with_stream(lib, stream, ttc_index, &mut ft_stream, &mut adapter);
        if raw_face.is_null() {
            unref_global_ft_library();
            return ptr::null_mut();
        }

        // setupAxes
        if (((*raw_face).face_flags as i64) & FT_FACE_FLAG_MULTIPLE_MASTERS) != 0 && !axes.is_empty()
        {
            let coords: Vec<FT_Fixed> = axes.iter().map(|&v| v as FT_Fixed).collect();
            let _ = FT_Set_Var_Design_Coordinates(raw_face, coords.len() as FT_UInt, coords.as_ptr());
        }

        // setupPalette
        let mut sk_palette = Vec::new();
        let mut palette_data: FT_Palette_Data = mem::zeroed();
        if FT_Palette_Data_Get(raw_face, &mut palette_data) == 0 {
            let base_idx =
                variation::resolve_base_palette_index(palette_index, palette_data.num_palettes);
            let mut ft_palette: *mut FT_Color = ptr::null_mut();
            if FT_Palette_Select(raw_face, base_idx, &mut ft_palette) == 0 && !ft_palette.is_null()
            {
                let count = palette_data.num_palette_entries as usize;
                let ft_slice = slice::from_raw_parts_mut(ft_palette, count);
                let mut bgra: Vec<[u8; 4]> = ft_slice
                    .iter()
                    .map(|c| [c.blue, c.green, c.red, c.alpha])
                    .collect();
                let ov_pairs: Vec<(u16, u32)> =
                    overrides.iter().map(|o| (o.index, o.color)).collect();
                sk_palette = variation::apply_palette_overrides(&mut bgra, &ov_pairs);
                for (dst, &[b, g, r, a]) in ft_slice.iter_mut().zip(bgra.iter()) {
                    dst.blue = b;
                    dst.green = g;
                    dst.red = r;
                    dst.alpha = a;
                }
            }
        }

        // Fallback symbol charmap if no unicode charmap selected.
        if (*raw_face).charmap.is_null() {
            let _ = FT_Select_Charmap(raw_face, FT_ENCODING_MS_SYMBOL);
        }

        let inner = Box::new(FaceRecInner {
            face: raw_face,
            _ft_stream: ft_stream,
            _adapter: adapter,
            palette: sk_palette,
        });
        Box::into_raw(inner) as *mut FreeTypeFaceHandle
    }

    pub unsafe fn get_units_per_em(face: FT_Face) -> i32 {
        if face.is_null() {
            return 0;
        }
        let face_upem = (*face).units_per_EM;
        let head_upem = if face_upem == 0 {
            let head = FT_Get_Sfnt_Table(face, FT_SFNT_HEAD) as *const TT_Header;
            if !head.is_null() {
                Some((*head).Units_Per_EM)
            } else {
                None
            }
        } else {
            None
        };
        metrics::compute_units_per_em(face_upem, head_upem)
    }

    pub unsafe fn get_axes(face: FT_Face) -> Option<Vec<AxisDef>> {
        if face.is_null() {
            return None;
        }
        if (((*face).face_flags as i64) & FT_FACE_FLAG_MULTIPLE_MASTERS) == 0 {
            return Some(Vec::new());
        }
        let mut variations: *mut FT_MM_Var = ptr::null_mut();
        if FT_Get_MM_Var(face, &mut variations) != 0 || variations.is_null() {
            return None;
        }
        let num_axis = (*variations).num_axis as usize;
        let mut out = Vec::with_capacity(num_axis);
        for i in 0..num_axis {
            let ft_axis = *(*variations).axis.add(i);
            out.push(AxisDef {
                tag: ft_axis.tag as u32,
                min: ft_fixed_to_scalar(ft_axis.minimum as i64),
                def: ft_fixed_to_scalar(ft_axis.def as i64),
                max: ft_fixed_to_scalar(ft_axis.maximum as i64),
            });
        }
        let lib = (*(*face).glyph).library;
        let _ = FT_Done_MM_Var(lib, variations);
        Some(out)
    }

    pub unsafe fn get_variation_design_position(
        face: FT_Face,
        out_coords: Option<&mut [FreeTypeAxisCoord]>,
    ) -> i32 {
        if face.is_null() {
            return -1;
        }
        if (((*face).face_flags as i64) & FT_FACE_FLAG_MULTIPLE_MASTERS) == 0 {
            return 0;
        }
        let mut variations: *mut FT_MM_Var = ptr::null_mut();
        if FT_Get_MM_Var(face, &mut variations) != 0 || variations.is_null() {
            return -1;
        }
        let lib = (*(*face).glyph).library;
        let num_axis = (*variations).num_axis as usize;
        let Some(dst) = out_coords else {
            let _ = FT_Done_MM_Var(lib, variations);
            return num_axis as i32;
        };
        if dst.len() < num_axis {
            let _ = FT_Done_MM_Var(lib, variations);
            return num_axis as i32;
        }
        let mut raw = vec![0 as FT_Fixed; num_axis];
        if FT_Get_Var_Design_Coordinates(face, num_axis as FT_UInt, raw.as_mut_ptr()) != 0 {
            let _ = FT_Done_MM_Var(lib, variations);
            return -1;
        }
        for i in 0..num_axis {
            dst[i] = FreeTypeAxisCoord {
                axis: (*(*variations).axis.add(i)).tag as u32,
                value: ft_fixed_to_scalar(raw[i] as i64),
            };
        }
        let _ = FT_Done_MM_Var(lib, variations);
        num_axis as i32
    }

    pub unsafe fn get_variation_design_parameters(
        face: FT_Face,
        out_params: Option<&mut [FreeTypeAxisDef]>,
    ) -> i32 {
        if face.is_null() {
            return -1;
        }
        if (((*face).face_flags as i64) & FT_FACE_FLAG_MULTIPLE_MASTERS) == 0 {
            return 0;
        }
        let mut variations: *mut FT_MM_Var = ptr::null_mut();
        if FT_Get_MM_Var(face, &mut variations) != 0 || variations.is_null() {
            return -1;
        }
        let lib = (*(*face).glyph).library;
        let num_axis = (*variations).num_axis as usize;
        let Some(dst) = out_params else {
            let _ = FT_Done_MM_Var(lib, variations);
            return num_axis as i32;
        };
        if dst.len() < num_axis {
            let _ = FT_Done_MM_Var(lib, variations);
            return num_axis as i32;
        }
        for i in 0..num_axis {
            let ax = *(*variations).axis.add(i);
            let mut ax_flags: FT_UInt = 0;
            let hidden = FT_Get_Var_Axis_Flags(variations, i as FT_UInt, &mut ax_flags) == 0
                && (ax_flags & FT_VAR_AXIS_FLAG_HIDDEN) != 0;
            dst[i] = FreeTypeAxisDef {
                tag: ax.tag as u32,
                min: ft_fixed_to_scalar(ax.minimum as i64),
                def: ft_fixed_to_scalar(ax.def as i64),
                max: ft_fixed_to_scalar(ax.maximum as i64),
                hidden,
            };
        }
        let _ = FT_Done_MM_Var(lib, variations);
        num_axis as i32
    }

    pub unsafe fn get_advanced_metrics(
        face: FT_Face,
        header_bytes: &[u8],
        out: &mut FreeTypeAdvancedMetrics,
    ) -> bool {
        if face.is_null() {
            return false;
        }
        *out = FreeTypeAdvancedMetrics::default();

        let ps_name_ptr = FT_Get_Postscript_Name(face);
        if !ps_name_ptr.is_null() {
            let bytes = CStr::from_ptr(ps_name_ptr).to_bytes().to_vec();
            out.postscript_name = FreeTypeBytes::from_vec(bytes);
        }

        let fmt_ptr = FT_Get_X11_Font_Format(face);
        let fmt_str = if fmt_ptr.is_null() {
            None
        } else {
            CStr::from_ptr(fmt_ptr).to_str().ok()
        };
        let font_type = metrics::classify_font_type(fmt_str);
        out.font_type = font_type;

        let is_standard_ot = if header_bytes.len() >= 4 {
            metrics::is_standard_opentype_header([
                header_bytes[0],
                header_bytes[1],
                header_bytes[2],
                header_bytes[3],
            ])
        } else {
            false
        };
        let has_mm = (((*face).face_flags as i64) & FT_FACE_FLAG_MULTIPLE_MASTERS) != 0;
        let fs_type = FT_Get_FSType_Flags(face);
        out.flags = metrics::compute_advanced_metrics_flags(has_mm, fs_type, font_type, is_standard_ot);

        let is_fixed_width = (((*face).face_flags as i64) & FT_FACE_FLAG_FIXED_WIDTH) != 0;
        let is_italic = (((*face).style_flags as i64) & FT_STYLE_FLAG_ITALIC) != 0;

        let mut ps_info: PS_FontInfoRec = mem::zeroed();
        if FT_Get_PS_Font_Info(face, &mut ps_info) == 0 {
            out.italic_angle = ps_info.italic_angle as i16;
        } else {
            let post = FT_Get_Sfnt_Table(face, FT_SFNT_POST) as *const TT_Postscript;
            if !post.is_null() {
                out.italic_angle = fixed_floor_to_int((*post).italicAngle as i32) as i16;
            } else {
                out.italic_angle = 0;
            }
        }

        out.ascent = (*face).ascender;
        out.descent = (*face).descender;

        let pclt = FT_Get_Sfnt_Table(face, FT_SFNT_PCLT) as *const TT_PCLT;
        let mut pclt_serif = None;
        if !pclt.is_null() {
            out.cap_height = (*pclt).CapHeight as i16;
            pclt_serif = Some((*pclt).SerifStyle);
        } else {
            let os2 = FT_Get_Sfnt_Table(face, FT_SFNT_OS2) as *const TT_OS2;
            if !os2.is_null() && (*os2).version != 0xFFFF && (*os2).version >= 2 {
                out.cap_height = (*os2).sCapHeight;
            }
        }
        out.style = metrics::compute_advanced_metrics_style(is_fixed_width, is_italic, pclt_serif);

        out.bbox_left = (*face).bbox.xMin as i32;
        out.bbox_top = (*face).bbox.yMax as i32;
        out.bbox_right = (*face).bbox.xMax as i32;
        out.bbox_bottom = (*face).bbox.yMin as i32;
        true
    }

    // ------------------------------------------------------------------------
    // Outline decomposition -> PathVerb / FreeTypePathCallbacks
    // ------------------------------------------------------------------------

    unsafe extern "C" fn ft_sink_move_to(to: *const FT_Vector, user: *mut c_void) -> c_int {
        let sink = &mut *(user as *mut GeometrySink);
        sink.move_to((*to).x as i64, (*to).y as i64);
        0
    }

    unsafe extern "C" fn ft_sink_line_to(to: *const FT_Vector, user: *mut c_void) -> c_int {
        let sink = &mut *(user as *mut GeometrySink);
        sink.line_to((*to).x as i64, (*to).y as i64);
        0
    }

    unsafe extern "C" fn ft_sink_conic_to(
        ctrl: *const FT_Vector,
        to: *const FT_Vector,
        user: *mut c_void,
    ) -> c_int {
        let sink = &mut *(user as *mut GeometrySink);
        sink.conic_to((*ctrl).x as i64, (*ctrl).y as i64, (*to).x as i64, (*to).y as i64);
        0
    }

    unsafe extern "C" fn ft_sink_cubic_to(
        c1: *const FT_Vector,
        c2: *const FT_Vector,
        to: *const FT_Vector,
        user: *mut c_void,
    ) -> c_int {
        let sink = &mut *(user as *mut GeometrySink);
        sink.cubic_to(
            (*c1).x as i64,
            (*c1).y as i64,
            (*c2).x as i64,
            (*c2).y as i64,
            (*to).x as i64,
            (*to).y as i64,
        );
        0
    }

    static FT_SINK_FUNCS: FT_Outline_Funcs = FT_Outline_Funcs {
        move_to: Some(ft_sink_move_to),
        line_to: Some(ft_sink_line_to),
        conic_to: Some(ft_sink_conic_to),
        cubic_to: Some(ft_sink_cubic_to),
        shift: 0,
        delta: 0,
    };

    pub unsafe fn decompose_slot_outline_verbs(face: FT_Face) -> Option<Vec<PathVerb>> {
        if face.is_null() || (*face).glyph.is_null() {
            return None;
        }
        let slot = (*face).glyph;
        if (*slot).format != FT_GLYPH_FORMAT_OUTLINE {
            return None;
        }
        let mut sink = GeometrySink::new();
        let err = FT_Outline_Decompose(
            &mut (*slot).outline,
            &FT_SINK_FUNCS,
            (&mut sink as *mut GeometrySink) as *mut c_void,
        );
        if err != 0 {
            return None;
        }
        Some(sink.finish())
    }

    pub unsafe fn emit_verbs_to_callbacks(verbs: &[PathVerb], cb: &FreeTypePathCallbacks) {
        for &v in verbs {
            match v {
                PathVerb::MoveTo(x, y) => {
                    if let Some(f) = cb.move_to {
                        f(cb.ctx, x, y);
                    }
                }
                PathVerb::LineTo(x, y) => {
                    if let Some(f) = cb.line_to {
                        f(cb.ctx, x, y);
                    }
                }
                PathVerb::QuadTo(cx, cy, x, y) => {
                    if let Some(f) = cb.quad_to {
                        f(cb.ctx, cx, cy, x, y);
                    }
                }
                PathVerb::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    if let Some(f) = cb.cubic_to {
                        f(cb.ctx, c1x, c1y, c2x, c2y, x, y);
                    }
                }
                PathVerb::Close => {
                    if let Some(f) = cb.close {
                        f(cb.ctx);
                    }
                }
            }
        }
    }

    fn verbs_to_ffi(verbs: &[PathVerb]) -> Vec<FreeTypePathVerb> {
        verbs
            .iter()
            .map(|&v| match v {
                PathVerb::MoveTo(x, y) => FreeTypePathVerb {
                    kind: 0,
                    coords: [x, y, 0.0, 0.0, 0.0, 0.0],
                },
                PathVerb::LineTo(x, y) => FreeTypePathVerb {
                    kind: 1,
                    coords: [x, y, 0.0, 0.0, 0.0, 0.0],
                },
                PathVerb::QuadTo(cx, cy, x, y) => FreeTypePathVerb {
                    kind: 2,
                    coords: [cx, cy, x, y, 0.0, 0.0],
                },
                PathVerb::CubicTo(c1x, c1y, c2x, c2y, x, y) => FreeTypePathVerb {
                    kind: 3,
                    coords: [c1x, c1y, c2x, c2y, x, y],
                },
                PathVerb::Close => FreeTypePathVerb {
                    kind: 4,
                    coords: [0.0; 6],
                },
            })
            .collect()
    }

    pub unsafe fn generate_face_path_verbs(
        face: FT_Face,
        glyph_id: u16,
        mut load_flags: u32,
    ) -> Option<Vec<PathVerb>> {
        if face.is_null() {
            return None;
        }
        load_flags |= FT_LOAD_BITMAP_METRICS_ONLY;
        load_flags |= FT_LOAD_NO_BITMAP;
        load_flags &= !FT_LOAD_RENDER;
        load_flags &= !FT_LOAD_COLOR;
        if FT_Load_Glyph(face, glyph_id as FT_UInt, load_flags as FT_Int32) != 0 {
            return None;
        }
        decompose_slot_outline_verbs(face)
    }

    // ------------------------------------------------------------------------
    // FT_Bitmap safe slice builder (supports positive and negative pitch)
    // ------------------------------------------------------------------------

    unsafe fn ft_bitmap_slice<'a>(
        buffer: *const u8,
        pitch: i32,
        num_rows: usize,
        row_len: usize,
    ) -> (&'a [u8], isize) {
        if buffer.is_null() || num_rows == 0 || row_len == 0 {
            return (&[], 0);
        }
        let abs_pitch = pitch.unsigned_abs() as usize;
        let span_rows = (num_rows - 1) * abs_pitch;
        let total_len = span_rows + row_len;
        if pitch >= 0 {
            (slice::from_raw_parts(buffer, total_len), 0)
        } else {
            let neg_offset = -((num_rows - 1) as isize) * (abs_pitch as isize);
            let base_ptr = buffer.offset(neg_offset);
            (
                slice::from_raw_parts(base_ptr, total_len),
                ((num_rows - 1) * abs_pitch) as isize,
            )
        }
    }

    pub unsafe fn copy_ft_bitmap_from_raw(
        ft_bmp: &FT_Bitmap,
        dst_format: u8,
        width: usize,
        height: usize,
        dst: &mut [u8],
        dst_row_bytes: usize,
        pm_is_bgra: bool,
    ) -> bool {
        let num_rows = if ft_bmp.pixel_mode == FT_PIXEL_MODE_LCD_V {
            height * 3
        } else {
            height
        };
        let row_len = match ft_bmp.pixel_mode {
            FT_PIXEL_MODE_MONO => width.div_ceil(8),
            flags::FT_PIXEL_MODE_LCD => width * 3,
            FT_PIXEL_MODE_BGRA => width * 4,
            _ => width,
        };
        let (src_slice, base_off) = ft_bitmap_slice(ft_bmp.buffer, ft_bmp.pitch, num_rows, row_len);
        bitmap::copy_ft_bitmap(
            src_slice,
            base_off,
            ft_bmp.pitch,
            ft_bmp.pixel_mode,
            width,
            height,
            dst_format,
            dst,
            dst_row_bytes,
            pm_is_bgra,
        )
    }

    // ------------------------------------------------------------------------
    // SkScalerContextFTUtils::generateGlyphImage core
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn utils_generate_glyph_image(
        face: FT_Face,
        flags: u16,
        mask_format: u8,
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        row_bytes: usize,
        sub_x_fixed: i32,
        sub_y_fixed: i32,
        bitmap_transform_is_identity: bool,
        image_buf: *mut u8,
        preblend_applicable: bool,
        table_r: *const u8,
        table_g: *const u8,
        table_b: *const u8,
        apply_gamma_to_a8: bool,
        pm_is_bgra: bool,
        out: &mut FreeTypeGenerateImageResult,
    ) {
        *out = FreeTypeGenerateImageResult::default();
        if face.is_null() || (*face).glyph.is_null() || image_buf.is_null() {
            return;
        }
        let img_size = row_bytes * (height.max(0) as usize);
        let dst_slice = slice::from_raw_parts_mut(image_buf, img_size);
        let slot = (*face).glyph;

        match (*slot).format {
            FT_GLYPH_FORMAT_OUTLINE => {
                let outline = &mut (*slot).outline;
                let mut dx = 0i32;
                let mut dy = 0i32;
                if (flags & SK_SCALER_FLAG_SUBPIXEL_POSITIONING) != 0 {
                    dx = fixed_to_fdot6(sub_x_fixed);
                    dy = -fixed_to_fdot6(sub_y_fixed);
                }

                dst_slice.fill(0);

                if outline.n_contours == 0 || outline.n_points == 0 {
                    return;
                }

                let mut bbox = FT_BBox::default();
                FT_Outline_Get_CBox(outline, &mut bbox);
                if !flags::validate_outline_cbox_for_image(
                    bbox.xMin as i64,
                    bbox.yMin as i64,
                    bbox.xMax as i64,
                    bbox.yMax as i64,
                    dx,
                    dy,
                ) {
                    return;
                }

                if mask_format == SK_MASK_FORMAT_LCD16 {
                    let do_bgr = (flags & SK_SCALER_FLAG_LCD_BGR_ORDER) != 0;
                    let do_vert = (flags & SK_SCALER_FLAG_LCD_VERTICAL) != 0;

                    FT_Outline_Translate(outline, dx as FT_Pos, dy as FT_Pos);
                    let mode = if do_vert {
                        FT_RENDER_MODE_LCD_V
                    } else {
                        FT_RENDER_MODE_LCD
                    };
                    if FT_Render_Glyph(slot, mode) != 0 {
                        return;
                    }

                    if (*slot).bitmap.buffer.is_null() {
                        return;
                    }

                    let mask_bounds = IRect::make_ltrb(left, top, left + width, top + height);
                    let Some(plan) = flags::compute_lcd_overlap(
                        do_vert,
                        (*slot).bitmap.pixel_mode,
                        (*slot).bitmap.width,
                        (*slot).bitmap.rows,
                        (*slot).bitmap.pitch,
                        (*slot).bitmap_left,
                        (*slot).bitmap_top,
                        mask_bounds,
                        row_bytes,
                    ) else {
                        return;
                    };

                    let clipped_ptr = (*slot).bitmap.buffer.offset(plan.ft_buffer_byte_offset);
                    let clipped_w = plan.overlap.width() as usize;
                    let clipped_h = plan.overlap.height() as usize;
                    let num_rows = if do_vert { clipped_h * 3 } else { clipped_h };
                    let row_len = if do_vert { clipped_w } else { clipped_w * 3 };
                    let (src_slice, base_off) =
                        ft_bitmap_slice(clipped_ptr, (*slot).bitmap.pitch, num_rows, row_len);

                    let (tr, tg, tb) = if preblend_applicable
                        && !table_r.is_null()
                        && !table_g.is_null()
                        && !table_b.is_null()
                    {
                        (
                            Some(&*(table_r as *const [u8; 256])),
                            Some(&*(table_g as *const [u8; 256])),
                            Some(&*(table_b as *const [u8; 256])),
                        )
                    } else {
                        (None, None, None)
                    };

                    bitmap::copy_ft_to_lcd16(
                        src_slice,
                        base_off,
                        (*slot).bitmap.pitch,
                        (*slot).bitmap.pixel_mode,
                        clipped_w,
                        clipped_h,
                        do_bgr,
                        tr,
                        tg,
                        tb,
                        &mut dst_slice[plan.mask_byte_offset..],
                        row_bytes,
                    );
                } else {
                    let Some(plan) = flags::compute_outline_bitmap_plan(
                        bbox.xMin as i64,
                        bbox.yMin as i64,
                        bbox.xMax as i64,
                        bbox.yMax as i64,
                        dx,
                        dy,
                        left,
                        top,
                        width,
                        height,
                    ) else {
                        return;
                    };

                    if plan.clear_high_precision {
                        outline.flags &= !FT_OUTLINE_HIGH_PRECISION;
                    }

                    FT_Outline_Translate(outline, plan.x_shift as FT_Pos, plan.y_shift as FT_Pos);

                    let target = FT_Bitmap {
                        width: width as u32,
                        rows: height as u32,
                        pitch: row_bytes as i32,
                        buffer: image_buf,
                        pixel_mode: bitmap::compute_ft_pixel_mode(mask_format),
                        num_grays: 256,
                        palette_mode: 0,
                        palette: ptr::null_mut(),
                    };
                    let _ = FT_Outline_Get_Bitmap((*slot).library, outline, &target);
                }
            }
            FT_GLYPH_FORMAT_BITMAP => {
                if bitmap_transform_is_identity {
                    let _ = copy_ft_bitmap_from_raw(
                        &(*slot).bitmap,
                        mask_format,
                        width as usize,
                        height as usize,
                        dst_slice,
                        row_bytes,
                        pm_is_bgra,
                    );
                } else {
                    // Caller scales the bitmap via SkCanvas::drawImage and then runs
                    // pack_a8_to_a1 / copy_a8_to_lcd16 / apply_preblend_a8.
                    out.status = 4;
                    out.bitmap_width = (*slot).bitmap.width;
                    out.bitmap_rows = (*slot).bitmap.rows;
                    out.bitmap_pixel_mode = (*slot).bitmap.pixel_mode;
                    out.bitmap_left = (*slot).bitmap_left;
                    out.bitmap_top = (*slot).bitmap_top;
                    return;
                }
            }
            _ => {
                dst_slice.fill(0);
                return;
            }
        }

        if apply_gamma_to_a8
            && mask_format == SK_MASK_FORMAT_A8
            && preblend_applicable
            && !table_g.is_null()
        {
            let tg = &*(table_g as *const [u8; 256]);
            bitmap::apply_preblend_a8(dst_slice, row_bytes, width as usize, height as usize, tg);
        }
    }

    // ------------------------------------------------------------------------
    // COLRv0 & COLRv1 traversal and bounds
    // ------------------------------------------------------------------------

    unsafe fn generate_face_path_colrv1(
        face: FT_Face,
        glyph_id: u16,
    ) -> Option<Vec<PathVerb>> {
        let mut load_flags = 0u32;
        load_flags |= FT_LOAD_BITMAP_METRICS_ONLY;
        load_flags |= FT_LOAD_NO_BITMAP;
        load_flags &= !FT_LOAD_RENDER;
        load_flags &= !FT_LOAD_COLOR;
        load_flags |= FT_LOAD_NO_HINTING;
        load_flags |= FT_LOAD_NO_AUTOHINT;
        load_flags |= FT_LOAD_IGNORE_TRANSFORM;

        let mut unscaled_size: FT_Size = ptr::null_mut();
        if FT_New_Size(face, &mut unscaled_size) != 0 || unscaled_size.is_null() {
            return None;
        }
        let old_size = (*face).size;

        let result = (|| {
            if FT_Activate_Size(unscaled_size) != 0 {
                return None;
            }
            let upem_fdot6 = (((*face).units_per_EM as i32) << 6) as FT_F26Dot6;
            if FT_Set_Char_Size(face, upem_fdot6, upem_fdot6, 72, 72) != 0 {
                return None;
            }
            if FT_Load_Glyph(face, glyph_id as FT_UInt, load_flags as FT_Int32) != 0 {
                return None;
            }
            decompose_slot_outline_verbs(face)
        })();

        let _ = FT_Activate_Size(old_size);
        let _ = FT_Done_Size(unscaled_size);
        result
    }

    unsafe fn fetch_colr_stops(
        face: FT_Face,
        color_stop_iter: FT_ColorStopIterator,
    ) -> Vec<RawColrStop> {
        let count = color_stop_iter.num_color_stops as usize;
        if count == 0 {
            return Vec::new();
        }
        let mut out = vec![
            RawColrStop {
                stop_offset: 0,
                palette_index: 0,
                alpha: 0,
            };
            count
        ];
        let mut ft_stop = FT_ColorStop::default();
        let mut iter = color_stop_iter;
        while FT_Get_Colorline_Stops(face, &mut ft_stop, &mut iter) != 0 {
            let idx = (iter.current_color_stop as usize).saturating_sub(1);
            if idx < count {
                out[idx] = RawColrStop {
                    stop_offset: ft_stop.stop_offset as i64,
                    palette_index: ft_stop.color.palette_index,
                    alpha: ft_stop.color.alpha as u16,
                };
            }
        }
        out
    }

    unsafe fn prepare_colrv1_paint(
        face: FT_Face,
        palette: &[u32],
        fg_color: u32,
        paint: &FT_COLR_Paint,
    ) -> Option<PreparedColrPaint> {
        match paint.format {
            FT_COLR_PAINTFORMAT_SOLID => {
                let s = paint.u.solid;
                colr::prepare_solid_paint(
                    s.color.palette_index,
                    s.color.alpha as u16,
                    palette,
                    fg_color,
                )
            }
            FT_COLR_PAINTFORMAT_LINEAR_GRADIENT => {
                let g = paint.u.linear_gradient;
                let stops = fetch_colr_stops(face, g.colorline.color_stop_iterator);
                colr::prepare_linear_gradient(
                    [g.p0.x as i64, g.p0.y as i64],
                    [g.p1.x as i64, g.p1.y as i64],
                    [g.p2.x as i64, g.p2.y as i64],
                    g.colorline.extend,
                    &stops,
                    palette,
                    fg_color,
                )
            }
            FT_COLR_PAINTFORMAT_RADIAL_GRADIENT => {
                let g = paint.u.radial_gradient;
                let stops = fetch_colr_stops(face, g.colorline.color_stop_iterator);
                colr::prepare_radial_gradient(
                    [g.c0.x as i64, g.c0.y as i64],
                    g.r0 as i64,
                    [g.c1.x as i64, g.c1.y as i64],
                    g.r1 as i64,
                    g.colorline.extend,
                    &stops,
                    palette,
                    fg_color,
                )
            }
            FT_COLR_PAINTFORMAT_SWEEP_GRADIENT => {
                let g = paint.u.sweep_gradient;
                let stops = fetch_colr_stops(face, g.colorline.color_stop_iterator);
                colr::prepare_sweep_gradient(
                    [g.center.x as i64, g.center.y as i64],
                    g.start_angle as i64,
                    g.end_angle as i64,
                    g.colorline.extend,
                    &stops,
                    palette,
                    fg_color,
                )
            }
            _ => None,
        }
    }

    fn with_paint_spec<R>(
        prepared: &PreparedColrPaint,
        f: impl FnOnce(&FreeTypeColrPaintSpec) -> R,
    ) -> R {
        match prepared {
            PreparedColrPaint::Solid(color) => {
                let spec = FreeTypeColrPaintSpec {
                    kind: 0,
                    tile_mode: 0,
                    color: *color,
                    p0: [0.0; 2],
                    p1: [0.0; 2],
                    r0: 0.0,
                    r1: 0.0,
                    start_angle: 0.0,
                    end_angle: 0.0,
                    stops: ptr::null(),
                    colors: ptr::null(),
                    stop_count: 0,
                };
                f(&spec)
            }
            PreparedColrPaint::LinearGradient {
                p0,
                p1,
                tile_mode,
                stops,
                colors,
            } => {
                let flat_colors: Vec<f32> = colors.iter().flat_map(|c| *c).collect();
                let spec = FreeTypeColrPaintSpec {
                    kind: 1,
                    tile_mode: *tile_mode,
                    color: [0.0; 4],
                    p0: *p0,
                    p1: *p1,
                    r0: 0.0,
                    r1: 0.0,
                    start_angle: 0.0,
                    end_angle: 0.0,
                    stops: stops.as_ptr(),
                    colors: flat_colors.as_ptr(),
                    stop_count: stops.len(),
                };
                f(&spec)
            }
            PreparedColrPaint::RadialGradient {
                start,
                start_radius,
                end,
                end_radius,
                tile_mode,
                stops,
                colors,
            } => {
                let flat_colors: Vec<f32> = colors.iter().flat_map(|c| *c).collect();
                let spec = FreeTypeColrPaintSpec {
                    kind: 2,
                    tile_mode: *tile_mode,
                    color: [0.0; 4],
                    p0: *start,
                    p1: *end,
                    r0: *start_radius,
                    r1: *end_radius,
                    start_angle: 0.0,
                    end_angle: 0.0,
                    stops: stops.as_ptr(),
                    colors: flat_colors.as_ptr(),
                    stop_count: stops.len(),
                };
                f(&spec)
            }
            PreparedColrPaint::SweepGradient {
                center,
                start_angle,
                end_angle,
                tile_mode,
                stops,
                colors,
            } => {
                let flat_colors: Vec<f32> = colors.iter().flat_map(|c| *c).collect();
                let spec = FreeTypeColrPaintSpec {
                    kind: 3,
                    tile_mode: *tile_mode,
                    color: [0.0; 4],
                    p0: *center,
                    p1: [0.0; 2],
                    r0: 0.0,
                    r1: 0.0,
                    start_angle: *start_angle,
                    end_angle: *end_angle,
                    stops: stops.as_ptr(),
                    colors: flat_colors.as_ptr(),
                    stop_count: stops.len(),
                };
                f(&spec)
            }
        }
    }

    unsafe fn colrv1_extract_transform(paint: &FT_COLR_Paint) -> Option<(Matrix, FT_OpaquePaint)> {
        match paint.format {
            FT_COLR_PAINTFORMAT_TRANSFORM => {
                let t = paint.u.transform;
                Some((
                    colr::colrv1_transform_to_matrix(&ColrTransform::Affine {
                        xx: t.affine.xx as i64,
                        xy: t.affine.xy as i64,
                        dx: t.affine.dx as i64,
                        yx: t.affine.yx as i64,
                        yy: t.affine.yy as i64,
                        dy: t.affine.dy as i64,
                    }),
                    t.paint,
                ))
            }
            FT_COLR_PAINTFORMAT_TRANSLATE => {
                let t = paint.u.translate;
                Some((
                    colr::colrv1_transform_to_matrix(&ColrTransform::Translate {
                        dx: t.dx as i64,
                        dy: t.dy as i64,
                    }),
                    t.paint,
                ))
            }
            FT_COLR_PAINTFORMAT_SCALE => {
                let t = paint.u.scale;
                Some((
                    colr::colrv1_transform_to_matrix(&ColrTransform::Scale {
                        scale_x: t.scale_x as i64,
                        scale_y: t.scale_y as i64,
                        center_x: t.center_x as i64,
                        center_y: t.center_y as i64,
                    }),
                    t.paint,
                ))
            }
            FT_COLR_PAINTFORMAT_ROTATE => {
                let t = paint.u.rotate;
                Some((
                    colr::colrv1_transform_to_matrix(&ColrTransform::Rotate {
                        angle: t.angle as i64,
                        center_x: t.center_x as i64,
                        center_y: t.center_y as i64,
                    }),
                    t.paint,
                ))
            }
            FT_COLR_PAINTFORMAT_SKEW => {
                let t = paint.u.skew;
                Some((
                    colr::colrv1_transform_to_matrix(&ColrTransform::Skew {
                        x_skew_angle: t.x_skew_angle as i64,
                        y_skew_angle: t.y_skew_angle as i64,
                        center_x: t.center_x as i64,
                        center_y: t.center_y as i64,
                    }),
                    t.paint,
                ))
            }
            _ => None,
        }
    }

    unsafe fn get_clip_box_polygon(
        face: FT_Face,
        glyph_id: u16,
        untransformed: bool,
    ) -> Option<[f32; 8]> {
        let old_size = (*face).size;
        let mut old_transform = FT_Matrix::default();
        let mut old_delta = FT_Vector::default();
        let mut unscaled_size: FT_Size = ptr::null_mut();

        if untransformed {
            if FT_New_Size(face, &mut unscaled_size) != 0 || unscaled_size.is_null() {
                return None;
            }
            if FT_Activate_Size(unscaled_size) != 0 {
                let _ = FT_Done_Size(unscaled_size);
                return None;
            }
            let upem_fdot6 = (((*face).units_per_EM as i32) << 6) as FT_F26Dot6;
            if FT_Set_Char_Size(face, upem_fdot6, 0, 0, 0) != 0 {
                let _ = FT_Activate_Size(old_size);
                let _ = FT_Done_Size(unscaled_size);
                return None;
            }
            FT_Get_Transform(face, &mut old_transform, &mut old_delta);
            FT_Set_Transform(face, ptr::null_mut(), ptr::null_mut());
        }

        let mut clip_box = FT_ClipBox::default();
        let found = FT_Get_Color_Glyph_ClipBox(face, glyph_id as FT_UInt, &mut clip_box) != 0;
        let poly = if found {
            Some(colr::clip_box_polygon_points([
                [clip_box.bottom_left.x as i64, clip_box.bottom_left.y as i64],
                [clip_box.top_left.x as i64, clip_box.top_left.y as i64],
                [clip_box.top_right.x as i64, clip_box.top_right.y as i64],
                [
                    clip_box.bottom_right.x as i64,
                    clip_box.bottom_right.y as i64,
                ],
            ]))
        } else {
            None
        };

        if untransformed {
            let _ = FT_Activate_Size(old_size);
            FT_Set_Transform(face, &mut old_transform, &mut old_delta);
            let _ = FT_Done_Size(unscaled_size);
        }

        poly
    }

    type PaintKey = (usize, u8);

    fn paint_key(op: FT_OpaquePaint) -> PaintKey {
        (op.p as usize, op.insert_root_transform)
    }

    unsafe fn colrv1_traverse_paint(
        face: FT_Face,
        palette: &[u32],
        fg_color: u32,
        opaque_paint: FT_OpaquePaint,
        active: &mut HashSet<PaintKey>,
        cb: &FreeTypeColrCanvasCallbacks,
    ) -> bool {
        let key = paint_key(opaque_paint);
        if active.contains(&key) {
            return true;
        }
        active.insert(key);

        let mut paint: FT_COLR_Paint = mem::zeroed();
        if FT_Get_Paint(face, opaque_paint, &mut paint) == 0 {
            active.remove(&key);
            return false;
        }

        if let Some(save) = cb.save {
            save(cb.ctx);
        }

        let ok = match paint.format {
            FT_COLR_PAINTFORMAT_COLR_LAYERS => {
                let mut iter = paint.u.colr_layers.layer_iterator;
                let mut layer_paint = FT_OpaquePaint {
                    p: ptr::null_mut(),
                    insert_root_transform: 1,
                };
                let mut res = true;
                while FT_Get_Paint_Layers(face, &mut iter, &mut layer_paint) != 0 {
                    if !colrv1_traverse_paint(face, palette, fg_color, layer_paint, active, cb) {
                        res = false;
                        break;
                    }
                }
                res
            }
            FT_COLR_PAINTFORMAT_GLYPH => {
                let g = paint.u.glyph;
                let mut fill_paint: FT_COLR_Paint = mem::zeroed();
                if FT_Get_Paint(face, g.paint, &mut fill_paint) == 0 {
                    false
                } else if matches!(
                    fill_paint.format,
                    FT_COLR_PAINTFORMAT_SOLID
                        | FT_COLR_PAINTFORMAT_LINEAR_GRADIENT
                        | FT_COLR_PAINTFORMAT_RADIAL_GRADIENT
                        | FT_COLR_PAINTFORMAT_SWEEP_GRADIENT
                ) {
                    if let Some(prepared) =
                        prepare_colrv1_paint(face, palette, fg_color, &fill_paint)
                    {
                        if let Some(verbs) = generate_face_path_colrv1(face, g.glyphID as u16) {
                            let ffi_verbs = verbs_to_ffi(&verbs);
                            with_paint_spec(&prepared, |spec| {
                                if let Some(draw_path) = cb.draw_path {
                                    draw_path(cb.ctx, ffi_verbs.as_ptr(), ffi_verbs.len(), spec);
                                }
                            });
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else if let Some(verbs) = generate_face_path_colrv1(face, g.glyphID as u16) {
                    let ffi_verbs = verbs_to_ffi(&verbs);
                    if let Some(clip_path) = cb.clip_path {
                        clip_path(cb.ctx, ffi_verbs.as_ptr(), ffi_verbs.len());
                    }
                    colrv1_traverse_paint(face, palette, fg_color, g.paint, active, cb)
                } else {
                    false
                }
            }
            FT_COLR_PAINTFORMAT_COLR_GLYPH => colrv1_start_glyph(
                face,
                palette,
                fg_color,
                paint.u.colr_glyph.glyphID as u16,
                FT_COLOR_NO_ROOT_TRANSFORM,
                active,
                cb,
            ),
            FT_COLR_PAINTFORMAT_TRANSFORM
            | FT_COLR_PAINTFORMAT_TRANSLATE
            | FT_COLR_PAINTFORMAT_SCALE
            | FT_COLR_PAINTFORMAT_ROTATE
            | FT_COLR_PAINTFORMAT_SKEW => {
                if let Some((mat, child)) = colrv1_extract_transform(&paint) {
                    if let Some(concat) = cb.concat_matrix {
                        concat(cb.ctx, mat.mat.as_ptr());
                    }
                    colrv1_traverse_paint(face, palette, fg_color, child, active, cb)
                } else {
                    false
                }
            }
            FT_COLR_PAINTFORMAT_COMPOSITE => {
                let comp = paint.u.composite;
                let mut res = false;
                if let Some(save_layer) = cb.save_layer {
                    save_layer(cb.ctx, false, 0);
                }
                if colrv1_traverse_paint(face, palette, fg_color, comp.backdrop_paint, active, cb) {
                    let bm = colr::to_sk_blend_mode(comp.composite_mode);
                    if let Some(save_layer) = cb.save_layer {
                        save_layer(cb.ctx, true, bm);
                    }
                    res =
                        colrv1_traverse_paint(face, palette, fg_color, comp.source_paint, active, cb);
                    if let Some(restore) = cb.restore {
                        restore(cb.ctx);
                    }
                }
                if let Some(restore) = cb.restore {
                    restore(cb.ctx);
                }
                res
            }
            FT_COLR_PAINTFORMAT_SOLID
            | FT_COLR_PAINTFORMAT_LINEAR_GRADIENT
            | FT_COLR_PAINTFORMAT_RADIAL_GRADIENT
            | FT_COLR_PAINTFORMAT_SWEEP_GRADIENT => {
                if let Some(prepared) = prepare_colrv1_paint(face, palette, fg_color, &paint) {
                    with_paint_spec(&prepared, |spec| {
                        if let Some(draw_paint) = cb.draw_paint {
                            draw_paint(cb.ctx, spec);
                        }
                    });
                    true
                } else {
                    false
                }
            }
            _ => false,
        };

        if let Some(restore) = cb.restore {
            restore(cb.ctx);
        }
        active.remove(&key);
        ok
    }

    unsafe fn colrv1_start_glyph(
        face: FT_Face,
        palette: &[u32],
        fg_color: u32,
        glyph_id: u16,
        root_transform: FT_Color_Root_Transform,
        active: &mut HashSet<PaintKey>,
        cb: &FreeTypeColrCanvasCallbacks,
    ) -> bool {
        let mut opaque_paint = FT_OpaquePaint {
            p: ptr::null_mut(),
            insert_root_transform: 1,
        };
        if FT_Get_Color_Glyph_Paint(face, glyph_id as FT_UInt, root_transform, &mut opaque_paint)
            == 0
        {
            return false;
        }
        let untransformed = root_transform == FT_COLOR_NO_ROOT_TRANSFORM;
        if let Some(poly) = get_clip_box_polygon(face, glyph_id, untransformed) {
            if let Some(clip_poly) = cb.clip_polygon {
                clip_poly(cb.ctx, poly.as_ptr());
            }
        }
        colrv1_traverse_paint(face, palette, fg_color, opaque_paint, active, cb)
    }

    pub unsafe fn draw_colr_v1(
        face: FT_Face,
        glyph_id: u16,
        is_subpixel: bool,
        sub_x_fixed: i32,
        sub_y_fixed: i32,
        fg_color: u32,
        palette: &[u32],
        cb: &FreeTypeColrCanvasCallbacks,
    ) -> bool {
        if face.is_null() {
            return false;
        }
        if is_subpixel {
            if let Some(translate) = cb.translate {
                translate(
                    cb.ctx,
                    fixed_to_scalar(sub_x_fixed),
                    fixed_to_scalar(sub_y_fixed),
                );
            }
        }
        let mut active = HashSet::new();
        colrv1_start_glyph(
            face,
            palette,
            fg_color,
            glyph_id,
            FT_COLOR_INCLUDE_ROOT_TRANSFORM,
            &mut active,
            cb,
        )
    }

    pub unsafe fn draw_colr_v0(
        face: FT_Face,
        glyph_id: u16,
        load_flags: u32,
        is_subpixel: bool,
        sub_x_fixed: i32,
        sub_y_fixed: i32,
        fg_color: u32,
        palette: &[u32],
        cb: &FreeTypeColrV0Callbacks,
    ) -> bool {
        if face.is_null() {
            return false;
        }
        if is_subpixel {
            if let Some(translate) = cb.translate {
                translate(
                    cb.ctx,
                    fixed_to_scalar(sub_x_fixed),
                    fixed_to_scalar(sub_y_fixed),
                );
            }
        }
        let mut have_layers = false;
        let mut iter = FT_LayerIterator {
            num_layers: 0,
            layer: 0,
            p: ptr::null_mut(),
        };
        let mut layer_glyph_idx: FT_UInt = 0;
        let mut layer_color_idx: FT_UInt = 0;
        let anti_alias = (load_flags & FT_LOAD_TARGET_MONO) == 0;
        while FT_Get_Color_Glyph_Layer(
            face,
            glyph_id as FT_UInt,
            &mut layer_glyph_idx,
            &mut layer_color_idx,
            &mut iter,
        ) != 0
        {
            have_layers = true;
            let color = if layer_color_idx == FOREGROUND_COLOR_PALETTE_INDEX as u32 {
                fg_color
            } else if (layer_color_idx as usize) < palette.len() {
                palette[layer_color_idx as usize]
            } else {
                0
            };
            if let Some(verbs) = generate_face_path_verbs(face, layer_glyph_idx as u16, load_flags) {
                let ffi_verbs = verbs_to_ffi(&verbs);
                if let Some(draw_layer) = cb.draw_layer {
                    draw_layer(
                        cb.ctx,
                        color,
                        anti_alias,
                        ffi_verbs.as_ptr(),
                        ffi_verbs.len(),
                    );
                }
            }
        }
        have_layers
    }

    unsafe fn colrv1_traverse_paint_bounds(
        ctm: &mut Matrix,
        bounds: &mut Rect,
        face: FT_Face,
        opaque_paint: FT_OpaquePaint,
        active: &mut HashSet<PaintKey>,
    ) -> bool {
        let key = paint_key(opaque_paint);
        if active.contains(&key) {
            return false;
        }
        active.insert(key);

        let mut paint: FT_COLR_Paint = mem::zeroed();
        if FT_Get_Paint(face, opaque_paint, &mut paint) == 0 {
            active.remove(&key);
            return false;
        }

        let saved_ctm = *ctm;
        let ok = match paint.format {
            FT_COLR_PAINTFORMAT_COLR_LAYERS => {
                let mut iter = paint.u.colr_layers.layer_iterator;
                let mut layer_paint = FT_OpaquePaint {
                    p: ptr::null_mut(),
                    insert_root_transform: 1,
                };
                let mut res = true;
                while FT_Get_Paint_Layers(face, &mut iter, &mut layer_paint) != 0 {
                    if !colrv1_traverse_paint_bounds(ctm, bounds, face, layer_paint, active) {
                        res = false;
                        break;
                    }
                }
                res
            }
            FT_COLR_PAINTFORMAT_GLYPH => {
                if let Some(verbs) = generate_face_path_colrv1(face, paint.u.glyph.glyphID as u16) {
                    let b = skia_rs_freetype::outline::verbs_control_bounds(&verbs, Some(ctm));
                    bounds.join(b);
                    true
                } else {
                    false
                }
            }
            FT_COLR_PAINTFORMAT_COLR_GLYPH => colrv1_start_glyph_bounds(
                ctm,
                bounds,
                face,
                paint.u.colr_glyph.glyphID as u16,
                FT_COLOR_NO_ROOT_TRANSFORM,
                active,
            ),
            FT_COLR_PAINTFORMAT_TRANSFORM
            | FT_COLR_PAINTFORMAT_TRANSLATE
            | FT_COLR_PAINTFORMAT_SCALE
            | FT_COLR_PAINTFORMAT_ROTATE
            | FT_COLR_PAINTFORMAT_SKEW => {
                if let Some((mat, child)) = colrv1_extract_transform(&paint) {
                    ctm.pre_concat(&mat);
                    colrv1_traverse_paint_bounds(ctm, bounds, face, child, active)
                } else {
                    false
                }
            }
            FT_COLR_PAINTFORMAT_COMPOSITE => {
                let comp = paint.u.composite;
                colrv1_traverse_paint_bounds(ctm, bounds, face, comp.backdrop_paint, active)
                    && colrv1_traverse_paint_bounds(ctm, bounds, face, comp.source_paint, active)
            }
            FT_COLR_PAINTFORMAT_SOLID
            | FT_COLR_PAINTFORMAT_LINEAR_GRADIENT
            | FT_COLR_PAINTFORMAT_RADIAL_GRADIENT
            | FT_COLR_PAINTFORMAT_SWEEP_GRADIENT => true,
            _ => false,
        };

        *ctm = saved_ctm;
        active.remove(&key);
        ok
    }

    unsafe fn colrv1_start_glyph_bounds(
        ctm: &mut Matrix,
        bounds: &mut Rect,
        face: FT_Face,
        glyph_id: u16,
        root_transform: FT_Color_Root_Transform,
        active: &mut HashSet<PaintKey>,
    ) -> bool {
        let mut opaque_paint = FT_OpaquePaint {
            p: ptr::null_mut(),
            insert_root_transform: 1,
        };
        FT_Get_Color_Glyph_Paint(face, glyph_id as FT_UInt, root_transform, &mut opaque_paint) != 0
            && colrv1_traverse_paint_bounds(ctm, bounds, face, opaque_paint, active)
    }

    pub unsafe fn compute_colr_v1_bounds(face: FT_Face, glyph_id: u16) -> Option<Rect> {
        if face.is_null() {
            return None;
        }
        let mut ctm = Matrix::identity();
        let mut bounds = Rect::make_empty();
        let mut active = HashSet::new();
        if colrv1_start_glyph_bounds(
            &mut ctm,
            &mut bounds,
            face,
            glyph_id,
            FT_COLOR_INCLUDE_ROOT_TRANSFORM,
            &mut active,
        ) {
            Some(bounds)
        } else {
            None
        }
    }

    pub unsafe fn get_svg_glyph_info(
        face: FT_Face,
        is_subpixel: bool,
        sub_x_fixed: i32,
        sub_y_fixed: i32,
        out: &mut FreeTypeSvgGlyphInfo,
    ) -> bool {
        if face.is_null() || (*face).glyph.is_null() {
            return false;
        }
        let slot = (*face).glyph;
        if (*slot).format != FT_GLYPH_FORMAT_SVG || (*slot).other.is_null() {
            return false;
        }
        let ft_svg = &*((*slot).other as *const FT_SVG_DocumentRec);
        out.svg_document = ft_svg.svg_document;
        out.svg_document_length = ft_svg.svg_document_length as usize;
        out.units_per_em = ft_svg.units_per_EM;
        out.matrix = colr::compute_svg_glyph_matrix(
            ft_svg.transform.xx as i64,
            ft_svg.transform.xy as i64,
            ft_svg.transform.yx as i64,
            ft_svg.transform.yy as i64,
            ft_svg.delta.x as i64,
            ft_svg.delta.y as i64,
            ft_svg.metrics.x_scale as i64,
            ft_svg.metrics.y_scale as i64,
            is_subpixel,
            sub_x_fixed,
            sub_y_fixed,
        );
        true
    }

    // ------------------------------------------------------------------------
    // SkScalerContext_FreeType state & methods
    // ------------------------------------------------------------------------

    pub struct ScalerContextInner {
        pub face: FT_Face,
        pub ft_size: FT_Size,
        pub strike_index: i32,
        pub matrix22_scalar: Matrix,
        pub matrix22: FT_Matrix,
        #[allow(dead_code)]
        pub scale_x: f32,
        pub scale_y: f32,
        pub load_glyph_flags: u32,
        pub rec_flags: u16,
        pub do_linear_metrics: bool,
        pub lcd_is_vert: bool,
        pub is_vertical: bool,
        pub degenerate_matrix: bool,
        pub manual_ft_transform: bool,
        pub outline_embolden_divisor: i64,
    }

    impl Drop for ScalerContextInner {
        fn drop(&mut self) {
            unsafe {
                if !self.ft_size.is_null() {
                    let _ = FT_Done_Size(self.ft_size);
                    self.ft_size = ptr::null_mut();
                }
            }
        }
    }

    impl ScalerContextInner {
        pub unsafe fn setup_size(&mut self) -> FT_Error {
            let err = FT_Activate_Size(self.ft_size);
            if err != 0 {
                return err;
            }
            if self.degenerate_matrix {
                FT_Set_Transform(self.face, ptr::null_mut(), ptr::null_mut());
                self.manual_ft_transform = true;
                return 0;
            }
            FT_Set_Transform(self.face, &mut self.matrix22, ptr::null_mut());
            let id = FT_Matrix {
                xx: SK_FIXED_1 as FT_Fixed,
                xy: 0,
                yx: 0,
                yy: SK_FIXED_1 as FT_Fixed,
            };
            if self.matrix22 != id {
                let mut applied = FT_Matrix::default();
                FT_Get_Transform(self.face, &mut applied, ptr::null_mut());
                self.manual_ft_transform = applied != self.matrix22;
            } else {
                self.manual_ft_transform = false;
            }
            0
        }

        pub unsafe fn load_glyph(&mut self, glyph_id: u16, load_flags: u32) -> FT_Error {
            let err = FT_Load_Glyph(self.face, glyph_id as FT_UInt, load_flags as FT_Int32);
            if err == 0 && self.manual_ft_transform && (load_flags & FT_LOAD_IGNORE_TRANSFORM) == 0
            {
                let slot = (*self.face).glyph;
                if (*slot).format == FT_GLYPH_FORMAT_OUTLINE {
                    FT_Outline_Transform(&mut (*slot).outline, &self.matrix22);
                }
                FT_Vector_Transform(&mut (*slot).advance, &self.matrix22);
            }
            err
        }

        pub unsafe fn embolden_if_needed(&mut self, glyph_id: u16) -> bool {
            if (self.rec_flags & SK_SCALER_FLAG_EMBOLDEN) == 0 {
                return false;
            }
            let slot = (*self.face).glyph;
            if (*slot).format == FT_GLYPH_FORMAT_OUTLINE {
                let strength = FT_MulFix(
                    (*self.face).units_per_EM as FT_Long,
                    (*(*self.face).size).metrics.y_scale,
                ) / (self.outline_embolden_divisor as FT_Long);
                FT_Outline_Embolden(&mut (*slot).outline, strength) == 0
            } else if (*slot).format == FT_GLYPH_FORMAT_BITMAP {
                if (*slot).bitmap.buffer.is_null() {
                    let _ = self.load_glyph(glyph_id, self.load_glyph_flags);
                }
                let _ = FT_GlyphSlot_Own_Bitmap(slot);
                FT_Bitmap_Embolden(
                    (*slot).library,
                    &mut (*slot).bitmap,
                    FT_BITMAP_EMBOLDEN_STRENGTH as FT_Pos,
                    0,
                ) == 0
            } else {
                false
            }
        }

        unsafe fn get_bounds_of_current_outline_glyph(&self) -> Option<Rect> {
            let slot = (*self.face).glyph;
            if (*slot).format != FT_GLYPH_FORMAT_OUTLINE || (*slot).outline.n_contours == 0 {
                return None;
            }
            let mut bbox = FT_BBox::default();
            FT_Outline_Get_CBox(&(*slot).outline, &mut bbox);
            flags::compute_outline_glyph_bounds(
                bbox.xMin as i64,
                bbox.yMin as i64,
                bbox.xMax as i64,
                bbox.yMax as i64,
            )
        }

        unsafe fn get_cbox_for_letter(&mut self, letter: u8) -> Option<FT_BBox> {
            let gid = FT_Get_Char_Index(self.face, letter as FT_ULong);
            if gid == 0 {
                return None;
            }
            if self.load_glyph(gid as u16, self.load_glyph_flags) != 0 {
                return None;
            }
            let slot = (*self.face).glyph;
            if (*slot).format != FT_GLYPH_FORMAT_OUTLINE {
                return None;
            }
            if !self.degenerate_matrix {
                let _ = self.embolden_if_needed(gid as u16);
            }
            let mut bbox = FT_BBox::default();
            FT_Outline_Get_CBox(&(*slot).outline, &mut bbox);
            Some(bbox)
        }

        unsafe fn get_colr_v1_bounds(&mut self, glyph_id: u16) -> Option<Rect> {
            let mut clip_box = FT_ClipBox::default();
            if FT_Get_Color_Glyph_ClipBox(self.face, glyph_id as FT_UInt, &mut clip_box) != 0 {
                if self.manual_ft_transform {
                    FT_Vector_Transform(&mut clip_box.bottom_left, &self.matrix22);
                    FT_Vector_Transform(&mut clip_box.top_left, &self.matrix22);
                    FT_Vector_Transform(&mut clip_box.top_right, &self.matrix22);
                    FT_Vector_Transform(&mut clip_box.bottom_right, &self.matrix22);
                }
                return Some(colr::compute_clip_box_bounds([
                    [clip_box.bottom_left.x as i64, clip_box.bottom_left.y as i64],
                    [clip_box.top_left.x as i64, clip_box.top_left.y as i64],
                    [clip_box.top_right.x as i64, clip_box.top_right.y as i64],
                    [
                        clip_box.bottom_right.x as i64,
                        clip_box.bottom_right.y as i64,
                    ],
                ]));
            }
            let mut bounds = compute_colr_v1_bounds(self.face, glyph_id)?;
            if self.setup_size() != 0 {
                return None;
            }
            if self.manual_ft_transform {
                if let Some((mapped, _)) = self.matrix22_scalar.map_rect_non_perspective(bounds) {
                    bounds = mapped;
                }
            }
            Some(bounds)
        }

        unsafe fn should_subpixel_bitmap(
            &self,
            is_subpixel: bool,
            sub_x_fixed: i32,
            sub_y_fixed: i32,
            mat: &Matrix,
        ) -> bool {
            let is_bitmap = (*(*self.face).glyph).format == FT_GLYPH_FORMAT_BITMAP;
            let is_scalable = (((*self.face).face_flags as i64) & FT_FACE_FLAG_SCALABLE) != 0;
            flags::should_subpixel_bitmap(
                is_bitmap,
                is_subpixel,
                sub_x_fixed,
                sub_y_fixed,
                is_scalable,
                mat.is_identity(),
            )
        }

        pub unsafe fn generate_metrics(
            &mut self,
            glyph_id: u16,
            initial_mask_format: u8,
            sub_x_fixed: i32,
            sub_y_fixed: i32,
            is_subpixel: bool,
            out: &mut FreeTypeGlyphMetricsResult,
        ) {
            *out = FreeTypeGlyphMetricsResult {
                mask_format: initial_mask_format,
                ..Default::default()
            };

            if self.setup_size() != 0 {
                return;
            }

            let mut have_layers = false;
            let mut bounds = Rect::make_empty();
            let is_scalable = (((*self.face).face_flags as i64) & FT_FACE_FLAG_SCALABLE) != 0;

            if is_scalable {
                let mut opaque_layer_paint = FT_OpaquePaint {
                    p: ptr::null_mut(),
                    insert_root_transform: 1,
                };
                if FT_Get_Color_Glyph_Paint(
                    self.face,
                    glyph_id as FT_UInt,
                    FT_COLOR_INCLUDE_ROOT_TRANSFORM,
                    &mut opaque_layer_paint,
                ) != 0
                {
                    have_layers = true;
                    out.extra_bits = SCALER_CONTEXT_BITS_COLR_V1;
                    if !self.degenerate_matrix {
                        match self.get_colr_v1_bounds(glyph_id) {
                            Some(b) => bounds = b,
                            None => return,
                        }
                    }
                }

                if !have_layers {
                    let mut iter = FT_LayerIterator {
                        num_layers: 0,
                        layer: 0,
                        p: ptr::null_mut(),
                    };
                    let mut layer_glyph_idx: FT_UInt = 0;
                    let mut layer_color_idx: FT_UInt = 0;
                    let mut lflags = self.load_glyph_flags;
                    lflags |= FT_LOAD_BITMAP_METRICS_ONLY;
                    lflags |= FT_LOAD_NO_BITMAP;
                    lflags &= !FT_LOAD_RENDER;
                    lflags &= !FT_LOAD_COLOR;
                    while FT_Get_Color_Glyph_Layer(
                        self.face,
                        glyph_id as FT_UInt,
                        &mut layer_glyph_idx,
                        &mut layer_color_idx,
                        &mut iter,
                    ) != 0
                    {
                        have_layers = true;
                        if self.load_glyph(layer_glyph_idx as u16, lflags) != 0 {
                            return;
                        }
                        if !self.degenerate_matrix {
                            if let Some(cur_b) = self.get_bounds_of_current_outline_glyph() {
                                bounds.join(cur_b);
                            }
                        }
                    }
                    if have_layers {
                        out.extra_bits = SCALER_CONTEXT_BITS_COLR_V0;
                    }
                }

                if have_layers {
                    out.mask_format = SK_MASK_FORMAT_ARGB32;
                    out.never_request_path = true;
                    flags::update_bounds_for_subpixel(
                        &mut bounds,
                        sub_x_fixed,
                        sub_y_fixed,
                        is_subpixel,
                    );
                }
            }

            if self.load_glyph(glyph_id, self.load_glyph_flags | FT_LOAD_BITMAP_METRICS_ONLY) != 0 {
                return;
            }

            if !have_layers {
                if !self.degenerate_matrix {
                    let _ = self.embolden_if_needed(glyph_id);
                }

                let slot = (*self.face).glyph;
                match (*slot).format {
                    FT_GLYPH_FORMAT_OUTLINE => {
                        if self.degenerate_matrix {
                            return;
                        }
                        if let Some(b) = self.get_bounds_of_current_outline_glyph() {
                            bounds = b;
                        }
                        flags::update_bounds_for_subpixel(
                            &mut bounds,
                            sub_x_fixed,
                            sub_y_fixed,
                            is_subpixel,
                        );
                        flags::update_bounds_for_lcd(
                            &mut bounds,
                            out.mask_format,
                            self.lcd_is_vert,
                        );
                    }
                    FT_GLYPH_FORMAT_BITMAP => {
                        out.never_request_path = true;
                        if (*slot).bitmap.pixel_mode == FT_PIXEL_MODE_BGRA {
                            out.mask_format = SK_MASK_FORMAT_ARGB32;
                        }
                        if self.degenerate_matrix {
                            return;
                        }
                        if self.is_vertical {
                            let mut vec = FT_Vector {
                                x: (*slot).metrics.vertBearingX - (*slot).metrics.horiBearingX,
                                y: -(*slot).metrics.vertBearingY - (*slot).metrics.horiBearingY,
                            };
                            FT_Vector_Transform(&mut vec, &self.matrix22);
                            (*slot).bitmap_left += ft_pos_fdot6_floor(vec.x as i64) as i32;
                            (*slot).bitmap_top += ft_pos_fdot6_floor(vec.y as i64) as i32;
                        }
                        let mut bmp_bounds = Rect {
                            left: (*slot).bitmap_left as f32,
                            top: -((*slot).bitmap_top as f32),
                            right: ((*slot).bitmap_left as f32) + ((*slot).bitmap.width as f32),
                            bottom: (-((*slot).bitmap_top as f32)) + ((*slot).bitmap.rows as f32),
                        };
                        if let Some((mapped, _)) =
                            self.matrix22_scalar.map_rect_non_perspective(bmp_bounds)
                        {
                            bmp_bounds = mapped;
                        }
                        let do_sub = self.should_subpixel_bitmap(
                            is_subpixel,
                            sub_x_fixed,
                            sub_y_fixed,
                            &self.matrix22_scalar,
                        );
                        flags::update_bounds_for_subpixel(
                            &mut bmp_bounds,
                            sub_x_fixed,
                            sub_y_fixed,
                            do_sub,
                        );
                        bounds = bmp_bounds;
                    }
                    FT_GLYPH_FORMAT_SVG => {
                        out.extra_bits = SCALER_CONTEXT_BITS_SVG;
                        out.mask_format = SK_MASK_FORMAT_ARGB32;
                        out.never_request_path = true;
                        if self.degenerate_matrix {
                            return;
                        }
                        out.needs_svg_bounds = true;
                    }
                    _ => return,
                }
            }

            if self.degenerate_matrix {
                return;
            }

            let slot = (*self.face).glyph;
            let adv = flags::compute_glyph_advance(
                self.is_vertical,
                self.do_linear_metrics,
                (*slot).linearHoriAdvance as i64,
                (*slot).linearVertAdvance as i64,
                (*slot).advance.x as i64,
                (*slot).advance.y as i64,
                self.matrix22_scalar.mat[0],
                self.matrix22_scalar.mat[1],
                self.matrix22_scalar.mat[3],
                self.matrix22_scalar.mat[4],
            );
            out.advance_x = adv[0];
            out.advance_y = adv[1];
            out.bounds_left = bounds.left;
            out.bounds_top = bounds.top;
            out.bounds_right = bounds.right;
            out.bounds_bottom = bounds.bottom;
            out.ok = true;
        }

        #[allow(clippy::too_many_arguments)]
        pub unsafe fn prepare_image(
            &mut self,
            glyph_id: u16,
            extra_bits: u16,
            mask_format: u8,
            left: i32,
            top: i32,
            width: i32,
            height: i32,
            row_bytes: usize,
            sub_x_fixed: i32,
            sub_y_fixed: i32,
            is_subpixel: bool,
            image_buf: *mut u8,
            preblend_applicable: bool,
            table_r: *const u8,
            table_g: *const u8,
            table_b: *const u8,
            apply_gamma_to_a8: bool,
            pm_is_bgra: bool,
            out: &mut FreeTypeGenerateImageResult,
        ) {
            *out = FreeTypeGenerateImageResult::default();
            let img_size = row_bytes * (height.max(0) as usize);
            if self.degenerate_matrix || self.setup_size() != 0 {
                if !image_buf.is_null() && img_size > 0 {
                    ptr::write_bytes(image_buf, 0, img_size);
                }
                return;
            }

            if extra_bits == SCALER_CONTEXT_BITS_COLR_V0 {
                out.status = 1;
                return;
            }
            if extra_bits == SCALER_CONTEXT_BITS_COLR_V1 {
                out.status = 2;
                return;
            }
            if extra_bits == SCALER_CONTEXT_BITS_SVG {
                if self.load_glyph(glyph_id, self.load_glyph_flags) != 0 {
                    return;
                }
                out.status = 3;
                return;
            }

            if self.load_glyph(glyph_id, self.load_glyph_flags) != 0 {
                if !image_buf.is_null() && img_size > 0 {
                    ptr::write_bytes(image_buf, 0, img_size);
                }
                return;
            }
            let _ = self.embolden_if_needed(glyph_id);

            let mut bitmap_matrix = self.matrix22_scalar;
            if self.should_subpixel_bitmap(is_subpixel, sub_x_fixed, sub_y_fixed, &bitmap_matrix) {
                bitmap_matrix.post_translate(
                    fixed_to_scalar(sub_x_fixed),
                    fixed_to_scalar(sub_y_fixed),
                );
            }

            utils_generate_glyph_image(
                self.face,
                self.rec_flags,
                mask_format,
                left,
                top,
                width,
                height,
                row_bytes,
                sub_x_fixed,
                sub_y_fixed,
                bitmap_matrix.is_identity(),
                image_buf,
                preblend_applicable,
                table_r,
                table_g,
                table_b,
                apply_gamma_to_a8,
                pm_is_bgra,
                out,
            );
            if out.status == 4 {
                out.bitmap_transform = bitmap_matrix.mat;
            }
        }

        pub unsafe fn generate_path(
            &mut self,
            glyph_id: u16,
            cb: &FreeTypePathCallbacks,
            out_modified: &mut bool,
            out_empty_degenerate: &mut bool,
            out_offset_x: &mut f32,
            out_offset_y: &mut f32,
        ) -> bool {
            *out_modified = false;
            *out_empty_degenerate = false;
            *out_offset_x = 0.0;
            *out_offset_y = 0.0;

            if (((*self.face).face_flags as i64) & FT_FACE_FLAG_SCALABLE) == 0
                || self.setup_size() != 0
            {
                return false;
            }

            let mut lflags = self.load_glyph_flags;
            lflags |= FT_LOAD_NO_BITMAP;
            lflags &= !FT_LOAD_RENDER;

            if self.load_glyph(glyph_id, lflags) != 0
                || (*(*self.face).glyph).format != FT_GLYPH_FORMAT_OUTLINE
            {
                return false;
            }

            if self.degenerate_matrix {
                *out_empty_degenerate = true;
                return true;
            }

            let mut modified = self.embolden_if_needed(glyph_id);
            let Some(verbs) = decompose_slot_outline_verbs(self.face) else {
                return false;
            };
            emit_verbs_to_callbacks(&verbs, cb);

            if self.is_vertical {
                let slot = (*self.face).glyph;
                let mut vec = FT_Vector {
                    x: (*slot).metrics.vertBearingX - (*slot).metrics.horiBearingX,
                    y: -(*slot).metrics.vertBearingY - (*slot).metrics.horiBearingY,
                };
                FT_Vector_Transform(&mut vec, &self.matrix22);
                *out_offset_x = skia_rs_freetype::fixed::ft_pos_fdot6_to_scalar(vec.x as i64);
                *out_offset_y = -skia_rs_freetype::fixed::ft_pos_fdot6_to_scalar(vec.y as i64);
                modified = true;
            }

            *out_modified = modified;
            true
        }

        pub unsafe fn generate_font_metrics(&mut self, out: &mut FreeTypeFontMetrics) {
            *out = FreeTypeFontMetrics::default();
            if self.setup_size() != 0 {
                return;
            }

            let face = self.face;
            let upem = get_units_per_em(face);

            let os2_ptr = FT_Get_Sfnt_Table(face, FT_SFNT_OS2) as *const TT_OS2;
            let os2 = if !os2_ptr.is_null() {
                Some(Os2MetricsInfo {
                    version: (*os2_ptr).version,
                    x_avg_char_width: (*os2_ptr).xAvgCharWidth,
                    y_strikeout_size: (*os2_ptr).yStrikeoutSize,
                    y_strikeout_position: (*os2_ptr).yStrikeoutPosition,
                    fs_selection: (*os2_ptr).fsSelection,
                    s_typo_ascender: (*os2_ptr).sTypoAscender,
                    s_typo_descender: (*os2_ptr).sTypoDescender,
                    s_typo_line_gap: (*os2_ptr).sTypoLineGap,
                    s_x_height: (*os2_ptr).sxHeight,
                    s_cap_height: (*os2_ptr).sCapHeight,
                })
            } else {
                None
            };

            let face_flags = (*face).face_flags as i64;
            let mut cbox_x_ymax = None;
            let mut cbox_h_ymax = None;
            let mut bitmap_strike = None;

            if (face_flags & FT_FACE_FLAG_SCALABLE) != 0 {
                let has_x_height = os2.map_or(false, |o| o.s_x_height != 0);
                let has_cap_height =
                    os2.map_or(false, |o| o.version != 0xFFFF && o.version >= 2 && o.s_cap_height != 0);
                if !has_x_height {
                    if let Some(bb) = self.get_cbox_for_letter(b'x') {
                        cbox_x_ymax = Some(bb.yMax as i64);
                    }
                }
                if !has_cap_height {
                    if let Some(bb) = self.get_cbox_for_letter(b'H') {
                        cbox_h_ymax = Some(bb.yMax as i64);
                    }
                }
            } else if self.strike_index != -1 {
                let sm = (*(*face).size).metrics;
                let strike = *(*face).available_sizes.add(self.strike_index as usize);
                let post_ptr = FT_Get_Sfnt_Table(face, FT_SFNT_POST) as *const TT_Postscript;
                let (post_ut, post_up) = if !post_ptr.is_null() {
                    (
                        Some((*post_ptr).underlineThickness),
                        Some((*post_ptr).underlinePosition),
                    )
                } else {
                    (None, None)
                };
                bitmap_strike = Some(BitmapStrikeMetricsInfo {
                    x_ppem: sm.x_ppem,
                    y_ppem: sm.y_ppem,
                    ascender: sm.ascender as i64,
                    descender: sm.descender as i64,
                    height: sm.height as i64,
                    strike_width: strike.width,
                    post_underline_thickness: post_ut,
                    post_underline_position: post_up,
                });
            }

            let input = FontMetricsInput {
                face_flags,
                upem,
                scale_y: self.scale_y,
                ascender: (*face).ascender,
                descender: (*face).descender,
                height: (*face).height,
                bbox_x_min: (*face).bbox.xMin as i64,
                bbox_y_min: (*face).bbox.yMin as i64,
                bbox_x_max: (*face).bbox.xMax as i64,
                bbox_y_max: (*face).bbox.yMax as i64,
                underline_position: (*face).underline_position,
                underline_thickness: (*face).underline_thickness,
                os2,
                cbox_x_ymax,
                cbox_h_ymax,
                bitmap_strike,
            };
            let res = metrics::compute_font_metrics(&input);
            *out = FreeTypeFontMetrics {
                flags: res.flags,
                top: res.top,
                ascent: res.ascent,
                descent: res.descent,
                bottom: res.bottom,
                leading: res.leading,
                avg_char_width: res.avg_char_width,
                max_char_width: res.max_char_width,
                x_min: res.x_min,
                x_max: res.x_max,
                x_height: res.x_height,
                cap_height: res.cap_height,
                underline_thickness: res.underline_thickness,
                underline_position: res.underline_position,
                strikeout_thickness: res.strikeout_thickness,
                strikeout_position: res.strikeout_position,
            };
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn scaler_create(
        face: FT_Face,
        mask_format: u8,
        hinting: u8,
        rec_flags: u16,
        is_vertical: bool,
        is_android_framework: bool,
        has_svg_decoder_factory: bool,
        compute_succeeded: bool,
        scale_x: f32,
        scale_y: f32,
        mat22_in: &[f32; 9],
        outline_embolden_divisor: i32,
    ) -> *mut FreeTypeScalerHandle {
        if face.is_null() {
            return ptr::null_mut();
        }

        let lcd_is_vert = (rec_flags & SK_SCALER_FLAG_LCD_VERTICAL) != 0;
        let (mut load_flags, mut linear_metrics) = flags::compute_load_glyph_flags(
            mask_format,
            hinting,
            rec_flags,
            is_vertical,
            is_android_framework,
        );

        let mut ft_size: FT_Size = ptr::null_mut();
        if FT_New_Size(face, &mut ft_size) != 0 || ft_size.is_null() {
            return ptr::null_mut();
        }
        if FT_Activate_Size(ft_size) != 0 {
            let _ = FT_Done_Size(ft_size);
            return ptr::null_mut();
        }

        let mut matrix22_scalar = Matrix::identity();
        matrix22_scalar.set9(mat22_in);

        let (scale_x_fdot6, scale_y_fdot6) = flags::clamp_char_size_fdot6(scale_x, scale_y);
        let mut strike_index = -1i32;

        let face_flags = (*face).face_flags as i64;
        if (face_flags & FT_FACE_FLAG_SCALABLE) != 0 {
            if FT_Set_Char_Size(
                face,
                scale_x_fdot6 as FT_F26Dot6,
                scale_y_fdot6 as FT_F26Dot6,
                72,
                72,
            ) != 0
            {
                let _ = FT_Done_Size(ft_size);
                return ptr::null_mut();
            }
            let ftmetrics = (*(*face).size).metrics;
            flags::adjust_small_scalable_matrix(
                &mut matrix22_scalar,
                scale_x,
                scale_y,
                (*face).units_per_EM,
                ftmetrics.x_scale as i64,
                ftmetrics.y_scale as i64,
            );
            if has_svg_decoder_factory {
                load_flags |= FT_LOAD_COLOR;
            }
        } else if (face_flags & FT_FACE_FLAG_FIXED_SIZES) != 0 {
            let n = (*face).num_fixed_sizes.max(0) as usize;
            let mut ppems = Vec::with_capacity(n);
            for i in 0..n {
                ppems.push((*(*face).available_sizes.add(i)).y_ppem as i64);
            }
            strike_index = flags::choose_bitmap_strike(&ppems, scale_y_fdot6 as i64);
            if strike_index == -1 {
                let _ = FT_Done_Size(ft_size);
                return ptr::null_mut();
            }
            if FT_Select_Size(face, strike_index) != 0 {
                let _ = FT_Done_Size(ft_size);
                return ptr::null_mut();
            }
            let sm = (*(*face).size).metrics;
            matrix22_scalar.pre_scale(
                scale_x / (sm.x_ppem as f32),
                scale_y / (sm.y_ppem as f32),
            );
            linear_metrics = false;
            load_flags &= !FT_LOAD_NO_BITMAP;
            load_flags |= FT_LOAD_COLOR;
        } else {
            let _ = FT_Done_Size(ft_size);
            return ptr::null_mut();
        }

        let (m22, degenerate_matrix) = flags::matrix22_from_sk_matrix(
            matrix22_scalar.mat[0],
            matrix22_scalar.mat[1],
            matrix22_scalar.mat[3],
            matrix22_scalar.mat[4],
            compute_succeeded,
        );
        let ft_mat = FT_Matrix {
            xx: m22.xx as FT_Fixed,
            xy: m22.xy as FT_Fixed,
            yx: m22.yx as FT_Fixed,
            yy: m22.yy as FT_Fixed,
        };

        let inner = Box::new(ScalerContextInner {
            face,
            ft_size,
            strike_index,
            matrix22_scalar,
            matrix22: ft_mat,
            scale_x,
            scale_y,
            load_glyph_flags: load_flags,
            rec_flags,
            do_linear_metrics: linear_metrics,
            lcd_is_vert,
            is_vertical,
            degenerate_matrix,
            manual_ft_transform: false,
            outline_embolden_divisor: outline_embolden_divisor.max(1) as i64,
        });
        Box::into_raw(inner) as *mut FreeTypeScalerHandle
    }

    // ------------------------------------------------------------------------
    // SkFontScanner_FreeType helpers
    // ------------------------------------------------------------------------

    pub unsafe fn scanner_scan_file(
        lib: FT_Library,
        stream: &FreeTypeStreamDesc,
        out_num_faces: *mut i32,
    ) -> bool {
        let mut ft_stream = None;
        let mut adapter = None;
        let face = open_face_with_stream(lib, stream, -1, &mut ft_stream, &mut adapter);
        if face.is_null() {
            return false;
        }
        if !out_num_faces.is_null() {
            *out_num_faces = (*face).num_faces as i32;
        }
        let _ = FT_Done_Face(face);
        true
    }

    pub unsafe fn scanner_scan_face(
        lib: FT_Library,
        stream: &FreeTypeStreamDesc,
        face_index: i32,
        out_num_instances: *mut i32,
    ) -> bool {
        let mut ft_stream = None;
        let mut adapter = None;
        let face =
            open_face_with_stream(lib, stream, -(face_index + 1), &mut ft_stream, &mut adapter);
        if face.is_null() {
            return false;
        }
        if !out_num_instances.is_null() {
            *out_num_instances = ((*face).style_flags >> 16) as i32;
        }
        let _ = FT_Done_Face(face);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn scanner_scan_instance(
        lib: FT_Library,
        stream: &FreeTypeStreamDesc,
        face_index: i32,
        instance_index: i32,
        want_name: bool,
        want_axes: bool,
        want_position: bool,
        out: &mut FreeTypeScanInstanceResult,
    ) -> bool {
        *out = FreeTypeScanInstanceResult::default();
        let mut ft_stream = None;
        let mut adapter = None;
        let ttc_index = (instance_index << 16) + face_index;
        let face = open_face_with_stream(lib, stream, ttc_index, &mut ft_stream, &mut adapter);
        if face.is_null() {
            return false;
        }

        let has_axes = (((*face).face_flags as i64) & FT_FACE_FLAG_MULTIPLE_MASTERS) != 0;
        let os2_ptr = FT_Get_Sfnt_Table(face, FT_SFNT_OS2) as *const TT_OS2;
        let os2 = if !os2_ptr.is_null() && (*os2_ptr).version != 0xFFFF {
            Some(ScanOs2Style {
                weight_class: (*os2_ptr).usWeightClass,
                width_class: (*os2_ptr).usWidthClass,
                fs_selection: (*os2_ptr).fsSelection,
            })
        } else {
            None
        };

        let fetched_axes: Option<Vec<AxisDef>> = if has_axes {
            get_axes(face)
        } else {
            Some(Vec::new())
        };
        let mut var_coords_i64: Option<Vec<i64>> = None;
        let mut pos_vec: Vec<FreeTypeAxisCoord> = Vec::new();

        if has_axes {
            if let Some(defs) = fetched_axes.as_ref() {
                let n = defs.len();
                if n > 0 {
                    let mut raw = vec![0 as FT_Fixed; n];
                    if FT_Get_Var_Design_Coordinates(face, n as FT_UInt, raw.as_mut_ptr()) == 0 {
                        var_coords_i64 = Some(raw.iter().map(|&v| v as i64).collect());
                        if want_position {
                            pos_vec = defs
                                .iter()
                                .zip(raw.iter())
                                .map(|(d, &r)| FreeTypeAxisCoord {
                                    axis: d.tag,
                                    value: ft_fixed_to_scalar(r as i64),
                                })
                                .collect();
                        }
                    } else if want_position {
                        let _ = FT_Done_Face(face);
                        return false;
                    }
                }
            }
        }

        let mut ps_weight_owned: Option<String> = None;
        if os2.is_none() && !has_axes {
            let mut ps_info: PS_FontInfoRec = mem::zeroed();
            if FT_Get_PS_Font_Info(face, &mut ps_info) == 0 && !ps_info.weight.is_null() {
                if let Ok(s) = CStr::from_ptr(ps_info.weight).to_str() {
                    ps_weight_owned = Some(s.to_owned());
                }
            }
        }

        let resolved_style = variation::resolve_scan_instance_style(
            (*face).style_flags as i64,
            os2,
            has_axes,
            fetched_axes.as_deref().unwrap_or(&[]),
            var_coords_i64.as_deref(),
            ps_weight_owned.as_deref(),
        );

        let mut out_axes_vec: Vec<FreeTypeAxisDef> = Vec::new();
        if want_axes {
            let Some(defs) = fetched_axes else {
                let _ = FT_Done_Face(face);
                return false;
            };
            out_axes_vec = defs
                .into_iter()
                .map(|a| FreeTypeAxisDef {
                    tag: a.tag,
                    min: a.min,
                    def: a.def,
                    max: a.max,
                    hidden: false,
                })
                .collect();
        }

        if want_name && !(*face).family_name.is_null() {
            let bytes = CStr::from_ptr((*face).family_name).to_bytes().to_vec();
            out.family_name = FreeTypeBytes::from_vec(bytes);
        }

        out.style = FreeTypeFontStyle {
            weight: resolved_style.weight,
            width: resolved_style.width,
            slant: resolved_style.slant,
        };
        out.is_fixed_pitch = (((*face).face_flags as i64) & FT_FACE_FLAG_FIXED_WIDTH) != 0;

        if !out_axes_vec.is_empty() {
            out.axes_ptr = out_axes_vec.as_mut_ptr();
            out.axes_len = out_axes_vec.len();
            out.axes_cap = out_axes_vec.capacity();
            mem::forget(out_axes_vec);
        }
        if !pos_vec.is_empty() {
            out.pos_ptr = pos_vec.as_mut_ptr();
            out.pos_len = pos_vec.len();
            out.pos_cap = pos_vec.capacity();
            mem::forget(pos_vec);
        }

        let _ = FT_Done_Face(face);
        out.ok = true;
        true
    }

    pub unsafe fn get_glyph_to_unicode_map(face: FT_Face, dst: &mut [i32]) {
        if face.is_null() || dst.is_empty() {
            return;
        }
        let num_glyphs = dst.len().min((*face).num_glyphs.max(0) as usize);
        if num_glyphs == 0 {
            return;
        }
        dst.fill(0);
        let mut gindex: FT_UInt = 0;
        let mut char_code = FT_Get_First_Char(face, &mut gindex);
        while gindex != 0 {
            let gi = gindex as usize;
            if gi < num_glyphs && dst[gi] == 0 {
                dst[gi] = char_code as i32;
            }
            char_code = FT_Get_Next_Char(face, char_code, &mut gindex);
        }
    }

    pub unsafe fn get_postscript_glyph_names(
        face: FT_Face,
        ctx: *mut c_void,
        cb: FreeTypeStringCallback,
    ) {
        if face.is_null() {
            return;
        }
        let num_glyphs = (*face).num_glyphs.max(0) as usize;
        if (((*face).face_flags as i64) & FT_FACE_FLAG_GLYPH_NAMES) != 0 {
            for gid in 0..num_glyphs {
                let mut buf = [0u8; 128];
                let _ = FT_Get_Glyph_Name(
                    face,
                    gid as FT_UInt,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as FT_UInt,
                );
                buf[127] = 0;
                cb(ctx, gid, buf.as_ptr() as *const c_char);
            }
        }
    }

    pub unsafe fn get_kerning_pair_adjustments(
        face: FT_Face,
        glyphs: &[u16],
        adjustments: &mut [i32],
    ) -> bool {
        if face.is_null()
            || (((*face).face_flags as i64) & FT_FACE_FLAG_KERNING) == 0
            || glyphs.len() != adjustments.len() + 1
        {
            return false;
        }
        for i in 0..adjustments.len() {
            let mut delta = FT_Vector::default();
            if FT_Get_Kerning(
                face,
                glyphs[i] as FT_UInt,
                glyphs[i + 1] as FT_UInt,
                FT_KERNING_UNSCALED,
                &mut delta,
            ) != 0
            {
                return false;
            }
            adjustments[i] = delta.x as i32;
        }
        true
    }

    pub unsafe fn get_table_tags(face: FT_Face, tags: Option<&mut [u32]>) -> i32 {
        if face.is_null() {
            return 0;
        }
        let mut table_count: FT_ULong = 0;
        if FT_Sfnt_Table_Info(face, 0, ptr::null_mut(), &mut table_count) != 0 {
            return 0;
        }
        if let Some(dst) = tags {
            let count = (table_count as usize).min(dst.len());
            for (idx, slot) in dst.iter_mut().take(count).enumerate() {
                let mut tag: FT_ULong = 0;
                let mut len: FT_ULong = 0;
                if FT_Sfnt_Table_Info(face, idx as FT_UInt, &mut tag, &mut len) != 0 {
                    return 0;
                }
                *slot = tag as u32;
            }
        }
        table_count as i32
    }

    pub unsafe fn get_table_data(
        face: FT_Face,
        tag: u32,
        offset: usize,
        length: usize,
        data: *mut u8,
    ) -> usize {
        if face.is_null() {
            return 0;
        }
        let mut table_length: FT_ULong = 0;
        if FT_Load_Sfnt_Table(face, tag as FT_ULong, 0, ptr::null_mut(), &mut table_length) != 0 {
            return 0;
        }
        if (offset as FT_ULong) > table_length {
            return 0;
        }
        let mut size = (length as FT_ULong).min(table_length - (offset as FT_ULong));
        if !data.is_null()
            && FT_Load_Sfnt_Table(face, tag as FT_ULong, offset as FT_Long, data, &mut size) != 0
        {
            return 0;
        }
        size as usize
    }

    pub unsafe fn copy_table_data(face: FT_Face, tag: u32, out: &mut FreeTypeBytes) -> bool {
        *out = FreeTypeBytes::empty();
        if face.is_null() {
            return false;
        }
        let mut table_length: FT_ULong = 0;
        if FT_Load_Sfnt_Table(face, tag as FT_ULong, 0, ptr::null_mut(), &mut table_length) != 0 {
            return false;
        }
        let mut buf = vec![0u8; table_length as usize];
        if FT_Load_Sfnt_Table(
            face,
            tag as FT_ULong,
            0,
            buf.as_mut_ptr(),
            &mut table_length,
        ) != 0
        {
            return false;
        }
        buf.truncate(table_length as usize);
        *out = FreeTypeBytes::from_vec(buf);
        true
    }
}

// ============================================================================
// Exported `skia_rs_freetype_*` C FFI entry points
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_free_bytes(buf: FreeTypeBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_free_scan_instance(res: FreeTypeScanInstanceResult) {
    skia_rs_freetype_free_bytes(res.family_name);
    if !res.axes_ptr.is_null() && res.axes_cap > 0 {
        drop(Vec::from_raw_parts(res.axes_ptr, res.axes_len, res.axes_cap));
    }
    if !res.pos_ptr.is_null() && res.pos_cap > 0 {
        drop(Vec::from_raw_parts(res.pos_ptr, res.pos_len, res.pos_cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_error_string(err: i32) -> *const c_char {
    #[cfg(feature = "freetype")]
    {
        let p = ft_sys::FT_Error_String(err);
        if !p.is_null() {
            return p;
        }
    }
    #[cfg(not(feature = "freetype"))]
    let _ = err;
    b"\0".as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_library_new(set_lcd_filter: bool) -> *mut c_void {
    #[cfg(feature = "freetype")]
    {
        ft_impl::library_new(set_lcd_filter) as *mut c_void
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = set_lcd_filter;
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_library_destroy(lib: *mut c_void) {
    #[cfg(feature = "freetype")]
    {
        ft_impl::library_destroy(lib as ft_sys::FT_Library);
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = lib;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_face_create(
    stream: *const FreeTypeStreamDesc,
    ttc_index: i32,
    axes: *const i32,
    axis_count: i32,
    palette_index: i32,
    palette_overrides: *const FreeTypePaletteOverride,
    palette_override_count: i32,
) -> *mut FreeTypeFaceHandle {
    #[cfg(feature = "freetype")]
    {
        if stream.is_null() {
            return ptr::null_mut();
        }
        let axes_slice = if !axes.is_null() && axis_count > 0 {
            slice::from_raw_parts(axes, axis_count as usize)
        } else {
            &[]
        };
        let ov_slice = if !palette_overrides.is_null() && palette_override_count > 0 {
            slice::from_raw_parts(palette_overrides, palette_override_count as usize)
        } else {
            &[]
        };
        ft_impl::face_create(&*stream, ttc_index, axes_slice, palette_index, ov_slice)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            stream,
            ttc_index,
            axes,
            axis_count,
            palette_index,
            palette_overrides,
            palette_override_count,
        );
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_face_destroy(handle: *mut FreeTypeFaceHandle) {
    #[cfg(feature = "freetype")]
    {
        if !handle.is_null() {
            drop(Box::from_raw(handle as *mut ft_impl::FaceRecInner));
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = handle;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_face_raw(handle: *const FreeTypeFaceHandle) -> *mut c_void {
    #[cfg(feature = "freetype")]
    {
        if handle.is_null() {
            return ptr::null_mut();
        }
        (*(handle as *const ft_impl::FaceRecInner)).face as *mut c_void
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = handle;
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_face_palette(
    handle: *const FreeTypeFaceHandle,
    out_count: *mut usize,
) -> *const u32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    #[cfg(feature = "freetype")]
    {
        if handle.is_null() {
            return ptr::null();
        }
        let inner = &*(handle as *const ft_impl::FaceRecInner);
        if !out_count.is_null() {
            *out_count = inner.palette.len();
        }
        if inner.palette.is_empty() {
            ptr::null()
        } else {
            inner.palette.as_ptr()
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = handle;
        ptr::null()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_units_per_em(face: *mut c_void) -> i32 {
    #[cfg(feature = "freetype")]
    {
        ft_impl::get_units_per_em(face as ft_sys::FT_Face)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = face;
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_advanced_metrics(
    face: *mut c_void,
    header_bytes: *const u8,
    header_len: usize,
    out: *mut FreeTypeAdvancedMetrics,
) -> bool {
    if out.is_null() {
        return false;
    }
    #[cfg(feature = "freetype")]
    {
        let hdr = if !header_bytes.is_null() && header_len > 0 {
            slice::from_raw_parts(header_bytes, header_len)
        } else {
            &[]
        };
        ft_impl::get_advanced_metrics(face as ft_sys::FT_Face, hdr, &mut *out)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, header_bytes, header_len);
        *out = FreeTypeAdvancedMetrics::default();
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_glyph_to_unicode_map(
    face: *mut c_void,
    dst: *mut i32,
    dst_len: usize,
) {
    #[cfg(feature = "freetype")]
    {
        if !dst.is_null() && dst_len > 0 {
            let s = slice::from_raw_parts_mut(dst, dst_len);
            ft_impl::get_glyph_to_unicode_map(face as ft_sys::FT_Face, s);
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, dst, dst_len);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_postscript_glyph_names(
    face: *mut c_void,
    ctx: *mut c_void,
    cb: Option<FreeTypeStringCallback>,
) {
    #[cfg(feature = "freetype")]
    {
        if let Some(f) = cb {
            ft_impl::get_postscript_glyph_names(face as ft_sys::FT_Face, ctx, f);
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, ctx, cb);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_postscript_name(
    face: *mut c_void,
    out: *mut FreeTypeBytes,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        let f = face as ft_sys::FT_Face;
        if f.is_null() {
            return false;
        }
        let ps = ft_sys::FT_Get_Postscript_Name(f);
        if ps.is_null() {
            return false;
        }
        if !out.is_null() {
            let bytes = std::ffi::CStr::from_ptr(ps).to_bytes().to_vec();
            *out = FreeTypeBytes::from_vec(bytes);
        }
        true
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, out);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_kerning_pair_adjustments(
    face: *mut c_void,
    glyphs: *const u16,
    glyph_count: usize,
    adjustments: *mut i32,
    adj_count: usize,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if glyphs.is_null() || adjustments.is_null() {
            return false;
        }
        let g = slice::from_raw_parts(glyphs, glyph_count);
        let a = slice::from_raw_parts_mut(adjustments, adj_count);
        ft_impl::get_kerning_pair_adjustments(face as ft_sys::FT_Face, g, a)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, glyphs, glyph_count, adjustments, adj_count);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_char_index(face: *mut c_void, codepoint: u32) -> u16 {
    #[cfg(feature = "freetype")]
    {
        let f = face as ft_sys::FT_Face;
        if f.is_null() {
            return 0;
        }
        ft_sys::FT_Get_Char_Index(f, codepoint as ft_sys::FT_ULong) as u16
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, codepoint);
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_count_glyphs(face: *mut c_void) -> i32 {
    #[cfg(feature = "freetype")]
    {
        let f = face as ft_sys::FT_Face;
        if f.is_null() {
            0
        } else {
            (*f).num_glyphs as i32
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = face;
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_variation_design_position(
    face: *mut c_void,
    coords: *mut FreeTypeAxisCoord,
    coord_count: usize,
) -> i32 {
    #[cfg(feature = "freetype")]
    {
        let s = if !coords.is_null() && coord_count > 0 {
            Some(slice::from_raw_parts_mut(coords, coord_count))
        } else {
            None
        };
        ft_impl::get_variation_design_position(face as ft_sys::FT_Face, s)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, coords, coord_count);
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_variation_design_parameters(
    face: *mut c_void,
    params: *mut FreeTypeAxisDef,
    param_count: usize,
) -> i32 {
    #[cfg(feature = "freetype")]
    {
        let s = if !params.is_null() && param_count > 0 {
            Some(slice::from_raw_parts_mut(params, param_count))
        } else {
            None
        };
        ft_impl::get_variation_design_parameters(face as ft_sys::FT_Face, s)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, params, param_count);
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_table_tags(
    face: *mut c_void,
    tags: *mut u32,
    tag_count: usize,
) -> i32 {
    #[cfg(feature = "freetype")]
    {
        let s = if !tags.is_null() && tag_count > 0 {
            Some(slice::from_raw_parts_mut(tags, tag_count))
        } else {
            None
        };
        ft_impl::get_table_tags(face as ft_sys::FT_Face, s)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, tags, tag_count);
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_get_table_data(
    face: *mut c_void,
    tag: u32,
    offset: usize,
    length: usize,
    data: *mut u8,
) -> usize {
    #[cfg(feature = "freetype")]
    {
        ft_impl::get_table_data(face as ft_sys::FT_Face, tag, offset, length, data)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, tag, offset, length, data);
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_copy_table_data(
    face: *mut c_void,
    tag: u32,
    out: *mut FreeTypeBytes,
) -> bool {
    if out.is_null() {
        return false;
    }
    #[cfg(feature = "freetype")]
    {
        ft_impl::copy_table_data(face as ft_sys::FT_Face, tag, &mut *out)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, tag);
        *out = FreeTypeBytes::empty();
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_filter_rec(
    text_size: f32,
    pre_skew_x: f32,
    post00: f32,
    post01: f32,
    post10: f32,
    post11: f32,
    mask_format: u8,
    hinting: u8,
    apply_gamma_to_a8: bool,
    use_freetype_embolden: bool,
) -> FreeTypeFilterRecResult {
    let r = flags::filter_scaler_rec(
        text_size,
        pre_skew_x,
        [[post00, post01], [post10, post11]],
        mask_format,
        hinting,
        apply_gamma_to_a8,
        use_freetype_embolden,
    );
    FreeTypeFilterRecResult {
        text_size: r.text_size,
        hinting: r.hinting,
        use_stroke_for_fake_bold: r.use_stroke_for_fake_bold,
        ignore_pre_blend: r.ignore_pre_blend,
    }
}

// ============================================================================
// SkScalerContext_FreeType FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_create(
    face: *mut c_void,
    mask_format: u8,
    hinting: u8,
    flags: u16,
    is_vertical: bool,
    is_android_framework: bool,
    has_svg_decoder_factory: bool,
    compute_succeeded: bool,
    scale_x: f32,
    scale_y: f32,
    mat22_in: *const f32,
    outline_embolden_divisor: i32,
) -> *mut FreeTypeScalerHandle {
    #[cfg(feature = "freetype")]
    {
        if mat22_in.is_null() {
            return ptr::null_mut();
        }
        let m = &*(mat22_in as *const [f32; 9]);
        ft_impl::scaler_create(
            face as ft_sys::FT_Face,
            mask_format,
            hinting,
            flags,
            is_vertical,
            is_android_framework,
            has_svg_decoder_factory,
            compute_succeeded,
            scale_x,
            scale_y,
            m,
            outline_embolden_divisor,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            face,
            mask_format,
            hinting,
            flags,
            is_vertical,
            is_android_framework,
            has_svg_decoder_factory,
            compute_succeeded,
            scale_x,
            scale_y,
            mat22_in,
            outline_embolden_divisor,
        );
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_destroy(scaler: *mut FreeTypeScalerHandle) {
    #[cfg(feature = "freetype")]
    {
        if !scaler.is_null() {
            drop(Box::from_raw(scaler as *mut ft_impl::ScalerContextInner));
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = scaler;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_load_flags(
    scaler: *const FreeTypeScalerHandle,
) -> u32 {
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null() {
            0
        } else {
            (*(scaler as *const ft_impl::ScalerContextInner)).load_glyph_flags
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = scaler;
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_setup_size(
    scaler: *mut FreeTypeScalerHandle,
) -> i32 {
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null() {
            return -1;
        }
        (*(scaler as *mut ft_impl::ScalerContextInner)).setup_size()
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = scaler;
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_load_glyph(
    scaler: *mut FreeTypeScalerHandle,
    glyph_id: u16,
    load_flags: u32,
) -> i32 {
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null() {
            return -1;
        }
        (*(scaler as *mut ft_impl::ScalerContextInner)).load_glyph(glyph_id, load_flags)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (scaler, glyph_id, load_flags);
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_generate_metrics(
    scaler: *mut FreeTypeScalerHandle,
    glyph_id: u16,
    mask_format: u8,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    is_subpixel: bool,
    out: *mut FreeTypeGlyphMetricsResult,
) {
    if out.is_null() {
        return;
    }
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null() {
            *out = FreeTypeGlyphMetricsResult::default();
            return;
        }
        (*(scaler as *mut ft_impl::ScalerContextInner)).generate_metrics(
            glyph_id,
            mask_format,
            sub_x_fixed,
            sub_y_fixed,
            is_subpixel,
            &mut *out,
        );
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (scaler, glyph_id, mask_format, sub_x_fixed, sub_y_fixed, is_subpixel);
        *out = FreeTypeGlyphMetricsResult::default();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_prepare_image(
    scaler: *mut FreeTypeScalerHandle,
    glyph_id: u16,
    extra_bits: u16,
    mask_format: u8,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    row_bytes: usize,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    is_subpixel: bool,
    image_buf: *mut u8,
    preblend_applicable: bool,
    table_r: *const u8,
    table_g: *const u8,
    table_b: *const u8,
    apply_gamma_to_a8: bool,
    pm_is_bgra: bool,
    out: *mut FreeTypeGenerateImageResult,
) {
    if out.is_null() {
        return;
    }
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null() {
            *out = FreeTypeGenerateImageResult::default();
            return;
        }
        (*(scaler as *mut ft_impl::ScalerContextInner)).prepare_image(
            glyph_id,
            extra_bits,
            mask_format,
            left,
            top,
            width,
            height,
            row_bytes,
            sub_x_fixed,
            sub_y_fixed,
            is_subpixel,
            image_buf,
            preblend_applicable,
            table_r,
            table_g,
            table_b,
            apply_gamma_to_a8,
            pm_is_bgra,
            &mut *out,
        );
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            scaler,
            glyph_id,
            extra_bits,
            mask_format,
            left,
            top,
            width,
            height,
            row_bytes,
            sub_x_fixed,
            sub_y_fixed,
            is_subpixel,
            image_buf,
            preblend_applicable,
            table_r,
            table_g,
            table_b,
            apply_gamma_to_a8,
            pm_is_bgra,
        );
        *out = FreeTypeGenerateImageResult::default();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_generate_path(
    scaler: *mut FreeTypeScalerHandle,
    glyph_id: u16,
    cb: *const FreeTypePathCallbacks,
    out_modified: *mut bool,
    out_empty_degenerate: *mut bool,
    out_offset_x: *mut f32,
    out_offset_y: *mut f32,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null()
            || cb.is_null()
            || out_modified.is_null()
            || out_empty_degenerate.is_null()
            || out_offset_x.is_null()
            || out_offset_y.is_null()
        {
            return false;
        }
        (*(scaler as *mut ft_impl::ScalerContextInner)).generate_path(
            glyph_id,
            &*cb,
            &mut *out_modified,
            &mut *out_empty_degenerate,
            &mut *out_offset_x,
            &mut *out_offset_y,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            scaler,
            glyph_id,
            cb,
            out_modified,
            out_empty_degenerate,
            out_offset_x,
            out_offset_y,
        );
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scaler_generate_font_metrics(
    scaler: *mut FreeTypeScalerHandle,
    out: *mut FreeTypeFontMetrics,
) {
    if out.is_null() {
        return;
    }
    #[cfg(feature = "freetype")]
    {
        if scaler.is_null() {
            *out = FreeTypeFontMetrics::default();
            return;
        }
        (*(scaler as *mut ft_impl::ScalerContextInner)).generate_font_metrics(&mut *out);
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = scaler;
        *out = FreeTypeFontMetrics::default();
    }
}

// ============================================================================
// SkScalerContextFTUtils FFI (works on any raw FT_Face)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_generate_glyph_image(
    face: *mut c_void,
    flags: u16,
    mask_format: u8,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    row_bytes: usize,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    bitmap_transform_is_identity: bool,
    image_buf: *mut u8,
    preblend_applicable: bool,
    table_r: *const u8,
    table_g: *const u8,
    table_b: *const u8,
    apply_gamma_to_a8: bool,
    pm_is_bgra: bool,
    out: *mut FreeTypeGenerateImageResult,
) {
    if out.is_null() {
        return;
    }
    #[cfg(feature = "freetype")]
    {
        ft_impl::utils_generate_glyph_image(
            face as ft_sys::FT_Face,
            flags,
            mask_format,
            left,
            top,
            width,
            height,
            row_bytes,
            sub_x_fixed,
            sub_y_fixed,
            bitmap_transform_is_identity,
            image_buf,
            preblend_applicable,
            table_r,
            table_g,
            table_b,
            apply_gamma_to_a8,
            pm_is_bgra,
            &mut *out,
        );
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            face,
            flags,
            mask_format,
            left,
            top,
            width,
            height,
            row_bytes,
            sub_x_fixed,
            sub_y_fixed,
            bitmap_transform_is_identity,
            image_buf,
            preblend_applicable,
            table_r,
            table_g,
            table_b,
            apply_gamma_to_a8,
            pm_is_bgra,
        );
        *out = FreeTypeGenerateImageResult::default();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_copy_ft_bitmap(
    face: *mut c_void,
    dst_format: u8,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_row_bytes: usize,
    pm_is_bgra: bool,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        let f = face as ft_sys::FT_Face;
        if f.is_null() || (*f).glyph.is_null() || dst.is_null() {
            return false;
        }
        let dst_slice = slice::from_raw_parts_mut(dst, dst_row_bytes * height);
        ft_impl::copy_ft_bitmap_from_raw(
            &(*(*f).glyph).bitmap,
            dst_format,
            width,
            height,
            dst_slice,
            dst_row_bytes,
            pm_is_bgra,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, dst_format, width, height, dst, dst_row_bytes, pm_is_bgra);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_pack_a8_to_a1(
    src: *const u8,
    src_row_bytes: usize,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_row_bytes: usize,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, src_row_bytes * height);
    let d = slice::from_raw_parts_mut(dst, dst_row_bytes * height);
    bitmap::pack_a8_to_a1(s, src_row_bytes, width, height, d, dst_row_bytes);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_copy_a8_to_lcd16(
    src: *const u8,
    src_row_bytes: usize,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_row_bytes: usize,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, src_row_bytes * height);
    let d = slice::from_raw_parts_mut(dst, dst_row_bytes * height);
    bitmap::copy_a8_to_lcd16(s, src_row_bytes, width, height, d, dst_row_bytes);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_apply_preblend_a8(
    buf: *mut u8,
    row_bytes: usize,
    width: usize,
    height: usize,
    table_g: *const u8,
) {
    if buf.is_null() || table_g.is_null() || width == 0 || height == 0 {
        return;
    }
    let d = slice::from_raw_parts_mut(buf, row_bytes * height);
    let tg = &*(table_g as *const [u8; 256]);
    bitmap::apply_preblend_a8(d, row_bytes, width, height, tg);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_generate_glyph_path(
    face: *mut c_void,
    cb: *const FreeTypePathCallbacks,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if cb.is_null() {
            return false;
        }
        if let Some(verbs) = ft_impl::decompose_slot_outline_verbs(face as ft_sys::FT_Face) {
            ft_impl::emit_verbs_to_callbacks(&verbs, &*cb);
            true
        } else {
            false
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, cb);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_generate_face_path(
    face: *mut c_void,
    glyph_id: u16,
    load_flags: u32,
    cb: *const FreeTypePathCallbacks,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if cb.is_null() {
            return false;
        }
        if let Some(verbs) =
            ft_impl::generate_face_path_verbs(face as ft_sys::FT_Face, glyph_id, load_flags)
        {
            ft_impl::emit_verbs_to_callbacks(&verbs, &*cb);
            true
        } else {
            false
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, glyph_id, load_flags, cb);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_draw_colr_v0(
    face: *mut c_void,
    glyph_id: u16,
    load_flags: u32,
    is_subpixel: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    fg_color: u32,
    palette: *const u32,
    palette_len: usize,
    cb: *const FreeTypeColrV0Callbacks,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if cb.is_null() {
            return false;
        }
        let pal = if !palette.is_null() && palette_len > 0 {
            slice::from_raw_parts(palette, palette_len)
        } else {
            &[]
        };
        ft_impl::draw_colr_v0(
            face as ft_sys::FT_Face,
            glyph_id,
            load_flags,
            is_subpixel,
            sub_x_fixed,
            sub_y_fixed,
            fg_color,
            pal,
            &*cb,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            face,
            glyph_id,
            load_flags,
            is_subpixel,
            sub_x_fixed,
            sub_y_fixed,
            fg_color,
            palette,
            palette_len,
            cb,
        );
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_draw_colr_v1(
    face: *mut c_void,
    glyph_id: u16,
    is_subpixel: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    fg_color: u32,
    palette: *const u32,
    palette_len: usize,
    cb: *const FreeTypeColrCanvasCallbacks,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if cb.is_null() {
            return false;
        }
        let pal = if !palette.is_null() && palette_len > 0 {
            slice::from_raw_parts(palette, palette_len)
        } else {
            &[]
        };
        ft_impl::draw_colr_v1(
            face as ft_sys::FT_Face,
            glyph_id,
            is_subpixel,
            sub_x_fixed,
            sub_y_fixed,
            fg_color,
            pal,
            &*cb,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            face,
            glyph_id,
            is_subpixel,
            sub_x_fixed,
            sub_y_fixed,
            fg_color,
            palette,
            palette_len,
            cb,
        );
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_compute_colr_v1_bounds(
    face: *mut c_void,
    glyph_id: u16,
    out_bounds4: *mut f32,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if out_bounds4.is_null() {
            return false;
        }
        if let Some(b) = ft_impl::compute_colr_v1_bounds(face as ft_sys::FT_Face, glyph_id) {
            let dst = slice::from_raw_parts_mut(out_bounds4, 4);
            dst[0] = b.left;
            dst[1] = b.top;
            dst[2] = b.right;
            dst[3] = b.bottom;
            true
        } else {
            false
        }
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, glyph_id, out_bounds4);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_utils_get_svg_glyph_info(
    face: *mut c_void,
    is_subpixel: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    out: *mut FreeTypeSvgGlyphInfo,
) -> bool {
    if out.is_null() {
        return false;
    }
    #[cfg(feature = "freetype")]
    {
        ft_impl::get_svg_glyph_info(
            face as ft_sys::FT_Face,
            is_subpixel,
            sub_x_fixed,
            sub_y_fixed,
            &mut *out,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (face, is_subpixel, sub_x_fixed, sub_y_fixed);
        false
    }
}

// ============================================================================
// SkFontScanner_FreeType FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scanner_scan_file(
    library: *mut c_void,
    stream: *const FreeTypeStreamDesc,
    out_num_faces: *mut i32,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if stream.is_null() {
            return false;
        }
        ft_impl::scanner_scan_file(library as ft_sys::FT_Library, &*stream, out_num_faces)
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (library, stream, out_num_faces);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scanner_scan_face(
    library: *mut c_void,
    stream: *const FreeTypeStreamDesc,
    face_index: i32,
    out_num_instances: *mut i32,
) -> bool {
    #[cfg(feature = "freetype")]
    {
        if stream.is_null() {
            return false;
        }
        ft_impl::scanner_scan_face(
            library as ft_sys::FT_Library,
            &*stream,
            face_index,
            out_num_instances,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (library, stream, face_index, out_num_instances);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scanner_scan_instance(
    library: *mut c_void,
    stream: *const FreeTypeStreamDesc,
    face_index: i32,
    instance_index: i32,
    want_name: bool,
    want_axes: bool,
    want_position: bool,
    out: *mut FreeTypeScanInstanceResult,
) -> bool {
    if out.is_null() {
        return false;
    }
    #[cfg(feature = "freetype")]
    {
        if stream.is_null() {
            *out = FreeTypeScanInstanceResult::default();
            return false;
        }
        ft_impl::scanner_scan_instance(
            library as ft_sys::FT_Library,
            &*stream,
            face_index,
            instance_index,
            want_name,
            want_axes,
            want_position,
            &mut *out,
        )
    }
    #[cfg(not(feature = "freetype"))]
    {
        let _ = (
            library,
            stream,
            face_index,
            instance_index,
            want_name,
            want_axes,
            want_position,
        );
        *out = FreeTypeScanInstanceResult::default();
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_freetype_scanner_compute_axis_values(
    axes: *const FreeTypeAxisDef,
    axis_count: usize,
    current: *const FreeTypeAxisCoord,
    current_count: usize,
    requested: *const FreeTypeAxisCoord,
    requested_count: usize,
    out_axis_values: *mut i32,
    has_style: bool,
    inout_style: *mut FreeTypeFontStyle,
) {
    let defs: Vec<AxisDef> = if !axes.is_null() && axis_count > 0 {
        slice::from_raw_parts(axes, axis_count)
            .iter()
            .map(|a| AxisDef {
                tag: a.tag,
                min: a.min,
                def: a.def,
                max: a.max,
            })
            .collect()
    } else {
        Vec::new()
    };
    let cur: Vec<AxisCoord> = if !current.is_null() && current_count > 0 {
        slice::from_raw_parts(current, current_count)
            .iter()
            .map(|c| AxisCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    let req: Vec<AxisCoord> = if !requested.is_null() && requested_count > 0 {
        slice::from_raw_parts(requested, requested_count)
            .iter()
            .map(|c| AxisCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    let initial_style = if has_style && !inout_style.is_null() {
        let s = *inout_style;
        Some(FontStyleValue {
            weight: s.weight,
            width: s.width,
            slant: s.slant,
        })
    } else {
        None
    };

    let (vals, updated_style) = variation::compute_axis_values(&defs, &cur, &req, initial_style);
    if !out_axis_values.is_null() && !vals.is_empty() {
        let dst = slice::from_raw_parts_mut(out_axis_values, vals.len());
        dst.copy_from_slice(&vals);
    }
    if let (Some(st), false) = (updated_style, inout_style.is_null()) {
        *inout_style = FreeTypeFontStyle {
            weight: st.weight,
            width: st.width,
            slant: st.slant,
        };
    }
}
