//! DirectWrite ScalerContext logic: OpenType `maxp`/`gasp`/`EBLC`/`EBSC`/`head` parsers,
//! rendering/measuring/antialias/gridfit mode selection, font metrics & advance calculation,
//! BW/A8/LCD16 mask conversion kernels, and COLRv1 gradient math & blend/tile mode mapping.
//!
//! Ports logic from `src/ports/SkScalerContext_win_dw.cpp`.

use crate::gdi_font::{
    is_axis_aligned, pack_888_to_rgb16, FLAG_EMBEDDED_BITMAP_TEXT, FLAG_GEN_A8_FROM_LCD,
    SK_HINTING_NONE, SK_MASK_A8, SK_MASK_BW,
};

// DirectWrite rendering / texture / measuring / antialias / gridfit constants
pub const DW_RENDERING_MODE_ALIASED: u32 = 1;
pub const DW_RENDERING_MODE_GDI_CLASSIC: u32 = 2;
pub const DW_RENDERING_MODE_NATURAL: u32 = 4;
pub const DW_RENDERING_MODE_NATURAL_SYMMETRIC: u32 = 5;

pub const DW_TEXTURE_ALIASED_1X1: u32 = 0;
pub const DW_TEXTURE_CLEARTYPE_3X1: u32 = 1;

pub const DW_MEASURING_MODE_NATURAL: u32 = 0;
pub const DW_MEASURING_MODE_GDI_CLASSIC: u32 = 1;
pub const DW_MEASURING_MODE_GDI_NATURAL: u32 = 2;

pub const DW_ANTIALIAS_MODE_CLEARTYPE: u32 = 0;
pub const DW_ANTIALIAS_MODE_GRAYSCALE: u32 = 1;

pub const DW_GRID_FIT_MODE_DISABLED: u32 = 1;
pub const DW_GRID_FIT_MODE_ENABLED: u32 = 2;

// `SkFontMetrics::FontMetricsFlags`
pub const FM_FLAG_UNDERLINE_THICKNESS: u32 = 1 << 0;
pub const FM_FLAG_UNDERLINE_POSITION: u32 = 1 << 1;
pub const FM_FLAG_STRIKEOUT_THICKNESS: u32 = 1 << 2;
pub const FM_FLAG_STRIKEOUT_POSITION: u32 = 1 << 3;
pub const FM_FLAG_BOUNDS_INVALID: u32 = 1 << 4;

// GASP behavior masks (big-endian in table -> converted to host u16)
const GASP_GRIDFIT_MASK: u16 = 0x0001;
const GASP_SYMMETRIC_SMOOTHING_MASK: u16 = 0x0008;

// ============================================================================
// OpenType Table Parsers (`maxp`, `gasp`, `EBLC`, `EBSC`, `head`)
// ============================================================================

/// Returns `true` if the OpenType `maxp` table is TrueType v1.0 with non-zero `maxSizeOfInstructions`.
pub fn is_maxp_hinted(maxp: &[u8]) -> bool {
    if maxp.len() < 32 {
        return false;
    }
    let version = u32::from_be_bytes([maxp[0], maxp[1], maxp[2], maxp[3]]);
    if version != 0x0001_0000 {
        return false;
    }
    // maxSizeOfInstructions is at byte offset 26 (u16 BE)
    let max_instructions = u16::from_be_bytes([maxp[26], maxp[27]]);
    max_instructions != 0
}

/// Inclusive `[min, max]` range entry from an OpenType `gasp` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GaspRange {
    pub min: i32,
    pub max: i32,
    pub version: u16,
    pub flags: u16,
}

impl GaspRange {
    pub fn is_gridfit_only(&self) -> bool {
        self.flags == GASP_GRIDFIT_MASK
    }

    pub fn is_symmetric_smoothing(&self) -> bool {
        (self.flags & GASP_SYMMETRIC_SMOOTHING_MASK) != 0
    }
}

/// Finds the `gasp` range covering `size` PPEM.
pub fn find_gasp_range(gasp: &[u8], size: i32) -> Option<GaspRange> {
    if gasp.len() < 4 {
        return None;
    }
    let version = u16::from_be_bytes([gasp[0], gasp[1]]);
    if version != 0 && version != 1 {
        return None;
    }
    let num_ranges = u16::from_be_bytes([gasp[2], gasp[3]]) as usize;
    if num_ranges > 1024 || gasp.len() < 4 + num_ranges * 4 {
        return None;
    }
    let mut min_ppem: i32 = -1;
    for i in 0..num_ranges {
        let off = 4 + i * 4;
        let max_ppem = u16::from_be_bytes([gasp[off], gasp[off + 1]]) as i32;
        let flags = u16::from_be_bytes([gasp[off + 2], gasp[off + 3]]);
        if min_ppem < size && size <= max_ppem {
            return Some(GaspRange {
                min: min_ppem + 1,
                max: max_ppem,
                version,
                flags,
            });
        }
        min_ppem = max_ppem;
    }
    None
}

/// Checks if an OpenType `EBLC` table contains a bitmap strike with square PPEM in `[min_ppem, max_ppem]`.
pub fn eblc_has_bitmap_strike(eblc: &[u8], min_ppem: i32, max_ppem: i32) -> bool {
    // EBLC header: version(4) = 0x00020000, numSizes(4); BitmapSizeTable = 48 bytes each
    if eblc.len() < 8 {
        return false;
    }
    let version = u32::from_be_bytes([eblc[0], eblc[1], eblc[2], eblc[3]]);
    if version != 0x0002_0000 {
        return false;
    }
    let num_sizes = u32::from_be_bytes([eblc[4], eblc[5], eblc[6], eblc[7]]) as usize;
    if num_sizes > 1024 || eblc.len() < 8 + num_sizes * 48 {
        return false;
    }
    for i in 0..num_sizes {
        let off = 8 + i * 48;
        // BitmapSizeTable layout: startGlyphIndex(40..42), endGlyphIndex(42..44), ppemX(44), ppemY(45)
        // Note: upstream compares native-order struct fields `endGlyphIndex >= startGlyphIndex + 3`,
        // using big-endian decoding for proper OpenType glyph index order.
        let start_glyph = u16::from_be_bytes([eblc[off + 40], eblc[off + 41]]);
        let end_glyph = u16::from_be_bytes([eblc[off + 42], eblc[off + 43]]);
        let ppem_x = eblc[off + 44] as i32;
        let ppem_y = eblc[off + 45] as i32;
        if ppem_x == ppem_y
            && min_ppem <= ppem_x
            && ppem_x <= max_ppem
            && end_glyph >= start_glyph.saturating_add(3)
        {
            return true;
        }
    }
    false
}

