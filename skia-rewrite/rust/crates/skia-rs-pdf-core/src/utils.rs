//! Safe Rust port of `src/pdf/SkPDFUtils.cpp` and `src/pdf/SkKeyedImage.cpp`,
//! plus exact `SkFloatToDecimal` formatting.

use crate::resource_dict::{self, ResourceType};
use crate::types::{self, ByteSink};

/// Maximum length of a decimal float string including NUL terminator (`49`).
pub const MAX_FLOAT_TO_DECIMAL_LEN: usize = 49;

/// Number of decimal places for float color components (`4`).
pub const FLOAT_COLOR_DECIMAL_COUNT: usize = 4;

// ============================================================================
// Exact port of SkFloatToDecimal (src/utils/SkFloatToDecimal.cpp)
// ============================================================================

fn pow_by_squaring(mut value: f64, mut base: f64, mut e: i32) -> f64 {
    debug_assert!(e > 0);
    loop {
        if (e & 1) != 0 {
            value *= base;
        }
        e >>= 1;
        if e == 0 {
            return value;
        }
        base *= base;
    }
}

fn pow10(e: i32) -> f64 {
    match e {
        0 => 1.0,
        1 => 10.0,
        2 => 100.0,
        3 => 1e+03,
        4 => 1e+04,
        5 => 1e+05,
        6 => 1e+06,
        7 => 1e+07,
        8 => 1e+08,
        9 => 1e+09,
        10 => 1e+10,
        11 => 1e+11,
        12 => 1e+12,
        13 => 1e+13,
        14 => 1e+14,
        15 => 1e+15,
        _ if e > 15 => pow_by_squaring(1e+15, 10.0, e - 15),
        _ => pow_by_squaring(1.0, 0.1, -e),
    }
}

/// Computes the binary exponent `exp` such that `value = m * 2^exp` with `0.5 <= m < 1.0`,
/// matching `std::frexp(value, &exp)` for positive finite non-zero `f32`.
#[inline]
fn frexp_exp_positive(value: f32) -> i32 {
    let bits = value.to_bits();
    let raw_exp = ((bits >> 23) & 0xFF) as i32;
    if raw_exp != 0 {
        raw_exp - 126
    } else {
        let mant = bits & 0x007F_FFFF;
        let lz = (mant.leading_zeros() as i32) - 9;
        -126 - lz
    }
}

/// Reference `SkFloatToDecimal` slow path for non-integer or large floats.
fn float_to_decimal_slow(mut value: f32) -> ([u8; MAX_FLOAT_TO_DECIMAL_LEN], usize) {
    let mut output = [0u8; MAX_FLOAT_TO_DECIMAL_LEN];
    let mut out_idx = 0usize;
    let end = MAX_FLOAT_TO_DECIMAL_LEN - 1;

    if value == f32::INFINITY {
        value = f32::MAX;
    }
    if value == f32::NEG_INFINITY {
        value = -f32::MAX;
    }
    if !value.is_finite() || value == 0.0f32 {
        output[0] = b'0';
        output[1] = 0;
        return (output, 1);
    }
    if value < 0.0f32 {
        output[out_idx] = b'-';
        out_idx += 1;
        value = -value;
    }

    let binary_exponent = frexp_exp_positive(value);
    const K_LOG2: f64 = 0.3010299956639812;
    let decimal_exponent = (K_LOG2 * (binary_exponent as f64)).floor() as i32;
    let mut decimal_shift = decimal_exponent - 8;
    let power = pow10(-decimal_shift);
    let mut d = ((value as f64) * power + 0.5) as i32;
    if d > 167_772_159 {
        decimal_shift = decimal_exponent - 7;
        d = ((value as f64) * (power * 0.1) + 0.5) as i32;
    }
    while d % 10 == 0 {
        d /= 10;
        decimal_shift += 1;
    }

    let mut buffer = [0u8; 9];
    let mut buffer_index = 0usize;
    loop {
        buffer[buffer_index] = (d % 10) as u8;
        buffer_index += 1;
        d /= 10;
        if d == 0 {
            break;
        }
    }

    if decimal_shift >= 0 {
        while buffer_index > 0 {
            buffer_index -= 1;
            output[out_idx] = b'0' + buffer[buffer_index];
            out_idx += 1;
        }
        for _ in 0..decimal_shift {
            output[out_idx] = b'0';
            out_idx += 1;
        }
    } else {
        let mut places_before_decimal = (buffer_index as i32) + decimal_shift;
        if places_before_decimal > 0 {
            while places_before_decimal > 0 {
                places_before_decimal -= 1;
                buffer_index -= 1;
                output[out_idx] = b'0' + buffer[buffer_index];
                out_idx += 1;
            }
            output[out_idx] = b'.';
            out_idx += 1;
        } else {
            output[out_idx] = b'.';
            out_idx += 1;
            let mut places_after_decimal = -places_before_decimal;
            while places_after_decimal > 0 {
                places_after_decimal -= 1;
                output[out_idx] = b'0';
                out_idx += 1;
            }
        }
        while buffer_index > 0 {
            buffer_index -= 1;
            output[out_idx] = b'0' + buffer[buffer_index];
            out_idx += 1;
            if out_idx == end {
                break;
            }
        }
    }
    output[out_idx] = 0;
    (output, out_idx)
}

