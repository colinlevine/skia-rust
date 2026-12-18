//! GDI font host logic: LOGFONT ↔ SkFontStyle, scaler rec filtering, inverse gamma LUTs,
//! RGB→A8 / RGB→LCD16 / BW mask blitters, TrueType `TTPOLYGONHEADER`/`TTPOLYCURVE` outline
//! decoder (standard and slight-hinted X/Y merge), SFNT table directory parsing, and advanced
//! metrics computation.
//!
//! Ports logic from `src/ports/SkFontHost_win.cpp`.

use crate::com::PathCmd;

// `SkMask::Format` constants
pub const SK_MASK_BW: u8 = 0;
pub const SK_MASK_A8: u8 = 1;
pub const SK_MASK_LCD16: u8 = 4;

// `SkFontHinting` constants
pub const SK_HINTING_NONE: u8 = 0;
pub const SK_HINTING_SLIGHT: u8 = 1;
pub const SK_HINTING_NORMAL: u8 = 2;
pub const SK_HINTING_FULL: u8 = 3;

// `SkScalerContext::Flags` constants
pub const FLAG_EMBEDDED_BITMAP_TEXT: u32 = 0x0004;
pub const FLAG_EMBOLDEN: u32 = 0x0008;
pub const FLAG_FORCE_AUTOHINTING: u32 = 0x0020;
pub const FLAG_LCD_VERTICAL: u32 = 0x0200;
pub const FLAG_LCD_BGR_ORDER: u32 = 0x0400;
pub const FLAG_GEN_A8_FROM_LCD: u32 = 0x0800;

// Win32 GDI constants
pub const NONANTIALIASED_QUALITY: u8 = 3;
pub const ANTIALIASED_QUALITY: u8 = 4;
pub const CLEARTYPE_QUALITY: u8 = 5;
pub const ANSI_CHARSET: u8 = 0;
pub const DEFAULT_CHARSET: u8 = 1;

pub const TMPF_FIXED_PITCH: u8 = 0x01;
pub const TMPF_VECTOR: u8 = 0x02;
pub const TMPF_TRUETYPE: u8 = 0x04;
pub const TMPF_DEVICE: u8 = 0x08;

pub const FF_ROMAN: u8 = 1 << 4;
pub const FF_SCRIPT: u8 = 4 << 4;

pub const TT_PRIM_LINE: u16 = 1;
pub const TT_PRIM_QSPLINE: u16 = 2;

// `SkFontStyle` constants
pub const SK_FONT_STYLE_NORMAL_WIDTH: i32 = 5;
pub const SK_FONT_STYLE_UPRIGHT_SLANT: i32 = 0;
pub const SK_FONT_STYLE_ITALIC_SLANT: i32 = 1;

// `SkAdvancedTypefaceMetrics` constants
pub const ADV_STYLE_FIXED_PITCH: u32 = 0x0000_0001;
pub const ADV_STYLE_SERIF: u32 = 0x0000_0002;
pub const ADV_STYLE_SCRIPT: u32 = 0x0000_0008;
pub const ADV_STYLE_ITALIC: u32 = 0x0000_0040;
pub const ADV_FLAG_NOT_EMBEDDABLE: u8 = 1 << 1;

/// GDI font classification matching `SkScalerContext_GDI::Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GdiFontType {
    TrueType = 0,
    Bitmap = 1,
    Line = 2,
}

/// Maps `LOGFONT` weight & italic flag to `(weight, width, slant)` for `SkFontStyle`.
pub fn style_from_logfont(weight: i32, italic: bool) -> (i32, i32, i32) {
    let slant = if italic {
        SK_FONT_STYLE_ITALIC_SLANT
    } else {
        SK_FONT_STYLE_UPRIGHT_SLANT
    };
    (weight, SK_FONT_STYLE_NORMAL_WIDTH, slant)
}

/// Returns `true` if `LOGFONT` should be included by `enum_family_proc`.
pub fn valid_logfont_for_enum(first_char: u16, charset: u8) -> bool {
    first_char != 0 && first_char != ('@' as u16) && charset == ANSI_CHARSET
}

/// Returns `true` if the font is fixed-pitch (`TMPF_FIXED_PITCH` is inverted in Win32!).
pub fn gdi_is_fixed_pitch(tm_pitch_and_family: u8) -> bool {
    (tm_pitch_and_family & TMPF_FIXED_PITCH) == 0
}