/// Checks if an OpenType `EBSC` table contains a scaling strike with square PPEM in `[min_ppem, max_ppem]`.
pub fn ebsc_has_bitmap_strike(ebsc: &[u8], min_ppem: i32, max_ppem: i32) -> bool {
    // EBSC header: version(4) = 0x00020000, numSizes(4); BitmapScaleTable = 28 bytes each
    if ebsc.len() < 8 {
        return false;
    }
    let version = u32::from_be_bytes([ebsc[0], ebsc[1], ebsc[2], ebsc[3]]);
    if version != 0x0002_0000 {
        return false;
    }
    let num_sizes = u32::from_be_bytes([ebsc[4], ebsc[5], ebsc[6], ebsc[7]]) as usize;
    if num_sizes > 1024 || ebsc.len() < 8 + num_sizes * 28 {
        return false;
    }
    for i in 0..num_sizes {
        let off = 8 + i * 28;
        // BitmapScaleTable layout: hori(12) + vert(12) = 24, ppemX(24), ppemY(25)
        let ppem_x = ebsc[off + 24] as i32;
        let ppem_y = ebsc[off + 25] as i32;
        if ppem_x == ppem_y && min_ppem <= ppem_x && ppem_x <= max_ppem {
            return true;
        }
    }
    false
}

/// Parses `head` table v1.0 bounding box `(xMin, yMin, xMax, yMax)`.
pub fn parse_head_bbox(head: &[u8]) -> Option<(i16, i16, i16, i16)> {
    if head.len() < 54 {
        return None;
    }
    let version = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if version != 0x0001_0000 {
        return None;
    }
    let x_min = i16::from_be_bytes([head[36], head[37]]);
    let y_min = i16::from_be_bytes([head[38], head[39]]);
    let x_max = i16::from_be_bytes([head[40], head[41]]);
    let y_max = i16::from_be_bytes([head[42], head[43]]);
    Some((x_min, y_min, x_max, y_max))
}

// ============================================================================
// DirectWrite Rendering Mode Selection
// ============================================================================

/// Inputs for `select_dw_rendering_config`.
#[derive(Debug, Clone, Copy)]
pub struct DwRenderingConfigInput {
    pub real_text_size: f32,
    pub mask_format: u8,
    pub flags: u32,
    pub hinting: u8,
    pub pre_skew_x: f32,
    pub post_2x2: [[f32; 2]; 2],
    pub is_linear_metrics: bool,
    pub has_factory2_and_face2: bool,
    pub has_cbdt: bool,
}

/// Output DirectWrite rendering/measuring/antialias/gridfit configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DwRenderingConfig {
    pub text_size_render: f32,
    pub text_size_measure: f32,
    pub rendering_mode: u32,
    pub texture_type: u32,
    pub measuring_mode: u32,
    pub antialias_mode: u32,
    pub grid_fit_mode: u32,
}

/// Selects DirectWrite rendering/measuring/texture/antialias/gridfit modes.
///
/// Exact safe Rust port of the decision tree in `SkScalerContext_DW::SkScalerContext_DW`.
pub fn select_dw_rendering_config(
    input: &DwRenderingConfigInput,
    gasp: Option<&[u8]>,
    eblc: Option<&[u8]>,
    ebsc: Option<&[u8]>,
    maxp: Option<&[u8]>,
) -> DwRenderingConfig {
    let real_text_size = input.real_text_size;
    let mut gdi_text_size = (real_text_size * 64.0).round() / 64.0;
    if gdi_text_size == 0.0 {
        gdi_text_size = 1.0;
    }

    let bitmap_requested = (input.flags & FLAG_EMBEDDED_BITMAP_TEXT) != 0;
    let mut treat_like_bitmap = false;
    let mut axis_aligned_bitmap = false;
    if bitmap_requested {
        let bitmap_ppem = gdi_text_size as i32;
        let (min_p, max_p) = match gasp.and_then(|g| find_gasp_range(g, bitmap_ppem)) {
            Some(r) if r.is_gridfit_only() => (r.min, r.max),
            _ => (bitmap_ppem, bitmap_ppem),
        };
        treat_like_bitmap = eblc.is_some_and(|e| eblc_has_bitmap_strike(e, min_p, max_p))
            || ebsc.is_some_and(|e| ebsc_has_bitmap_strike(e, min_p, max_p));
        axis_aligned_bitmap = is_axis_aligned(input.pre_skew_x, input.post_2x2);
    }

    let (
        mut text_size_render,
        mut rendering_mode,
        mut texture_type,
        mut text_size_measure,
        mut measuring_mode,
    ) = if input.mask_format == SK_MASK_BW {
        (
            gdi_text_size,
            DW_RENDERING_MODE_ALIASED,
            DW_TEXTURE_ALIASED_1X1,
            gdi_text_size,
            DW_MEASURING_MODE_GDI_CLASSIC,
        )
    } else if treat_like_bitmap && axis_aligned_bitmap {
        (
            gdi_text_size,
            DW_RENDERING_MODE_GDI_CLASSIC,
            DW_TEXTURE_CLEARTYPE_3X1,
            gdi_text_size,
            DW_MEASURING_MODE_GDI_CLASSIC,
        )
    } else if treat_like_bitmap {
        (
            gdi_text_size,
            DW_RENDERING_MODE_NATURAL_SYMMETRIC,
            DW_TEXTURE_CLEARTYPE_3X1,
            gdi_text_size,
            DW_MEASURING_MODE_GDI_CLASSIC,
        )
    } else if let Some(r) = gasp
        .and_then(|g| find_gasp_range(g, gdi_text_size.round() as i32))
        .filter(|r| r.version >= 1)
    {
        let mode = if r.is_symmetric_smoothing() {
            DW_RENDERING_MODE_NATURAL_SYMMETRIC
        } else {
            DW_RENDERING_MODE_NATURAL
        };
        (
            real_text_size,
            mode,
            DW_TEXTURE_CLEARTYPE_3X1,
            real_text_size,
            DW_MEASURING_MODE_NATURAL,
        )
    } else if real_text_size > 20.0 || !maxp.is_some_and(is_maxp_hinted) {
        (
            real_text_size,
            DW_RENDERING_MODE_NATURAL_SYMMETRIC,
            DW_TEXTURE_CLEARTYPE_3X1,
            real_text_size,
            DW_MEASURING_MODE_NATURAL,
        )
    } else {
        (
            gdi_text_size,
            DW_RENDERING_MODE_NATURAL,
            DW_TEXTURE_CLEARTYPE_3X1,
            real_text_size,
            DW_MEASURING_MODE_NATURAL,
        )
    };

    let mut antialias_mode = DW_ANTIALIAS_MODE_CLEARTYPE;
    if input.has_factory2_and_face2
        && input.mask_format == SK_MASK_A8
        && (input.flags & FLAG_GEN_A8_FROM_LCD) == 0
    {
        texture_type = DW_TEXTURE_ALIASED_1X1;
        antialias_mode = DW_ANTIALIAS_MODE_GRAYSCALE;
    }

    let mut grid_fit_mode = DW_GRID_FIT_MODE_ENABLED;
    if input.hinting == SK_HINTING_NONE {
        grid_fit_mode = DW_GRID_FIT_MODE_DISABLED;
        if rendering_mode != DW_RENDERING_MODE_ALIASED {
            rendering_mode = DW_RENDERING_MODE_NATURAL_SYMMETRIC;
        }
    }

    if input.is_linear_metrics {
        text_size_measure = real_text_size;
        measuring_mode = DW_MEASURING_MODE_NATURAL;
    }

    if measuring_mode != DW_MEASURING_MODE_NATURAL && input.has_cbdt {
        measuring_mode = DW_MEASURING_MODE_NATURAL;
    }

    let _ = &mut text_size_render;
    DwRenderingConfig {
        text_size_render,
        text_size_measure,
        rendering_mode,
        texture_type,
        measuring_mode,
        antialias_mode,
        grid_fit_mode,
    }
}

