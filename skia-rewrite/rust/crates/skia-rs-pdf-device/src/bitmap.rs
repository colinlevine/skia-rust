//! Safe Rust port of `src/pdf/SkPDFBitmap.cpp`.

/// Stream encoding format for PDF Image XObjects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum StreamFormat {
    Dct = 0,
    Flate = 1,
    Uncompressed = 2,
}

impl StreamFormat {
    /// Returns the PDF `/Filter` name if applicable (`None` for Uncompressed).
    pub fn filter_name(self) -> Option<&'static str> {
        match self {
            Self::Dct => Some("DCTDecode"),
            Self::Flate => Some("FlateDecode"),
            Self::Uncompressed => None,
        }
    }

    /// Whether `/ColorTransform 0` must be emitted (true for DCTDecode).
    pub fn has_color_transform_zero(self) -> bool {
        matches!(self, Self::Dct)
    }

    /// Chooses `Uncompressed` vs `Flate` from `SkPDF::Metadata::CompressionLevel` (`0` = None).
    pub fn from_compression_level(compression_level: i32) -> Self {
        if compression_level == 0 {
            Self::Uncompressed
        } else {
            Self::Flate
        }
    }
}

/// Pixel color type categories handled by `SkPDFBitmap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PdfBitmapColorKind {
    Alpha8 = 0,
    Gray8 = 1,
    Bgra8888 = 2,
    Rgba8888 = 3,
}

impl PdfBitmapColorKind {
    pub fn channels(self) -> i32 {
        match self {
            Self::Alpha8 | Self::Gray8 => 1,
            Self::Bgra8888 | Self::Rgba8888 => 3,
        }
    }

    pub fn default_color_space(self) -> &'static str {
        match self {
            Self::Alpha8 | Self::Gray8 => "DeviceGray",
            Self::Bgra8888 | Self::Rgba8888 => "DeviceRGB",
        }
    }
}

/// Checks whether an ICC profile's input channel count mismatches the expected PDF channels.
/// Matches `icc_channel_mismatch` in `SkPDFBitmap.cpp`.
#[inline]
pub fn icc_channel_mismatch(icc_channels: i32, expected_channels: i32) -> bool {
    0 < icc_channels && expected_channels != icc_channels
}

/// Classifies a JPEG candidate for direct `/DCTDecode` passthrough.
/// Matches the safety checks in `do_jpeg` in `SkPDFBitmap.cpp`.
///
/// `encoded_color`: `0` = YUV, `1` = Gray, other = unsupported.
/// `is_top_left_origin`: true iff `codec->getOrigin() == kTopLeft_SkEncodedOrigin`.
/// Returns `Some((channels, color_space_name))` if valid for passthrough, `None` otherwise.
pub fn classify_jpeg_passthrough(
    jpeg_w: i32,
    jpeg_h: i32,
    expected_w: i32,
    expected_h: i32,
    encoded_color: i32,
    is_top_left_origin: bool,
) -> Option<(i32, &'static str)> {
    let yuv = encoded_color == 0;
    let good_color_type = yuv || encoded_color == 1;
    if jpeg_w != expected_w || jpeg_h != expected_h || !good_color_type || !is_top_left_origin {
        return None;
    }
    if yuv {
        Some((3, "DeviceRGB"))
    } else {
        Some((1, "DeviceGray"))
    }
}

/// Exact port of `get_neighbor_avg_color` in `SkPDFBitmap.cpp`.
/// `pixels` is row-major `SkColor` (`0xAARRGGBB`, i.e. BGRA_8888 little-endian `u32`).
#[cold]
#[inline(never)]
pub fn get_neighbor_avg_color(
    pixels: &[u32],
    width: usize,
    height: usize,
    x_orig: usize,
    y_orig: usize,
) -> u32 {
    let mut r: u32 = 0;
    let mut g: u32 = 0;
    let mut b: u32 = 0;
    let mut n: u32 = 0;

    let ymin = y_orig.saturating_sub(1);
    let ymax = (y_orig + 1).min(height - 1);
    let xmin = x_orig.saturating_sub(1);
    let xmax = (x_orig + 1).min(width - 1);

    for y in ymin..=ymax {
        let row_start = y * width;
        for &color in &pixels[row_start + xmin..=row_start + xmax] {
            // Matches `if (color != SK_ColorTRANSPARENT)` (SK_ColorTRANSPARENT == 0)
            if color != 0 {
                r += (color >> 16) & 0xFF;
                g += (color >> 8) & 0xFF;
                b += color & 0xFF;
                n += 1;
            }
        }
    }
    if n > 0 {
        0xFF00_0000 | ((r / n) << 16) | ((g / n) << 8) | (b / n)
    } else {
        0
    }
}

