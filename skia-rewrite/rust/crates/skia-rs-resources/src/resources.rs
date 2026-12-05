//! Resource provider logic: OS path joining, base64 `data:` URI decoding,
//! resource cache management, `ImageDecodeStrategy` predecode/downscale planning,
//! and video asset sliding-window timestamp tracking.

use std::collections::HashMap;

/// Data URI prefix for image assets (`DataURIResourceProviderProxy::loadImageAsset`).
pub const DATA_URI_IMAGE_PREFIX: &[u8] = b"data:image/";
/// Data URI prefix for font assets (`DataURIResourceProviderProxy::loadTypeface`).
pub const DATA_URI_FONT_PREFIX: &[u8] = b"data:font/";
/// Data URI base64 encoding marker.
pub const DATA_URI_BASE64_MARKER: &[u8] = b";base64,";

/// Maximum pixel area (`2048 * 2048`) before `ImageDecodeStrategy::PreDecode` downscales
/// a lazy image during `MultiFrameImageAsset::generateFrame`.
pub const PREDECODE_MAX_AREA: u64 = 2048 * 2048;

// ============================================================================
// Base64 encoding / decoding (faithful port of SkBase64)
// ============================================================================

/// Error codes returned by [`base64_decode`], matching `SkBase64::Error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base64Error {
    /// Invalid or misplaced padding (`=` at position 0 or 1, or single dangling char).
    PadError,
    /// Non-whitespace byte outside the standard Base64 alphabet.
    BadCharError,
}

const DECODE_PAD: i8 = -2;
const ENCODE_PAD: usize = 64;

const DEFAULT_ENCODE: &[u8; 65] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";

// Maps ASCII bytes in range '+' (43) ..= 'z' (122) to 6-bit values, -1 (invalid), or -2 ('=').
const DECODE_TABLE: [i8; 80] = [
    62, -1, -1, -1, 63, // '+' ',' '-' '.' '/'
    52, 53, 54, 55, 56, 57, 58, 59, 60, 61, // '0'..'9'
    -1, -1, -1, DECODE_PAD, -1, -1, -1, // ':' ';' '<' '=' '>' '?' '@'
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, // 'A'..'P'
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25, // 'Q'..'Z'
    -1, -1, -1, -1, -1, -1, // '[' '\' ']' '^' '_' '`'
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, // 'a'..'p'
    42, 43, 44, 45, 46, 47, 48, 49, 50, 51, // 'q'..'z'
];

/// Returns the encoded byte length for `src_len` raw input bytes (matching `SkBase64::EncodedSize`).
#[inline]
pub const fn base64_encoded_size(src_len: usize) -> usize {
    src_len.div_ceil(3) * 4
}

/// Encodes `src` using the standard Base64 alphabet (matching `SkBase64::Encode`).
pub fn base64_encode(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(base64_encoded_size(src.len()));
    let mut chunks = src.chunks_exact(3);
    for chunk in &mut chunks {
        let a = chunk[0] as usize;
        let b = chunk[1] as usize;
        let c = chunk[2] as usize;
        out.push(DEFAULT_ENCODE[a >> 2]);
        out.push(DEFAULT_ENCODE[((b >> 4) | (a << 4)) & 0x3F]);
        out.push(DEFAULT_ENCODE[((c >> 6) | (b << 2)) & 0x3F]);
        out.push(DEFAULT_ENCODE[c & 0x3F]);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let a = rem[0] as usize;
        let (k1, k2) = if rem.len() == 2 {
            let b = rem[1] as usize;
            (b >> 4, (b << 2) & 0x3F)
        } else {
            (0, ENCODE_PAD)
        };
        out.push(DEFAULT_ENCODE[a >> 2]);
        out.push(DEFAULT_ENCODE[(k1 | (a << 4)) & 0x3F]);
        out.push(DEFAULT_ENCODE[k2]);
        out.push(DEFAULT_ENCODE[ENCODE_PAD]);
    }
    out
}

