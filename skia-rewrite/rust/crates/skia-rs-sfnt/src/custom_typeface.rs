//! Custom typeface builder, metrics scaling, glyph metrics/bounds, and binary serialization.
//!
//! Direct safe Rust port of `src/utils/SkCustomTypeface.cpp`.

/// Maximum glyph count allowed during deserialization (`kMaxGlyphCount`).
pub const MAX_GLYPH_COUNT: usize = 65_536;
/// 16-byte header magic written by `SkUserTypeface::onOpenStream`.
pub const CUSTOM_TYPEFACE_HEADER: &[u8; 16] = b"SkUserTypeface01";
/// Units-per-em returned by `SkUserTypeface::onGetUPEM`.
pub const CUSTOM_TYPEFACE_UPEM: i32 = 2048;

/// Serialized glyph type discriminator (`GlyphType::kPath = 0`).
pub const GLYPH_TYPE_PATH: u32 = 0;

/// `SkMask::kARGB32_Format` enum value (matching `src/core/SkMask.h`: BW=0, A8=1, 3D=2, ARGB32=3).
pub const MASK_FORMAT_ARGB32: u8 = 3;

/// 2D axis-aligned rectangle matching `SkRect` layout (`fLeft, fTop, fRight, fBottom`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Inverted initial bounding box matching `{SK_ScalarMax, SK_ScalarMax, -SK_ScalarMax, -SK_ScalarMax}`.
    pub const fn inverted_max() -> Self {
        Self {
            left: f32::MAX,
            top: f32::MAX,
            right: -f32::MAX,
            bottom: -f32::MAX,
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    #[inline]
    pub fn is_finite(&self) -> bool {
        self.left.is_finite()
            && self.top.is_finite()
            && self.right.is_finite()
            && self.bottom.is_finite()
    }

    /// Union `r` into `self`, matching `SkRect::join`.
    pub fn join(&mut self, r: Self) {
        if r.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = r;
        } else {
            self.left = cpp_min_f32(self.left, r.left);
            self.top = cpp_min_f32(self.top, r.top);
            self.right = cpp_max_f32(self.right, r.right);
            self.bottom = cpp_max_f32(self.bottom, r.bottom);
        }
    }

    #[inline]
    pub fn offset(&mut self, dx: f32, dy: f32) {
        self.left += dx;
        self.top += dy;
        self.right += dx;
        self.bottom += dy;
    }

    /// Round out to an integer rectangle, matching `SkRect::roundOut`.
    #[inline]
    pub fn round_out(&self) -> IRect {
        IRect {
            left: saturate_f32_to_i32(self.left.floor()),
            top: saturate_f32_to_i32(self.top.floor()),
            right: saturate_f32_to_i32(self.right.ceil()),
            bottom: saturate_f32_to_i32(self.bottom.ceil()),
        }
    }
}

#[inline]
fn cpp_min_f32(a: f32, b: f32) -> f32 {
    if b < a {
        b
    } else {
        a
    }
}

#[inline]
fn cpp_max_f32(a: f32, b: f32) -> f32 {
    if a < b {
        b
    } else {
        a
    }
}

#[inline]
fn saturate_f32_to_i32(x: f32) -> i32 {
    const MAX_S32_FITS_IN_FLOAT: f32 = 2147483520.0;
    const MIN_S32_FITS_IN_FLOAT: f32 = -2147483648.0;
    if x > MAX_S32_FITS_IN_FLOAT {
        i32::MAX
    } else if x < MIN_S32_FITS_IN_FLOAT {
        i32::MIN
    } else if x.is_nan() {
        i32::MIN
    } else {
        x as i32
    }
}

/// Integer rectangle matching `SkIRect` layout (`fLeft, fTop, fRight, fBottom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// 3x3 row-major matrix matching `SkMatrix::get9` layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix3x3(pub [f32; 9]);