/// Returns `true` if GDI can render the font with ClearType LCD.
pub fn gdi_can_be_lcd(tm_pitch_and_family: u8) -> bool {
    !((tm_pitch_and_family & TMPF_VECTOR) != 0 && (tm_pitch_and_family & TMPF_DEVICE) != 0)
}

/// Classifies GDI font type from `TEXTMETRIC::tmPitchAndFamily`.
pub fn classify_gdi_font_type(tm_pitch_and_family: u8) -> GdiFontType {
    if (tm_pitch_and_family & TMPF_VECTOR) != 0 {
        if (tm_pitch_and_family & (TMPF_TRUETYPE | TMPF_DEVICE)) != 0 {
            GdiFontType::TrueType
        } else {
            GdiFontType::Line
        }
    } else {
        GdiFontType::Bitmap
    }
}

/// Computes `lfQuality` for GDI `CreateFontIndirect`.
pub fn compute_gdi_quality(mask_format: u8, flags: u32) -> u8 {
    match mask_format {
        SK_MASK_BW => NONANTIALIASED_QUALITY,
        SK_MASK_LCD16 => CLEARTYPE_QUALITY,
        _ => {
            if (flags & FLAG_GEN_A8_FROM_LCD) != 0 {
                CLEARTYPE_QUALITY
            } else {
                ANTIALIASED_QUALITY
            }
        }
    }
}

/// Returns `true` if there is no non-90-degree rotation or skew.
pub fn is_axis_aligned(pre_skew_x: f32, post_2x2: [[f32; 2]; 2]) -> bool {
    pre_skew_x == 0.0
        && ((post_2x2[0][1] == 0.0 && post_2x2[1][0] == 0.0)
            || (post_2x2[0][0] == 0.0 && post_2x2[1][1] == 0.0))
}

/// Returns `true` if GDI should generate the glyph from its path with Skia instead of GDI blitting.
pub fn need_to_render_with_skia(
    hinting: u8,
    mask_format: u8,
    axis_aligned: bool,
    enforce_rotated_aa: bool,
) -> bool {
    if enforce_rotated_aa && mask_format == SK_MASK_A8 && !axis_aligned {
        return true;
    }
    hinting == SK_HINTING_NONE || hinting == SK_HINTING_SLIGHT
}

/// Filters `SkScalerContextRec` fields for `LogFontTypeface::onFilterRec`.
///
/// Returns `(mask_format, flags, hinting)`.
pub fn filter_gdi_rec(
    mut mask_format: u8,
    mut flags: u32,
    hinting: u8,
    can_be_lcd: bool,
) -> (u8, u32, u8) {
    if (flags & (FLAG_LCD_BGR_ORDER | FLAG_LCD_VERTICAL)) != 0 {
        mask_format = SK_MASK_A8;
        flags |= FLAG_GEN_A8_FROM_LCD;
    }

    let unsupported = FLAG_FORCE_AUTOHINTING
        | FLAG_EMBEDDED_BITMAP_TEXT
        | FLAG_EMBOLDEN
        | FLAG_LCD_BGR_ORDER
        | FLAG_LCD_VERTICAL;
    flags &= !unsupported;

    let out_hinting = match hinting {
        SK_HINTING_NONE | SK_HINTING_SLIGHT => SK_HINTING_NONE,
        SK_HINTING_NORMAL | SK_HINTING_FULL => SK_HINTING_NORMAL,
        _ => hinting,
    };

    if !can_be_lcd && mask_format == SK_MASK_LCD16 {
        mask_format = SK_MASK_A8;
        flags &= !FLAG_GEN_A8_FROM_LCD;
    }

    (mask_format, flags, out_hinting)
}

/// Aligns `n` up to a multiple of 32 (for 1bpp DIB section row widths).
pub fn align_to_32(n: i32) -> i32 {
    (n + 31) & !31
}

/// Rounds `scale_y` to an integer GDI text size, clamping 0 to 1.0.
pub fn compute_gdi_text_size(scale_y: f32) -> f32 {
    let rounded = (scale_y + 0.5).floor();
    if rounded == 0.0 {
        1.0
    } else {
        rounded
    }
}

/// Builds a 256-entry power LUT `round((i / 255.0)^gamma * 255.0)` matching `build_power_table`.
pub fn build_power_table(gamma: f32) -> [u8; 256] {
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let x = (i as f32 / 255.0).powf(gamma);
        let xx = (x * 255.0 + 0.5).floor();
        *slot = xx.clamp(0.0, 255.0) as u8;
    }
    table
}