/// Exact port of `get_neighbor_avg_color` for `kRGBA_8888_SkColorType` (`u32` `0xAABBGGRR`).
#[cold]
#[inline(never)]
pub fn get_neighbor_avg_color_rgba(
    pixels: &[u32],
    width: usize,
    height: usize,
    x_orig: usize,
    y_orig: usize,
) -> u32 {
    let mut r: u32 = 0;
    let mut g: u32 = 0;
    let mut b: u32 = 0;
    let mut n: u32 = 0;

    let ymin = y_orig.saturating_sub(1);
    let ymax = (y_orig + 1).min(height - 1);
    let xmin = x_orig.saturating_sub(1);
    let xmax = (x_orig + 1).min(width - 1);

    for y in ymin..=ymax {
        let row_start = y * width;
        for &color in &pixels[row_start + xmin..=row_start + xmax] {
            if color != 0 {
                r += color & 0xFF;
                g += (color >> 8) & 0xFF;
                b += (color >> 16) & 0xFF;
                n += 1;
            }
        }
    }
    if n > 0 {
        0xFF00_0000 | ((b / n) << 16) | ((g / n) << 8) | (r / n)
    } else {
        0
    }
}

/// Scalar check returning `true` iff every pixel in `pixels` (`BGRA_8888` or `RGBA_8888`,
/// where alpha is in bits 24..31) has alpha == `0xFF`.
pub fn is_all_opaque_u32(pixels: &[u32]) -> bool {
    for chunk in pixels.chunks(64) {
        let mut acc = 0xFFFF_FFFFu32;
        for &px in chunk {
            acc &= px;
        }
        if (acc >> 24) != 0xFF {
            return false;
        }
    }
    true
}

/// Scalar `BGRA_8888` (`0xAARRGGBB`) -> tightly packed `RGB24` conversion.
#[inline]
pub fn bgra_to_rgb24_scalar(src: &[u32], dst: &mut [u8]) {
    debug_assert_eq!(dst.len(), src.len() * 3);
    let (dst_chunks, _) = dst.as_chunks_mut::<3>();
    for (&color, out) in src.iter().zip(dst_chunks.iter_mut()) {
        *out = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
    }
}

/// Scalar `RGBA_8888` (`0xAABBGGRR`) -> tightly packed `RGB24` conversion.
#[inline]
pub fn rgba_to_rgb24_scalar(src: &[u32], dst: &mut [u8]) {
    debug_assert_eq!(dst.len(), src.len() * 3);
    let (dst_chunks, _) = dst.as_chunks_mut::<3>();
    for (&color, out) in src.iter().zip(dst_chunks.iter_mut()) {
        *out = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
    }
}

/// Scalar `BGRA_8888`/`RGBA_8888` -> `A8` alpha byte extraction.
#[inline]
pub fn u32_to_a8_scalar(src: &[u32], dst: &mut [u8]) {
    debug_assert_eq!(dst.len(), src.len());
    for (&px, out) in src.iter().zip(dst.iter_mut()) {
        *out = (px >> 24) as u8;
    }
}

/// Fast path for extracting RGB bytes from tightly packed opaque `kBGRA_8888_SkColorType`
/// (`u32` `0xAARRGGBB`) pixels where every pixel is known to have non-zero alpha.
/// Calls `write_chunk` in chunks up to 3072 bytes (matching `byteBuffer[3072]` in `SkPDFBitmap.cpp`).
pub fn extract_bgra_rgb_chunks_opaque(pixels: &[u32], mut write_chunk: impl FnMut(&[u8])) {
    const CHUNK_PIXELS: usize = 1024; // 1024 * 3 == 3072 bytes
    let mut byte_buffer = [0u8; CHUNK_PIXELS * 3];

    for px_chunk in pixels.chunks(CHUNK_PIXELS) {
        let dst = &mut byte_buffer[..px_chunk.len() * 3];
        bgra_to_rgb24_scalar(px_chunk, dst);
        write_chunk(dst);
    }
}

/// Fast path for extracting RGB bytes from tightly packed opaque `kRGBA_8888_SkColorType`
/// (`u32` `0xAABBGGRR`) pixels where every pixel is known to have non-zero alpha.
pub fn extract_rgba_rgb_chunks_opaque(pixels: &[u32], mut write_chunk: impl FnMut(&[u8])) {
    const CHUNK_PIXELS: usize = 1024; // 1024 * 3 == 3072 bytes
    let mut byte_buffer = [0u8; CHUNK_PIXELS * 3];

    for px_chunk in pixels.chunks(CHUNK_PIXELS) {
        let dst = &mut byte_buffer[..px_chunk.len() * 3];
        rgba_to_rgb24_scalar(px_chunk, dst);
        write_chunk(dst);
    }
}

