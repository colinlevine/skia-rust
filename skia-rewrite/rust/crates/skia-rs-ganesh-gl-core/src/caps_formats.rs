//! Safe Rust port of `GrGLCaps::initFormatTable` from `src/gpu/ganesh/gl/GrGLCaps.cpp`.

use skia_rs_ganesh_core::types::{GrColorType, GR_COLOR_TYPE_COUNT};
use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::gl_constants::{
    gl_ver, GrGLAngleBackend, GrGLDriver, GrGLFormat, GrGLStandard, GrGLVersion,
    GR_GL_ALPHA, GR_GL_ALPHA8, GR_GL_BGRA, GR_GL_BGRA8, GR_GL_COLOR_FORMAT_COUNT,
    GR_GL_COMPRESSED_ETC1_RGB8, GR_GL_COMPRESSED_RGB8_ETC2,
    GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT, GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT, GR_GL_FLOAT,
    GR_GL_HALF_FLOAT, GR_GL_HALF_FLOAT_OES, GR_GL_LUMINANCE, GR_GL_LUMINANCE16F,
    GR_GL_LUMINANCE8, GR_GL_LUMINANCE8_ALPHA8, GR_GL_LUMINANCE_ALPHA, GR_GL_R16, GR_GL_R16F,
    GR_GL_R8, GR_GL_RED, GR_GL_RG, GR_GL_RG16, GR_GL_RG16F, GR_GL_RG8, GR_GL_RGB, GR_GL_RGB10_A2,
    GR_GL_RGB565, GR_GL_RGB8, GR_GL_RGBA, GR_GL_RGBA16, GR_GL_RGBA16F, GR_GL_RGBA4, GR_GL_RGBA8,
    GR_GL_RGBX8, GR_GL_SRGB8_ALPHA8, GR_GL_SRGB_ALPHA, GR_GL_UNSIGNED_BYTE,
    GR_GL_UNSIGNED_INT_2_10_10_10_REV, GR_GL_UNSIGNED_SHORT, GR_GL_UNSIGNED_SHORT_4_4_4_4,
    GR_GL_UNSIGNED_SHORT_5_6_5,
};

// FormatInfo::fFlags
pub const FORMAT_FLAG_TEXTURABLE: u32 = 0x01;
pub const FORMAT_FLAG_FBO_COLOR_ATTACHMENT: u32 = 0x02;
pub const FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA: u32 = 0x04;
pub const FORMAT_FLAG_USE_TEX_STORAGE: u32 = 0x08;
pub const FORMAT_FLAG_TRANSFERS: u32 = 0x10;

// ColorTypeInfo::fFlags
pub const COLOR_TYPE_FLAG_UPLOAD_DATA: u32 = 0x1;
pub const COLOR_TYPE_FLAG_RENDERABLE: u32 = 0x2;

// GrGLCaps::FormatType
pub const FORMAT_TYPE_UNKNOWN: u32 = 0;
pub const FORMAT_TYPE_NORMALIZED_FIXED_POINT: u32 = 1;
pub const FORMAT_TYPE_FLOAT: u32 = 2;

pub const MAX_COLOR_TYPE_INFOS_PER_FORMAT: usize = 4;
pub const MAX_EXTERNAL_IO_FORMATS_PER_CT: usize = 2;

/// Mirrors `GrGLCaps::FormatWorkarounds`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatWorkarounds {
    pub disable_srgb_render_with_msaa_for_mac_amd: bool,
    pub disable_rgba16f_tex_storage_for_cr_bug_1008003: bool,
    pub disable_bgra_texture_storage_for_intel_windows_es: bool,
    pub disable_luminance16f: bool,
    pub disable_tex_storage: bool,
    pub disallow_direct_rg8_read_pixels: bool,
    pub disallow_bgra8_read_pixels: bool,
    pub disallow_r8_for_powervr_sgx54x: bool,
    pub disallow_unorm16_transfers: bool,
    pub disallow_texture_unorm16: bool,
    pub disallow_etc2_compression: bool,
}

/// Mirrors `GrGLCaps::ColorTypeInfo::ExternalIOFormats`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalIoFormatSpec {
    pub color_type: u32,
    pub external_type: u32,
    pub external_tex_image_format: u32,
    pub external_read_format: u32,
    pub requires_implementation_read_query: bool,
}

/// Mirrors `GrGLCaps::ColorTypeInfo`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ColorTypeInfoSpec {
    pub color_type: u32,
    pub flags: u32,
    pub read_swizzle_key: u16,
    pub write_swizzle_key: u16,
    pub external_io_format_count: u8,
    pub external_io_formats: [ExternalIoFormatSpec; MAX_EXTERNAL_IO_FORMATS_PER_CT],
}

impl Default for ColorTypeInfoSpec {
    fn default() -> Self {
        Self {
            color_type: GrColorType::Unknown as u32,
            flags: 0,
            read_swizzle_key: Swizzle::RGBA().as_key(),
            write_swizzle_key: Swizzle::RGBA().as_key(),
            external_io_format_count: 0,
            external_io_formats: [ExternalIoFormatSpec::default(); MAX_EXTERNAL_IO_FORMATS_PER_CT],
        }
    }
}

/// Mirrors `GrGLCaps::FormatInfo` (everything populated by `initFormatTable`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatInfoSpec {
    pub flags: u32,
    pub format_type: u32,
    pub compressed_internal_format: u32,
    pub internal_format_for_tex_image_or_storage: u32,
    pub internal_format_for_renderbuffer: u32,
    pub default_external_format: u32,
    pub default_external_type: u32,
    pub default_color_type: u32,
    pub color_type_info_count: u8,
    pub color_type_infos: [ColorTypeInfoSpec; MAX_COLOR_TYPE_INFOS_PER_FORMAT],
}

impl FormatInfoSpec {
    fn push_ct(&mut self, ct: ColorTypeInfoSpec) {
        let idx = self.color_type_info_count as usize;
        self.color_type_infos[idx] = ct;
        self.color_type_info_count += 1;
    }
}