/// Decodes standard Base64 bytes, faithfully matching `SkBase64::Decode`:
/// - ASCII bytes `<= b' '` (excluding NUL `0`) are skipped as whitespace.
/// - An embedded NUL byte (`0`) terminates decoding immediately.
/// - Trailing unpadded 2- or 3-character groups at end-of-input are accepted.
/// - Invalid characters return [`Base64Error::BadCharError`]; invalid padding returns
///   [`Base64Error::PadError`].
pub fn base64_decode(src: &[u8]) -> Result<Vec<u8>, Base64Error> {
    let mut out = Vec::with_capacity((src.len() / 4) * 3 + 3);
    let mut pos = 0usize;
    let mut pad_two = false;
    let mut pad_three = false;

    'outer: while pos < src.len() {
        let mut bytes = [0u8; 4];
        let mut byte = 0usize;

        while byte < 4 {
            if pos >= src.len() {
                if byte == 0 {
                    break 'outer;
                }
                if byte < 2 {
                    return Err(Base64Error::PadError);
                }
                pad_three = true;
                if byte == 2 {
                    pad_two = true;
                }
                break;
            }

            let src_byte = src[pos];
            pos += 1;

            if src_byte == 0 {
                break 'outer;
            }
            if src_byte <= b' ' {
                continue;
            }
            if !(b'+'..=b'z').contains(&src_byte) {
                return Err(Base64Error::BadCharError);
            }

            let decoded = DECODE_TABLE[(src_byte - b'+') as usize];
            if decoded < 0 {
                if decoded == DECODE_PAD {
                    if byte < 2 {
                        return Err(Base64Error::PadError);
                    }
                    pad_three = true;
                    if byte == 2 {
                        pad_two = true;
                    }
                    break;
                }
                return Err(Base64Error::BadCharError);
            }

            bytes[byte] = decoded as u8;
            byte += 1;

            // Check whether input continues (matching SkBase64's `if (*src) continue;`).
            let has_more = pos < src.len() && src[pos] != 0;
            if has_more {
                continue;
            }

            if byte == 4 {
                break;
            }
            if byte < 2 {
                return Err(Base64Error::PadError);
            }
            pad_three = true;
            if byte == 2 {
                pad_two = true;
            }
            break;
        }

        let one = (bytes[0] << 2) | (bytes[1] >> 4);
        let two = (bytes[1] << 4) | (bytes[2] >> 2);
        let three = (bytes[2] << 6) | bytes[3];

        out.push(one);
        if pad_two {
            break;
        }
        out.push(two);
        if pad_three {
            break;
        }
        out.push(three);
    }

    Ok(out)
}

// ============================================================================
// Data URI decoding (`DataURIResourceProviderProxy`)
// ============================================================================

/// Finds the first index of `needle` inside `haystack`.
fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Decodes a Base64-encoded `data:` URI matching `prefix`, e.g.
/// `data:image/<type>;base64,<payload>` or `data:font/<type>;base64,<payload>`.
///
/// Mirrors `decode_datauri` in `SkResources.cpp`.
pub fn decode_data_uri(prefix: &[u8], uri: &[u8]) -> Option<Vec<u8>> {
    if !uri.starts_with(prefix) {
        return None;
    }
    let after_prefix = &uri[prefix.len()..];
    let marker_offset = find_subslice(after_prefix, DATA_URI_BASE64_MARKER)?;
    let b64_data = &after_prefix[marker_offset + DATA_URI_BASE64_MARKER.len()..];
    base64_decode(b64_data).ok()
}

// ============================================================================
// Path joining (`FileResourceProvider` / `SkOSPath::Join`)
// ============================================================================

/// Joins two path components with `separator`, faithfully matching `SkOSPath::Join`:
/// - Starts with `root`.
/// - If `root` is non-empty and does not already end with `separator`, appends `separator`.
/// - Appends `relative`.
pub fn join_os_path(root: &[u8], relative: &[u8], separator: u8) -> Vec<u8> {
    let needs_sep = !root.is_empty() && !root.ends_with(&[separator]);
    let mut result = Vec::with_capacity(root.len() + usize::from(needs_sep) + relative.len());
    result.extend_from_slice(root);
    if needs_sep {
        result.push(separator);
    }
    result.extend_from_slice(relative);
    result
}