/// Formats `value` into decimal notation without scientific notation, matching
/// Skia's `SkFloatToDecimal` bit-for-bit. Returns `(buffer, len)` with NUL at `buffer[len]`.
#[inline]
pub fn float_to_decimal(value: f32) -> ([u8; MAX_FLOAT_TO_DECIMAL_LEN], usize) {
    if (-16_777_216.0..=16_777_216.0).contains(&value) {
        let iv = value as i32;
        if iv as f32 == value {
            let mut output = [0u8; MAX_FLOAT_TO_DECIMAL_LEN];
            let mut tmp = [0u8; 12];
            let mut n = iv.unsigned_abs();
            let mut pos = tmp.len();
            loop {
                pos -= 1;
                tmp[pos] = b'0' + (n % 10) as u8;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            if iv < 0 {
                pos -= 1;
                tmp[pos] = b'-';
            }
            let digits = &tmp[pos..];
            output[..digits.len()].copy_from_slice(digits);
            output[digits.len()] = 0;
            return (output, digits.len());
        }
    }
    float_to_decimal_slow(value)
}

/// Appends a formatted PDF scalar into any `ByteSink` (fast-pathing exact small integers).
#[inline]
pub fn append_scalar_into<S: ByteSink + ?Sized>(value: f32, out: &mut S) {
    if (-16_777_216.0..=16_777_216.0).contains(&value) {
        let iv = value as i32;
        if iv as f32 == value {
            types::write_int_into(out, iv);
            return;
        }
    }
    let (buf, len) = float_to_decimal_slow(value);
    out.push_slice(&buf[..len]);
}

/// Appends a formatted PDF scalar to `out`.
#[inline]
pub fn append_scalar(value: f32, out: &mut Vec<u8>) {
    append_scalar_into(value, out);
}

// ============================================================================
// Color component formatting (ColorToDecimal / ColorToDecimalF)
// ============================================================================

fn print_permil_as_decimal(mut x: i32, result: &mut [u8], places: usize) -> usize {
    result[0] = b'.';
    for i in (1..=places).rev() {
        result[i] = b'0' + ((x % 10) as u8);
        x /= 10;
    }
    let mut j = places;
    while j > 1 {
        if result[j] != b'0' {
            break;
        }
        j -= 1;
    }
    result[j + 1] = 0;
    j + 1
}

/// Matches `sk_float_round2int` (`sk_float_saturate2int(floor(x + 0.5))`).
#[inline]
fn sk_float_round2int(x: f32) -> i32 {
    const MAX_S32_FITS_IN_FLOAT: f32 = 2_147_483_520.0;
    const MIN_S32_FITS_IN_FLOAT: f32 = -2_147_483_648.0;
    let r = (x + 0.5f32).floor();
    let r = if r < MAX_S32_FITS_IN_FLOAT {
        r
    } else {
        MAX_S32_FITS_IN_FLOAT
    };
    let r = if r > MIN_S32_FITS_IN_FLOAT {
        r
    } else {
        MIN_S32_FITS_IN_FLOAT
    };
    r as i32
}

/// Exact port of `SkPDFUtils::ColorToDecimal`.
pub fn color_to_decimal(value: u8) -> ([u8; 5], usize) {
    let mut result = [0u8; 5];
    if value == 255 || value == 0 {
        result[0] = if value != 0 { b'1' } else { b'0' };
        result[1] = 0;
        return (result, 1);
    }
    // SkFixedRoundToInt((SK_Fixed1 * 1000 / 255) * value)
    // SK_Fixed1 = 65536, SK_FixedHalf = 32768
    let fixed_factor: i32 = (65536 * 1000) / 255;
    let x = ((fixed_factor * (value as i32)) + 32768) >> 16;
    let len = print_permil_as_decimal(x, &mut result, 3);
    (result, len)
}

/// Exact port of `SkPDFUtils::ColorToDecimalF`.
pub fn color_to_decimal_f(value: f32) -> ([u8; FLOAT_COLOR_DECIMAL_COUNT + 2], usize) {
    const FACTOR: i32 = 10_000;
    let mut result = [0u8; FLOAT_COLOR_DECIMAL_COUNT + 2];
    let x = sk_float_round2int(value * (FACTOR as f32));
    if x >= FACTOR || x <= 0 {
        result[0] = if x > 0 { b'1' } else { b'0' };
        result[1] = 0;
        return (result, 1);
    }
    let len = print_permil_as_decimal(x, &mut result, FLOAT_COLOR_DECIMAL_COUNT);
    (result, len)
}

// ============================================================================
// Blend mode names (SkPDFUtils::BlendModeName)
// ============================================================================

/// Maps `SkBlendMode` discriminant to PDF blend mode name (PDF32000 11.3.5).
pub fn blend_mode_name(mode: i32) -> Option<&'static str> {
    match mode {
        3 => Some("Normal"),      // kSrcOver
        11 => Some("Normal"),     // kXor (unsupported)
        12 => Some("Normal"),     // kPlus (unsupported)
        14 => Some("Screen"),     // kScreen
        15 => Some("Overlay"),    // kOverlay
        16 => Some("Darken"),     // kDarken
        17 => Some("Lighten"),    // kLighten
        18 => Some("ColorDodge"), // kColorDodge
        19 => Some("ColorBurn"),  // kColorBurn
        20 => Some("HardLight"),  // kHardLight
        21 => Some("SoftLight"),  // kSoftLight
        22 => Some("Difference"), // kDifference
        23 => Some("Exclusion"),  // kExclusion
        24 => Some("Multiply"),   // kMultiply
        25 => Some("Hue"),        // kHue
        26 => Some("Saturation"), // kSaturation
        27 => Some("Color"),      // kColor
        28 => Some("Luminosity"), // kLuminosity
        _ => None,
    }
}