impl ColorTypeInfoSpec {
    fn new(color_type: GrColorType, flags: u32) -> Self {
        Self {
            color_type: color_type as u32,
            flags,
            ..Default::default()
        }
    }

    fn with_read_swizzle(mut self, swiz: Swizzle) -> Self {
        self.read_swizzle_key = swiz.as_key();
        self
    }

    fn with_write_swizzle(mut self, swiz: Swizzle) -> Self {
        self.write_swizzle_key = swiz.as_key();
        self
    }

    fn push_io(
        &mut self,
        color_type: GrColorType,
        external_type: u32,
        external_tex_image_format: u32,
        external_read_format: u32,
        requires_implementation_read_query: bool,
    ) {
        let idx = self.external_io_format_count as usize;
        self.external_io_formats[idx] = ExternalIoFormatSpec {
            color_type: color_type as u32,
            external_type,
            external_tex_image_format,
            external_read_format,
            requires_implementation_read_query,
        };
        self.external_io_format_count += 1;
    }
}

fn set_ct_format(table: &mut [u32; GR_COLOR_TYPE_COUNT], ct: GrColorType, fmt: GrGLFormat) {
    let idx = ct as usize;
    debug_assert_eq!(table[idx], GrGLFormat::Unknown as u32);
    table[idx] = fmt as u32;
}

fn set_ct_format_if_unknown(
    table: &mut [u32; GR_COLOR_TYPE_COUNT],
    ct: GrColorType,
    fmt: GrGLFormat,
) {
    let idx = ct as usize;
    if table[idx] == GrGLFormat::Unknown as u32 {
        table[idx] = fmt as u32;
    }
}