/// Computes horizontal glyph advance from DirectWrite `DWRITE_GLYPH_METRICS::advanceWidth`.
pub fn compute_dw_advance_x(
    text_size_measure: f32,
    advance_width: u32,
    design_units_per_em: u16,
    measuring_mode: u32,
) -> f32 {
    if design_units_per_em == 0 {
        return 0.0;
    }
    let mut adv = text_size_measure * (advance_width as f32) / (design_units_per_em as f32);
    if measuring_mode == DW_MEASURING_MODE_GDI_CLASSIC
        || measuring_mode == DW_MEASURING_MODE_GDI_NATURAL
    {
        adv = adv.round();
    }
    adv
}

/// DirectWrite font metrics output matching `SkFontMetrics`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DwFontMetrics {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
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

/// Raw `DWRITE_FONT_METRICS` fields + optional `DWRITE_FONT_METRICS1` glyphBox or `head` table.
#[derive(Debug, Clone, Copy)]
pub struct DwRawFontMetrics {
    pub design_units_per_em: u16,
    pub ascent: u16,
    pub descent: u16,
    pub line_gap: i16,
    pub cap_height: u16,
    pub x_height: u16,
    pub underline_position: i16,
    pub underline_thickness: u16,
    pub strikethrough_position: i16,
    pub strikethrough_thickness: u16,
    pub has_variations: bool,
    pub has_metrics1_box: bool,
    pub glyph_box_left: i16,
    pub glyph_box_top: i16,
    pub glyph_box_right: i16,
    pub glyph_box_bottom: i16,
}

/// Computes `SkFontMetrics` fields for `SkScalerContext_DW::generateFontMetrics`.
pub fn compute_dw_font_metrics(
    text_size_render: f32,
    raw: &DwRawFontMetrics,
    head_table: Option<&[u8]>,
) -> DwFontMetrics {
    let upem = raw.design_units_per_em as f32;
    let mut m = DwFontMetrics::default();
    if upem == 0.0 {
        return m;
    }

    m.ascent = -text_size_render * (raw.ascent as f32) / upem;
    m.descent = text_size_render * (raw.descent as f32) / upem;
    m.leading = text_size_render * (raw.line_gap as f32) / upem;
    m.x_height = text_size_render * (raw.x_height as f32) / upem;
    m.cap_height = text_size_render * (raw.cap_height as f32) / upem;
    m.underline_thickness = text_size_render * (raw.underline_thickness as f32) / upem;
    m.underline_position = -(text_size_render * (raw.underline_position as f32) / upem);
    m.strikeout_thickness = text_size_render * (raw.strikethrough_thickness as f32) / upem;
    m.strikeout_position = -(text_size_render * (raw.strikethrough_position as f32) / upem);

    m.flags |= FM_FLAG_UNDERLINE_THICKNESS
        | FM_FLAG_UNDERLINE_POSITION
        | FM_FLAG_STRIKEOUT_THICKNESS
        | FM_FLAG_STRIKEOUT_POSITION;

    if raw.has_variations {
        m.flags |= FM_FLAG_BOUNDS_INVALID;
    }

    if raw.has_metrics1_box {
        m.top = -text_size_render * (raw.glyph_box_top as f32) / upem;
        m.bottom = -text_size_render * (raw.glyph_box_bottom as f32) / upem;
        m.x_min = text_size_render * (raw.glyph_box_left as f32) / upem;
        m.x_max = text_size_render * (raw.glyph_box_right as f32) / upem;
        m.max_char_width = m.x_max - m.x_min;
        return m;
    }

    if let Some((x_min, y_min, x_max, y_max)) = head_table.and_then(parse_head_bbox) {
        m.top = -text_size_render * (y_max as f32) / upem;
        m.bottom = -text_size_render * (y_min as f32) / upem;
        m.x_min = text_size_render * (x_min as f32) / upem;
        m.x_max = text_size_render * (x_max as f32) / upem;
        m.max_char_width = m.x_max - m.x_min;
        return m;
    }

    m.flags |= FM_FLAG_BOUNDS_INVALID;
    m.top = m.ascent;
    m.bottom = m.descent;
    m
}