// ============================================================================
// PDF path / graphics content stream operators
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[inline]
pub fn move_to_into<S: ByteSink + ?Sized>(x: f32, y: f32, out: &mut S) {
    append_scalar_into(x, out);
    out.push_byte(b' ');
    append_scalar_into(y, out);
    out.push_slice(b" m\n");
}

pub fn move_to(x: f32, y: f32, out: &mut Vec<u8>) {
    move_to_into(x, y, out);
}

#[inline]
pub fn append_line_into<S: ByteSink + ?Sized>(x: f32, y: f32, out: &mut S) {
    append_scalar_into(x, out);
    out.push_byte(b' ');
    append_scalar_into(y, out);
    out.push_slice(b" l\n");
}

pub fn append_line(x: f32, y: f32, out: &mut Vec<u8>) {
    append_line_into(x, y, out);
}

pub fn append_cubic_into<S: ByteSink + ?Sized>(
    ctl1_x: f32,
    ctl1_y: f32,
    ctl2_x: f32,
    ctl2_y: f32,
    dst_x: f32,
    dst_y: f32,
    out: &mut S,
) {
    let use_c = ctl2_x != dst_x || ctl2_y != dst_y;
    append_scalar_into(ctl1_x, out);
    out.push_byte(b' ');
    append_scalar_into(ctl1_y, out);
    out.push_byte(b' ');
    if use_c {
        append_scalar_into(ctl2_x, out);
        out.push_byte(b' ');
        append_scalar_into(ctl2_y, out);
        out.push_byte(b' ');
    }
    append_scalar_into(dst_x, out);
    out.push_byte(b' ');
    append_scalar_into(dst_y, out);
    out.push_slice(if use_c { b" c\n" } else { b" y\n" });
}

pub fn append_cubic(
    ctl1_x: f32,
    ctl1_y: f32,
    ctl2_x: f32,
    ctl2_y: f32,
    dst_x: f32,
    dst_y: f32,
    out: &mut Vec<u8>,
) {
    append_cubic_into(ctl1_x, ctl1_y, ctl2_x, ctl2_y, dst_x, dst_y, out);
}

pub fn append_quad_into<S: ByteSink + ?Sized>(p0: Point, p1: Point, p2: Point, out: &mut S) {
    // Matches SkConvertQuadToCubic exactly:
    // scale = (float)(2.0 / 3.0)
    // c1 = s0 + (s1 - s0) * scale
    // c2 = s2 + (s1 - s2) * scale
    let scale: f32 = (2.0_f64 / 3.0_f64) as f32;
    let c1_x = p0.x + (p1.x - p0.x) * scale;
    let c1_y = p0.y + (p1.y - p0.y) * scale;
    let c2_x = p2.x + (p1.x - p2.x) * scale;
    let c2_y = p2.y + (p1.y - p2.y) * scale;
    append_cubic_into(c1_x, c1_y, c2_x, c2_y, p2.x, p2.y, out);
}

pub fn append_quad(p0: Point, p1: Point, p2: Point, out: &mut Vec<u8>) {
    append_quad_into(p0, p1, p2, out);
}

pub fn append_rectangle_into<S: ByteSink + ?Sized>(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    out: &mut S,
) {
    // Matches std::min(rect.fBottom, rect.fTop)
    let b = if bottom < top { bottom } else { top };
    append_scalar_into(left, out);
    out.push_byte(b' ');
    append_scalar_into(b, out);
    out.push_byte(b' ');
    append_scalar_into(right - left, out);
    out.push_byte(b' ');
    append_scalar_into(bottom - top, out);
    out.push_slice(b" re\n");
}

pub fn append_rectangle(left: f32, top: f32, right: f32, bottom: f32, out: &mut Vec<u8>) {
    append_rectangle_into(left, top, right, bottom, out);
}

#[inline]
pub fn close_path_into<S: ByteSink + ?Sized>(out: &mut S) {
    out.push_slice(b"h\n");
}

pub fn close_path(out: &mut Vec<u8>) {
    close_path_into(out);
}

/// `style`: 0 = Fill, 1 = Stroke, 2 = StrokeAndFill (matches `SkPaint::Style`).
/// `fill_type`: 0 = Winding, 1 = EvenOdd, 2 = InverseWinding, 3 = InverseEvenOdd.
#[inline]
pub fn paint_path_into<S: ByteSink + ?Sized>(style: u32, fill_type: u32, out: &mut S) {
    match style {
        0 => out.push_byte(b'f'),
        2 => out.push_byte(b'B'),
        1 => out.push_byte(b'S'),
        _ => {}
    }
    if style != 1 && fill_type == 1 {
        out.push_byte(b'*');
    }
    out.push_byte(b'\n');
}