impl Default for Matrix3x3 {
    fn default() -> Self {
        Self([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
    }
}

impl Matrix3x3 {
    pub fn map_point(&self, x: f32, y: f32) -> (f32, f32) {
        let m = &self.0;
        let px = m[0] * x + m[1] * y + m[2];
        let py = m[3] * x + m[4] * y + m[5];
        if m[6] != 0.0 || m[7] != 0.0 || m[8] != 1.0 {
            let w = m[6] * x + m[7] * y + m[8];
            let inv_w = if w != 0.0 { 1.0 / w } else { 0.0 };
            (px * inv_w, py * inv_w)
        } else {
            (px, py)
        }
    }

    pub fn map_rect(&self, r: Rect) -> Rect {
        let corners = [
            self.map_point(r.left, r.top),
            self.map_point(r.right, r.top),
            self.map_point(r.right, r.bottom),
            self.map_point(r.left, r.bottom),
        ];
        let mut left = corners[0].0;
        let mut right = corners[0].0;
        let mut top = corners[0].1;
        let mut bottom = corners[0].1;
        for &(cx, cy) in &corners[1..] {
            if cx < left {
                left = cx;
            }
            if cx > right {
                right = cx;
            }
            if cy < top {
                top = cy;
            }
            if cy > bottom {
                bottom = cy;
            }
        }
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// Exact mirror of `SkFontMetrics` (16 fields, 64 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FontMetrics {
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

impl FontMetrics {
    pub const SERIALIZED_SIZE: usize = 64;

    pub fn to_ne_bytes(&self) -> [u8; Self::SERIALIZED_SIZE] {
        let mut out = [0u8; Self::SERIALIZED_SIZE];
        out[0..4].copy_from_slice(&self.flags.to_ne_bytes());
        out[4..8].copy_from_slice(&self.top.to_ne_bytes());
        out[8..12].copy_from_slice(&self.ascent.to_ne_bytes());
        out[12..16].copy_from_slice(&self.descent.to_ne_bytes());
        out[16..20].copy_from_slice(&self.bottom.to_ne_bytes());
        out[20..24].copy_from_slice(&self.leading.to_ne_bytes());
        out[24..28].copy_from_slice(&self.avg_char_width.to_ne_bytes());
        out[28..32].copy_from_slice(&self.max_char_width.to_ne_bytes());
        out[32..36].copy_from_slice(&self.x_min.to_ne_bytes());
        out[36..40].copy_from_slice(&self.x_max.to_ne_bytes());
        out[40..44].copy_from_slice(&self.x_height.to_ne_bytes());
        out[44..48].copy_from_slice(&self.cap_height.to_ne_bytes());
        out[48..52].copy_from_slice(&self.underline_thickness.to_ne_bytes());
        out[52..56].copy_from_slice(&self.underline_position.to_ne_bytes());
        out[56..60].copy_from_slice(&self.strikeout_thickness.to_ne_bytes());
        out[60..64].copy_from_slice(&self.strikeout_position.to_ne_bytes());
        out
    }

    pub fn from_ne_bytes(b: &[u8; Self::SERIALIZED_SIZE]) -> Self {
        Self {
            flags: u32::from_ne_bytes([b[0], b[1], b[2], b[3]]),
            top: f32::from_ne_bytes([b[4], b[5], b[6], b[7]]),
            ascent: f32::from_ne_bytes([b[8], b[9], b[10], b[11]]),
            descent: f32::from_ne_bytes([b[12], b[13], b[14], b[15]]),
            bottom: f32::from_ne_bytes([b[16], b[17], b[18], b[19]]),
            leading: f32::from_ne_bytes([b[20], b[21], b[22], b[23]]),
            avg_char_width: f32::from_ne_bytes([b[24], b[25], b[26], b[27]]),
            max_char_width: f32::from_ne_bytes([b[28], b[29], b[30], b[31]]),
            x_min: f32::from_ne_bytes([b[32], b[33], b[34], b[35]]),
            x_max: f32::from_ne_bytes([b[36], b[37], b[38], b[39]]),
            x_height: f32::from_ne_bytes([b[40], b[41], b[42], b[43]]),
            cap_height: f32::from_ne_bytes([b[44], b[45], b[46], b[47]]),
            underline_thickness: f32::from_ne_bytes([b[48], b[49], b[50], b[51]]),
            underline_position: f32::from_ne_bytes([b[52], b[53], b[54], b[55]]),
            strikeout_thickness: f32::from_ne_bytes([b[56], b[57], b[58], b[59]]),
            strikeout_position: f32::from_ne_bytes([b[60], b[61], b[62], b[63]]),
        }
    }
}

/// Scale X and Y font metrics independently, mirroring `scale_fontmetrics`.
pub fn scale_font_metrics(src: FontMetrics, sx: f32, sy: f32) -> FontMetrics {
    FontMetrics {
        flags: src.flags,
        top: src.top * sy,
        ascent: src.ascent * sy,
        descent: src.descent * sy,
        bottom: src.bottom * sy,
        leading: src.leading * sy,
        avg_char_width: src.avg_char_width * sx,
        max_char_width: src.max_char_width * sx,
        x_min: src.x_min * sx,
        x_max: src.x_max * sx,
        x_height: src.x_height * sy,
        cap_height: src.cap_height * sy,
        underline_thickness: src.underline_thickness * sy,
        underline_position: src.underline_position * sy,
        strikeout_thickness: src.strikeout_thickness * sy,
        strikeout_position: src.strikeout_position * sy,
    }
}

/// Per-glyph metadata stored in a custom typeface.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CustomGlyphRec {
    pub advance: f32,
    /// Stored `GlyphRec::fBounds` (used for drawable metrics and binary serialization).
    pub bounds: Rect,
    pub is_drawable: bool,
}

impl CustomGlyphRec {
    /// Returns `true` when this glyph record is bit-identical to a default unpopulated glyph.
    #[inline]
    pub fn is_default_empty(&self) -> bool {
        !self.is_drawable
            && self.advance.to_bits() == 0
            && self.bounds.left.to_bits() == 0
            && self.bounds.top.to_bits() == 0
            && self.bounds.right.to_bits() == 0
            && self.bounds.bottom.to_bits() == 0
    }
}

/// Sparse glyph input record used when constructing a [`CustomTypeface`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SparseGlyphInput {
    pub gid: u16,
    pub rec: CustomGlyphRec,
    /// Effective bounds for font bounding-box union (`bounds` for drawable, path bounds for path).
    pub union_bounds: Rect,
}

/// Compact 24-byte sparse entry stored inside [`CustomTypeface`].
#[derive(Debug, Clone, Copy, PartialEq)]
struct SparseGlyph {
    bounds: Rect,
    advance: f32,
    gid: u16,
    is_drawable: bool,
}

impl SparseGlyph {
    #[inline]
    fn to_rec(self) -> CustomGlyphRec {
        CustomGlyphRec {
            advance: self.advance,
            bounds: self.bounds,
            is_drawable: self.is_drawable,
        }
    }
}

/// Per-glyph metrics produced by `SkUserScalerContext::generateMetrics`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomGlyphMetrics {
    pub advance_x: f32,
    pub advance_y: f32,
    pub bounds: IRect,
    pub mask_format: u8,
    pub never_request_path: bool,
    pub compute_from_path: bool,
}

/// Pure-Rust backing store for `SkUserTypeface`.
///
/// Populated non-default glyphs are stored sparsely in a sorted `Vec` (binary-searched on `gid`),
/// while `glyph_count` preserves the exact logical glyph table length (`max_gid + 1`).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomTypeface {
    style_value: i32,
    metrics: FontMetrics,
    glyph_count: usize,
    glyphs: Vec<SparseGlyph>,
    /// Optional per-glyph serialized path blobs (populated only by [`CustomTypefaceBuilder`];
    /// empty when constructed via FFI).
    serialized_paths: Vec<(u16, Vec<u8>)>,
}