/// Returns the GDI grayscale inverse-gamma LUT (hard-coded gamma 2.3).
pub fn inverse_gamma_table_gdi() -> [u8; 256] {
    build_power_table(2.3)
}

/// Returns the GDI ClearType inverse-gamma LUT from `SPI_GETFONTSMOOTHINGCONTRAST`.
///
/// If `contrast_level == 0`, uses the Windows default `1400` (gamma 1.4).
pub fn inverse_gamma_table_cleartype(contrast_level: u32) -> [u8; 256] {
    let level = if contrast_level == 0 {
        1400
    } else {
        contrast_level
    };
    build_power_table(level as f32 / 1000.0)
}

/// ITU BT.709 luminance matching `SkComputeLuminance` in `src/core/SkColorData.h`.
#[inline]
pub fn compute_luminance(r: u8, g: u8, b: u8) -> u8 {
    (((r as u32) * 54 + (g as u32) * 183 + (b as u32) * 19) >> 8) as u8
}

/// Packs 8-bit RGB into RGB565 matching `SkPack888ToRGB16` in `src/core/SkColorData.h`.
#[inline]
pub fn pack_888_to_rgb16(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

/// Applies a 256-entry inverse-gamma table in-place to a GDI `xxRRGGBB` pixel buffer.
pub fn apply_inverse_gamma_to_rgb_buffer(
    pixels: &mut [u8],
    src_rb: usize,
    width: usize,
    height: usize,
    table: &[u8; 256],
) {
    for y in 0..height {
        let row_start = y * src_rb;
        for x in 0..width {
            let off = row_start + x * 4;
            if off + 4 > pixels.len() {
                break;
            }
            let px = u32::from_ne_bytes([
                pixels[off],
                pixels[off + 1],
                pixels[off + 2],
                pixels[off + 3],
            ]);
            let r = ((px >> 16) & 0xFF) as usize;
            let g = ((px >> 8) & 0xFF) as usize;
            let b = (px & 0xFF) as usize;
            let out = ((table[r] as u32) << 16) | ((table[g] as u32) << 8) | (table[b] as u32);
            pixels[off..off + 4].copy_from_slice(&out.to_ne_bytes());
        }
    }
}

/// Copies a bottom-up GDI 1bpp BW bitmap into a top-down Skia BW mask buffer.
pub fn gdi_bw_flip_rows(
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_rb: usize,
    height: usize,
) {
    if height == 0 {
        return;
    }
    for y in 0..height {
        let s_off = y * src_rb;
        let d_off = (height - 1 - y) * dst_rb;
        if s_off + dst_rb <= src.len() && d_off + dst_rb <= dst.len() {
            dst[d_off..d_off + dst_rb].copy_from_slice(&src[s_off..s_off + dst_rb]);
        }
    }
}

/// Converts a bottom-up GDI `xxRRGGBB` DIB into a top-down A8 mask with optional preblend LUT.
pub fn gdi_rgb_to_a8(
    src: &[u8],
    src_rb: usize,
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_rb: usize,
    preblend_g: Option<&[u8; 256]>,
) {
    if height == 0 {
        return;
    }
    for y in 0..height {
        let s_row = y * src_rb;
        let d_row = (height - 1 - y) * dst_rb;
        for x in 0..width {
            let s_off = s_row + x * 4;
            let d_off = d_row + x;
            if s_off + 4 > src.len() || d_off >= dst.len() {
                break;
            }
            let px = u32::from_ne_bytes([
                src[s_off],
                src[s_off + 1],
                src[s_off + 2],
                src[s_off + 3],
            ]);
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            let lum = compute_luminance(r, g, b);
            dst[d_off] = match preblend_g {
                Some(lut) => lut[lum as usize],
                None => lum,
            };
        }
    }
}

/// Converts a bottom-up GDI `xxRRGGBB` DIB into a top-down RGB565 LCD16 mask with optional preblend.
pub fn gdi_rgb_to_lcd16(
    src: &[u8],
    src_rb: usize,
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_rb: usize,
    preblend: Option<(&[u8; 256], &[u8; 256], &[u8; 256])>,
) {
    if height == 0 {
        return;
    }
    for y in 0..height {
        let s_row = y * src_rb;
        let d_row = (height - 1 - y) * dst_rb;
        for x in 0..width {
            let s_off = s_row + x * 4;
            let d_off = d_row + x * 2;
            if s_off + 4 > src.len() || d_off + 2 > dst.len() {
                break;
            }
            let px = u32::from_ne_bytes([
                src[s_off],
                src[s_off + 1],
                src[s_off + 2],
                src[s_off + 3],
            ]);
            let mut r = ((px >> 16) & 0xFF) as u8;
            let mut g = ((px >> 8) & 0xFF) as u8;
            let mut b = (px & 0xFF) as u8;
            if let Some((tr, tg, tb)) = preblend {
                r = tr[r as usize];
                g = tg[g as usize];
                b = tb[b as usize];
            }
            let packed = pack_888_to_rgb16(r, g, b);
            dst[d_off..d_off + 2].copy_from_slice(&packed.to_ne_bytes());
        }
    }
}

/// Sanitizes BMP glyph IDs returned by `GetGlyphIndicesW(..., GGI_MARK_NONEXISTING_GLYPHS)`.
pub fn sanitize_bmp_glyphs(glyphs: &mut [u16], ox1f_hack: bool) {
    for g in glyphs.iter_mut() {
        if *g == 0xFFFF || (ox1f_hack && *g == 0x1F) {
            *g = 0;
        }
    }
}

/// Parses big-endian OpenType table directory entries into host-order tags.
pub fn parse_sfnt_table_tags(dir_bytes: &[u8], num_tables: usize) -> Vec<u32> {
    let max_entries = (dir_bytes.len() / 16).min(num_tables);
    let mut tags = Vec::with_capacity(max_entries);
    for i in 0..max_entries {
        let off = i * 16;
        let tag = u32::from_be_bytes([
            dir_bytes[off],
            dir_bytes[off + 1],
            dir_bytes[off + 2],
            dir_bytes[off + 3],
        ]);
        tags.push(tag);
    }
    tags
}

// ============================================================================
// GDI TrueType Outline Buffer (`TTPOLYGONHEADER` / `TTPOLYCURVE`) Decoder
// ============================================================================

/// Fixed-point 16.16 coordinate matching Win32 `FIXED` (`WORD fract; short value;` in little-endian).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fixed16 {
    raw: i32,
}