/// Extracts RGB bytes from tightly packed `kBGRA_8888_SkColorType` (`u32` `0xAARRGGBB`) pixels,
/// replacing fully transparent (`alpha == 0`) pixels with their 3x3 neighbor average color.
/// Calls `write_chunk` in chunks up to 3072 bytes (matching `byteBuffer[3072]` in `SkPDFBitmap.cpp`).
pub fn extract_bgra_rgb_chunks(
    pixels: &[u32],
    width: usize,
    height: usize,
    mut write_chunk: impl FnMut(&[u8]),
) {
    debug_assert_eq!(pixels.len(), width * height);
    if width == 0 || height == 0 {
        return;
    }
    const CHUNK_PIXELS: usize = 1024; // 1024 * 3 == 3072 bytes
    let mut byte_buffer = [[0u8; 3]; CHUNK_PIXELS];
    let mut px_in_buf = 0usize;

    for y in 0..height {
        let row = &pixels[y * width..(y + 1) * width];
        let mut x = 0usize;
        while x < width {
            let take = (width - x).min(CHUNK_PIXELS - px_in_buf);
            let src_slice = &row[x..x + take];
            let dst_slice = &mut byte_buffer[px_in_buf..px_in_buf + take];
            for (i, (&px, dst)) in src_slice.iter().zip(dst_slice.iter_mut()).enumerate() {
                let color = if (px & 0xFF00_0000) == 0 {
                    get_neighbor_avg_color(pixels, width, height, x + i, y)
                } else {
                    px
                };
                *dst = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
            }
            x += take;
            px_in_buf += take;
            if px_in_buf == CHUNK_PIXELS {
                write_chunk(byte_buffer.as_flattened());
                px_in_buf = 0;
            }
        }
    }
    if px_in_buf > 0 {
        write_chunk(byte_buffer[..px_in_buf].as_flattened());
    }
}

/// Extracts RGB bytes from tightly packed `kRGBA_8888_SkColorType` (`u32` `0xAABBGGRR`) pixels,
/// replacing fully transparent (`alpha == 0`) pixels with their 3x3 neighbor average color.
pub fn extract_rgba_rgb_chunks(
    pixels: &[u32],
    width: usize,
    height: usize,
    mut write_chunk: impl FnMut(&[u8]),
) {
    debug_assert_eq!(pixels.len(), width * height);
    if width == 0 || height == 0 {
        return;
    }
    const CHUNK_PIXELS: usize = 1024; // 1024 * 3 == 3072 bytes
    let mut byte_buffer = [[0u8; 3]; CHUNK_PIXELS];
    let mut px_in_buf = 0usize;

    for y in 0..height {
        let row = &pixels[y * width..(y + 1) * width];
        let mut x = 0usize;
        while x < width {
            let take = (width - x).min(CHUNK_PIXELS - px_in_buf);
            let src_slice = &row[x..x + take];
            let dst_slice = &mut byte_buffer[px_in_buf..px_in_buf + take];
            for (i, (&px, dst)) in src_slice.iter().zip(dst_slice.iter_mut()).enumerate() {
                let color = if (px & 0xFF00_0000) == 0 {
                    get_neighbor_avg_color_rgba(pixels, width, height, x + i, y)
                } else {
                    px
                };
                *dst = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
            }
            x += take;
            px_in_buf += take;
            if px_in_buf == CHUNK_PIXELS {
                write_chunk(byte_buffer.as_flattened());
                px_in_buf = 0;
            }
        }
    }
    if px_in_buf > 0 {
        write_chunk(byte_buffer[..px_in_buf].as_flattened());
    }
}

/// Extracts alpha bytes from tightly packed `kBGRA_8888_SkColorType` or `kRGBA_8888_SkColorType` pixels.
/// Calls `write_chunk` in chunks up to 4092 bytes (matching `byteBuffer[4092]` in `SkPDFBitmap.cpp`).
pub fn extract_bgra_alpha_chunks(pixels: &[u32], mut write_chunk: impl FnMut(&[u8])) {
    let mut byte_buffer = [0u8; 4092];
    for px_chunk in pixels.chunks(4092) {
        let dst_slice = &mut byte_buffer[..px_chunk.len()];
        u32_to_a8_scalar(px_chunk, dst_slice);
        write_chunk(dst_slice);
    }
}