pub fn paint_path(style: u32, fill_type: u32, out: &mut Vec<u8>) {
    paint_path_into(style, fill_type, out);
}

#[inline]
pub fn apply_graphic_state_into<S: ByteSink + ?Sized>(object_index: i32, out: &mut S) {
    resource_dict::write_resource_name_into(out, ResourceType::ExtGState, object_index);
    out.push_slice(b" gs\n");
}

pub fn apply_graphic_state(object_index: i32, out: &mut Vec<u8>) {
    apply_graphic_state_into(object_index, out);
}

#[inline]
pub fn apply_pattern_into<S: ByteSink + ?Sized>(object_index: i32, out: &mut S) {
    out.push_slice(b"/Pattern CS/Pattern cs");
    resource_dict::write_resource_name_into(out, ResourceType::Pattern, object_index);
    out.push_slice(b" SCN");
    resource_dict::write_resource_name_into(out, ResourceType::Pattern, object_index);
    out.push_slice(b" scn\n");
}

pub fn apply_pattern(object_index: i32, out: &mut Vec<u8>) {
    apply_pattern_into(object_index, out);
}

pub fn append_transform_into<S: ByteSink + ?Sized>(affine: [f32; 6], out: &mut S) {
    for v in affine {
        append_scalar_into(v, out);
        out.push_byte(b' ');
    }
    out.push_slice(b"cm\n");
}

pub fn append_transform(affine: [f32; 6], out: &mut Vec<u8>) {
    append_transform_into(affine, out);
}

// ============================================================================
// ContourBuffer for SkPDFUtils::EmitPath
// ============================================================================

/// Path verb opcode passed to `ContourBuffer` (conics are pre-converted to quads).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PdfPathVerb {
    Move = 0,
    Line = 1,
    Quad = 2,
    Cubic = 3,
    Close = 4,
}

#[derive(Debug, Clone, Copy)]
struct Line {
    orig: Point,
    vec: Point,
}

fn all_points_eq(pts: &[Point]) -> bool {
    if pts.len() <= 1 {
        return true;
    }
    let first = pts[0];
    pts[1..].iter().all(|p| p.x == first.x && p.y == first.y)
}

fn select_line(pts: &[Point]) -> Option<Line> {
    let p0 = pts[0];
    for p in pts[1..].iter().rev() {
        if p.x != p0.x || p.y != p0.y {
            return Some(Line {
                orig: p0,
                vec: Point {
                    x: p.x - p0.x,
                    y: p.y - p0.y,
                },
            });
        }
    }
    None
}

/// Safe Rust port of `ContourBuffer` in `src/pdf/SkPDFUtils.cpp`.
pub struct ContourBuffer {
    discard_empty_area: bool,
    preserve_empty_verbs: bool,
    buffer: Vec<u8>,
    current_line: Option<Line>,
    all_collinear: bool,
    wrote_content: bool,
    output: Vec<u8>,
}

impl ContourBuffer {
    pub fn new(preserve_empty_verbs: bool, discard_empty_area: bool) -> Self {
        Self {
            discard_empty_area,
            preserve_empty_verbs,
            buffer: Vec::new(),
            current_line: None,
            all_collinear: true,
            wrote_content: false,
            output: Vec::new(),
        }
    }

    fn update_state(&mut self, pts: &[Point]) {
        if !self.discard_empty_area || !self.all_collinear {
            return;
        }
        if self.current_line.is_none() {
            self.current_line = select_line(pts);
            if self.current_line.is_none() {
                return;
            }
        }
        let line = self.current_line.unwrap();
        const EPS: f32 = 1.0f32 / ((1u32 << 24) as f32);
        for pt in &pts[1..] {
            let dx = pt.x - line.orig.x;
            let dy = pt.y - line.orig.y;
            let cross = line.vec.x * dy - line.vec.y * dx;
            if !(cross.abs() <= EPS) {
                self.all_collinear = false;
                break;
            }
        }
    }

    pub fn append_move(&mut self, p0: Point) {
        self.flush_contour();
        move_to(p0.x, p0.y, &mut self.buffer);
    }

    pub fn append_line(&mut self, p0: Point, p1: Point) {
        let pts = [p0, p1];
        if !self.preserve_empty_verbs && all_points_eq(&pts) {
            return;
        }
        self.update_state(&pts);
        append_line(p1.x, p1.y, &mut self.buffer);
    }

    pub fn append_quad(&mut self, p0: Point, p1: Point, p2: Point) {
        let pts = [p0, p1, p2];
        if !self.preserve_empty_verbs && all_points_eq(&pts) {
            return;
        }
        self.update_state(&pts);
        append_quad(p0, p1, p2, &mut self.buffer);
    }

    /// Appends a quad already produced from a conic (empty-verb check already passed).
    pub fn append_conic_quad(&mut self, p0: Point, p1: Point, p2: Point) {
        let pts = [p0, p1, p2];
        self.update_state(&pts);
        append_quad(p0, p1, p2, &mut self.buffer);
    }