// ============================================================================
// DirectWrite Mask Conversion Kernels (BW, Grayscale→A8, RGB→A8, RGB→LCD16)
// ============================================================================

/// Packs 1-byte-per-pixel DirectWrite bilevel alpha mask into 1bpp `kBW_Format`.
pub fn dw_bilevel_to_bw(src: &[u8], width: usize, height: usize, dst: &mut [u8]) {
    let dst_rb = (width + 7) >> 3;
    let byte_count = width >> 3;
    let bit_count = width & 7;
    let mut s_off = 0usize;

    for y in 0..height {
        let d_row = y * dst_rb;
        for i in 0..byte_count {
            if s_off + 8 > src.len() || d_row + i >= dst.len() {
                break;
            }
            let byte = (src[s_off] & (1 << 7))
                | (src[s_off + 1] & (1 << 6))
                | (src[s_off + 2] & (1 << 5))
                | (src[s_off + 3] & (1 << 4))
                | (src[s_off + 4] & (1 << 3))
                | (src[s_off + 5] & (1 << 2))
                | (src[s_off + 6] & (1 << 1))
                | (src[s_off + 7] & (1 << 0));
            dst[d_row + i] = byte;
            s_off += 8;
        }
        if bit_count > 0 && d_row + byte_count < dst.len() {
            let mut byte = 0u8;
            let mut mask = 0x80u8;
            for i in 0..bit_count {
                if s_off + i < src.len() {
                    byte |= src[s_off + i] & mask;
                }
                mask >>= 1;
            }
            dst[d_row + byte_count] = byte;
        }
        s_off += bit_count;
    }
}

/// Converts DirectWrite grayscale alpha texture to `kA8_Format` with optional preblend LUT.
pub fn dw_grayscale_to_a8(
    src: &[u8],
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_rb: usize,
    preblend_g: Option<&[u8; 256]>,
) {
    let mut s_off = 0usize;
    for y in 0..height {
        let d_row = y * dst_rb;
        for x in 0..width {
            if s_off >= src.len() || d_row + x >= dst.len() {
                break;
            }
            let a = src[s_off];
            s_off += 1;
            dst[d_row + x] = match preblend_g {
                Some(lut) => lut[a as usize],
                None => a,
            };
        }
    }
}

/// Converts DirectWrite 3x1 ClearType RGB alpha texture to `kA8_Format` (`(r+g+b)/3`).
pub fn dw_rgb_to_a8(
    src: &[u8],
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_rb: usize,
    preblend_g: Option<&[u8; 256]>,
) {
    let mut s_off = 0usize;
    for y in 0..height {
        let d_row = y * dst_rb;
        for x in 0..width {
            if s_off + 3 > src.len() || d_row + x >= dst.len() {
                break;
            }
            let r = src[s_off] as u32;
            let g = src[s_off + 1] as u32;
            let b = src[s_off + 2] as u32;
            s_off += 3;
            let avg = ((r + g + b) / 3) as u8;
            dst[d_row + x] = match preblend_g {
                Some(lut) => lut[avg as usize],
                None => avg,
            };
        }
    }
}

/// Converts DirectWrite 3x1 ClearType RGB alpha texture to `kLCD16_Format` (RGB or BGR order).
pub fn dw_rgb_to_lcd16(
    src: &[u8],
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_rb: usize,
    is_rgb: bool,
    preblend: Option<(&[u8; 256], &[u8; 256], &[u8; 256])>,
) {
    let mut s_off = 0usize;
    for y in 0..height {
        let d_row = y * dst_rb;
        for x in 0..width {
            if s_off + 3 > src.len() || d_row + x * 2 + 2 > dst.len() {
                break;
            }
            let (mut r, mut g, mut b) = if is_rgb {
                (src[s_off], src[s_off + 1], src[s_off + 2])
            } else {
                (src[s_off + 2], src[s_off + 1], src[s_off])
            };
            s_off += 3;
            if let Some((tr, tg, tb)) = preblend {
                r = tr[r as usize];
                g = tg[g as usize];
                b = tb[b as usize];
            }
            let packed = pack_888_to_rgb16(r, g, b);
            let d_off = d_row + x * 2;
            dst[d_off..d_off + 2].copy_from_slice(&packed.to_ne_bytes());
        }
    }
}

// ============================================================================
// COLRv0 / COLRv1 Color & Gradient Math
// ============================================================================

/// Resolves a COLRv0 layer color from palette index, returning `(SkColor, is_valid)`.
pub fn resolve_colr_v0_color(
    palette_index: u16,
    foreground_color: u32,
    palette: &[u32],
) -> (u32, bool) {
    if palette_index == 0xFFFF {
        (foreground_color, true)
    } else if (palette_index as usize) < palette.len() {
        (palette[palette_index as usize], true)
    } else {
        (0xFF00_0000, false) // SK_ColorBLACK
    }
}

/// Maps `D2D1_EXTEND_MODE` (`0=CLAMP, 1=WRAP, 2=MIRROR`) to `SkTileMode` (`0=kClamp, 1=kRepeat, 2=kMirror`).
pub fn dw_extend_mode_to_tile_mode(extend_mode: u32) -> u32 {
    match extend_mode {
        0 => 0, // kClamp
        1 => 1, // kRepeat
        2 => 2, // kMirror
        _ => 0,
    }
}