impl Fixed16 {
    #[inline]
    fn from_le_bytes(b: &[u8]) -> Self {
        let fract = u16::from_le_bytes([b[0], b[1]]);
        let value = i16::from_le_bytes([b[2], b[3]]);
        let raw = ((value as i32) << 16) | (fract as i32);
        Self { raw }
    }

    #[inline]
    fn to_f32(self) -> f32 {
        (self.raw as f32) * (1.0 / 65536.0)
    }

    #[inline]
    fn ave(self, other: Self) -> Self {
        Self {
            raw: (self.raw.wrapping_add(other.raw)) >> 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PointFx {
    x: Fixed16,
    y: Fixed16,
}

impl PointFx {
    #[inline]
    fn from_le_bytes(b: &[u8]) -> Self {
        Self {
            x: Fixed16::from_le_bytes(&b[0..4]),
            y: Fixed16::from_le_bytes(&b[4..8]),
        }
    }
}

/// Iterator yielding `(PointFx, curve_type)` across a GDI glyph outline buffer.
///
/// Matches `GDIGlyphbufferPointIter` in `SkFontHost_win.cpp`.
struct GdiPointIter<'a> {
    buf: &'a [u8],
    poly_off: usize,
    poly_end: usize,
    curve_off: usize,
    curve_type: u16,
    points_rem: usize,
    in_polygon: bool,
}

impl<'a> GdiPointIter<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            poly_off: 0,
            poly_end: 0,
            curve_off: 0,
            curve_type: 0,
            points_rem: 0,
            in_polygon: false,
        }
    }

    fn current_curve_type(&self) -> u16 {
        self.curve_type
    }

    fn next_point(&mut self) -> Option<PointFx> {
        loop {
            if !self.in_polygon {
                if self.poly_off + 16 > self.buf.len() {
                    return None;
                }
                let cb = u32::from_le_bytes([
                    self.buf[self.poly_off],
                    self.buf[self.poly_off + 1],
                    self.buf[self.poly_off + 2],
                    self.buf[self.poly_off + 3],
                ]) as usize;
                if cb < 16 || self.poly_off + cb > self.buf.len() {
                    return None;
                }
                let start = PointFx::from_le_bytes(&self.buf[self.poly_off + 8..self.poly_off + 16]);
                self.poly_end = self.poly_off + cb;
                self.curve_off = self.poly_off + 16;
                self.poly_off = self.poly_end;
                self.in_polygon = true;
                self.points_rem = 0;

                // Prime the first curve so `curve_type` matches upstream `fPointIter.set(curve)`.
                if !self.load_next_curve() {
                    self.in_polygon = false;
                    return None;
                }
                return Some(start);
            }

            if self.points_rem == 0 && !self.load_next_curve() {
                self.in_polygon = false;
                continue;
            }

            if self.curve_off + 8 > self.poly_end {
                self.in_polygon = false;
                return None;
            }
            let pt = PointFx::from_le_bytes(&self.buf[self.curve_off..self.curve_off + 8]);
            self.curve_off += 8;
            self.points_rem -= 1;
            return Some(pt);
        }
    }

    fn load_next_curve(&mut self) -> bool {
        if self.curve_off + 4 > self.poly_end {
            return false;
        }
        let w_type = u16::from_le_bytes([self.buf[self.curve_off], self.buf[self.curve_off + 1]]);
        let cpfx = u16::from_le_bytes([self.buf[self.curve_off + 2], self.buf[self.curve_off + 3]])
            as usize;
        self.curve_off += 4;
        if self.curve_off + cpfx * 8 > self.poly_end {
            return false;
        }
        self.curve_type = w_type;
        self.points_rem = cpfx;
        true
    }
}