impl CustomTypeface {
    /// Construct from sparse populated glyph entries and logical `glyph_count` (`max_gid + 1`),
    /// computing the union bounds across all glyphs (matching `SkCustomTypefaceBuilder::detach`).
    /// Returns `None` if `glyph_count == 0`.
    pub fn from_sparse_parts(
        style_value: i32,
        mut metrics: FontMetrics,
        glyph_count: usize,
        mut entries: Vec<SparseGlyphInput>,
    ) -> Option<Self> {
        if glyph_count == 0 {
            return None;
        }

        entries.retain(|e| (e.gid as usize) < glyph_count);

        let strictly_sorted = entries.windows(2).all(|w| w[0].gid < w[1].gid);
        if !strictly_sorted {
            entries.sort_by_key(|e| e.gid);
            let mut write = 0usize;
            for read in 0..entries.len() {
                if read + 1 < entries.len() && entries[read].gid == entries[read + 1].gid {
                    continue;
                }
                entries[write] = entries[read];
                write += 1;
            }
            entries.truncate(write);
        }

        let mut bounds = Rect::inverted_max();
        let mut sparse = Vec::new();
        for entry in &entries {
            bounds.join(entry.union_bounds);
            if !entry.rec.is_default_empty() {
                sparse.push(SparseGlyph {
                    bounds: entry.rec.bounds,
                    advance: entry.rec.advance,
                    gid: entry.gid,
                    is_drawable: entry.rec.is_drawable,
                });
            }
        }
        sparse.shrink_to_fit();

        metrics.top = bounds.top;
        metrics.bottom = bounds.bottom;
        metrics.x_min = bounds.left;
        metrics.x_max = bounds.right;

        Some(Self {
            style_value,
            metrics,
            glyph_count,
            glyphs: sparse,
            serialized_paths: Vec::new(),
        })
    }