/// Maps `DWRITE_COLOR_COMPOSITE_MODE` (0..=27) to `SkBlendMode` integer value.
pub fn dw_composite_mode_to_blend_mode(composite_mode: u32) -> u32 {
    match composite_mode {
        0 => 0,   // CLEAR -> kClear
        1 => 1,   // SRC -> kSrc
        2 => 2,   // DEST -> kDst
        3 => 3,   // SRC_OVER -> kSrcOver
        4 => 4,   // DEST_OVER -> kDstOver
        5 => 5,   // SRC_IN -> kSrcIn
        6 => 6,   // DEST_IN -> kDstIn
        7 => 7,   // SRC_OUT -> kSrcOut
        8 => 8,   // DEST_OUT -> kDstOut
        9 => 9,   // SRC_ATOP -> kSrcATop
        10 => 10, // DEST_ATOP -> kDstATop
        11 => 11, // XOR -> kXor
        12 => 12, // PLUS -> kPlus
        13 => 14, // SCREEN -> kScreen (SkBlendMode::kModulate is 13!)
        14 => 15, // OVERLAY -> kOverlay
        15 => 16, // DARKEN -> kDarken
        16 => 17, // LIGHTEN -> kLighten
        17 => 18, // COLOR_DODGE -> kColorDodge
        18 => 19, // COLOR_BURN -> kColorBurn
        19 => 20, // HARD_LIGHT -> kHardLight
        20 => 21, // SOFT_LIGHT -> kSoftLight
        21 => 22, // DIFFERENCE -> kDifference
        22 => 23, // EXCLUSION -> kExclusion
        23 => 24, // MULTIPLY -> kMultiply
        24 => 25, // HSL_HUE -> kHue
        25 => 26, // HSL_SATURATION -> kSaturation
        26 => 27, // HSL_COLOR -> kColor
        27 => 28, // HSL_LUMINOSITY -> kLuminosity
        _ => 2,   // default -> kDst
    }
}

/// Gradient stop matching `D2D1_GRADIENT_STOP`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub position: f32,
    pub color: [f32; 4],
}

fn lerp_color(c0: [f32; 4], c1: [f32; 4], t: f32) -> [f32; 4] {
    if t < 0.0 {
        return c0;
    }
    if t > 1.0 {
        return c1;
    }
    [
        c0[0] + (c1[0] - c0[0]) * t,
        c0[1] + (c1[1] - c0[1]) * t,
        c0[2] + (c1[2] - c0[2]) * t,
        c0[3] + (c1[3] - c0[3]) * t,
    ]
}

fn vector_projection(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let len_sq = b[0] * b[0] + b[1] * b[1];
    let len = len_sq.sqrt();
    if len == 0.0 {
        return [0.0, 0.0];
    }
    let scale = (a[0] * b[0] + a[1] * b[1]) / len_sq;
    [b[0] * scale, b[1] * scale]
}

fn truncate_to_stop_interpolating(
    zero_radius_stop: f32,
    stops: &mut Vec<GradientStop>,
    truncate_start: bool,
) {
    if stops.len() <= 1
        || zero_radius_stop < stops[0].position
        || stops[stops.len() - 1].position < zero_radius_stop
    {
        return;
    }

    let after_idx = if truncate_start {
        stops.partition_point(|s| s.position < zero_radius_stop)
    } else {
        stops.partition_point(|s| s.position <= zero_radius_stop)
    };
    if after_idx == 0 || after_idx >= stops.len() {
        return;
    }

    let prev = stops[after_idx - 1];
    let curr = stops[after_idx];
    let denom = curr.position - prev.position;
    let t = if denom != 0.0 {
        (zero_radius_stop - prev.position) / denom
    } else {
        0.0
    };
    let color = lerp_color(prev.color, curr.color, t);

    if truncate_start {
        stops.drain(0..after_idx);
        stops.insert(0, GradientStop { position: 0.0, color });
    } else {
        stops.truncate(after_idx);
        stops.push(GradientStop { position: 1.0, color });
    }
}

/// Prepared COLRv1 linear gradient draw plan.
#[derive(Debug, Clone, PartialEq)]
pub enum ColrLinearPlan {
    Empty,
    Solid([f32; 4]),
    Gradient {
        p0: [f32; 2],
        p1: [f32; 2],
        tile_mode: u32,
        stops: Vec<GradientStop>,
    },
}

/// Prepares COLRv1 linear gradient geometry & normalized stops.
pub fn prepare_colrv1_linear_gradient(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    extend_mode: u32,
    mut stops: Vec<GradientStop>,
) -> ColrLinearPlan {
    if stops.is_empty() {
        return ColrLinearPlan::Empty;
    }
    if stops.len() == 1 {
        return ColrLinearPlan::Solid(stops[0].color);
    }

    let d1 = [p1[0] - p0[0], p1[1] - p0[1]];
    let d2 = [p2[0] - p0[0], p2[1] - p0[1]];
    let cross = d1[0] * d2[1] - d1[1] * d2[0];
    if p1 == p0 || p2 == p0 || cross == 0.0 {
        return ColrLinearPlan::Solid(stops[0].color);
    }

    let perp = [d2[1], -d2[0]];
    let proj = vector_projection(d1, perp);
    let p3 = [p0[0] + proj[0], p0[1] + proj[1]];
    let mut out_p0 = p0;
    let mut out_p1 = p3;

    let tile_mode = dw_extend_mode_to_tile_mode(extend_mode);
    let mut range = stops[stops.len() - 1].position - stops[0].position;
    if range == 0.0 {
        if tile_mode != 0 {
            return ColrLinearPlan::Empty;
        }
        let last = *stops.last().unwrap();
        stops.push(GradientStop {
            position: last.position + 1.0,
            color: last.color,
        });
        range = 1.0;
    }

    if range != 1.0 || stops[0].position != 0.0 {
        let p0p3 = [p3[0] - p0[0], p3[1] - p0[1]];
        let first_pos = stops[0].position;
        let last_pos = stops[stops.len() - 1].position;
        out_p0 = [p0[0] + p0p3[0] * first_pos, p0[1] + p0p3[1] * first_pos];
        out_p1 = [p0[0] + p0p3[0] * last_pos, p0[1] + p0p3[1] * last_pos];

        let scale = 1.0 / range;
        for s in &mut stops {
            s.position = (s.position - first_pos) * scale;
        }
    }

    ColrLinearPlan::Gradient {
        p0: out_p0,
        p1: out_p1,
        tile_mode,
        stops,
    }
}

/// Prepared COLRv1 radial gradient draw plan.
#[derive(Debug, Clone, PartialEq)]
pub enum ColrRadialPlan {
    Empty,
    Solid([f32; 4]),
    Gradient {
        start: [f32; 2],
        start_radius: f32,
        end: [f32; 2],
        end_radius: f32,
        tile_mode: u32,
        stops: Vec<GradientStop>,
    },
}