/// Resolves a resource path as `Join(Join(base_dir, resource_path), resource_name)`,
/// matching `FileResourceProvider::load`.
pub fn join_resource_path(
    base_dir: &[u8],
    resource_path: &[u8],
    resource_name: &[u8],
    separator: u8,
) -> Vec<u8> {
    let full_dir = join_os_path(base_dir, resource_path, separator);
    join_os_path(&full_dir, resource_name, separator)
}

// ============================================================================
// Caching resource key & cache table (`CachingResourceProvider`)
// ============================================================================

/// Normalizes a nullable C resource ID into a cache key (matching `SkString(resource_id)`).
pub fn normalize_cache_key(resource_id: Option<&[u8]>) -> Vec<u8> {
    match resource_id {
        Some(bytes) => bytes.to_vec(),
        None => Vec::new(),
    }
}

/// Safe generic asset cache matching `CachingResourceProvider`'s lookup semantics,
/// including caching negative (`None`) lookup results to avoid redundant loads.
#[derive(Debug, Default)]
pub struct ResourceCache<T> {
    entries: HashMap<Vec<u8>, Option<T>>,
}

impl<T> ResourceCache<T> {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Looks up `resource_id` in the cache.
    /// Returns `Some(&Some(v))` for a cached asset, `Some(&None)` for a cached miss,
    /// or `None` if the key has never been queried.
    pub fn get(&self, resource_id: Option<&[u8]>) -> Option<&Option<T>> {
        let key = resource_id.unwrap_or(&[]);
        self.entries.get(key)
    }

    /// Inserts an asset (or `None` for a failed lookup) under `resource_id`.
    pub fn insert(&mut self, resource_id: Option<&[u8]>, value: Option<T>) {
        self.entries.insert(normalize_cache_key(resource_id), value);
    }

    /// Looks up `resource_id`, invoking `loader` at most once on a cache miss and
    /// caching the returned `Option<T>` (including `None`).
    pub fn get_or_insert_with<F>(&mut self, resource_id: Option<&[u8]>, loader: F) -> Option<T>
    where
        T: Clone,
        F: FnOnce() -> Option<T>,
    {
        let key = normalize_cache_key(resource_id);
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }
        let loaded = loader();
        self.entries.insert(key, loaded.clone());
        loaded
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

// ============================================================================
// ImageDecodeStrategy & MultiFrameImageAsset frame/predecode planning
// ============================================================================

/// Mirrors `skresources::ImageDecodeStrategy`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageDecodeStrategy {
    LazyDecode = 0,
    PreDecode = 1,
}

impl ImageDecodeStrategy {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::PreDecode,
            _ => Self::LazyDecode,
        }
    }
}

/// Action planned for a frame returned by `SkAnimCodecPlayer::getFrame()` under
/// a given [`ImageDecodeStrategy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreDecodeAction {
    /// Leave the image unchanged (lazy strategy, or image is already rasterized).
    KeepAsIs,
    /// Force-decode into a raster image (`image->makeRasterImage(nullptr)`).
    MakeRaster,
    /// Decode and downscale to `(width, height)` because area exceeded `2048 * 2048`.
    Downscale { width: i32, height: i32 },
}

/// Computes the pre-decode action for `MultiFrameImageAsset::generateFrame`.
pub fn plan_predecode(
    strategy: ImageDecodeStrategy,
    is_lazy: bool,
    width: i32,
    height: i32,
) -> PreDecodeAction {
    if strategy != ImageDecodeStrategy::PreDecode || !is_lazy {
        return PreDecodeAction::KeepAsIs;
    }

    if width <= 0 || height <= 0 {
        return PreDecodeAction::MakeRaster;
    }

    let area = (width as u64).saturating_mul(height as u64);
    if area > PREDECODE_MAX_AREA {
        let scale = ((PREDECODE_MAX_AREA as f32) / (area as f32)).sqrt();
        let dst_w = (scale * (width as f32)) as i32;
        let dst_h = (scale * (height as f32)) as i32;
        PreDecodeAction::Downscale {
            width: dst_w,
            height: dst_h,
        }
    } else {
        PreDecodeAction::MakeRaster
    }
}