    /// Construct from dense builder outputs, storing only non-default glyphs sparsely while
    /// preserving `glyph_count` and computing union bounds across all glyphs.
    /// Returns `None` if `glyphs` is empty.
    pub fn from_parts(
        style_value: i32,
        mut metrics: FontMetrics,
        glyphs: &[(CustomGlyphRec, Rect)],
    ) -> Option<Self> {
        if glyphs.is_empty() {
            return None;
        }
        let glyph_count = glyphs.len();
        let mut bounds = Rect::inverted_max();
        let mut sparse = Vec::new();
        for (gid, &(rec, union_bounds)) in glyphs.iter().enumerate() {
            bounds.join(union_bounds);
            if !rec.is_default_empty() {
                if let Ok(gid_u16) = u16::try_from(gid) {
                    sparse.push(SparseGlyph {
                        bounds: rec.bounds,
                        advance: rec.advance,
                        gid: gid_u16,
                        is_drawable: rec.is_drawable,
                    });
                }
            }
        }
        sparse.shrink_to_fit();

        metrics.top = bounds.top;
        metrics.bottom = bounds.bottom;
        metrics.x_min = bounds.left;
        metrics.x_max = bounds.right;

        Some(Self {
            style_value,
            metrics,
            glyph_count,
            glyphs: sparse,
            serialized_paths: Vec::new(),
        })
    }

    pub fn style_value(&self) -> i32 {
        self.style_value
    }

    pub fn metrics(&self) -> FontMetrics {
        self.metrics
    }

    pub fn glyph_count(&self) -> usize {
        self.glyph_count
    }

    /// Number of non-default populated glyph records stored in the sparse table.
    pub fn populated_glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    /// Approximate total memory (stack + heap capacities) used by this [`CustomTypeface`].
    pub fn approx_bytes_used(&self) -> usize {
        core::mem::size_of::<Self>()
            + self.glyphs.capacity() * core::mem::size_of::<SparseGlyph>()
            + self.serialized_paths.capacity() * core::mem::size_of::<(u16, Vec<u8>)>()
            + self
                .serialized_paths
                .iter()
                .map(|(_, p)| p.capacity())
                .sum::<usize>()
    }

    pub fn upem(&self) -> i32 {
        CUSTOM_TYPEFACE_UPEM
    }

    #[inline]
    fn lookup_glyph_in_range(&self, gid: u16) -> CustomGlyphRec {
        match self.glyphs.binary_search_by_key(&gid, |g| g.gid) {
            Ok(idx) => self.glyphs[idx].to_rec(),
            Err(_) => CustomGlyphRec::default(),
        }
    }

    pub fn glyph(&self, gid: u16) -> Option<CustomGlyphRec> {
        if (gid as usize) >= self.glyph_count {
            return None;
        }
        Some(self.lookup_glyph_in_range(gid))
    }

    pub fn compute_bounds(&self) -> Rect {
        Rect::new(
            self.metrics.x_min,
            self.metrics.top,
            self.metrics.x_max,
            self.metrics.bottom,
        )
    }

    /// Mirrors `SkUserTypeface::getGlyphToUnicodeMap`.
    pub fn glyph_to_unicode_map(&self, out: &mut [i32]) {
        let n = self.glyph_count.min(out.len());
        for (gid, slot) in out.iter_mut().take(n).enumerate() {
            *slot = gid as i32;
        }
    }

    /// Mirrors `SkUserTypeface::onCharsToGlyphs`.
    pub fn chars_to_glyphs(&self, chars: &[i32], out: &mut [u16]) {
        let count = self.glyph_count as i32;
        for (&ch, slot) in chars.iter().zip(out.iter_mut()) {
            *slot = if ch < count { ch as u16 } else { 0 };
        }
    }