    pub fn append_cubic(&mut self, p0: Point, p1: Point, p2: Point, p3: Point) {
        let pts = [p0, p1, p2, p3];
        if !self.preserve_empty_verbs && all_points_eq(&pts) {
            return;
        }
        self.update_state(&pts);
        append_cubic(p1.x, p1.y, p2.x, p2.y, p3.x, p3.y, &mut self.buffer);
    }

    pub fn append_close(&mut self) {
        close_path(&mut self.buffer);
        self.flush_contour();
    }

    pub fn flush_contour(&mut self) {
        let discard = self.discard_empty_area && self.all_collinear;
        if !discard && !self.buffer.is_empty() {
            self.output.extend_from_slice(&self.buffer);
            self.wrote_content = true;
        }
        self.buffer.clear();
        self.current_line = None;
        self.all_collinear = true;
    }

    pub fn finish(mut self) -> (Vec<u8>, bool) {
        self.flush_contour();
        (self.output, self.wrote_content)
    }
}

// ============================================================================
// SkKeyedImage / SkBitmapKey helpers (src/pdf/SkKeyedImage.cpp)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub fn intersect(self, other: IRect) -> Option<IRect> {
        let r = IRect {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        if r.left < r.right && r.top < r.bottom {
            Some(r)
        } else {
            None
        }
    }

    pub fn make_offset(self, dx: i32, dy: i32) -> IRect {
        IRect {
            left: self.left.saturating_add(dx),
            top: self.top.saturating_add(dy),
            right: self.right.saturating_add(dx),
            bottom: self.bottom.saturating_add(dy),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BitmapKey {
    pub subset: IRect,
    pub id: u32,
}

/// Computes `SkBitmapKeyFromImage` fields from image / optional backing bitmap metadata.
pub fn bitmap_key_from_image(
    has_image: bool,
    has_bitmap: bool,
    img_bounds: IRect,
    pixel_ref_origin_x: i32,
    pixel_ref_origin_y: i32,
    bitmap_gen_id: u32,
    image_unique_id: u32,
) -> BitmapKey {
    if !has_image {
        return BitmapKey::default();
    }
    if has_bitmap {
        BitmapKey {
            subset: img_bounds.make_offset(pixel_ref_origin_x, pixel_ref_origin_y),
            id: bitmap_gen_id,
        }
    } else {
        BitmapKey {
            subset: img_bounds,
            id: image_unique_id,
        }
    }
}

/// Computes the intersected subset rectangle and resulting `BitmapKey` for `SkKeyedImage::subset`.
pub fn subset_bitmap_key(
    orig_key: BitmapKey,
    img_bounds: IRect,
    subset: IRect,
) -> Option<(IRect, BitmapKey)> {
    let intersected = subset.intersect(img_bounds)?;
    let new_key = BitmapKey {
        subset: intersected.make_offset(orig_key.subset.left, orig_key.subset.top),
        id: orig_key.id,
    };
    Some((intersected, new_key))
}

/// Runs `ContourBuffer` over a flat slice of path verbs & xy coordinates in one shot.
/// Verb codes: `0` = Move (1 pt), `1` = Line (2 pts), `2` = Quad (3 pts),
/// `3` = ConicQuad (3 pts), `4` = Cubic (4 pts), `5` = Close (0 pts).
pub fn emit_path_verbs(
    verbs: &[u8],
    pts: &[f32],
    preserve_empty_verbs: bool,
    discard_empty_area: bool,
) -> (Vec<u8>, bool) {
    let mut cb = ContourBuffer::new(preserve_empty_verbs, discard_empty_area);
    let mut i = 0usize;
    let pt = |idx: usize| Point { x: pts[idx], y: pts[idx + 1] };
    for &v in verbs {
        match v {
            0 if i + 2 <= pts.len() => { cb.append_move(pt(i)); i += 2; }
            1 if i + 4 <= pts.len() => { cb.append_line(pt(i), pt(i + 2)); i += 4; }
            2 if i + 6 <= pts.len() => { cb.append_quad(pt(i), pt(i + 2), pt(i + 4)); i += 6; }
            3 if i + 6 <= pts.len() => { cb.append_conic_quad(pt(i), pt(i + 2), pt(i + 4)); i += 6; }
            4 if i + 8 <= pts.len() => { cb.append_cubic(pt(i), pt(i + 2), pt(i + 4), pt(i + 6)); i += 8; }
            5 => cb.append_close(),
            _ => break,
        }
    }
    cb.finish()
}

/// Stack-first byte buffer used by `emit_path_verbs_streaming` to avoid heap allocations
/// for small and medium contours while bounding peak memory on large paths.
struct SmallPathBuf {
    inline: [u8; 512],
    inline_len: usize,
    heap: Vec<u8>,
    spilled: bool,
}

impl SmallPathBuf {
    #[inline]
    fn new() -> Self {
        Self {
            inline: [0u8; 512],
            inline_len: 0,
            heap: Vec::new(),
            spilled: false,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        if self.spilled {
            self.heap.len()
        } else {
            self.inline_len
        }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    fn as_slice(&self) -> &[u8] {
        if self.spilled {
            &self.heap
        } else {
            &self.inline[..self.inline_len]
        }
    }

    #[inline]
    fn clear(&mut self) {
        if self.spilled {
            self.heap.clear();
        } else {
            self.inline_len = 0;
        }
    }

    #[cold]
    fn spill_with(&mut self, extra: &[u8]) {
        self.heap
            .reserve((self.inline_len + extra.len()).max(4096));
        self.heap.extend_from_slice(&self.inline[..self.inline_len]);
        self.heap.extend_from_slice(extra);
        self.inline_len = 0;
        self.spilled = true;
    }
}

impl ByteSink for SmallPathBuf {
    #[inline]
    fn push_byte(&mut self, b: u8) {
        if !self.spilled {
            if self.inline_len < self.inline.len() {
                self.inline[self.inline_len] = b;
                self.inline_len += 1;
                return;
            }
            self.spill_with(&[b]);
        } else {
            self.heap.push(b);
        }
    }

    #[inline]
    fn push_slice(&mut self, s: &[u8]) {
        if !self.spilled {
            if self.inline_len + s.len() <= self.inline.len() {
                self.inline[self.inline_len..self.inline_len + s.len()].copy_from_slice(s);
                self.inline_len += s.len();
                return;
            }
            self.spill_with(s);
        } else {
            self.heap.extend_from_slice(s);
        }
    }
}

/// Streams `ContourBuffer` over a flat slice of path verbs & xy coordinates, flushing
/// emitted PDF path operators in ~4 KB chunks directly to `on_chunk` without ever
/// materializing the full path content in a single contiguous `Vec<u8>`.
pub fn emit_path_verbs_streaming(
    verbs: &[u8],
    pts: &[f32],
    preserve_empty_verbs: bool,
    discard_empty_area: bool,
    mut on_chunk: impl FnMut(&[u8]),
) -> bool {
    const FLUSH_THRESHOLD: usize = 4096;
    let mut buffer = SmallPathBuf::new();
    let mut current_line: Option<Line> = None;
    let mut all_collinear = true;
    let mut contour_flushed = false;
    let mut wrote_content = false;

    let update_state =
        |pts_slice: &[Point], current_line: &mut Option<Line>, all_collinear: &mut bool| {
            if !discard_empty_area || !*all_collinear {
                return;
            }
            if current_line.is_none() {
                *current_line = select_line(pts_slice);
                if current_line.is_none() {
                    return;
                }
            }
            let line = current_line.unwrap();
            const EPS: f32 = 1.0f32 / ((1u32 << 24) as f32);
            for pt in &pts_slice[1..] {
                let dx = pt.x - line.orig.x;
                let dy = pt.y - line.orig.y;
                let cross = line.vec.x * dy - line.vec.y * dx;
                if !(cross.abs() <= EPS) {
                    *all_collinear = false;
                    break;
                }
            }
        };

    let flush_if_guaranteed = |buffer: &mut SmallPathBuf,
                               all_collinear: bool,
                               contour_flushed: &mut bool,
                               wrote_content: &mut bool,
                               on_chunk: &mut dyn FnMut(&[u8])| {
        if (!discard_empty_area || !all_collinear) && buffer.len() >= FLUSH_THRESHOLD {
            on_chunk(buffer.as_slice());
            buffer.clear();
            *contour_flushed = true;
            *wrote_content = true;
        }
    };

    let flush_contour = |buffer: &mut SmallPathBuf,
                         current_line: &mut Option<Line>,
                         all_collinear: &mut bool,
                         contour_flushed: &mut bool,
                         wrote_content: &mut bool,
                         on_chunk: &mut dyn FnMut(&[u8])| {
        let discard = discard_empty_area && *all_collinear && !*contour_flushed;
        if !discard && !buffer.is_empty() {
            on_chunk(buffer.as_slice());
            *wrote_content = true;
        }
        buffer.clear();
        *current_line = None;
        *all_collinear = true;
        *contour_flushed = false;
    };

    let mut i = 0usize;
    let pt = |idx: usize| Point {
        x: pts[idx],
        y: pts[idx + 1],
    };
    for &v in verbs {
        match v {
            0 if i + 2 <= pts.len() => {
                flush_contour(
                    &mut buffer,
                    &mut current_line,
                    &mut all_collinear,
                    &mut contour_flushed,
                    &mut wrote_content,
                    &mut on_chunk,
                );
                let p0 = pt(i);
                move_to_into(p0.x, p0.y, &mut buffer);
                i += 2;
            }
            1 if i + 4 <= pts.len() => {
                let (p0, p1) = (pt(i), pt(i + 2));
                i += 4;
                let s = [p0, p1];
                if preserve_empty_verbs || !all_points_eq(&s) {
                    update_state(&s, &mut current_line, &mut all_collinear);
                    append_line_into(p1.x, p1.y, &mut buffer);
                    flush_if_guaranteed(
                        &mut buffer,
                        all_collinear,
                        &mut contour_flushed,
                        &mut wrote_content,
                        &mut on_chunk,
                    );
                }
            }
            2 if i + 6 <= pts.len() => {
                let (p0, p1, p2) = (pt(i), pt(i + 2), pt(i + 4));
                i += 6;
                let s = [p0, p1, p2];
                if preserve_empty_verbs || !all_points_eq(&s) {
                    update_state(&s, &mut current_line, &mut all_collinear);
                    append_quad_into(p0, p1, p2, &mut buffer);
                    flush_if_guaranteed(
                        &mut buffer,
                        all_collinear,
                        &mut contour_flushed,
                        &mut wrote_content,
                        &mut on_chunk,
                    );
                }
            }
            3 if i + 6 <= pts.len() => {
                let (p0, p1, p2) = (pt(i), pt(i + 2), pt(i + 4));
                i += 6;
                let s = [p0, p1, p2];
                update_state(&s, &mut current_line, &mut all_collinear);
                append_quad_into(p0, p1, p2, &mut buffer);
                flush_if_guaranteed(
                    &mut buffer,
                    all_collinear,
                    &mut contour_flushed,
                    &mut wrote_content,
                    &mut on_chunk,
                );
            }
            4 if i + 8 <= pts.len() => {
                let (p0, p1, p2, p3) = (pt(i), pt(i + 2), pt(i + 4), pt(i + 6));
                i += 8;
                let s = [p0, p1, p2, p3];
                if preserve_empty_verbs || !all_points_eq(&s) {
                    update_state(&s, &mut current_line, &mut all_collinear);
                    append_cubic_into(p1.x, p1.y, p2.x, p2.y, p3.x, p3.y, &mut buffer);
                    flush_if_guaranteed(
                        &mut buffer,
                        all_collinear,
                        &mut contour_flushed,
                        &mut wrote_content,
                        &mut on_chunk,
                    );
                }
            }
            5 => {
                close_path_into(&mut buffer);
                flush_contour(
                    &mut buffer,
                    &mut current_line,
                    &mut all_collinear,
                    &mut contour_flushed,
                    &mut wrote_content,
                    &mut on_chunk,
                );
            }
            _ => break,
        }
    }
    flush_contour(
        &mut buffer,
        &mut current_line,
        &mut all_collinear,
        &mut contour_flushed,
        &mut wrote_content,
        &mut on_chunk,
    );
    wrote_content
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(v: f32) -> String {
        let (buf, len) = float_to_decimal(v);
        std::str::from_utf8(&buf[..len]).unwrap().to_string()
    }

    #[test]
    fn test_float_to_decimal_special_and_roundtrip() {
        assert_eq!(fmt(0.0), "0");
        assert_eq!(fmt(-0.0), "0");
        assert_eq!(fmt(f32::NAN), "0");
        assert_eq!(fmt(0.5), ".5");
        assert_eq!(fmt(-0.5), "-.5");
        assert_eq!(fmt(1.0), "1");
        assert_eq!(fmt(-1.0), "-1");
        assert_eq!(fmt(42.0), "42");
        assert_eq!(fmt(110999.75), "110999.75");

        let cases = [
            0.0f32,
            -0.0,
            1.0,
            -1.0,
            std::f32::consts::PI,
            0.1,
            f32::MIN_POSITIVE,
            f32::MAX,
            -f32::MIN_POSITIVE,
            -f32::MAX,
            f32::MIN_POSITIVE / 16.0,
            -f32::MIN_POSITIVE / 16.0,
            -f32::MIN_POSITIVE / 8_388_608.0,
            1.0 / 65536.0,
            50_000_000.1,
        ];
        for v in cases {
            let s = fmt(v);
            assert!(s.len() < MAX_FLOAT_TO_DECIMAL_LEN);
            let parsed: f32 = s.parse().expect("valid decimal float");
            assert_eq!(parsed, v, "roundtrip failed for {v}: got {s}");
        }
        // Inf -> FLT_MAX
        assert_eq!(fmt(f32::INFINITY), fmt(f32::MAX));
        assert_eq!(fmt(f32::NEG_INFINITY), fmt(-f32::MAX));
    }

    #[test]
    fn test_float_to_decimal_integer_fast_path_bit_exact() {
        let check = |v: f32| {
            let (b_fast, l_fast) = float_to_decimal(v);
            let (b_slow, l_slow) = float_to_decimal_slow(v);
            assert_eq!(
                &b_fast[..l_fast],
                &b_slow[..l_slow],
                "fast/slow mismatch for {v}"
            );
            assert_eq!(b_fast[l_fast], 0);
            let mut sink_buf = [0u8; MAX_FLOAT_TO_DECIMAL_LEN];
            let mut sink = types::SliceSink::new(&mut sink_buf);
            append_scalar_into(v, &mut sink);
            assert_eq!(sink.as_slice(), &b_slow[..l_slow]);
        };
        for i in -100_000i32..=100_000 {
            check(i as f32);
        }
        for v in [
            -0.0f32,
            0.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            9_999_999.0,
            -9_999_999.0,
            10_000_000.0,
            -10_000_000.0,
            16_777_214.0,
            -16_777_214.0,
            16_777_215.0,
            -16_777_215.0,
            16_777_216.0,
            -16_777_216.0,
            16_777_218.0,
            -16_777_218.0,
            0.5,
            -0.5,
            123.456,
        ] {
            check(v);
        }
    }

    #[test]
    fn test_color_to_decimal_all_256() {
        for i in 0u16..256 {
            let (buf, len) = color_to_decimal(i as u8);
            let s = std::str::from_utf8(&buf[..len]).unwrap();
            let f: f64 = s.parse().unwrap();
            let rt = (0.5 + f * 255.0) as i32;
            assert_eq!(rt, i as i32, "byte {i} formatted as {s}");
        }
        assert_eq!(&color_to_decimal(0).0[..1], b"0");
        assert_eq!(&color_to_decimal(255).0[..1], b"1");
    }

    #[test]
    fn test_color_to_decimal_f() {
        let fmt_cf = |v: f32| {
            let (b, l) = color_to_decimal_f(v);
            std::str::from_utf8(&b[..l]).unwrap().to_string()
        };
        assert_eq!(fmt_cf(0.0), "0");
        assert_eq!(fmt_cf(-0.5), "0");
        assert_eq!(fmt_cf(1.0), "1");
        assert_eq!(fmt_cf(1.5), "1");
        assert_eq!(fmt_cf(0.5), ".5");
        assert_eq!(fmt_cf(0.25), ".25");
        assert_eq!(fmt_cf(0.1234), ".1234");
    }

    #[test]
    fn test_contour_buffer_collinear_discard() {
        let mut cb = ContourBuffer::new(false, true);
        // Collinear contour: M10,10 L20,20 L30,30 -> discarded
        cb.append_move(Point { x: 10.0, y: 10.0 });
        cb.append_line(Point { x: 10.0, y: 10.0 }, Point { x: 20.0, y: 20.0 });
        cb.append_line(Point { x: 20.0, y: 20.0 }, Point { x: 30.0, y: 30.0 });
        // Non-collinear contour: M10,10 L20,20 L20,30 Z -> kept
        cb.append_move(Point { x: 10.0, y: 10.0 });
        cb.append_line(Point { x: 10.0, y: 10.0 }, Point { x: 20.0, y: 20.0 });
        cb.append_line(Point { x: 20.0, y: 20.0 }, Point { x: 20.0, y: 30.0 });
        cb.append_close();
        let (out, wrote) = cb.finish();
        assert!(wrote);
        assert_eq!(out, b"10 10 m\n20 20 l\n20 30 l\nh\n");
    }

    #[test]
    fn test_pdf_operators() {
        let mut out = Vec::new();
        append_rectangle(10.0, 20.0, 110.0, 70.0, &mut out);
        assert_eq!(out, b"10 20 100 50 re\n");

        out.clear();
        apply_graphic_state(5, &mut out);
        assert_eq!(out, b"/G5 gs\n");

        out.clear();
        apply_pattern(3, &mut out);
        assert_eq!(out, b"/Pattern CS/Pattern cs/P3 SCN/P3 scn\n");

        out.clear();
        paint_path(0, 1, &mut out);
        assert_eq!(out, b"f*\n");

        out.clear();
        append_transform([1.0, 0.0, 0.0, 1.0, 10.0, 20.0], &mut out);
        assert_eq!(out, b"1 0 0 1 10 20 cm\n");
    }

    #[test]
    fn test_subset_bitmap_key() {
        let orig = BitmapKey {
            subset: IRect { left: 10, top: 20, right: 110, bottom: 120 },
            id: 42,
        };
        let bounds = IRect { left: 0, top: 0, right: 100, bottom: 100 };
        let sub = IRect { left: 5, top: 10, right: 55, bottom: 60 };
        let (inter, key) = subset_bitmap_key(orig, bounds, sub).unwrap();
        assert_eq!(inter, sub);
        assert_eq!(key.id, 42);
        assert_eq!(key.subset, IRect { left: 15, top: 30, right: 65, bottom: 80 });
    }

    #[test]
    fn test_emit_path_verbs_streaming_bit_exact_parity() {
        let mut verbs = Vec::new();
        let mut pts = Vec::new();

        // Contour 1: purely collinear (should be discarded when discard_empty_area = true)
        verbs.push(0);
        pts.extend_from_slice(&[0.0, 0.0]);
        for k in 1..=20 {
            verbs.push(1);
            let p = (k - 1) as f32;
            let q = k as f32;
            pts.extend_from_slice(&[p, p, q, q]);
        }
        verbs.push(5);

        // Contour 2: large non-collinear contour (> 16 KB output)
        verbs.push(0);
        pts.extend_from_slice(&[0.0, 0.0]);
        for k in 1..=1000 {
            let x0 = (k - 1) as f32;
            let y0 = ((k - 1) % 7) as f32 * 3.5;
            let x1 = k as f32;
            let y1 = (k % 7) as f32 * 3.5;
            verbs.push(1);
            pts.extend_from_slice(&[x0, y0, x1, y1]);
        }
        verbs.push(5);

        for preserve_empty in [false, true] {
            for discard_empty in [false, true] {
                let (expected, exp_wrote) =
                    emit_path_verbs(&verbs, &pts, preserve_empty, discard_empty);
                let mut streamed = Vec::new();
                let mut chunks = 0usize;
                let got_wrote = emit_path_verbs_streaming(
                    &verbs,
                    &pts,
                    preserve_empty,
                    discard_empty,
                    |c| {
                        chunks += 1;
                        streamed.extend_from_slice(c);
                    },
                );
                assert_eq!(got_wrote, exp_wrote);
                assert_eq!(streamed, expected);
                assert!(chunks > 1, "expected multi-chunk streaming flush");
            }
        }
    }
}