/// Returns true iff an image asset with `duration_ms` is animated (`duration_ms > 0`).
#[inline]
pub const fn is_multi_frame(duration_ms: u32) -> bool {
    duration_ms > 0
}

/// Returns true iff `MultiFrameImageAsset::getFrame` needs to call `generateFrame`.
#[inline]
pub const fn should_generate_frame(has_cached_frame: bool, duration_ms: u32) -> bool {
    !has_cached_frame || is_multi_frame(duration_ms)
}

/// Converts a frame time in seconds to milliseconds (`static_cast<uint32_t>(t * 1000)`).
#[inline]
pub fn seconds_to_msec(t_secs: f32) -> u32 {
    if !t_secs.is_finite() || t_secs <= 0.0 {
        0
    } else {
        (t_secs * 1000.0) as u32
    }
}

// ============================================================================
// VideoAsset two-frame sliding window state (`HAVE_VIDEO_DECODER`)
// ============================================================================

/// Sliding-window timestamp state matching `VideoAsset` in `SkResources.cpp`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoWindowState {
    pub stamp0: f64,
    pub stamp1: f64,
    pub eof: bool,
}

impl Default for VideoWindowState {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoWindowState {
    pub const fn new() -> Self {
        Self {
            stamp0: 0.0,
            stamp1: 0.0,
            eof: false,
        }
    }

    /// Pins a requested timestamp `t_float` into `[0.0, duration]`.
    pub fn pin_time(t_float: f32, duration: f64) -> f64 {
        let t = t_float as f64;
        if t < 0.0 {
            0.0
        } else if t > duration {
            duration
        } else {
            t
        }
    }

    /// Returns true if seeking to `t` requires rewinding the decoder.
    pub fn needs_rewind(&self, t: f64) -> bool {
        t < self.stamp0
    }

    /// Resets timestamps and EOF flag after rewinding.
    pub fn on_rewind(&mut self) {
        self.stamp0 = 0.0;
        self.stamp1 = 0.0;
        self.eof = false;
    }

    /// Returns true while the sliding window must advance to reach `t`.
    pub fn should_advance(&self, t: f64) -> bool {
        !self.eof && t >= self.stamp1
    }