/// Decodes a GDI `GetGlyphOutlineW(GGO_NATIVE)` buffer into Skia path commands.
///
/// Exact safe Rust port of `SkGDIGeometrySink::process(glyphbuf, total_size)`.
pub fn decode_gdi_glyph_outline(glyphbuf: &[u8]) -> Vec<PathCmd> {
    let mut cmds = Vec::new();
    let mut cur_glyph = 0usize;
    let end_glyph = glyphbuf.len();

    while cur_glyph + 16 <= end_glyph {
        let cb = u32::from_le_bytes([
            glyphbuf[cur_glyph],
            glyphbuf[cur_glyph + 1],
            glyphbuf[cur_glyph + 2],
            glyphbuf[cur_glyph + 3],
        ]) as usize;
        if cb < 16 || cur_glyph + cb > end_glyph {
            break;
        }

        let end_poly = cur_glyph + cb;
        let mut cur_poly = cur_glyph + 16;

        let mut started = false;
        let mut current = PointFx::from_le_bytes(&glyphbuf[cur_glyph + 8..cur_glyph + 16]);

        while cur_poly + 4 <= end_poly {
            let w_type = u16::from_le_bytes([glyphbuf[cur_poly], glyphbuf[cur_poly + 1]]);
            let cpfx = u16::from_le_bytes([glyphbuf[cur_poly + 2], glyphbuf[cur_poly + 3]]) as usize;
            let pts_off = cur_poly + 4;
            let curve_size = 4 + cpfx * 8;
            if cur_poly + curve_size > end_poly {
                break;
            }

            if w_type == TT_PRIM_LINE {
                for i in 0..cpfx {
                    let pnt_b = PointFx::from_le_bytes(&glyphbuf[pts_off + i * 8..pts_off + i * 8 + 8]);
                    if current != pnt_b {
                        if !started {
                            started = true;
                            cmds.push(PathCmd::MoveTo(current.x.to_f32(), -current.y.to_f32()));
                        }
                        current = pnt_b;
                        cmds.push(PathCmd::LineTo(pnt_b.x.to_f32(), -pnt_b.y.to_f32()));
                    }
                }
            } else if w_type == TT_PRIM_QSPLINE && cpfx >= 2 {
                for u in 0..(cpfx - 1) {
                    let pnt_b =
                        PointFx::from_le_bytes(&glyphbuf[pts_off + u * 8..pts_off + u * 8 + 8]);
                    let mut pnt_c = PointFx::from_le_bytes(
                        &glyphbuf[pts_off + (u + 1) * 8..pts_off + (u + 1) * 8 + 8],
                    );
                    if u < cpfx - 2 {
                        pnt_c.x = pnt_b.x.ave(pnt_c.x);
                        pnt_c.y = pnt_b.y.ave(pnt_c.y);
                    }
                    if current != pnt_b || current != pnt_c {
                        if !started {
                            started = true;
                            cmds.push(PathCmd::MoveTo(current.x.to_f32(), -current.y.to_f32()));
                        }
                        current = pnt_c;
                        cmds.push(PathCmd::QuadTo(
                            pnt_b.x.to_f32(),
                            -pnt_b.y.to_f32(),
                            pnt_c.x.to_f32(),
                            -pnt_c.y.to_f32(),
                        ));
                    }
                }
            }

            cur_poly += curve_size;
        }

        cur_glyph += cb;
        if started {
            cmds.push(PathCmd::Close);
        }
    }

    cmds
}