// ============================================================================
// Safe AVX2 Pixel Extraction & Opaque Detection (`#![forbid(unsafe_code)]`)
// ============================================================================

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use core::arch::x86_64::*;

    const ALPHA_MASK: i32 = 0x8888_8888u32 as i32;

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_u32x8(p: &[u32; 8]) -> __m256i {
        _mm256_setr_epi32(
            p[0] as i32,
            p[1] as i32,
            p[2] as i32,
            p[3] as i32,
            p[4] as i32,
            p[5] as i32,
            p[6] as i32,
            p[7] as i32,
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m128i(v: __m128i, out: &mut [u8; 16]) {
        let b0 = _mm_extract_epi64::<0>(v).to_ne_bytes();
        let b1 = _mm_extract_epi64::<1>(v).to_ne_bytes();
        *out = [
            b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7], b1[0], b1[1], b1[2], b1[3],
            b1[4], b1[5], b1[6], b1[7],
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m256i(v: __m256i, out: &mut [u8; 32]) {
        let lo = _mm256_castsi256_si128(v);
        let hi = _mm256_extracti128_si256::<1>(v);
        let b0 = _mm_extract_epi64::<0>(lo).to_ne_bytes();
        let b1 = _mm_extract_epi64::<1>(lo).to_ne_bytes();
        let b2 = _mm_extract_epi64::<0>(hi).to_ne_bytes();
        let b3 = _mm_extract_epi64::<1>(hi).to_ne_bytes();
        *out = [
            b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7], b1[0], b1[1], b1[2], b1[3],
            b1[4], b1[5], b1[6], b1[7], b2[0], b2[1], b2[2], b2[3], b2[4], b2[5], b2[6], b2[7],
            b3[0], b3[1], b3[2], b3[3], b3[4], b3[5], b3[6], b3[7],
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn shuf_bgra_to_rgb24() -> __m256i {
        _mm256_setr_epi8(
            2, 1, 0, 6, 5, 4, 10, 9, 8, 14, 13, 12, -1, -1, -1, -1,
            2, 1, 0, 6, 5, 4, 10, 9, 8, 14, 13, 12, -1, -1, -1, -1,
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn shuf_rgba_to_rgb24() -> __m256i {
        _mm256_setr_epi8(
            0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, -1, -1, -1, -1,
            0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, -1, -1, -1, -1,
        )
    }

    /// Shuffles 8 pixels in `v` into 24 RGB bytes written to `out`.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn shuffle_store_rgb24_x8(v: __m256i, shuf: __m256i, out: &mut [u8; 24]) {
        let s = _mm256_shuffle_epi8(v, shuf);
        let lo = _mm256_castsi256_si128(s);
        let hi = _mm256_extracti128_si256::<1>(s);
        let p0 = _mm_or_si128(lo, _mm_slli_si128::<12>(hi));
        let p1 = _mm_srli_si128::<4>(hi);
        let (out16, out8) = out.split_at_mut(16);
        let (c16, _) = out16.as_chunks_mut::<16>();
        store_m128i(p0, &mut c16[0]);
        out8.copy_from_slice(&_mm_extract_epi64::<0>(p1).to_ne_bytes());
    }

    /// Shuffles 16 pixels (`v0`, `v1`) into 48 RGB bytes written via 3 contiguous 16-byte stores.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn shuffle_store_rgb24_x16(v0: __m256i, v1: __m256i, shuf: __m256i, out: &mut [u8; 48]) {
        let s0 = _mm256_shuffle_epi8(v0, shuf);
        let s1 = _mm256_shuffle_epi8(v1, shuf);
        let a0 = _mm256_castsi256_si128(s0);
        let a1 = _mm256_extracti128_si256::<1>(s0);
        let b0 = _mm256_castsi256_si128(s1);
        let b1 = _mm256_extracti128_si256::<1>(s1);

        let p0 = _mm_or_si128(a0, _mm_slli_si128::<12>(a1));
        let p1 = _mm_or_si128(_mm_srli_si128::<4>(a1), _mm_slli_si128::<8>(b0));
        let p2 = _mm_or_si128(_mm_srli_si128::<8>(b0), _mm_slli_si128::<4>(b1));

        let (chunks16, _) = out.as_chunks_mut::<16>();
        store_m128i(p0, &mut chunks16[0]);
        store_m128i(p1, &mut chunks16[1]);
        store_m128i(p2, &mut chunks16[2]);
    }

    #[target_feature(enable = "avx2")]
    pub fn is_all_opaque_u32_avx2(pixels: &[u32]) -> bool {
        let all_ff = _mm256_set1_epi8(-1);

        let (chunks32, rem32) = pixels.as_chunks::<32>();
        for c in chunks32 {
            let (lanes, _) = c.as_chunks::<8>();
            let v0 = load_u32x8(&lanes[0]);
            let v1 = load_u32x8(&lanes[1]);
            let v2 = load_u32x8(&lanes[2]);
            let v3 = load_u32x8(&lanes[3]);
            let acc = _mm256_and_si256(_mm256_and_si256(v0, v1), _mm256_and_si256(v2, v3));
            let eq = _mm256_cmpeq_epi8(acc, all_ff);
            if (_mm256_movemask_epi8(eq) & ALPHA_MASK) != ALPHA_MASK {
                return false;
            }
        }

        let (chunks8, rem8) = rem32.as_chunks::<8>();
        for c in chunks8 {
            let v = load_u32x8(c);
            let eq = _mm256_cmpeq_epi8(v, all_ff);
            if (_mm256_movemask_epi8(eq) & ALPHA_MASK) != ALPHA_MASK {
                return false;
            }
        }

        for &px in rem8 {
            if (px >> 24) != 0xFF {
                return false;
            }
        }
        true
    }

    #[target_feature(enable = "avx2")]
    fn convert_rgb24_avx2<const IS_RGBA: bool>(src: &[u32], dst: &mut [u8]) {
        debug_assert_eq!(dst.len(), src.len() * 3);
        let shuf = if IS_RGBA {
            shuf_rgba_to_rgb24()
        } else {
            shuf_bgra_to_rgb24()
        };

        let (src16, src_rem16) = src.as_chunks::<16>();
        let (dst48, dst_rem48) = dst.as_chunks_mut::<48>();
        for (s, d) in src16.iter().zip(dst48.iter_mut()) {
            let (lanes, _) = s.as_chunks::<8>();
            shuffle_store_rgb24_x16(load_u32x8(&lanes[0]), load_u32x8(&lanes[1]), shuf, d);
        }

        let (src8, src_tail) = src_rem16.as_chunks::<8>();
        let (dst24, dst_tail) = dst_rem48.as_chunks_mut::<24>();
        for (s, d) in src8.iter().zip(dst24.iter_mut()) {
            shuffle_store_rgb24_x8(load_u32x8(s), shuf, d);
        }

        if IS_RGBA {
            super::rgba_to_rgb24_scalar(src_tail, dst_tail);
        } else {
            super::bgra_to_rgb24_scalar(src_tail, dst_tail);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn bgra_to_rgb24_avx2(src: &[u32], dst: &mut [u8]) {
        convert_rgb24_avx2::<false>(src, dst);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_rgb24_avx2(src: &[u32], dst: &mut [u8]) {
        convert_rgb24_avx2::<true>(src, dst);
    }

    #[target_feature(enable = "avx2")]
    pub fn u32_to_a8_avx2(src: &[u32], dst: &mut [u8]) {
        debug_assert_eq!(dst.len(), src.len());
        let perm = _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7);

        let (src32, src_rem32) = src.as_chunks::<32>();
        let (dst32, dst_rem32) = dst.as_chunks_mut::<32>();
        for (s, d) in src32.iter().zip(dst32.iter_mut()) {
            let (lanes, _) = s.as_chunks::<8>();
            let a0 = _mm256_srli_epi32::<24>(load_u32x8(&lanes[0]));
            let a1 = _mm256_srli_epi32::<24>(load_u32x8(&lanes[1]));
            let a2 = _mm256_srli_epi32::<24>(load_u32x8(&lanes[2]));
            let a3 = _mm256_srli_epi32::<24>(load_u32x8(&lanes[3]));
            let p01 = _mm256_packus_epi32(a0, a1);
            let p23 = _mm256_packus_epi32(a2, a3);
            let packed = _mm256_packus_epi16(p01, p23);
            let ordered = _mm256_permutevar8x32_epi32(packed, perm);
            store_m256i(ordered, d);
        }

        let shuf8 = _mm256_setr_epi8(
            3, 7, 11, 15, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
            3, 7, 11, 15, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
        );
        let (src8, src_tail) = src_rem32.as_chunks::<8>();
        let (dst8, dst_tail) = dst_rem32.as_chunks_mut::<8>();
        for (s, d) in src8.iter().zip(dst8.iter_mut()) {
            let sh = _mm256_shuffle_epi8(load_u32x8(s), shuf8);
            let lo = _mm_cvtsi128_si32(_mm256_castsi256_si128(sh)).to_ne_bytes();
            let hi = _mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(sh)).to_ne_bytes();
            *d = [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]];
        }

        super::u32_to_a8_scalar(src_tail, dst_tail);
    }

    #[target_feature(enable = "avx2")]
    pub fn extract_bgra_rgb_chunks_opaque_avx2(
        pixels: &[u32],
        mut write_chunk: impl FnMut(&[u8]),
    ) {
        const CHUNK_PIXELS: usize = 1024;
        let mut byte_buffer = [0u8; CHUNK_PIXELS * 3];
        for px_chunk in pixels.chunks(CHUNK_PIXELS) {
            let dst = &mut byte_buffer[..px_chunk.len() * 3];
            bgra_to_rgb24_avx2(px_chunk, dst);
            write_chunk(dst);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn extract_rgba_rgb_chunks_opaque_avx2(
        pixels: &[u32],
        mut write_chunk: impl FnMut(&[u8]),
    ) {
        const CHUNK_PIXELS: usize = 1024;
        let mut byte_buffer = [0u8; CHUNK_PIXELS * 3];
        for px_chunk in pixels.chunks(CHUNK_PIXELS) {
            let dst = &mut byte_buffer[..px_chunk.len() * 3];
            rgba_to_rgb24_avx2(px_chunk, dst);
            write_chunk(dst);
        }
    }

    #[target_feature(enable = "avx2")]
    fn extract_rgb_chunks_non_opaque_avx2<const IS_RGBA: bool>(
        pixels: &[u32],
        width: usize,
        height: usize,
        mut write_chunk: impl FnMut(&[u8]),
    ) {
        debug_assert_eq!(pixels.len(), width * height);
        if width == 0 || height == 0 {
            return;
        }
        const CHUNK_PIXELS: usize = 1024;
        let mut byte_buffer = [0u8; CHUNK_PIXELS * 3];
        let mut px_in_buf = 0usize;

        let shuf = if IS_RGBA {
            shuf_rgba_to_rgb24()
        } else {
            shuf_bgra_to_rgb24()
        };
        let zero = _mm256_setzero_si256();

        for y in 0..height {
            let row = &pixels[y * width..(y + 1) * width];
            let mut x = 0usize;
            while x < width {
                let take = (width - x).min(CHUNK_PIXELS - px_in_buf);
                let src_slice = &row[x..x + take];
                let dst_slice = &mut byte_buffer[px_in_buf * 3..(px_in_buf + take) * 3];

                let (src8, src_tail) = src_slice.as_chunks::<8>();
                let (dst24, dst_tail) = dst_slice.as_chunks_mut::<24>();
                for (blk_idx, (s, d)) in src8.iter().zip(dst24.iter_mut()).enumerate() {
                    let v = load_u32x8(s);
                    let eq_zero = _mm256_cmpeq_epi8(v, zero);
                    if (_mm256_movemask_epi8(eq_zero) & ALPHA_MASK) == 0 {
                        shuffle_store_rgb24_x8(v, shuf, d);
                    } else {
                        let base_x = x + blk_idx * 8;
                        let (d3, _) = d.as_chunks_mut::<3>();
                        for (j, (&px, out)) in s.iter().zip(d3.iter_mut()).enumerate() {
                            if IS_RGBA {
                                let color = if (px & 0xFF00_0000) == 0 {
                                    super::get_neighbor_avg_color_rgba(
                                        pixels,
                                        width,
                                        height,
                                        base_x + j,
                                        y,
                                    )
                                } else {
                                    px
                                };
                                *out = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
                            } else {
                                let color = if (px & 0xFF00_0000) == 0 {
                                    super::get_neighbor_avg_color(
                                        pixels,
                                        width,
                                        height,
                                        base_x + j,
                                        y,
                                    )
                                } else {
                                    px
                                };
                                *out = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
                            }
                        }
                    }
                }

                let tail_x = x + src8.len() * 8;
                let (d3_tail, _) = dst_tail.as_chunks_mut::<3>();
                for (j, (&px, out)) in src_tail.iter().zip(d3_tail.iter_mut()).enumerate() {
                    if IS_RGBA {
                        let color = if (px & 0xFF00_0000) == 0 {
                            super::get_neighbor_avg_color_rgba(pixels, width, height, tail_x + j, y)
                        } else {
                            px
                        };
                        *out = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
                    } else {
                        let color = if (px & 0xFF00_0000) == 0 {
                            super::get_neighbor_avg_color(pixels, width, height, tail_x + j, y)
                        } else {
                            px
                        };
                        *out = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
                    }
                }

                x += take;
                px_in_buf += take;
                if px_in_buf == CHUNK_PIXELS {
                    write_chunk(&byte_buffer);
                    px_in_buf = 0;
                }
            }
        }
        if px_in_buf > 0 {
            write_chunk(&byte_buffer[..px_in_buf * 3]);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn extract_bgra_rgb_chunks_avx2(
        pixels: &[u32],
        width: usize,
        height: usize,
        write_chunk: impl FnMut(&[u8]),
    ) {
        extract_rgb_chunks_non_opaque_avx2::<false>(pixels, width, height, write_chunk);
    }

    #[target_feature(enable = "avx2")]
    pub fn extract_rgba_rgb_chunks_avx2(
        pixels: &[u32],
        width: usize,
        height: usize,
        write_chunk: impl FnMut(&[u8]),
    ) {
        extract_rgb_chunks_non_opaque_avx2::<true>(pixels, width, height, write_chunk);
    }

    #[target_feature(enable = "avx2")]
    pub fn extract_bgra_alpha_chunks_avx2(pixels: &[u32], mut write_chunk: impl FnMut(&[u8])) {
        let mut byte_buffer = [0u8; 4092];
        for px_chunk in pixels.chunks(4092) {
            let dst = &mut byte_buffer[..px_chunk.len()];
            u32_to_a8_avx2(px_chunk, dst);
            write_chunk(dst);
        }
    }
}

#[cfg(target_arch = "x86_64")]
pub use avx2::{
    bgra_to_rgb24_avx2, extract_bgra_alpha_chunks_avx2, extract_bgra_rgb_chunks_avx2,
    extract_bgra_rgb_chunks_opaque_avx2, extract_rgba_rgb_chunks_avx2,
    extract_rgba_rgb_chunks_opaque_avx2, is_all_opaque_u32_avx2, rgba_to_rgb24_avx2,
    u32_to_a8_avx2,
};

/// Emits `n` zero bytes in 4096-byte chunks (matching `fill_stream(stream, '\x00', n)`).
pub fn emit_zero_chunks(n: usize, mut write_chunk: impl FnMut(&[u8])) {
    let buffer = [0u8; 4096];
    let full = n / buffer.len();
    for _ in 0..full {
        write_chunk(&buffer);
    }
    let rem = n % buffer.len();
    if rem > 0 {
        write_chunk(&buffer[..rem]);
    }
}

/// Serializes a PDF Image XObject dictionary (including `/Filter`, optional `/ColorTransform`,
/// `/SMask`, `/ColorSpace` or `[/ICCBased <ref>]`, and `/Length`), matching `emit_image_stream`.
#[allow(clippy::too_many_arguments)]
pub fn serialize_image_stream_dict(
    width: i32,
    height: i32,
    color_space_name: &'static str,
    icc_ref: i32,
    smask_ref: i32,
    length: usize,
    format: StreamFormat,
) -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::{PdfArray, PdfDict};
    let mut dict = PdfDict::with_type("XObject");
    dict.insert_name("Subtype", "Image");
    dict.insert_int("Width", width);
    dict.insert_int("Height", height);
    if icc_ref >= 0 {
        let mut icc = PdfArray::with_capacity(2);
        icc.push_name_escaped(b"ICCBased");
        icc.push_ref(icc_ref);
        dict.insert_array("ColorSpace", icc);
    } else {
        dict.insert_name("ColorSpace", color_space_name);
    }
    if smask_ref >= 0 {
        dict.insert_ref("SMask", smask_ref);
    }
    dict.insert_int("BitsPerComponent", 8);
    if let Some(filter) = format.filter_name() {
        dict.insert_name("Filter", filter);
    }
    if format == StreamFormat::Dct {
        dict.insert_int("ColorTransform", 0);
    }
    dict.insert_int("Length", length as i32);
    dict.to_bytes()
}

/// Convenience helper returning all extracted RGB bytes for tests.
pub fn extract_bgra_rgb_vec(pixels: &[u32], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 3);
    extract_bgra_rgb_chunks(pixels, width, height, |chunk| out.extend_from_slice(chunk));
    out
}

/// Convenience helper returning all extracted Alpha bytes for tests.
pub fn extract_bgra_alpha_vec(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len());
    extract_bgra_alpha_chunks(pixels, |chunk| out.extend_from_slice(chunk));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_format_and_classification() {
        assert_eq!(StreamFormat::from_compression_level(0), StreamFormat::Uncompressed);
        assert_eq!(StreamFormat::from_compression_level(-1), StreamFormat::Flate);
        assert_eq!(StreamFormat::from_compression_level(6), StreamFormat::Flate);
        assert_eq!(StreamFormat::Dct.filter_name(), Some("DCTDecode"));
        assert!(StreamFormat::Dct.has_color_transform_zero());
        assert_eq!(StreamFormat::Flate.filter_name(), Some("FlateDecode"));
        assert!(!StreamFormat::Flate.has_color_transform_zero());
        assert_eq!(StreamFormat::Uncompressed.filter_name(), None);
    }

    #[test]
    fn test_jpeg_passthrough_classification() {
        assert_eq!(
            classify_jpeg_passthrough(10, 20, 10, 20, 0, true),
            Some((3, "DeviceRGB"))
        );
        assert_eq!(
            classify_jpeg_passthrough(10, 20, 10, 20, 1, true),
            Some((1, "DeviceGray"))
        );
        assert_eq!(classify_jpeg_passthrough(10, 20, 10, 21, 0, true), None);
        assert_eq!(classify_jpeg_passthrough(10, 20, 10, 20, 2, true), None);
        assert_eq!(classify_jpeg_passthrough(10, 20, 10, 20, 0, false), None);
    }

    #[test]
    fn test_icc_channel_mismatch() {
        assert!(!icc_channel_mismatch(-1, 3));
        assert!(!icc_channel_mismatch(0, 3));
        assert!(!icc_channel_mismatch(3, 3));
        assert!(icc_channel_mismatch(1, 3));
        assert!(icc_channel_mismatch(4, 3));
    }

    #[test]
    fn test_neighbor_avg_color_and_rgb_alpha_extraction() {
        // 2x2 image:
        // (0,0) = transparent (0x00000000)
        // (1,0) = opaque red (0xFFFF0000)
        // (0,1) = semi-transparent blue (0x800000FF)
        // (1,1) = opaque white (0xFFFFFFFF)
        let pixels = [0x0000_0000u32, 0xFFFF_0000, 0x8000_00FF, 0xFFFF_FFFF];
        let rgb = extract_bgra_rgb_vec(&pixels, 2, 2);
        // Average of (255,0,0), (0,0,255), (255,255,255) = (510/3=170, 255/3=85, 510/3=170)
        assert_eq!(rgb, vec![170, 85, 170, 255, 0, 0, 0, 0, 255, 255, 255, 255]);

        let alpha = extract_bgra_alpha_vec(&pixels);
        assert_eq!(alpha, vec![0x00, 0xFF, 0x80, 0xFF]);
    }

    #[test]
    fn test_emit_zero_chunks() {
        let mut total = 0usize;
        emit_zero_chunks(9000, |c| {
            assert!(c.iter().all(|&b| b == 0));
            total += c.len();
        });
        assert_eq!(total, 9000);
    }

    #[test]
    fn test_extract_bgra_rgb_chunks_opaque_and_multichunk_parity() {
        // 65 x 40 = 2600 pixels -> 2 full 3072-byte chunks (1024 px each) + 552 px (1656 bytes)
        let (w, h) = (65usize, 40usize);
        let mut opaque_pixels = Vec::with_capacity(w * h);
        for i in 0..(w * h) {
            let r = ((i * 37) & 0xFF) as u32;
            let g = ((i * 73 + 11) & 0xFF) as u32;
            let b = ((i * 19 + 5) & 0xFF) as u32;
            opaque_pixels.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
        }

        let mut chunks_gen = Vec::new();
        let mut bytes_gen = Vec::new();
        extract_bgra_rgb_chunks(&opaque_pixels, w, h, |c| {
            chunks_gen.push(c.len());
            bytes_gen.extend_from_slice(c);
        });

        let mut chunks_opaque = Vec::new();
        let mut bytes_opaque = Vec::new();
        extract_bgra_rgb_chunks_opaque(&opaque_pixels, |c| {
            chunks_opaque.push(c.len());
            bytes_opaque.extend_from_slice(c);
        });

        assert_eq!(chunks_gen, vec![3072, 3072, 552 * 3]);
        assert_eq!(chunks_opaque, chunks_gen);
        assert_eq!(bytes_opaque, bytes_gen);

        // Non-opaque multi-chunk with transparent pixels at corners, edges, chunk boundary, and isolated 3x3
        let mut mixed = opaque_pixels;
        mixed[0] = 0; // top-left corner
        mixed[w - 1] = 0; // top-right corner
        mixed[(h - 1) * w] = 0; // bottom-left corner
        mixed[w * h - 1] = 0; // bottom-right corner
        mixed[1023] = 0; // last pixel of chunk 0
        mixed[1024] = 0; // first pixel of chunk 1
        // 3x3 all-transparent block centered at (10, 10)
        for dy in 9..=11 {
            for dx in 9..=11 {
                mixed[dy * w + dx] = 0;
            }
        }
        // Pixel with alpha == 0 but non-zero RGB (still triggers neighbor avg)
        mixed[5 * w + 5] = 0x0012_3456;

        let got = extract_bgra_rgb_vec(&mixed, w, h);
        let mut expected = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let mut c = mixed[y * w + x];
                if ((c >> 24) & 0xFF) == 0 {
                    c = get_neighbor_avg_color(&mixed, w, h, x, y);
                }
                expected.push(((c >> 16) & 0xFF) as u8);
                expected.push(((c >> 8) & 0xFF) as u8);
                expected.push((c & 0xFF) as u8);
            }
        }
        assert_eq!(got, expected);

        // Alpha extraction across > 4092 pixels (9000 = 4092 + 4092 + 816)
        let alpha_px: Vec<u32> = (0..9000u32).map(|i| ((i & 0xFF) << 24) | 0x0012_3456).collect();
        let mut a_chunks = Vec::new();
        let mut a_bytes = Vec::new();
        extract_bgra_alpha_chunks(&alpha_px, |c| {
            a_chunks.push(c.len());
            a_bytes.extend_from_slice(c);
        });
        assert_eq!(a_chunks, vec![4092, 4092, 816]);
        let a_expected: Vec<u8> = (0..9000u32).map(|i| (i & 0xFF) as u8).collect();
        assert_eq!(a_bytes, a_expected);
    }
}