    /// Mirrors `SkUserScalerContext::generateMetrics`.
    pub fn generate_glyph_metrics(
        &self,
        gid: u16,
        matrix: &Matrix3x3,
        sub_x_fixed: i32,
        sub_y_fixed: i32,
        default_mask_format: u8,
    ) -> CustomGlyphMetrics {
        if (gid as usize) >= self.glyph_count {
            return CustomGlyphMetrics {
                advance_x: 0.0,
                advance_y: 0.0,
                bounds: IRect::default(),
                mask_format: default_mask_format,
                never_request_path: true,
                compute_from_path: false,
            };
        }

        let rec = self.lookup_glyph_in_range(gid);
        let (advance_x, advance_y) = matrix.map_point(rec.advance, 0.0);
        if rec.is_drawable {
            let mut bounds = matrix.map_rect(rec.bounds);
            let sub_x = (sub_x_fixed as f32) * (1.0 / 65536.0);
            let sub_y = (sub_y_fixed as f32) * (1.0 / 65536.0);
            bounds.offset(sub_x, sub_y);
            CustomGlyphMetrics {
                advance_x,
                advance_y,
                bounds: bounds.round_out(),
                mask_format: MASK_FORMAT_ARGB32,
                never_request_path: true,
                compute_from_path: false,
            }
        } else {
            CustomGlyphMetrics {
                advance_x,
                advance_y,
                bounds: IRect::default(),
                mask_format: default_mask_format,
                never_request_path: false,
                compute_from_path: true,
            }
        }
    }

    /// Mirrors `SkUserScalerContext::generateFontMetrics`.
    pub fn generate_font_metrics(&self, matrix: &Matrix3x3) -> FontMetrics {
        let (sx, sy) = matrix.map_point(1.0, 1.0);
        scale_font_metrics(self.metrics, sx, sy)
    }

    /// Serialize into the `"SkUserTypeface01"` binary stream format, using per-glyph
    /// pre-serialized path bytes (which must match `self.glyph_count()`).
    pub fn serialize_with_paths(&self, path_blobs: &[&[u8]]) -> Option<Vec<u8>> {
        if path_blobs.len() != self.glyph_count {
            return None;
        }
        let mut out = Vec::with_capacity(
            CUSTOM_TYPEFACE_HEADER.len() + FontMetrics::SERIALIZED_SIZE + 8 + self.glyph_count * 32,
        );
        out.extend_from_slice(CUSTOM_TYPEFACE_HEADER);
        out.extend_from_slice(&self.metrics.to_ne_bytes());
        out.extend_from_slice(&self.style_value.to_ne_bytes());
        out.extend_from_slice(&(self.glyph_count as u32).to_ne_bytes());

        let mut sparse_idx = 0usize;
        for (gid, blob) in path_blobs.iter().enumerate() {
            let rec = if sparse_idx < self.glyphs.len()
                && (self.glyphs[sparse_idx].gid as usize) == gid
            {
                let r = self.glyphs[sparse_idx].to_rec();
                sparse_idx += 1;
                r
            } else {
                CustomGlyphRec::default()
            };
            out.extend_from_slice(&GLYPH_TYPE_PATH.to_ne_bytes());
            out.extend_from_slice(&rec.advance.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.left.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.top.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.right.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.bottom.to_ne_bytes());
            out.extend_from_slice(&blob.len().to_ne_bytes());
            out.extend_from_slice(blob);
        }
        Some(out)
    }

    /// Serialize using the optional per-glyph serialized path blobs attached by
    /// [`CustomTypefaceBuilder`].
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            CUSTOM_TYPEFACE_HEADER.len() + FontMetrics::SERIALIZED_SIZE + 8 + self.glyph_count * 32,
        );
        out.extend_from_slice(CUSTOM_TYPEFACE_HEADER);
        out.extend_from_slice(&self.metrics.to_ne_bytes());
        out.extend_from_slice(&self.style_value.to_ne_bytes());
        out.extend_from_slice(&(self.glyph_count as u32).to_ne_bytes());

        let mut sparse_idx = 0usize;
        let mut path_idx = 0usize;
        for gid in 0..self.glyph_count {
            let rec = if sparse_idx < self.glyphs.len()
                && (self.glyphs[sparse_idx].gid as usize) == gid
            {
                let r = self.glyphs[sparse_idx].to_rec();
                sparse_idx += 1;
                r
            } else {
                CustomGlyphRec::default()
            };
            let blob: &[u8] = if path_idx < self.serialized_paths.len()
                && (self.serialized_paths[path_idx].0 as usize) == gid
            {
                let b = self.serialized_paths[path_idx].1.as_slice();
                path_idx += 1;
                b
            } else {
                &[]
            };
            out.extend_from_slice(&GLYPH_TYPE_PATH.to_ne_bytes());
            out.extend_from_slice(&rec.advance.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.left.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.top.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.right.to_ne_bytes());
            out.extend_from_slice(&rec.bounds.bottom.to_ne_bytes());
            out.extend_from_slice(&blob.len().to_ne_bytes());
            out.extend_from_slice(blob);
        }
        out
    }
}