/// Decodes a slight-hinted GDI outline combining X from `unhinted_buf` and Y from `hinted_buf`.
///
/// Returns `None` if point counts mismatch (caller falls back to `decode_gdi_glyph_outline`),
/// matching `SkGDIGeometrySink::process(glyphbuf, total_size, hintedYs)`.
pub fn decode_gdi_glyph_outline_slight_hinted(
    unhinted_buf: &[u8],
    hinted_buf: &[u8],
) -> Option<Vec<PathCmd>> {
    let mut cmds = Vec::new();
    let mut hinted = GdiPointIter::new(hinted_buf);
    let mut cur_glyph = 0usize;
    let end_glyph = unhinted_buf.len();

    while cur_glyph + 16 <= end_glyph {
        let cb = u32::from_le_bytes([
            unhinted_buf[cur_glyph],
            unhinted_buf[cur_glyph + 1],
            unhinted_buf[cur_glyph + 2],
            unhinted_buf[cur_glyph + 3],
        ]) as usize;
        if cb < 16 || cur_glyph + cb > end_glyph {
            break;
        }

        let end_poly = cur_glyph + cb;
        let mut cur_poly = cur_glyph + 16;

        let start_unhinted =
            PointFx::from_le_bytes(&unhinted_buf[cur_glyph + 8..cur_glyph + 16]);
        let hinted_pt = hinted.next_point()?;
        let mut started = false;
        let mut current = PointFx {
            x: start_unhinted.x,
            y: hinted_pt.y,
        };

        while cur_poly + 4 <= end_poly {
            let w_type = u16::from_le_bytes([unhinted_buf[cur_poly], unhinted_buf[cur_poly + 1]]);
            let cpfx =
                u16::from_le_bytes([unhinted_buf[cur_poly + 2], unhinted_buf[cur_poly + 3]])
                    as usize;
            let pts_off = cur_poly + 4;
            let curve_size = 4 + cpfx * 8;
            if cur_poly + curve_size > end_poly {
                break;
            }

            if w_type == TT_PRIM_LINE {
                for i in 0..cpfx {
                    let hpt = hinted.next_point()?;
                    let upt = PointFx::from_le_bytes(
                        &unhinted_buf[pts_off + i * 8..pts_off + i * 8 + 8],
                    );
                    let pnt_b = PointFx { x: upt.x, y: hpt.y };
                    if current != pnt_b {
                        if !started {
                            started = true;
                            cmds.push(PathCmd::MoveTo(current.x.to_f32(), -current.y.to_f32()));
                        }
                        current = pnt_b;
                        cmds.push(PathCmd::LineTo(pnt_b.x.to_f32(), -pnt_b.y.to_f32()));
                    }
                }
            } else if w_type == TT_PRIM_QSPLINE && cpfx >= 2 {
                let mut current_point =
                    PointFx::from_le_bytes(&unhinted_buf[pts_off..pts_off + 8]);
                let hpt0 = hinted.next_point()?;
                if hinted.current_curve_type() == TT_PRIM_QSPLINE {
                    current_point.y = hpt0.y;
                }
                for u in 0..(cpfx - 1) {
                    let pnt_b = current_point;
                    let mut pnt_c = PointFx::from_le_bytes(
                        &unhinted_buf[pts_off + (u + 1) * 8..pts_off + (u + 1) * 8 + 8],
                    );
                    let hpt = hinted.next_point()?;
                    if hinted.current_curve_type() == TT_PRIM_QSPLINE {
                        pnt_c.y = hpt.y;
                    }
                    current_point = pnt_c;

                    if u < cpfx - 2 {
                        pnt_c.x = pnt_b.x.ave(pnt_c.x);
                        pnt_c.y = pnt_b.y.ave(pnt_c.y);
                    }

                    if current != pnt_b || current != pnt_c {
                        if !started {
                            started = true;
                            cmds.push(PathCmd::MoveTo(current.x.to_f32(), -current.y.to_f32()));
                        }
                        current = pnt_c;
                        cmds.push(PathCmd::QuadTo(
                            pnt_b.x.to_f32(),
                            -pnt_b.y.to_f32(),
                            pnt_c.x.to_f32(),
                            -pnt_c.y.to_f32(),
                        ));
                    }
                }
            }

            cur_poly += curve_size;
        }

        cur_glyph += cb;
        if started {
            cmds.push(PathCmd::Close);
        }
    }

    Some(cmds)
}