/// Prepares COLRv1 radial (two-point conical) gradient parameters & stops, including
/// negative-radius truncation (Clamp) and positive circle projection (Repeat/Mirror).
pub fn prepare_colrv1_radial_gradient(
    mut start: [f32; 2],
    mut start_radius: f32,
    mut end: [f32; 2],
    mut end_radius: f32,
    extend_mode: u32,
    mut stops: Vec<GradientStop>,
) -> ColrRadialPlan {
    if stops.is_empty() {
        return ColrRadialPlan::Empty;
    }
    if stops.len() == 1 {
        return ColrRadialPlan::Solid(stops[0].color);
    }

    let tile_mode = dw_extend_mode_to_tile_mode(extend_mode);
    let mut range = stops[stops.len() - 1].position - stops[0].position;
    if range == 0.0 {
        if tile_mode != 0 {
            return ColrRadialPlan::Empty;
        }
        let last = *stops.last().unwrap();
        stops.push(GradientStop {
            position: last.position + 1.0,
            color: last.color,
        });
        range = 1.0;
    }

    if range != 1.0 || stops[0].position != 0.0 {
        let start_to_end = [end[0] - start[0], end[1] - start[1]];
        let radius_diff = end_radius - start_radius;
        let scale = 1.0 / range;
        let first_pos = stops[0].position;
        let last_pos = stops[stops.len() - 1].position;

        let new_end = [
            start[0] + start_to_end[0] * last_pos,
            start[1] + start_to_end[1] * last_pos,
        ];
        let new_start = [
            start[0] + start_to_end[0] * first_pos,
            start[1] + start_to_end[1] * first_pos,
        ];
        let new_end_r = start_radius + radius_diff * last_pos;
        let new_start_r = start_radius + radius_diff * first_pos;

        start = new_start;
        end = new_end;
        start_radius = new_start_r;
        end_radius = new_end_r;

        for s in &mut stops {
            s.position = (s.position - first_pos) * scale;
        }
    }

    if start_radius < 0.0 || end_radius < 0.0 {
        if start_radius == end_radius && start_radius < 0.0 {
            return ColrRadialPlan::Empty;
        }

        if tile_mode == 0 {
            let start_to_end = [end[0] - start[0], end[1] - start[1]];
            let radius_diff = end_radius - start_radius;
            let mut zero_radius_stop = 0.0f32;
            let mut truncate_start = true;

            if start_radius < 0.0 {
                truncate_start = true;
                zero_radius_stop = -start_radius / (end_radius - start_radius);
                start_radius = 0.0;
                let diff = [end[0] - start[0], end[1] - start[1]];
                start = [
                    start[0] + diff[0] * zero_radius_stop,
                    start[1] + diff[1] * zero_radius_stop,
                ];
            }
            if end_radius < 0.0 {
                truncate_start = false;
                zero_radius_stop = -start_radius / (end_radius - start_radius);
                end_radius = 0.0;
                let diff = [end[0] - start[0], end[1] - start[1]];
                let factor = 1.0 - zero_radius_stop;
                end = [end[0] - diff[0] * factor, end[1] - diff[1] * factor];
            }

            if !(start_radius == 0.0 && end_radius == 0.0) {
                truncate_to_stop_interpolating(zero_radius_stop, &mut stops, truncate_start);
            } else if radius_diff > 0.0 {
                end = [start[0] + start_to_end[0], start[1] + start_to_end[1]];
                end_radius = radius_diff;
                let last = *stops.last().unwrap();
                stops.clear();
                stops.push(last);
            } else {
                start = [start[0] - start_to_end[0], start[1] - start_to_end[1]];
                start_radius = -radius_diff;
                stops.truncate(1);
            }
        } else {
            let start_to_end = [end[0] - start[0], end[1] - start[1]];
            let radius_diff = end_radius - start_radius;
            let factor_zero_crossing = start_radius / (start_radius - end_radius);
            let in_range = (0.0..=1.0).contains(&factor_zero_crossing);
            let direction = if in_range && radius_diff < 0.0 {
                -1.0
            } else {
                1.0
            };
            let scaled = factor_zero_crossing * direction;
            let mut rounded = if scaled > 0.0 {
                scaled.ceil() as i32
            } else {
                (scaled.floor() as i32) - 1
            };
            if tile_mode == 2 && rounded % 2 != 0 {
                rounded += if rounded < 0 { -1 } else { 1 };
            }
            let proj = rounded as f32;
            start_radius += proj * radius_diff;
            end_radius += proj * radius_diff;
            start = [
                start[0] + start_to_end[0] * proj,
                start[1] + start_to_end[1] * proj,
            ];
            end = [
                end[0] + start_to_end[0] * proj,
                end[1] + start_to_end[1] * proj,
            ];
        }
    }

    ColrRadialPlan::Gradient {
        start,
        start_radius,
        end,
        end_radius,
        tile_mode,
        stops,
    }
}

/// Prepared COLRv1 sweep gradient draw plan.
#[derive(Debug, Clone, PartialEq)]
pub enum ColrSweepPlan {
    Empty,
    Solid([f32; 4]),
    Gradient {
        center: [f32; 2],
        start_angle: f32,
        end_angle: f32,
        tile_mode: u32,
        stops: Vec<GradientStop>,
    },
}