#[derive(Debug, Clone)]
struct BuilderGlyphEntry {
    gid: u16,
    rec: CustomGlyphRec,
    union_bounds: Rect,
    serialized_path: Vec<u8>,
}

/// Pure-Rust builder mirroring `SkCustomTypefaceBuilder` with sparse storage.
#[derive(Debug, Clone, Default)]
pub struct CustomTypefaceBuilder {
    glyph_count: usize,
    entries: Vec<BuilderGlyphEntry>,
    metrics: FontMetrics,
    style_value: i32,
}

impl CustomTypefaceBuilder {
    pub fn new() -> Self {
        // Default SkFontStyle: Normal(400) | Width::Normal(5) << 16 | Upright(0) << 24
        Self {
            glyph_count: 0,
            entries: Vec::new(),
            metrics: FontMetrics::default(),
            style_value: 400 + (5 << 16),
        }
    }

    pub fn set_metrics(&mut self, fm: FontMetrics, scale: f32) {
        self.metrics = scale_font_metrics(fm, scale, scale);
    }

    pub fn set_font_style(&mut self, style_value: i32) {
        self.style_value = style_value;
    }

    fn ensure_storage(&mut self, index: u16) -> &mut BuilderGlyphEntry {
        let needed = (index as usize) + 1;
        if needed > self.glyph_count {
            self.glyph_count = needed;
        }
        match self.entries.binary_search_by_key(&index, |e| e.gid) {
            Ok(pos) => &mut self.entries[pos],
            Err(pos) => {
                self.entries.insert(
                    pos,
                    BuilderGlyphEntry {
                        gid: index,
                        rec: CustomGlyphRec::default(),
                        union_bounds: Rect::default(),
                        serialized_path: Vec::new(),
                    },
                );
                &mut self.entries[pos]
            }
        }
    }

    pub fn set_glyph_path(
        &mut self,
        index: u16,
        advance: f32,
        path_bounds: Rect,
        serialized_path: Vec<u8>,
    ) {
        let entry = self.ensure_storage(index);
        entry.rec.advance = advance;
        entry.union_bounds = path_bounds;
        entry.rec.is_drawable = false;
        entry.serialized_path = serialized_path;
    }

    pub fn set_glyph_drawable(&mut self, index: u16, advance: f32, bounds: Rect) {
        let entry = self.ensure_storage(index);
        entry.rec.advance = advance;
        entry.rec.bounds = bounds;
        entry.union_bounds = bounds;
        entry.rec.is_drawable = true;
        entry.serialized_path.clear();
    }

    pub fn detach(self) -> Option<CustomTypeface> {
        if self.glyph_count == 0 {
            return None;
        }
        let mut sparse_inputs = Vec::with_capacity(self.entries.len());
        let mut serialized_paths = Vec::new();
        for entry in self.entries {
            if !entry.serialized_path.is_empty() {
                serialized_paths.push((entry.gid, entry.serialized_path));
            }
            sparse_inputs.push(SparseGlyphInput {
                gid: entry.gid,
                rec: entry.rec,
                union_bounds: entry.union_bounds,
            });
        }
        serialized_paths.shrink_to_fit();
        let mut tf = CustomTypeface::from_sparse_parts(
            self.style_value,
            self.metrics,
            self.glyph_count,
            sparse_inputs,
        )?;
        tf.serialized_paths = serialized_paths;
        Some(tf)
    }
}

/// Stream reader trait for deserializing `"SkUserTypeface01"` streams.
pub trait CustomStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> usize;
    fn remaining_length_is_below(&self, len: usize) -> bool;
}