    /// Updates window timestamps after decoding the next frame.
    pub fn on_advance(&mut self, next_stamp: f64, has_frame: bool) {
        self.stamp0 = self.stamp1;
        self.stamp1 = next_stamp;
        self.eof = !has_frame;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_encode_decode_standard_vectors() {
        let cases: &[(&[u8], &[u8])] = &[
            (b"", b""),
            (b"f", b"Zg=="),
            (b"fo", b"Zm8="),
            (b"foo", b"Zm9v"),
            (b"foob", b"Zm9vYg=="),
            (b"fooba", b"Zm9vYmE="),
            (b"foobar", b"Zm9vYmFy"),
            (b"Man", b"TWFu"),
            (b"Ma", b"TWE="),
            (b"M", b"TQ=="),
            (&[0x00, 0x10, 0x83, 0x10, 0x51, 0x87, 0x20, 0x92, 0x8b], b"ABCDEFGHIJKL"),
            (&[0xff, 0xef, 0xfe, 0x00, 0x01], b"/+/+AAE="),
        ];

        for &(raw, encoded) in cases {
            assert_eq!(base64_encoded_size(raw.len()), encoded.len());
            assert_eq!(base64_encode(raw), encoded);
            assert_eq!(base64_decode(encoded), Ok(raw.to_vec()));
        }
    }

    #[test]
    fn base64_decode_whitespace_unpadded_and_nul() {
        // Embedded whitespace (space, tab, CR, LF) is ignored.
        assert_eq!(base64_decode(b"  TW\nFu\r\t "), Ok(b"Man".to_vec()));
        assert_eq!(base64_decode(b"   \n\t  "), Ok(Vec::new()));

        // Unpadded trailing 2- and 3-char groups.
        assert_eq!(base64_decode(b"TQ"), Ok(b"M".to_vec()));
        assert_eq!(base64_decode(b"TWE"), Ok(b"Ma".to_vec()));

        // Embedded NUL stops decoding.
        assert_eq!(base64_decode(b"TWFu\0!!!!"), Ok(b"Man".to_vec()));
        assert_eq!(base64_decode(b"TQ\0"), Ok(b"M".to_vec()));
    }

    #[test]
    fn base64_decode_errors() {
        assert_eq!(base64_decode(b"="), Err(Base64Error::PadError));
        assert_eq!(base64_decode(b"A="), Err(Base64Error::PadError));
        assert_eq!(base64_decode(b"A"), Err(Base64Error::PadError));
        assert_eq!(base64_decode(b"TWFuA"), Err(Base64Error::PadError));
        assert_eq!(base64_decode(b"TWFu="), Err(Base64Error::PadError));
        assert_eq!(base64_decode(b"TW!u"), Err(Base64Error::BadCharError));
        assert_eq!(base64_decode(b"TW*u"), Err(Base64Error::BadCharError));
        assert_eq!(base64_decode(b"TW{u"), Err(Base64Error::BadCharError));
        assert_eq!(base64_decode(b"TW[u"), Err(Base64Error::BadCharError));
    }

    #[test]
    fn data_uri_decode_image_and_font() {
        let uri = b"data:image/png;base64,Zm9vYmFy";
        assert_eq!(
            decode_data_uri(DATA_URI_IMAGE_PREFIX, uri),
            Some(b"foobar".to_vec())
        );
        // Wrong prefix must not match.
        assert_eq!(decode_data_uri(DATA_URI_FONT_PREFIX, uri), None);

        // Font data URI with extra parameters before ;base64,
        let font_uri = b"data:font/ttf;charset=utf-8;base64,TWFu";
        assert_eq!(
            decode_data_uri(DATA_URI_FONT_PREFIX, font_uri),
            Some(b"Man".to_vec())
        );

        // Empty payload is still valid base64 (0 bytes).
        assert_eq!(
            decode_data_uri(DATA_URI_IMAGE_PREFIX, b"data:image/gif;base64,"),
            Some(Vec::new())
        );

        // Missing ;base64, marker fails.
        assert_eq!(
            decode_data_uri(DATA_URI_IMAGE_PREFIX, b"data:image/png,rawdata"),
            None
        );

        // Invalid base64 payload fails.
        assert_eq!(
            decode_data_uri(DATA_URI_IMAGE_PREFIX, b"data:image/png;base64,!!!"),
            None
        );

        // Non-data URI (plain filename) fails cleanly.
        assert_eq!(
            decode_data_uri(DATA_URI_IMAGE_PREFIX, b"images/foo.png"),
            None
        );
    }

    #[test]
    fn path_resolution_matches_sk_os_path_join() {
        assert_eq!(join_os_path(b"", b"foo.png", b'/'), b"foo.png");
        assert_eq!(join_os_path(b"/base", b"foo.png", b'/'), b"/base/foo.png");
        assert_eq!(join_os_path(b"/base/", b"foo.png", b'/'), b"/base/foo.png");
        assert_eq!(join_os_path(b"/base", b"", b'/'), b"/base/");

        assert_eq!(
            join_resource_path(b"/assets", b"images", b"hero.png", b'/'),
            b"/assets/images/hero.png"
        );
        assert_eq!(
            join_resource_path(b"/assets/", b"images/", b"hero.png", b'/'),
            b"/assets/images/hero.png"
        );
        assert_eq!(
            join_resource_path(b"/assets", b"", b"hero.png", b'/'),
            b"/assets/hero.png"
        );
        assert_eq!(
            join_resource_path(b"", b"sub", b"hero.png", b'/'),
            b"sub/hero.png"
        );
        // Windows separator check.
        assert_eq!(
            join_resource_path(b"C:\\assets", b"img", b"a.png", b'\\'),
            b"C:\\assets\\img\\a.png"
        );
    }

    #[test]
    fn resource_cache_hits_misses_and_negative_caching() {
        let mut cache: ResourceCache<u32> = ResourceCache::new();
        assert!(cache.is_empty());

        let mut loads = 0;
        let v1 = cache.get_or_insert_with(Some(b"img_0"), || {
            loads += 1;
            Some(42)
        });
        assert_eq!(v1, Some(42));
        assert_eq!(loads, 1);

        // Second lookup hits cache without calling loader.
        let v2 = cache.get_or_insert_with(Some(b"img_0"), || {
            loads += 1;
            Some(99)
        });
        assert_eq!(v2, Some(42));
        assert_eq!(loads, 1);

        // Negative result (`None`) is also cached (matches CachingResourceProvider).
        let miss1 = cache.get_or_insert_with(Some(b"missing"), || {
            loads += 1;
            None
        });
        assert_eq!(miss1, None);
        assert_eq!(loads, 2);

        let miss2 = cache.get_or_insert_with(Some(b"missing"), || {
            loads += 1;
            Some(7)
        });
        assert_eq!(miss2, None);
        assert_eq!(loads, 2);

        // Null key maps to empty key.
        assert_eq!(normalize_cache_key(None), b"");
        cache.insert(None, Some(1));
        assert_eq!(cache.get(Some(b"")), Some(&Some(1)));
        assert_eq!(cache.len(), 3);
    }

    #[test]
    fn predecode_strategy_and_frame_generation() {
        assert_eq!(
            plan_predecode(ImageDecodeStrategy::LazyDecode, true, 4096, 4096),
            PreDecodeAction::KeepAsIs
        );
        assert_eq!(
            plan_predecode(ImageDecodeStrategy::PreDecode, false, 4096, 4096),
            PreDecodeAction::KeepAsIs
        );
        assert_eq!(
            plan_predecode(ImageDecodeStrategy::PreDecode, true, 2048, 2048),
            PreDecodeAction::MakeRaster
        );
        assert_eq!(
            plan_predecode(ImageDecodeStrategy::PreDecode, true, 4096, 4096),
            PreDecodeAction::Downscale {
                width: 2048,
                height: 2048,
            }
        );
        assert_eq!(
            plan_predecode(ImageDecodeStrategy::PreDecode, true, 8192, 2048),
            PreDecodeAction::Downscale {
                width: 4096,
                height: 1024,
            }
        );

        assert!(!is_multi_frame(0));
        assert!(is_multi_frame(100));

        assert!(should_generate_frame(false, 0));
        assert!(!should_generate_frame(true, 0));
        assert!(should_generate_frame(true, 500));

        assert_eq!(seconds_to_msec(0.0), 0);
        assert_eq!(seconds_to_msec(1.5), 1500);
        assert_eq!(seconds_to_msec(-2.0), 0);
        assert_eq!(seconds_to_msec(f32::NAN), 0);
    }

    #[test]
    fn video_window_state_seek_advance_and_rewind() {
        assert_eq!(VideoWindowState::pin_time(-1.0, 10.0), 0.0);
        assert_eq!(VideoWindowState::pin_time(5.0, 10.0), 5.0);
        assert_eq!(VideoWindowState::pin_time(15.0, 10.0), 10.0);

        let mut win = VideoWindowState::new();
        assert!(!win.needs_rewind(0.0));
        assert!(win.should_advance(0.0));
        win.on_advance(0.5, true);
        assert!(!win.should_advance(0.25));
        assert!(win.should_advance(0.5));
        win.on_advance(1.0, true);
        assert_eq!(win.stamp0, 0.5);
        assert_eq!(win.stamp1, 1.0);

        // Seeking backward before stamp0 triggers rewind.
        assert!(win.needs_rewind(0.2));
        win.on_rewind();
        assert_eq!(win.stamp0, 0.0);
        assert_eq!(win.stamp1, 0.0);
        assert!(!win.eof);

        // EOF halts advancement.
        win.on_advance(2.0, false);
        assert!(win.eof);
        assert!(!win.should_advance(5.0));
    }
}