/// Prepares COLRv1 sweep gradient angles (converting CCW to CW) and normalized stops.
pub fn prepare_colrv1_sweep_gradient(
    center: [f32; 2],
    start_angle: f32,
    end_angle: f32,
    extend_mode: u32,
    mut stops: Vec<GradientStop>,
) -> ColrSweepPlan {
    if stops.is_empty() {
        return ColrSweepPlan::Empty;
    }
    if stops.len() == 1 {
        return ColrSweepPlan::Solid(stops[0].color);
    }

    let sector_angle = end_angle - start_angle;
    let tile_mode = dw_extend_mode_to_tile_mode(extend_mode);
    if sector_angle == 0.0 && tile_mode != 0 {
        return ColrSweepPlan::Empty;
    }

    let mut start_scaled = start_angle + sector_angle * stops[0].position;
    let mut end_scaled = start_angle + sector_angle * stops[stops.len() - 1].position;

    let mut range = stops[stops.len() - 1].position - stops[0].position;
    if range == 0.0 {
        if tile_mode != 0 {
            return ColrSweepPlan::Empty;
        }
        let last = *stops.last().unwrap();
        stops.push(GradientStop {
            position: last.position + 1.0,
            color: last.color,
        });
        range = 1.0;
    }

    let scale = 1.0 / range;
    let start_offset = stops[0].position;
    for s in &mut stops {
        s.position = (s.position - start_offset) * scale;
    }

    start_scaled = 360.0 - start_scaled;
    end_scaled = 360.0 - end_scaled;
    if start_scaled >= end_scaled {
        core::mem::swap(&mut start_scaled, &mut end_scaled);
        stops.reverse();
        for s in &mut stops {
            s.position = 1.0 - s.position;
        }
    }

    ColrSweepPlan::Gradient {
        center,
        start_angle: start_scaled,
        end_angle: end_scaled,
        tile_mode,
        stops,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gasp_maxp_eblc_parsers() {
        let mut maxp = [0u8; 32];
        maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        maxp[26..28].copy_from_slice(&42u16.to_be_bytes());
        assert!(is_maxp_hinted(&maxp));
        maxp[26..28].copy_from_slice(&0u16.to_be_bytes());
        assert!(!is_maxp_hinted(&maxp));

        // GASP v1 with 2 ranges: [0..=8] gridfit only, [9..=65535] symmetric smoothing
        let mut gasp = Vec::new();
        gasp.extend_from_slice(&1u16.to_be_bytes());
        gasp.extend_from_slice(&2u16.to_be_bytes());
        gasp.extend_from_slice(&8u16.to_be_bytes());
        gasp.extend_from_slice(&GASP_GRIDFIT_MASK.to_be_bytes());
        gasp.extend_from_slice(&0xFFFFu16.to_be_bytes());
        gasp.extend_from_slice(&(GASP_GRIDFIT_MASK | GASP_SYMMETRIC_SMOOTHING_MASK).to_be_bytes());

        let r_small = find_gasp_range(&gasp, 8).unwrap();
        assert_eq!((r_small.min, r_small.max, r_small.version), (0, 8, 1));
        assert!(r_small.is_gridfit_only());
        assert!(!r_small.is_symmetric_smoothing());

        let r_big = find_gasp_range(&gasp, 16).unwrap();
        assert_eq!((r_big.min, r_big.max), (9, 0xFFFF));
        assert!(r_big.is_symmetric_smoothing());
    }

    #[test]
    fn dw_rendering_mode_selection() {
        let base_input = DwRenderingConfigInput {
            real_text_size: 16.0,
            mask_format: SK_MASK_A8,
            flags: 0,
            hinting: 2, // Normal
            pre_skew_x: 0.0,
            post_2x2: [[1.0, 0.0], [0.0, 1.0]],
            is_linear_metrics: false,
            has_factory2_and_face2: true,
            has_cbdt: false,
        };
        let cfg = select_dw_rendering_config(&base_input, None, None, None, None);
        assert_eq!(cfg.rendering_mode, DW_RENDERING_MODE_NATURAL_SYMMETRIC);
        assert_eq!(cfg.antialias_mode, DW_ANTIALIAS_MODE_GRAYSCALE);
        assert_eq!(cfg.texture_type, DW_TEXTURE_ALIASED_1X1);

        let bw_input = DwRenderingConfigInput {
            mask_format: SK_MASK_BW,
            ..base_input
        };
        let bw_cfg = select_dw_rendering_config(&bw_input, None, None, None, None);
        assert_eq!(bw_cfg.rendering_mode, DW_RENDERING_MODE_ALIASED);
        assert_eq!(bw_cfg.measuring_mode, DW_MEASURING_MODE_GDI_CLASSIC);

        let cbdt_bw = DwRenderingConfigInput {
            has_cbdt: true,
            ..bw_input
        };
        let cbdt_cfg = select_dw_rendering_config(&cbdt_bw, None, None, None, None);
        assert_eq!(cbdt_cfg.measuring_mode, DW_MEASURING_MODE_NATURAL);
    }

    #[test]
    fn dw_mask_conversion_kernels() {
        let src_bw = [0xFF, 0x00, 0xFF, 0x00, 0xFF, 0xFF, 0x00, 0xFF, 0xFF, 0x00];
        let mut dst_bw = [0u8; 2];
        dw_bilevel_to_bw(&src_bw, 10, 1, &mut dst_bw);
        assert_eq!(dst_bw, [0b1010_1101, 0b1000_0000]);

        let src_rgb = [30u8, 60, 90, 255, 0, 0];
        let mut dst_a8 = [0u8; 2];
        dw_rgb_to_a8(&src_rgb, 2, 1, &mut dst_a8, 2, None);
        assert_eq!(dst_a8, [60, 85]);

        let mut dst_lcd = [0u8; 4];
        dw_rgb_to_lcd16(&src_rgb, 2, 1, &mut dst_lcd, 4, false, None);
        // BGR order for second pixel [255, 0, 0] -> b=255, g=0, r=0
        let px1 = u16::from_ne_bytes([dst_lcd[2], dst_lcd[3]]);
        assert_eq!(px1, pack_888_to_rgb16(0, 0, 255));
    }

    #[test]
    fn colrv1_gradient_math() {
        // Linear gradient with non-[0,1] stops
        let stops = vec![
            GradientStop { position: 0.25, color: [1.0, 0.0, 0.0, 1.0] },
            GradientStop { position: 0.75, color: [0.0, 0.0, 1.0, 1.0] },
        ];
        match prepare_colrv1_linear_gradient([0.0, 0.0], [100.0, 0.0], [0.0, 100.0], 0, stops) {
            ColrLinearPlan::Gradient { p0, p1, stops, .. } => {
                assert!((p0[0] - 25.0).abs() < 1e-4);
                assert!((p1[0] - 75.0).abs() < 1e-4);
                assert!((stops[0].position - 0.0).abs() < 1e-5);
                assert!((stops[1].position - 1.0).abs() < 1e-5);
            }
            other => panic!("unexpected linear plan: {:?}", other),
        }

        // Radial gradient with negative start radius under Clamp -> truncated at r=0
        let rad_stops = vec![
            GradientStop { position: 0.0, color: [1.0, 0.0, 0.0, 1.0] },
            GradientStop { position: 1.0, color: [0.0, 0.0, 1.0, 1.0] },
        ];
        match prepare_colrv1_radial_gradient([0.0, 0.0], -10.0, [20.0, 0.0], 10.0, 0, rad_stops) {
            ColrRadialPlan::Gradient { start, start_radius, end_radius, stops, .. } => {
                assert!((start[0] - 10.0).abs() < 1e-4);
                assert!((start_radius - 0.0).abs() < 1e-4);
                assert!((end_radius - 10.0).abs() < 1e-4);
                assert!((stops[0].color[0] - 0.5).abs() < 1e-4);
                assert!((stops[0].color[2] - 0.5).abs() < 1e-4);
            }
            other => panic!("unexpected radial plan: {:?}", other),
        }

        // Sweep gradient CCW [0, 90] -> CW [270, 360] with reversed stops
        let sw_stops = vec![
            GradientStop { position: 0.0, color: [1.0, 0.0, 0.0, 1.0] },
            GradientStop { position: 1.0, color: [0.0, 1.0, 0.0, 1.0] },
        ];
        match prepare_colrv1_sweep_gradient([5.0, 5.0], 0.0, 90.0, 0, sw_stops) {
            ColrSweepPlan::Gradient { start_angle, end_angle, stops, .. } => {
                assert!((start_angle - 270.0).abs() < 1e-4);
                assert!((end_angle - 360.0).abs() < 1e-4);
                assert_eq!(stops[0].color, [0.0, 1.0, 0.0, 1.0]);
                assert_eq!(stops[1].color, [1.0, 0.0, 0.0, 1.0]);
            }
            other => panic!("unexpected sweep plan: {:?}", other),
        }

        assert_eq!(dw_composite_mode_to_blend_mode(13), 14); // SCREEN -> kScreen
        assert_eq!(dw_composite_mode_to_blend_mode(27), 28); // HSL_LUMINOSITY -> kLuminosity
    }

    #[test]
    fn eblc_ebsc_and_head_font_metrics_fallback() {
        let mut eblc = vec![0u8; 8 + 48];
        eblc[0..4].copy_from_slice(&0x0002_0000u32.to_be_bytes());
        eblc[4..8].copy_from_slice(&1u32.to_be_bytes());
        eblc[8 + 40..8 + 42].copy_from_slice(&10u16.to_be_bytes());
        eblc[8 + 42..8 + 44].copy_from_slice(&20u16.to_be_bytes());
        eblc[8 + 44] = 12;
        eblc[8 + 45] = 12;
        assert!(eblc_has_bitmap_strike(&eblc, 10, 14));
        assert!(!eblc_has_bitmap_strike(&eblc, 13, 16));

        let mut ebsc = vec![0u8; 8 + 28];
        ebsc[0..4].copy_from_slice(&0x0002_0000u32.to_be_bytes());
        ebsc[4..8].copy_from_slice(&1u32.to_be_bytes());
        ebsc[8 + 24] = 14;
        ebsc[8 + 25] = 14;
        assert!(ebsc_has_bitmap_strike(&ebsc, 12, 16));
        assert!(!ebsc_has_bitmap_strike(&ebsc, 8, 12));

        let mut head = [0u8; 54];
        head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        head[36..38].copy_from_slice(&(-50i16).to_be_bytes());
        head[38..40].copy_from_slice(&(-250i16).to_be_bytes());
        head[40..42].copy_from_slice(&(950i16).to_be_bytes());
        head[42..44].copy_from_slice(&(750i16).to_be_bytes());

        let raw = DwRawFontMetrics {
            design_units_per_em: 1000,
            ascent: 800,
            descent: 200,
            line_gap: 100,
            cap_height: 700,
            x_height: 500,
            underline_position: -100,
            underline_thickness: 50,
            strikethrough_position: 300,
            strikethrough_thickness: 50,
            has_variations: false,
            has_metrics1_box: false,
            glyph_box_left: 0,
            glyph_box_top: 0,
            glyph_box_right: 0,
            glyph_box_bottom: 0,
        };
        let fm = compute_dw_font_metrics(20.0, &raw, Some(&head));
        assert!((fm.ascent - (-16.0)).abs() < 1e-4);
        assert!((fm.descent - 4.0).abs() < 1e-4);
        assert!((fm.top - (-15.0)).abs() < 1e-4);
        assert!((fm.bottom - 5.0).abs() < 1e-4);
        assert!((fm.max_char_width - 20.0).abs() < 1e-4);
        assert_eq!(fm.flags & FM_FLAG_BOUNDS_INVALID, 0);

        let fm_no_head = compute_dw_font_metrics(20.0, &raw, None);
        assert_ne!(fm_no_head.flags & FM_FLAG_BOUNDS_INVALID, 0);
        assert_eq!(fm_no_head.top, fm_no_head.ascent);
        assert_eq!(fm_no_head.bottom, fm_no_head.descent);
    }

    #[test]
    fn colrv1_radial_mirror_negative_radius_and_colr_v0() {
        let stops = vec![
            GradientStop { position: 0.0, color: [1.0, 0.0, 0.0, 1.0] },
            GradientStop { position: 1.0, color: [0.0, 1.0, 0.0, 1.0] },
        ];
        match prepare_colrv1_radial_gradient([0.0, 0.0], -5.0, [10.0, 0.0], 5.0, 2, stops) {
            ColrRadialPlan::Gradient { start_radius, end_radius, tile_mode, .. } => {
                assert_eq!(tile_mode, 2);
                assert!(start_radius >= 0.0);
                assert!(end_radius >= 0.0);
            }
            other => panic!("unexpected plan: {:?}", other),
        }

        let pal = [0xFF11_2233, 0xFF44_5566];
        assert_eq!(resolve_colr_v0_color(0xFFFF, 0xFFAA_BBCC, &pal), (0xFFAA_BBCC, true));
        assert_eq!(resolve_colr_v0_color(1, 0xFFAA_BBCC, &pal), (0xFF44_5566, true));
        assert_eq!(resolve_colr_v0_color(5, 0xFFAA_BBCC, &pal), (0xFF00_0000, false));
    }
}