/// Slice-backed [`CustomStreamReader`].
pub struct SliceCustomReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> SliceCustomReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
}

impl CustomStreamReader for SliceCustomReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        let avail = self.data.len().saturating_sub(self.pos);
        let n = buf.len().min(avail);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        n
    }

    fn remaining_length_is_below(&self, len: usize) -> bool {
        self.data.len().saturating_sub(self.pos) < len
    }
}

/// One glyph record parsed from a `"SkUserTypeface01"` stream.
#[derive(Debug, Clone, PartialEq)]
pub struct DeserializedGlyph {
    pub advance: f32,
    pub bounds: Rect,
    pub path_data: Vec<u8>,
}

/// Parsed payload of a `"SkUserTypeface01"` stream prior to C++ `SkPath::ReadFromMemory`.
#[derive(Debug, Clone, PartialEq)]
pub struct DeserializedCustomTypeface {
    pub metrics: FontMetrics,
    pub style_value: i32,
    pub glyphs: Vec<DeserializedGlyph>,
}

/// Parse and validate a `"SkUserTypeface01"` binary stream.
///
/// Mirrors `SkCustomTypefaceBuilder::Deserialize` validation and bounds checks.
pub fn deserialize_custom_typeface<R: CustomStreamReader>(
    reader: &mut R,
) -> Option<DeserializedCustomTypeface> {
    let mut header = [0u8; 16];
    if reader.read(&mut header) != 16 || &header != CUSTOM_TYPEFACE_HEADER {
        return None;
    }

    let mut metrics_bytes = [0u8; FontMetrics::SERIALIZED_SIZE];
    if reader.read(&mut metrics_bytes) != FontMetrics::SERIALIZED_SIZE {
        return None;
    }
    let metrics = FontMetrics::from_ne_bytes(&metrics_bytes);

    let mut style_bytes = [0u8; 4];
    if reader.read(&mut style_bytes) != 4 {
        return None;
    }
    let style_value = i32::from_ne_bytes(style_bytes);

    let mut count_bytes = [0u8; 4];
    if reader.read(&mut count_bytes) != 4 {
        return None;
    }
    let glyph_count = i32::from_ne_bytes(count_bytes);
    if glyph_count < 0 || (glyph_count as usize) > MAX_GLYPH_COUNT {
        return None;
    }
    let glyph_count = glyph_count as usize;

    let mut glyphs = Vec::with_capacity(glyph_count);
    for _ in 0..glyph_count {
        let mut gtype_bytes = [0u8; 4];
        if reader.read(&mut gtype_bytes) != 4 {
            return None;
        }
        let gtype = u32::from_ne_bytes(gtype_bytes);
        if gtype != GLYPH_TYPE_PATH {
            return None;
        }

        let mut adv_bytes = [0u8; 4];
        if reader.read(&mut adv_bytes) != 4 {
            return None;
        }
        let advance = f32::from_ne_bytes(adv_bytes);

        let mut rect_bytes = [0u8; 16];
        if reader.read(&mut rect_bytes) != 16 {
            return None;
        }
        let bounds = Rect {
            left: f32::from_ne_bytes([rect_bytes[0], rect_bytes[1], rect_bytes[2], rect_bytes[3]]),
            top: f32::from_ne_bytes([rect_bytes[4], rect_bytes[5], rect_bytes[6], rect_bytes[7]]),
            right: f32::from_ne_bytes([
                rect_bytes[8],
                rect_bytes[9],
                rect_bytes[10],
                rect_bytes[11],
            ]),
            bottom: f32::from_ne_bytes([
                rect_bytes[12],
                rect_bytes[13],
                rect_bytes[14],
                rect_bytes[15],
            ]),
        };
        if !bounds.is_finite() {
            return None;
        }

        let mut sz_bytes = [0u8; core::mem::size_of::<usize>()];
        if reader.read(&mut sz_bytes) != sz_bytes.len() {
            return None;
        }
        let sz = usize::from_ne_bytes(sz_bytes);
        if reader.remaining_length_is_below(sz) {
            return None;
        }

        let mut path_data = vec![0u8; sz];
        if reader.read(&mut path_data) != sz {
            return None;
        }

        glyphs.push(DeserializedGlyph {
            advance,
            bounds,
            path_data,
        });
    }

    Some(DeserializedCustomTypeface {
        metrics,
        style_value,
        glyphs,
    })
}