/// Complete safe Rust port of `GrGLCaps::initFormatTable`.
#[allow(clippy::too_many_arguments)]
pub fn build_format_table<F: Fn(&str) -> bool>(
    standard: GrGLStandard,
    version: GrGLVersion,
    is_core_profile: bool,
    ms_fbo_type: u32,
    angle_backend: GrGLAngleBackend,
    angle_driver: GrGLDriver,
    format_workarounds: &FormatWorkarounds,
    has_ext: &F,
    format_table: &mut [FormatInfoSpec; GR_GL_COLOR_FORMAT_COUNT],
    color_type_to_format: &mut [u32; GR_COLOR_TYPE_COUNT],
) {
    let is_gl = standard.is_gl();
    let is_gles = standard.is_gles();
    let is_webgl = standard.is_webgl();

    let non_msaa_render_flags = FORMAT_FLAG_FBO_COLOR_ATTACHMENT;
    let mut msaa_render_flags = non_msaa_render_flags;
    if ms_fbo_type != 0 {
        msaa_render_flags |= FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA;
    }

    let mut tex_storage_supported = if is_gl {
        version >= gl_ver(4, 2)
            || has_ext("GL_ARB_texture_storage")
            || has_ext("GL_EXT_texture_storage")
    } else if is_gles {
        version >= gl_ver(3, 0) || has_ext("GL_EXT_texture_storage")
    } else if is_webgl {
        version >= gl_ver(2, 0)
    } else {
        false
    };
    if format_workarounds.disable_tex_storage {
        tex_storage_supported = false;
    }

    let tex_image_supports_sized_internal_format =
        is_gl || (is_gles && version >= gl_ver(3, 0));

    let fp_render_flags = if is_gl {
        msaa_render_flags
    } else {
        non_msaa_render_flags
    };

    for slot in color_type_to_format.iter_mut() {
        *slot = GrGLFormat::Unknown as u32;
    }

    let half_float_type = if (is_gles && version < gl_ver(3, 0))
        || (is_webgl && version < gl_ver(2, 0))
    {
        GR_GL_HALF_FLOAT_OES
    } else {
        GR_GL_HALF_FLOAT
    };

    let bgra_read_fmt = if format_workarounds.disallow_bgra8_read_pixels {
        0
    } else {
        GR_GL_BGRA
    };

    // ------------------------------------------------------------------------
    // Format: RGBA8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgba8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGBA8;
        info.default_external_format = GR_GL_RGBA;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Rgba8888 as u32;
        info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        if is_gl || is_webgl {
            info.flags |= msaa_render_flags;
        } else if is_gles
            && (version >= gl_ver(3, 0)
                || has_ext("GL_OES_rgb8_rgba8")
                || has_ext("GL_ARM_rgba8"))
        {
            info.flags |= msaa_render_flags;
        }

        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGBA8;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGBA8
                } else {
                    GR_GL_RGBA
                };
        }

        let supports_bgra_color_type =
            is_gl && (version >= gl_ver(1, 2) || has_ext("GL_EXT_bgra"));

        // Surface: kRGBA_8888
        {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Rgba8888,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::Rgba8888, GrGLFormat::Rgba8);
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, GR_GL_RGBA, GR_GL_RGBA, false);
            ct.push_io(GrColorType::Bgra8888, GR_GL_UNSIGNED_BYTE, 0, bgra_read_fmt, !is_gl);
            info.push_ct(ct);
        }
        // Surface: kBGRA_8888
        if supports_bgra_color_type {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Bgra8888,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::Bgra8888, GrGLFormat::Rgba8);
            ct.push_io(GrColorType::Bgra8888, GR_GL_UNSIGNED_BYTE, GR_GL_BGRA, bgra_read_fmt, !is_gl);
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
        // Surface: kRGB_888x
        {
            let mut ct = ColorTypeInfoSpec::new(GrColorType::Rgb888x, COLOR_TYPE_FLAG_UPLOAD_DATA)
                .with_read_swizzle(Swizzle::RGB1());
            ct.push_io(GrColorType::Rgb888x, GR_GL_UNSIGNED_BYTE, GR_GL_RGBA, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
        // Surface: kBGR_888x
        if supports_bgra_color_type {
            let mut ct = ColorTypeInfoSpec::new(GrColorType::Bgr888x, COLOR_TYPE_FLAG_UPLOAD_DATA)
                .with_read_swizzle(Swizzle::RGB1());
            set_ct_format(color_type_to_format, GrColorType::Bgr888x, GrGLFormat::Rgba8);
            ct.push_io(GrColorType::Bgr888x, GR_GL_UNSIGNED_BYTE, GR_GL_BGRA, bgra_read_fmt, !is_gl);
            ct.push_io(GrColorType::Rgb888x, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: R8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::R8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_R8;
        info.default_external_format = GR_GL_RED;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::R8 as u32;
        let mut r8_support = if is_gl {
            version >= gl_ver(3, 0) || has_ext("GL_ARB_texture_rg")
        } else if is_gles {
            version >= gl_ver(3, 0) || has_ext("GL_EXT_texture_rg")
        } else if is_webgl {
            version >= gl_ver(2, 0)
        } else {
            false
        };
        if format_workarounds.disallow_r8_for_powervr_sgx54x {
            r8_support = false;
        }
        if r8_support {
            info.flags |= FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_R8;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_R8
                } else {
                    GR_GL_RED
                };
        }
        if r8_support {
            // Surface: kR_8
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::R8,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                );
                set_ct_format(color_type_to_format, GrColorType::R8, GrGLFormat::R8);
                ct.push_io(GrColorType::R8, GR_GL_UNSIGNED_BYTE, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::R8xxx, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kAlpha_8
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::Alpha8,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                )
                .with_read_swizzle(Swizzle::from_bytes(*b"000r"))
                .with_write_swizzle(Swizzle::from_bytes(*b"a000"));
                set_ct_format(color_type_to_format, GrColorType::Alpha8, GrGLFormat::R8);
                ct.push_io(GrColorType::Alpha8, GR_GL_UNSIGNED_BYTE, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::Alpha8xxx, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kGray_8
            {
                let mut ct = ColorTypeInfoSpec::new(GrColorType::Gray8, COLOR_TYPE_FLAG_UPLOAD_DATA)
                    .with_read_swizzle(Swizzle::from_bytes(*b"rrr1"));
                set_ct_format(color_type_to_format, GrColorType::Gray8, GrGLFormat::R8);
                ct.push_io(GrColorType::Gray8, GR_GL_UNSIGNED_BYTE, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::Gray8xxx, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: ALPHA8
    // ------------------------------------------------------------------------
    {
        let alpha8_valid_gl = is_gl && (!is_core_profile || version <= gl_ver(3, 0));
        let alpha8_valid_gles = is_gles;
        let alpha8_valid_webgl = is_webgl;
        let alpha8_valid = alpha8_valid_gl || alpha8_valid_gles || alpha8_valid_webgl;

        let info = &mut format_table[GrGLFormat::Alpha8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        let alpha8_sized_enum = alpha8_valid_gl
            || (alpha8_valid_gles && has_ext("GL_EXT_texture_storage"));
        let alpha8_tex_storage = alpha8_sized_enum && tex_storage_supported;
        let alpha8_renderable = alpha8_valid_gl
            && (version >= gl_ver(3, 0) || has_ext("GL_ARB_framebuffer_object"));

        info.internal_format_for_renderbuffer = GR_GL_ALPHA8;
        info.default_external_format = GR_GL_ALPHA;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Alpha8 as u32;
        if alpha8_valid {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        }
        if alpha8_renderable && alpha8_valid_gl {
            info.flags |= msaa_render_flags;
        }
        if alpha8_tex_storage {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_ALPHA8;
        } else if !is_gles && tex_image_supports_sized_internal_format && alpha8_sized_enum {
            info.internal_format_for_tex_image_or_storage = GR_GL_ALPHA8;
        } else {
            info.internal_format_for_tex_image_or_storage = GR_GL_ALPHA;
        }

        if alpha8_valid {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Alpha8,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format_if_unknown(color_type_to_format, GrColorType::Alpha8, GrGLFormat::Alpha8);
            ct.push_io(GrColorType::Alpha8, GR_GL_UNSIGNED_BYTE, GR_GL_ALPHA, GR_GL_ALPHA, !is_gl);
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Luminance / Luminance_Alpha shared checks
    // ------------------------------------------------------------------------
    let (lum8_supported, lum8_sized_supported) = if is_gl && !is_core_profile {
        (true, true)
    } else if is_gles {
        (
            true,
            tex_storage_supported && has_ext("GL_EXT_texture_storage"),
        )
    } else if is_webgl {
        (true, false)
    } else {
        (false, false)
    };

    // Format: LUMINANCE8
    {
        let info = &mut format_table[GrGLFormat::Luminance8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_LUMINANCE8;
        info.default_external_format = GR_GL_LUMINANCE;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Gray8 as u32;
        if lum8_supported {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        }
        if tex_storage_supported && lum8_sized_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE8;
        } else if tex_image_supports_sized_internal_format && lum8_sized_supported {
            info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE8;
        } else {
            info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE;
        }
        if lum8_supported {
            let mut ct = ColorTypeInfoSpec::new(GrColorType::Gray8, COLOR_TYPE_FLAG_UPLOAD_DATA);
            set_ct_format_if_unknown(
                color_type_to_format,
                GrColorType::Gray8,
                GrGLFormat::Luminance8,
            );
            ct.push_io(GrColorType::Gray8, GR_GL_UNSIGNED_BYTE, GR_GL_LUMINANCE, 0, false);
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // Format: LUMINANCE8_ALPHA8
    {
        let info = &mut format_table[GrGLFormat::Luminance8Alpha8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_LUMINANCE8_ALPHA8;
        info.default_external_format = GR_GL_LUMINANCE_ALPHA;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::GrayAlpha88 as u32;
        if lum8_supported {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        }
        if tex_storage_supported && lum8_sized_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE8_ALPHA8;
        } else if tex_image_supports_sized_internal_format && lum8_sized_supported {
            info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE8_ALPHA8;
        } else {
            info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE_ALPHA;
        }
        if lum8_supported {
            let mut ct =
                ColorTypeInfoSpec::new(GrColorType::GrayAlpha88, COLOR_TYPE_FLAG_UPLOAD_DATA);
            set_ct_format_if_unknown(
                color_type_to_format,
                GrColorType::GrayAlpha88,
                GrGLFormat::Luminance8Alpha8,
            );
            ct.push_io(
                GrColorType::GrayAlpha88,
                GR_GL_UNSIGNED_BYTE,
                GR_GL_LUMINANCE_ALPHA,
                0,
                false,
            );
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: BGRA8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Bgra8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.default_external_format = GR_GL_BGRA;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Bgra8888 as u32;

        let bgra_tex_image_format = if has_ext("GL_EXT_texture_format_BGRA8888") {
            GR_GL_BGRA
        } else {
            GR_GL_RGBA
        };

        let mut supports_bgra_tex_storage = false;
        if is_gles {
            if has_ext("GL_EXT_texture_format_BGRA8888") {
                info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
                if angle_backend != GrGLAngleBackend::Unknown && angle_driver != GrGLDriver::Mesa {
                    info.internal_format_for_renderbuffer = GR_GL_BGRA8;
                    info.flags |= msaa_render_flags;
                } else {
                    info.internal_format_for_renderbuffer = GR_GL_BGRA;
                    info.flags |= non_msaa_render_flags;
                }
                if has_ext("GL_EXT_texture_storage")
                    && !format_workarounds.disable_bgra_texture_storage_for_intel_windows_es
                {
                    supports_bgra_tex_storage = true;
                }
            } else if has_ext("GL_APPLE_texture_format_BGRA8888") && version >= gl_ver(3, 0) {
                info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
                info.internal_format_for_renderbuffer = GR_GL_RGBA8;
                supports_bgra_tex_storage = true;
            }
        }
        if tex_storage_supported && supports_bgra_tex_storage {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_BGRA8;
        } else {
            info.internal_format_for_tex_image_or_storage = bgra_tex_image_format;
        }

        if (info.flags & FORMAT_FLAG_TEXTURABLE) != 0 {
            // Surface: kBGRA_8888
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::Bgra8888,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                );
                set_ct_format(color_type_to_format, GrColorType::Bgra8888, GrGLFormat::Bgra8);
                ct.push_io(
                    GrColorType::Bgra8888,
                    GR_GL_UNSIGNED_BYTE,
                    GR_GL_BGRA,
                    bgra_read_fmt,
                    !is_gl,
                );
                ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kRGB_888x
            {
                let mut ct =
                    ColorTypeInfoSpec::new(GrColorType::Rgb888x, COLOR_TYPE_FLAG_UPLOAD_DATA)
                        .with_read_swizzle(Swizzle::RGB1());
                ct.push_io(GrColorType::Rgb888x, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kBGR_888x
            {
                let mut ct =
                    ColorTypeInfoSpec::new(GrColorType::Bgr888x, COLOR_TYPE_FLAG_UPLOAD_DATA)
                        .with_read_swizzle(Swizzle::RGB1());
                set_ct_format(color_type_to_format, GrColorType::Bgr888x, GrGLFormat::Bgra8);
                ct.push_io(
                    GrColorType::Bgr888x,
                    GR_GL_UNSIGNED_BYTE,
                    GR_GL_BGRA,
                    bgra_read_fmt,
                    !is_gl,
                );
                ct.push_io(GrColorType::Rgb888x, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGB565
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgb565 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGB565;
        info.default_external_format = GR_GL_RGB;
        info.default_external_type = GR_GL_UNSIGNED_SHORT_5_6_5;
        info.default_color_type = GrColorType::Bgr565 as u32;
        if is_gl {
            if version >= gl_ver(4, 2) || has_ext("GL_ARB_ES2_compatibility") {
                info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
            }
        } else if is_gles || is_webgl {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
        }
        if tex_storage_supported && is_gles {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGB565;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGB565
                } else {
                    GR_GL_RGB
                };
        }
        if (info.flags & FORMAT_FLAG_TEXTURABLE) != 0 {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Bgr565,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::Bgr565, GrGLFormat::Rgb565);
            ct.push_io(
                GrColorType::Bgr565,
                GR_GL_UNSIGNED_SHORT_5_6_5,
                GR_GL_RGB,
                GR_GL_RGB,
                !is_gl,
            );
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGBA16F
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgba16F as usize];
        info.format_type = FORMAT_TYPE_FLOAT;
        info.internal_format_for_renderbuffer = GR_GL_RGBA16F;
        info.default_external_format = GR_GL_RGBA;
        info.default_external_type = half_float_type;
        info.default_color_type = GrColorType::RgbaF16 as u32;
        let mut tex_support = false;
        let mut rt_support = false;

        if is_gl {
            if version >= gl_ver(3, 0) {
                tex_support = true;
                rt_support = true;
            } else if has_ext("GL_ARB_texture_float") {
                tex_support = true;
            }
        } else if is_gles {
            if version >= gl_ver(3, 0) {
                tex_support = true;
                rt_support = version >= gl_ver(3, 2)
                    || has_ext("GL_EXT_color_buffer_half_float")
                    || has_ext("GL_EXT_color_buffer_float");
            } else if has_ext("GL_OES_texture_half_float")
                && has_ext("GL_OES_texture_half_float_linear")
            {
                tex_support = true;
                rt_support = has_ext("GL_EXT_color_buffer_half_float");
            }
        } else if is_webgl {
            if version >= gl_ver(2, 0) {
                tex_support = true;
                rt_support = has_ext("GL_EXT_color_buffer_half_float")
                    || has_ext("EXT_color_buffer_half_float")
                    || has_ext("GL_EXT_color_buffer_float")
                    || has_ext("EXT_color_buffer_float");
            } else if (has_ext("GL_OES_texture_half_float") || has_ext("OES_texture_half_float"))
                && (has_ext("GL_OES_texture_half_float_linear")
                    || has_ext("OES_texture_half_float_linear"))
            {
                tex_support = true;
                rt_support = has_ext("GL_EXT_color_buffer_half_float")
                    || has_ext("EXT_color_buffer_half_float");
            }
        }

        if tex_support {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
            if rt_support {
                info.flags |= fp_render_flags;
            }
        }
        if tex_storage_supported && !format_workarounds.disable_rgba16f_tex_storage_for_cr_bug_1008003
        {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGBA16F;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGBA16F
                } else {
                    GR_GL_RGBA
                };
        }

        if tex_support {
            let ct_flags = COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE;
            // Surface: kRGBA_F16
            {
                let mut ct = ColorTypeInfoSpec::new(GrColorType::RgbaF16, ct_flags);
                set_ct_format(color_type_to_format, GrColorType::RgbaF16, GrGLFormat::Rgba16F);
                ct.push_io(GrColorType::RgbaF16, half_float_type, GR_GL_RGBA, GR_GL_RGBA, !is_gl);
                ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kRGBA_F16_Clamped
            {
                let mut ct = ColorTypeInfoSpec::new(GrColorType::RgbaF16Clamped, ct_flags);
                set_ct_format(
                    color_type_to_format,
                    GrColorType::RgbaF16Clamped,
                    GrGLFormat::Rgba16F,
                );
                ct.push_io(
                    GrColorType::RgbaF16Clamped,
                    half_float_type,
                    GR_GL_RGBA,
                    GR_GL_RGBA,
                    !is_gl,
                );
                ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kRGB_F16F16F16x
            {
                let mut ct =
                    ColorTypeInfoSpec::new(GrColorType::RgbF16F16F16x, COLOR_TYPE_FLAG_UPLOAD_DATA)
                        .with_read_swizzle(Swizzle::RGB1())
                        .with_write_swizzle(Swizzle::RGB1());
                set_ct_format(
                    color_type_to_format,
                    GrColorType::RgbF16F16F16x,
                    GrGLFormat::Rgba16F,
                );
                ct.push_io(
                    GrColorType::RgbF16F16F16x,
                    half_float_type,
                    GR_GL_RGBA,
                    GR_GL_RGBA,
                    !is_gl,
                );
                ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: R16F
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::R16F as usize];
        info.format_type = FORMAT_TYPE_FLOAT;
        info.internal_format_for_renderbuffer = GR_GL_R16F;
        info.default_external_format = GR_GL_RED;
        info.default_external_type = half_float_type;
        info.default_color_type = GrColorType::RF16 as u32;
        let mut tex_support = false;
        let mut rt_support = false;

        if is_gl {
            if version >= gl_ver(3, 0) || has_ext("GL_ARB_texture_rg") {
                tex_support = true;
                rt_support = true;
            }
        } else if is_gles {
            if version >= gl_ver(3, 0) {
                tex_support = true;
                rt_support = version >= gl_ver(3, 2)
                    || has_ext("GL_EXT_color_buffer_float")
                    || has_ext("GL_EXT_color_buffer_half_float");
            }
        } else if is_webgl && version >= gl_ver(2, 0) {
            tex_support = true;
            rt_support =
                has_ext("GL_EXT_color_buffer_float") || has_ext("EXT_color_buffer_float");
        }

        if tex_support {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
            if rt_support {
                info.flags |= fp_render_flags;
            }
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_R16F;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_R16F
                } else {
                    GR_GL_RED
                };
        }

        if tex_support {
            // Surface: kAlpha_F16
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::AlphaF16,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                )
                .with_read_swizzle(Swizzle::from_bytes(*b"000r"))
                .with_write_swizzle(Swizzle::from_bytes(*b"a000"));
                set_ct_format(color_type_to_format, GrColorType::AlphaF16, GrGLFormat::R16F);
                ct.push_io(GrColorType::AlphaF16, half_float_type, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::AlphaF32xxx, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kR_F16
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::RF16,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                );
                set_ct_format(color_type_to_format, GrColorType::RF16, GrGLFormat::R16F);
                ct.push_io(GrColorType::RF16, half_float_type, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: LUMINANCE16F
    // ------------------------------------------------------------------------
    {
        let mut lum16f_supported = false;
        let mut lum16f_sized = false;
        let mut lum_half_float_type = half_float_type;
        if is_gl {
            if !is_core_profile && has_ext("GL_ARB_texture_float") {
                lum16f_supported = true;
                lum16f_sized = true;
            }
        } else if is_gles
            && has_ext("GL_OES_texture_half_float_linear")
            && has_ext("GL_OES_texture_half_float")
        {
            lum16f_supported = true;
            lum_half_float_type = GR_GL_HALF_FLOAT_OES;
            lum16f_sized = has_ext("GL_EXT_texture_storage");
        }
        if format_workarounds.disable_luminance16f {
            lum16f_supported = false;
        }

        let info = &mut format_table[GrGLFormat::Luminance16F as usize];
        info.format_type = FORMAT_TYPE_FLOAT;
        info.internal_format_for_renderbuffer = GR_GL_LUMINANCE16F;
        info.default_external_format = GR_GL_LUMINANCE;
        info.default_external_type = lum_half_float_type;
        info.default_color_type = GrColorType::GrayF16 as u32;

        if lum16f_supported {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
            if tex_storage_supported && lum16f_sized {
                info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
                info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE16F;
            } else if tex_image_supports_sized_internal_format && lum16f_sized {
                info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE16F;
            } else {
                info.internal_format_for_tex_image_or_storage = GR_GL_LUMINANCE;
            }

            // Surface: kAlpha_F16
            {
                let mut ct =
                    ColorTypeInfoSpec::new(GrColorType::AlphaF16, COLOR_TYPE_FLAG_UPLOAD_DATA)
                        .with_read_swizzle(Swizzle::from_bytes(*b"000r"))
                        .with_write_swizzle(Swizzle::from_bytes(*b"aaa0"));
                set_ct_format_if_unknown(
                    color_type_to_format,
                    GrColorType::AlphaF16,
                    GrGLFormat::Luminance16F,
                );
                ct.push_io(GrColorType::AlphaF16, lum_half_float_type, GR_GL_LUMINANCE, 0, false);
                ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kR_F16
            {
                let mut ct =
                    ColorTypeInfoSpec::new(GrColorType::RF16, COLOR_TYPE_FLAG_UPLOAD_DATA)
                        .with_read_swizzle(Swizzle::from_bytes(*b"r001"))
                        .with_write_swizzle(Swizzle::from_bytes(*b"rrr1"));
                set_ct_format_if_unknown(
                    color_type_to_format,
                    GrColorType::RF16,
                    GrGLFormat::Luminance16F,
                );
                ct.push_io(GrColorType::RF16, lum_half_float_type, GR_GL_LUMINANCE, 0, false);
                ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGBX8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgbx8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGBX8;
        info.default_external_format = GR_GL_RGB;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Rgb888 as u32;

        let supports_sized_rgbx = is_gles
            && has_ext("GL_ANGLE_rgbx_internal_format")
            && (tex_storage_supported || tex_image_supports_sized_internal_format);

        if supports_sized_rgbx {
            info.internal_format_for_tex_image_or_storage = GR_GL_RGBX8;
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
            if tex_storage_supported {
                info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            }
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Rgb888x,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::Rgb888x, GrGLFormat::Rgbx8);
            ct.push_io(GrColorType::Rgb888, GR_GL_UNSIGNED_BYTE, GR_GL_RGB, 0, false);
            ct.push_io(GrColorType::Rgb888x, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBX8, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGB8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgb8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGB8;
        info.default_external_format = GR_GL_RGB;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Rgb888 as u32;
        info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        if is_gl {
            info.flags |= non_msaa_render_flags;
        } else if is_gles {
            if version >= gl_ver(3, 0) || has_ext("GL_OES_rgb8_rgba8") {
                info.flags |= msaa_render_flags;
            }
        } else if is_webgl {
            info.flags |= msaa_render_flags;
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGB8;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGB8
                } else {
                    GR_GL_RGB
                };
        }

        let mut ct = ColorTypeInfoSpec::new(
            GrColorType::Rgb888x,
            COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
        );
        set_ct_format_if_unknown(color_type_to_format, GrColorType::Rgb888x, GrGLFormat::Rgb8);
        ct.push_io(GrColorType::Rgb888, GR_GL_UNSIGNED_BYTE, GR_GL_RGB, 0, false);
        ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
        info.push_ct(ct);
    }

    // ------------------------------------------------------------------------
    // Format: RG8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rg8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RG8;
        info.default_external_format = GR_GL_RG;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Rg88 as u32;
        let rg8_support = if is_gl {
            version >= gl_ver(3, 0) || has_ext("GL_ARB_texture_rg")
        } else if is_gles {
            version >= gl_ver(3, 0) || has_ext("GL_EXT_texture_rg")
        } else if is_webgl {
            version >= gl_ver(2, 0)
        } else {
            false
        };
        if rg8_support {
            info.flags |= FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
            if tex_storage_supported {
                info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
                info.internal_format_for_tex_image_or_storage = GR_GL_RG8;
            }
        }
        if (info.flags & FORMAT_FLAG_USE_TEX_STORAGE) == 0 {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RG8
                } else {
                    GR_GL_RG
                };
        }
        if rg8_support {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Rg88,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::Rg88, GrGLFormat::Rg8);
            let rg_read = if is_gl && !format_workarounds.disallow_direct_rg8_read_pixels {
                GR_GL_RG
            } else {
                0
            };
            ct.push_io(GrColorType::Rg88, GR_GL_UNSIGNED_BYTE, GR_GL_RG, rg_read, false);
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGB10_A2
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgb10A2 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGB10_A2;
        info.default_external_format = GR_GL_RGBA;
        info.default_external_type = GR_GL_UNSIGNED_INT_2_10_10_10_REV;
        info.default_color_type = GrColorType::Rgba1010102 as u32;
        if is_gl || (is_gles && version >= gl_ver(3, 0)) {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS | msaa_render_flags;
        } else if is_gles && has_ext("GL_EXT_texture_type_2_10_10_10_REV") {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGB10_A2;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGB10_A2
                } else {
                    GR_GL_RGBA
                };
        }
        if (info.flags & FORMAT_FLAG_TEXTURABLE) != 0 {
            let supports_bgra_color_type =
                is_gl && (version >= gl_ver(1, 2) || has_ext("GL_EXT_bgra"));

            // Surface: kRGBA_1010102
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::Rgba1010102,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                );
                set_ct_format(color_type_to_format, GrColorType::Rgba1010102, GrGLFormat::Rgb10A2);
                ct.push_io(
                    GrColorType::Rgba1010102,
                    GR_GL_UNSIGNED_INT_2_10_10_10_REV,
                    GR_GL_RGBA,
                    GR_GL_RGBA,
                    !is_gl,
                );
                ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kBGRA_1010102
            if supports_bgra_color_type {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::Bgra1010102,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                );
                set_ct_format(color_type_to_format, GrColorType::Bgra1010102, GrGLFormat::Rgb10A2);
                ct.push_io(
                    GrColorType::Bgra1010102,
                    GR_GL_UNSIGNED_INT_2_10_10_10_REV,
                    GR_GL_BGRA,
                    bgra_read_fmt,
                    !is_gl,
                );
                ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kRGB_101010x
            {
                let mut ct =
                    ColorTypeInfoSpec::new(GrColorType::Rgb101010x, COLOR_TYPE_FLAG_UPLOAD_DATA)
                        .with_read_swizzle(Swizzle::RGB1())
                        .with_write_swizzle(Swizzle::RGB1());
                set_ct_format(color_type_to_format, GrColorType::Rgb101010x, GrGLFormat::Rgb10A2);
                ct.push_io(
                    GrColorType::Rgb101010x,
                    GR_GL_UNSIGNED_INT_2_10_10_10_REV,
                    GR_GL_RGBA,
                    GR_GL_RGBA,
                    !is_gl,
                );
                ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGBA4
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rgba4 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGBA4;
        info.default_external_format = GR_GL_RGBA;
        info.default_external_type = GR_GL_UNSIGNED_SHORT_4_4_4_4;
        info.default_color_type = GrColorType::Abgr4444 as u32;
        info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
        if is_gl {
            if version >= gl_ver(4, 2) {
                info.flags |= msaa_render_flags;
            }
        } else if is_gles || is_webgl {
            info.flags |= msaa_render_flags;
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGBA4;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGBA4
                } else {
                    GR_GL_RGBA
                };
        }
        let mut ct = ColorTypeInfoSpec::new(
            GrColorType::Abgr4444,
            COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
        );
        set_ct_format(color_type_to_format, GrColorType::Abgr4444, GrGLFormat::Rgba4);
        ct.push_io(
            GrColorType::Abgr4444,
            GR_GL_UNSIGNED_SHORT_4_4_4_4,
            GR_GL_RGBA,
            GR_GL_RGBA,
            !is_gl,
        );
        ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
        info.push_ct(ct);
    }

    // ------------------------------------------------------------------------
    // Format: SRGB8_ALPHA8
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Srgb8Alpha8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_SRGB8_ALPHA8;
        info.default_external_type = GR_GL_UNSIGNED_BYTE;
        info.default_color_type = GrColorType::Rgba8888Srgb as u32;
        info.default_external_format = GR_GL_RGBA;

        let mut srgb_tex_storage = tex_storage_supported;
        let mut srgb_tex_support = false;
        let mut srgb_rt_support = false;

        if is_gl {
            if version >= gl_ver(3, 0) {
                srgb_tex_support = true;
                srgb_rt_support = true;
            } else if has_ext("GL_EXT_texture_sRGB") {
                srgb_tex_support = true;
                if has_ext("GL_ARB_framebuffer_sRGB") || has_ext("GL_EXT_framebuffer_sRGB") {
                    srgb_rt_support = true;
                }
            }
        } else if is_gles {
            if version >= gl_ver(3, 0) || has_ext("GL_EXT_sRGB") {
                srgb_tex_support = true;
                srgb_rt_support = true;
            }
            if version < gl_ver(3, 0) {
                info.default_external_format = GR_GL_SRGB_ALPHA;
                srgb_tex_storage = false;
            }
        } else if is_webgl {
            if version >= gl_ver(2, 0) || has_ext("GL_EXT_sRGB") || has_ext("EXT_sRGB") {
                srgb_tex_support = true;
                srgb_rt_support = true;
            }
            if version < gl_ver(2, 0) {
                info.default_external_format = GR_GL_SRGB_ALPHA;
            }
        }

        if srgb_tex_support {
            info.flags = FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
            if srgb_rt_support {
                info.flags |= if format_workarounds.disable_srgb_render_with_msaa_for_mac_amd {
                    non_msaa_render_flags
                } else {
                    msaa_render_flags
                };
            }
        }
        if srgb_tex_storage {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_SRGB8_ALPHA8;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_SRGB8_ALPHA8
                } else {
                    GR_GL_SRGB_ALPHA
                };
        }
        if srgb_tex_support {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Rgba8888Srgb,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(
                color_type_to_format,
                GrColorType::Rgba8888Srgb,
                GrGLFormat::Srgb8Alpha8,
            );
            let tex_ext_fmt = if is_gles && version == gl_ver(2, 0) {
                GR_GL_SRGB_ALPHA
            } else {
                GR_GL_RGBA
            };
            ct.push_io(
                GrColorType::Rgba8888Srgb,
                GR_GL_UNSIGNED_BYTE,
                tex_ext_fmt,
                GR_GL_RGBA,
                false,
            );
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Compressed formats: BC1 RGB, BC1 RGBA, ETC2, ETC1
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::CompressedRgb8Bc1 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_tex_image_or_storage = GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT;
        if ((is_gl || is_gles) && has_ext("GL_EXT_texture_compression_s3tc"))
            || (is_webgl && has_ext("WEBGL_compressed_texture_s3tc"))
        {
            info.flags = FORMAT_FLAG_TEXTURABLE;
        }
    }
    {
        let info = &mut format_table[GrGLFormat::CompressedRgba8Bc1 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_tex_image_or_storage = GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT;
        if ((is_gl || is_gles) && has_ext("GL_EXT_texture_compression_s3tc"))
            || (is_webgl && has_ext("WEBGL_compressed_texture_s3tc"))
        {
            info.flags = FORMAT_FLAG_TEXTURABLE;
        }
    }
    {
        let info = &mut format_table[GrGLFormat::CompressedRgb8Etc2 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_tex_image_or_storage = GR_GL_COMPRESSED_RGB8_ETC2;
        if !format_workarounds.disallow_etc2_compression
            && ((is_gl && (version >= gl_ver(4, 3) || has_ext("GL_ARB_ES3_compatibility")))
                || (is_gles
                    && (version >= gl_ver(3, 0)
                        || has_ext("GL_OES_compressed_ETC2_RGB8_texture")))
                || (is_webgl && has_ext("WEBGL_compressed_texture_etc")))
        {
            info.flags = FORMAT_FLAG_TEXTURABLE;
        }
    }
    {
        let info = &mut format_table[GrGLFormat::CompressedEtc1Rgb8 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_tex_image_or_storage = GR_GL_COMPRESSED_ETC1_RGB8;
        if (is_gles && has_ext("GL_OES_compressed_ETC1_RGB8_texture"))
            || (is_webgl && has_ext("WEBGL_compressed_texture_etc1"))
        {
            info.flags = FORMAT_FLAG_TEXTURABLE;
        }
    }

    // ------------------------------------------------------------------------
    // Format: R16
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::R16 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_R16;
        info.default_external_format = GR_GL_RED;
        info.default_external_type = GR_GL_UNSIGNED_SHORT;
        info.default_color_type = GrColorType::R16 as u32;
        let r16_supported = !format_workarounds.disallow_texture_unorm16
            && ((is_gl && (version >= gl_ver(3, 0) || has_ext("GL_ARB_texture_rg")))
                || (is_gles && has_ext("GL_EXT_texture_norm16")));
        if r16_supported {
            info.flags = FORMAT_FLAG_TEXTURABLE | msaa_render_flags;
            if !format_workarounds.disallow_unorm16_transfers {
                info.flags |= FORMAT_FLAG_TRANSFERS;
            }
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_R16;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_R16
                } else {
                    GR_GL_RED
                };
        }
        if r16_supported {
            // Surface: kAlpha_16
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::Alpha16,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                )
                .with_read_swizzle(Swizzle::from_bytes(*b"000r"))
                .with_write_swizzle(Swizzle::from_bytes(*b"a000"));
                set_ct_format(color_type_to_format, GrColorType::Alpha16, GrGLFormat::R16);
                ct.push_io(GrColorType::Alpha16, GR_GL_UNSIGNED_SHORT, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::Alpha8xxx, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
            // Surface: kR_16
            {
                let mut ct = ColorTypeInfoSpec::new(
                    GrColorType::R16,
                    COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
                );
                set_ct_format(color_type_to_format, GrColorType::R16, GrGLFormat::R16);
                ct.push_io(GrColorType::R16, GR_GL_UNSIGNED_SHORT, GR_GL_RED, GR_GL_RED, !is_gl);
                ct.push_io(GrColorType::R8xxx, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
                info.push_ct(ct);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Format: RG16
    // ------------------------------------------------------------------------
    {
        let info = &mut format_table[GrGLFormat::Rg16 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RG16;
        info.default_external_format = GR_GL_RG;
        info.default_external_type = GR_GL_UNSIGNED_SHORT;
        info.default_color_type = GrColorType::Rg1616 as u32;
        let rg16_supported = !format_workarounds.disallow_texture_unorm16
            && ((is_gl && (version >= gl_ver(3, 0) || has_ext("GL_ARB_texture_rg")))
                || (is_gles && has_ext("GL_EXT_texture_norm16")));
        if rg16_supported {
            info.flags = FORMAT_FLAG_TEXTURABLE | msaa_render_flags;
            if !format_workarounds.disallow_unorm16_transfers {
                info.flags |= FORMAT_FLAG_TRANSFERS;
            }
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RG16;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RG16
                } else {
                    GR_GL_RG
                };
        }
        if rg16_supported {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Rg1616,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::Rg1616, GrGLFormat::Rg16);
            ct.push_io(GrColorType::Rg1616, GR_GL_UNSIGNED_SHORT, GR_GL_RG, GR_GL_RG, !is_gl);
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: RGBA16
    // ------------------------------------------------------------------------
    {
        let rgba16_support = !format_workarounds.disallow_texture_unorm16
            && ((is_gl && version >= gl_ver(3, 0))
                || (is_gles && has_ext("GL_EXT_texture_norm16")));
        let info = &mut format_table[GrGLFormat::Rgba16 as usize];
        info.format_type = FORMAT_TYPE_NORMALIZED_FIXED_POINT;
        info.internal_format_for_renderbuffer = GR_GL_RGBA16;
        info.default_external_format = GR_GL_RGBA;
        info.default_external_type = GR_GL_UNSIGNED_SHORT;
        info.default_color_type = GrColorType::Rgba16161616 as u32;
        if rgba16_support {
            info.flags = FORMAT_FLAG_TEXTURABLE | msaa_render_flags;
            if !format_workarounds.disallow_unorm16_transfers {
                info.flags |= FORMAT_FLAG_TRANSFERS;
            }
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RGBA16;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RGBA16
                } else {
                    GR_GL_RGBA
                };
        }
        if rgba16_support {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::Rgba16161616,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(
                color_type_to_format,
                GrColorType::Rgba16161616,
                GrGLFormat::Rgba16,
            );
            ct.push_io(
                GrColorType::Rgba16161616,
                GR_GL_UNSIGNED_SHORT,
                GR_GL_RGBA,
                GR_GL_RGBA,
                !is_gl,
            );
            ct.push_io(GrColorType::Rgba8888, GR_GL_UNSIGNED_BYTE, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }

    // ------------------------------------------------------------------------
    // Format: RG16F
    // ------------------------------------------------------------------------
    {
        let mut tex_support = false;
        let mut rt_support = false;
        if is_gl {
            if version >= gl_ver(3, 0) || has_ext("GL_ARB_texture_float") {
                tex_support = true;
                rt_support = true;
            }
        } else if is_gles {
            if version >= gl_ver(3, 0) {
                tex_support = true;
                rt_support = version >= gl_ver(3, 2)
                    || has_ext("GL_EXT_color_buffer_float")
                    || has_ext("GL_EXT_color_buffer_half_float");
            }
        } else if is_webgl && version >= gl_ver(2, 0) {
            tex_support = true;
            rt_support = has_ext("GL_EXT_color_buffer_half_float")
                || has_ext("EXT_color_buffer_half_float")
                || has_ext("GL_EXT_color_buffer_float")
                || has_ext("EXT_color_buffer_float");
        }

        let info = &mut format_table[GrGLFormat::Rg16F as usize];
        info.format_type = FORMAT_TYPE_FLOAT;
        info.internal_format_for_renderbuffer = GR_GL_RG16F;
        info.default_external_format = GR_GL_RG;
        info.default_external_type = half_float_type;
        info.default_color_type = GrColorType::RgF16 as u32;
        if tex_support {
            info.flags |= FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_TRANSFERS;
            if rt_support {
                info.flags |= fp_render_flags;
            }
        }
        if tex_storage_supported {
            info.flags |= FORMAT_FLAG_USE_TEX_STORAGE;
            info.internal_format_for_tex_image_or_storage = GR_GL_RG16F;
        } else {
            info.internal_format_for_tex_image_or_storage =
                if tex_image_supports_sized_internal_format {
                    GR_GL_RG16F
                } else {
                    GR_GL_RG
                };
        }
        if tex_support {
            let mut ct = ColorTypeInfoSpec::new(
                GrColorType::RgF16,
                COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE,
            );
            set_ct_format(color_type_to_format, GrColorType::RgF16, GrGLFormat::Rg16F);
            ct.push_io(GrColorType::RgF16, half_float_type, GR_GL_RG, GR_GL_RG, !is_gl);
            ct.push_io(GrColorType::RgbaF32, GR_GL_FLOAT, 0, GR_GL_RGBA, false);
            info.push_ct(ct);
        }
    }
}