/// Computes `SkAdvancedTypefaceMetrics::fStyle` bitmask from GDI `TEXTMETRIC` fields.
pub fn gdi_advanced_style_flags(tm_pitch_and_family: u8, tm_italic: u8) -> u32 {
    let mut style = 0u32;
    if (tm_pitch_and_family & TMPF_FIXED_PITCH) == 0 {
        style |= ADV_STYLE_FIXED_PITCH;
    }
    if tm_italic != 0 {
        style |= ADV_STYLE_ITALIC;
    }
    if (tm_pitch_and_family & FF_ROMAN) != 0 {
        style |= ADV_STYLE_SERIF;
    } else if (tm_pitch_and_family & FF_SCRIPT) != 0 {
        style |= ADV_STYLE_SCRIPT;
    }
    style
}

/// Selects the minimum positive stem width from candidate `abcB` widths (`i`, `I`, `!`, `1`).
pub fn compute_stem_v(abc_b_widths: &[i32]) -> i16 {
    let mut min_width = i16::MAX;
    let mut stem_v = 0i16;
    for &w in abc_b_widths {
        let w16 = w as i16;
        if w16 > 0 && w16 < min_width {
            min_width = w16;
            stem_v = w16;
        }
    }
    stem_v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_fixed(buf: &mut Vec<u8>, value: i16, fract: u16) {
        buf.extend_from_slice(&fract.to_le_bytes());
        buf.extend_from_slice(&value.to_le_bytes());
    }

    fn build_sample_tt_polygon() -> Vec<u8> {
        let mut buf = Vec::new();
        // TTPOLYGONHEADER: cb(4), dwType(4), pfxStart(8)
        // Followed by 1 LINE curve (1 point) + 1 QSPLINE curve (2 points)
        // Total size: 16 + (4 + 8) + (4 + 16) = 48
        buf.extend_from_slice(&48u32.to_le_bytes());
        buf.extend_from_slice(&24u32.to_le_bytes()); // TT_POLYGON_TYPE
        push_fixed(&mut buf, 0, 0);
        push_fixed(&mut buf, 0, 0);

        // LINE to (10, 0)
        buf.extend_from_slice(&TT_PRIM_LINE.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        push_fixed(&mut buf, 10, 0);
        push_fixed(&mut buf, 0, 0);

        // QSPLINE control (10, 10) -> (0, 10)
        buf.extend_from_slice(&TT_PRIM_QSPLINE.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        push_fixed(&mut buf, 10, 0);
        push_fixed(&mut buf, 10, 0);
        push_fixed(&mut buf, 0, 0);
        push_fixed(&mut buf, 10, 0);

        assert_eq!(buf.len(), 48);
        buf
    }

    #[test]
    fn gdi_outline_decoder_standard_and_slight_hinted() {
        let poly = build_sample_tt_polygon();
        let cmds = decode_gdi_glyph_outline(&poly);
        assert_eq!(
            cmds,
            vec![
                PathCmd::MoveTo(0.0, 0.0),
                PathCmd::LineTo(10.0, 0.0),
                PathCmd::QuadTo(10.0, -10.0, 0.0, -10.0),
                PathCmd::Close,
            ]
        );

        let hinted = decode_gdi_glyph_outline_slight_hinted(&poly, &poly).unwrap();
        assert_eq!(hinted, cmds);

        // Truncated hinted buffer triggers fallback (None)
        assert!(decode_gdi_glyph_outline_slight_hinted(&poly, &poly[..16]).is_none());
    }

    #[test]
    fn gamma_tables_and_mask_blitters() {
        let gdi_lut = inverse_gamma_table_gdi();
        assert_eq!(gdi_lut[0], 0);
        assert_eq!(gdi_lut[255], 255);
        assert!(gdi_lut[128] < 128);

        let ct_lut = inverse_gamma_table_cleartype(0);
        assert_eq!(ct_lut, build_power_table(1.4));

        // 2x2 bottom-up RGB -> top-down A8
        let mut src = Vec::new();
        // bottom row (y=0 in DIB -> y=1 in Skia): pure white, pure black
        src.extend_from_slice(&0x00FF_FFFFu32.to_ne_bytes());
        src.extend_from_slice(&0x0000_0000u32.to_ne_bytes());
        // top row (y=1 in DIB -> y=0 in Skia): pure green, pure red
        src.extend_from_slice(&0x0000_FF00u32.to_ne_bytes());
        src.extend_from_slice(&0x00FF_0000u32.to_ne_bytes());

        let mut dst = [0u8; 4];
        gdi_rgb_to_a8(&src, 8, 2, 2, &mut dst, 2, None);
        assert_eq!(dst[0], compute_luminance(0, 255, 0));
        assert_eq!(dst[1], compute_luminance(255, 0, 0));
        assert_eq!(dst[2], 255);
        assert_eq!(dst[3], 0);

        let mut lcd_dst = [0u8; 8];
        gdi_rgb_to_lcd16(&src, 8, 2, 2, &mut lcd_dst, 4, None);
        let px0 = u16::from_ne_bytes([lcd_dst[0], lcd_dst[1]]);
        assert_eq!(px0, pack_888_to_rgb16(0, 255, 0));
    }

    #[test]
    fn rec_filter_and_logfont_helpers() {
        let (fmt, flags, hint) = filter_gdi_rec(
            SK_MASK_LCD16,
            FLAG_LCD_BGR_ORDER | FLAG_EMBOLDEN,
            SK_HINTING_FULL,
            true,
        );
        assert_eq!(fmt, SK_MASK_A8);
        assert_eq!(flags, FLAG_GEN_A8_FROM_LCD);
        assert_eq!(hint, SK_HINTING_NORMAL);

        let (fmt2, flags2, hint2) = filter_gdi_rec(SK_MASK_LCD16, 0, SK_HINTING_SLIGHT, false);
        assert_eq!(fmt2, SK_MASK_A8);
        assert_eq!(flags2, 0);
        assert_eq!(hint2, SK_HINTING_NONE);

        assert!(valid_logfont_for_enum('A' as u16, ANSI_CHARSET));
        assert!(!valid_logfont_for_enum('@' as u16, ANSI_CHARSET));
        assert!(!valid_logfont_for_enum('A' as u16, DEFAULT_CHARSET));
        assert_eq!(compute_stem_v(&[0, -3, 120, 95, 110]), 95);
    }

    #[test]
    fn gdi_qspline_implicit_midpoint_and_bmp_sanitize() {
        // Polygon with 3-point QSPLINE: (0,0) -> control(10,0), control(10,10), end(0,10)
        // Implicit midpoint between (10,0) and (10,10) is (10,5).
        let mut buf = Vec::new();
        let cb: u32 = 16 + 4 + 3 * 8;
        buf.extend_from_slice(&cb.to_le_bytes());
        buf.extend_from_slice(&24u32.to_le_bytes());
        push_fixed(&mut buf, 0, 0);
        push_fixed(&mut buf, 0, 0);
        buf.extend_from_slice(&TT_PRIM_QSPLINE.to_le_bytes());
        buf.extend_from_slice(&3u16.to_le_bytes());
        push_fixed(&mut buf, 10, 0);
        push_fixed(&mut buf, 0, 0);
        push_fixed(&mut buf, 10, 0);
        push_fixed(&mut buf, 10, 0);
        push_fixed(&mut buf, 0, 0);
        push_fixed(&mut buf, 10, 0);

        let cmds = decode_gdi_glyph_outline(&buf);
        assert_eq!(
            cmds,
            vec![
                PathCmd::MoveTo(0.0, 0.0),
                PathCmd::QuadTo(10.0, 0.0, 10.0, -5.0),
                PathCmd::QuadTo(10.0, -10.0, 0.0, -10.0),
                PathCmd::Close,
            ]
        );

        let mut glyphs = [10u16, 0x1F, 0xFFFF, 42];
        sanitize_bmp_glyphs(&mut glyphs, false);
        assert_eq!(glyphs, [10, 0x1F, 0, 42]);
        sanitize_bmp_glyphs(&mut glyphs, true);
        assert_eq!(glyphs, [10, 0, 0, 42]);
    }
}
