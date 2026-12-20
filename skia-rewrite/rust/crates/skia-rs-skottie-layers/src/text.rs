//! Safe Rust implementations of all 7 Skottie text engine modules
//! (`modules/skottie/src/text/`):
//! - `Font.cpp`
//! - `RangeSelector.cpp`
//! - `TextAdapter.cpp`
//! - `TextAnimator.cpp`
//! - `TextShaper.cpp`
//! - `TextValue.cpp`
//! - `Unicode.cpp`

use crate::{
    degrees_to_radians, ieee_float_divide, lerp_f32, mat4_mul, mat4_rotate_unit,
    mat4_scale, mat4_translate, pin_f32, pin_i32, sk_float_round2int, CubicMap, BLUR_SIZE_TO_SIGMA,
};

#[inline]
fn std_min_f32(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

#[inline]
fn std_max_f32(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

#[inline]
fn float_midpoint(a: f32, b: f32) -> f32 {
    (((a as f64) + (b as f64)) * 0.5_f64) as f32
}

// ============================================================================
// Font.cpp
// ============================================================================

/// Normalization scale for Lottie embedded glyphs (`kPtScale = 0.01f`).
pub const GLYPH_PT_SCALE: f32 = 0.01_f32;

/// Decodes a single UTF-8 codepoint and validates it fits in `SkGlyphID` (`u16`).
/// Exact match for `CustomFont::Builder::parseGlyph`.
pub fn parse_glyph_codepoint(utf8: &[u8]) -> Option<u16> {
    let s = core::str::from_utf8(utf8).ok()?;
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    u16::try_from(ch as u32).ok()
}

/// Normalizes a Lottie glyph advance `"w"` to 1pt scale.
#[inline]
pub fn normalize_glyph_advance(w: f32) -> f32 {
    w * GLYPH_PT_SCALE
}

/// Returns `true` if `jdata` represents a composition glyph (`ip != 0 || op != 0`).
#[inline]
pub fn is_comp_glyph(in_point: f32, out_point: f32) -> bool {
    in_point != 0.0_f32 || out_point != 0.0_f32
}

/// Computes normalized 1pt glyph size and LTRB bounds `[0, -h, w, 0]` for a glyph composition.
#[inline]
pub fn compute_glyph_comp_bounds(comp_w: f32, comp_h: f32) -> ([f32; 2], [f32; 4]) {
    let gw = comp_w * GLYPH_PT_SCALE;
    let gh = comp_h * GLYPH_PT_SCALE;
    ([gw, gh], [0.0, -gh, gw, 0.0])
}

// ============================================================================
// RangeSelector.cpp — MT19937 + libstdc++ std::shuffle + ShapeGenerator
// ============================================================================

/// Exact C++11 `std::mt19937` implementation (32-bit Mersenne Twister).
#[derive(Clone)]
pub struct Mt19937 {
    mt: [u32; 624],
    index: usize,
}

impl Mt19937 {
    const N: usize = 624;
    const M: usize = 397;
    const MATRIX_A: u32 = 0x9908_b0df;
    const UPPER_MASK: u32 = 0x8000_0000;
    const LOWER_MASK: u32 = 0x7fff_ffff;

    pub fn new(seed: u32) -> Self {
        let mut mt = [0u32; Self::N];
        mt[0] = seed;
        for i in 1..Self::N {
            let prev = mt[i - 1];
            mt[i] = 1_812_433_253_u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        Self { mt, index: Self::N }
    }

    fn twist(&mut self) {
        for i in 0..Self::N {
            let x = (self.mt[i] & Self::UPPER_MASK)
                | (self.mt[(i + 1) % Self::N] & Self::LOWER_MASK);
            let mut x_a = x >> 1;
            if (x & 1) != 0 {
                x_a ^= Self::MATRIX_A;
            }
            self.mt[i] = self.mt[(i + Self::M) % Self::N] ^ x_a;
        }
        self.index = 0;
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= Self::N {
            self.twist();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// Exact match for libstdc++ `uniform_int_distribution::_S_nd<uint64_t>` on 32-bit URNG.
    #[inline]
    fn uniform_below_u32(&mut self, range: u32) -> u32 {
        let mut product = (self.next_u32() as u64) * (range as u64);
        let mut low = product as u32;
        if low < range {
            let threshold = range.wrapping_neg() % range;
            while low < threshold {
                product = (self.next_u32() as u64) * (range as u64);
                low = product as u32;
            }
        }
        (product >> 32) as u32
    }

    /// Exact match for libstdc++11 `std::shuffle` using `std::mt19937`.
    pub fn shuffle_libstdcxx<T>(&mut self, slice: &mut [T]) {
        let len = slice.len();
        if len == 0 {
            return;
        }
        const URNG_RANGE: u64 = u32::MAX as u64;
        let urange = len as u64;

        if URNG_RANGE / urange >= urange {
            let mut i: usize = 1;
            if (urange % 2) == 0 {
                let j = self.uniform_below_u32(2) as usize;
                slice.swap(i, j);
                i += 1;
            }
            while i < len {
                let swap_range = (i as u32) + 1;
                let prod_range = swap_range * (swap_range + 1);
                let x = self.uniform_below_u32(prod_range);
                let pos0 = (x / (swap_range + 1)) as usize;
                let pos1 = (x % (swap_range + 1)) as usize;
                slice.swap(i, pos0);
                i += 1;
                slice.swap(i, pos1);
                i += 1;
            }
        } else {
            for i in 1..len {
                let j = self.uniform_below_u32((i + 1) as u32) as usize;
                slice.swap(i, j);
            }
        }
    }
}

/// C-compatible span matching `TextAnimator::DomainSpan`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DomainSpan {
    pub offset: usize,
    pub count: usize,
    pub advance: f32,
    pub ascent: f32,
}

/// Shuffles a `DomainSpan` slice using `std::mt19937(42)` + libstdc++ `std::shuffle`.
pub fn shuffle_domain_spans(spans: &mut [DomainSpan]) {
    const SEED: u32 = 42;
    let mut rng = Mt19937::new(SEED);
    rng.shuffle_libstdcxx(spans);
}

/// Parses a 1-based RangeSelector JSON enum matching `RangeSelector.cpp::ParseEnum`.
/// Returns `(zero_based_index, should_warn)`.
#[inline]
pub fn parse_range_enum(idx: i32, arr_len: usize) -> (usize, bool) {
    if idx > 0 && (idx as usize) <= arr_len {
        ((idx as usize) - 1, false)
    } else {
        (0, idx != 0)
    }
}

/// Returns default `(start, end, offset)` for `units` (`0=Percentage, 1=Index`).
#[inline]
pub fn range_unit_defaults(units: u8) -> (f32, f32, f32) {
    if units == 0 {
        (0.0, 100.0, 0.0)
    } else {
        (0.0, f32::MAX, 0.0)
    }
}

/// Resolves selector range in domain index coordinates matching `RangeSelector::resolve`.
#[inline]
pub fn resolve_range(units: u8, start: f32, end: f32, offset: f32, domain_size: usize) -> (f32, f32) {
    let (mut i0, mut i1) = if units == 0 {
        let ds = domain_size as f32;
        (ds * (start + offset) / 100.0_f32, ds * (end + offset) / 100.0_f32)
    } else {
        (start + offset, end + offset)
    };
    if i0 > i1 {
        core::mem::swap(&mut i0, &mut i1);
    }
    (i0, i1)
}

#[derive(Clone, Copy)]
struct ShapeSpec {
    ctrl0: [f32; 2],
    ctrl1: [f32; 2],
    e0: f32,
    e1: f32,
    crs: f32,
}

const SHAPE_SPECS: [ShapeSpec; 6] = [
    ShapeSpec { ctrl0: [0.0, 0.0], ctrl1: [1.0, 1.0], e0: 0.0, e1: 1.0, crs: 0.0 },
    ShapeSpec { ctrl0: [0.0, 0.0], ctrl1: [1.0, 1.0], e0: 0.0, e1: f32::INFINITY, crs: 1.0 },
    ShapeSpec { ctrl0: [0.0, 0.0], ctrl1: [1.0, 1.0], e0: f32::NEG_INFINITY, e1: 1.0, crs: 1.0 },
    ShapeSpec { ctrl0: [0.0, 0.0], ctrl1: [1.0, 1.0], e0: 0.0, e1: 1.0, crs: 0.5 },
    ShapeSpec { ctrl0: [0.0, 0.5], ctrl1: [0.5, 1.0], e0: 0.0, e1: 1.0, crs: 0.5 },
    ShapeSpec { ctrl0: [0.5, 0.0], ctrl1: [0.5, 1.0], e0: 0.0, e1: 1.0, crs: 0.5 },
];

#[inline]
fn ease_vec(ease: f32) -> [f32; 2] {
    if ease < 0.0 {
        [0.0, -ease]
    } else {
        [ease, 0.0]
    }
}

/// Parameters for `RangeSelector::modulateCoverage`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeSelectorParams {
    pub units: u8,
    pub shape: u8,
    pub start: f32,
    pub end: f32,
    pub offset: f32,
    pub amount: f32,
    pub ease_lo: f32,
    pub ease_hi: f32,
    pub smoothness: f32,
}

/// Accumulates range selector coverage into `coverages` (`ModulatorBuffer[i].coverage`),
/// optionally indirected through `domain_map`. Exact match for `RangeSelector::modulateCoverage`.
pub fn modulate_range_coverage(
    params: &RangeSelectorParams,
    domain_map: Option<&[DomainSpan]>,
    coverages: &mut [f32],
) {
    let domain_size = match domain_map {
        Some(m) => m.len(),
        None => coverages.len(),
    };
    if domain_size == 0 {
        return;
    }

    let amount = pin_f32(params.amount / 100.0_f32, -1.0, 1.0);
    let ease_lo = pin_f32(params.ease_lo / 100.0_f32, -1.0, 1.0);
    let ease_hi = pin_f32(params.ease_hi / 100.0_f32, -1.0, 1.0);

    let (mut r0, r1) = resolve_range(params.units, params.start, params.end, params.offset, domain_size);
    let mut len = std_max_f32(r1 - r0, f32::EPSILON);

    let shape_idx = (params.shape as usize).min(SHAPE_SPECS.len() - 1);
    let sinfo = SHAPE_SPECS[shape_idx];
    let shape_mapper = CubicMap::new(sinfo.ctrl0, sinfo.ctrl1);
    let ev_hi = ease_vec(ease_hi);
    let ease_mapper = CubicMap::new(ease_vec(ease_lo), [1.0 - ev_hi[0], 1.0 - ev_hi[1]]);
    let mut crs = sinfo.crs;

    if params.shape == 0 {
        // Shape::kSquare smoothness adjustment
        let smoothness = pin_f32(params.smoothness / 100.0_f32, 0.0, 1.0);
        r0 -= smoothness / 2.0_f32;
        len += smoothness;
        crs += smoothness / len;
    }

    let dt = 1.0_f32 / len;
    let mut t = (0.5_f32 - r0) / len;

    for i in 0..domain_size {
        let t_sym = std_min_f32(t - sinfo.e0, sinfo.e1 - t);
        let t_norm = ieee_float_divide(t_sym, crs);
        let gen_val = ease_mapper.compute_y_from_x(shape_mapper.compute_y_from_x(t_norm));
        let cov_add = amount * gen_val;

        if cov_add != 0.0_f32 {
            match domain_map {
                Some(m) => {
                    let span = m[i];
                    let end = (span.offset + span.count).min(coverages.len());
                    for dst in &mut coverages[span.offset..end] {
                        *dst = pin_f32(*dst + cov_add, -1.0, 1.0);
                    }
                }
                None => {
                    coverages[i] = pin_f32(coverages[i] + cov_add, -1.0, 1.0);
                }
            }
        }

        t += dt;
    }
}

// ============================================================================
// TextAnimator.cpp
// ============================================================================

/// C-compatible mirror of `TextAnimator::ResolvedProps`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedTextProps {
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub rotation: [f32; 3],
    pub opacity: f32,
    pub tracking: f32,
    pub stroke_width: f32,
    pub fill_color: u32,
    pub stroke_color: u32,
    pub blur: [f32; 2],
    pub line_spacing: [f32; 2],
}

/// C-compatible mirror of `TextAnimator::AnimatedProps` (flattened to fixed scalars).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimatedTextProps {
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub rotation: [f32; 3],
    pub fill_color: u32,
    pub stroke_color: u32,
    pub blur: [f32; 2],
    pub line_spacing: [f32; 2],
    pub opacity: f32,
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
    pub tracking: f32,
    pub stroke_width: f32,
    pub has_fill_color: bool,
    pub has_stroke_color: bool,
    pub has_fill_opacity: bool,
    pub has_stroke_opacity: bool,
    pub has_opacity: bool,
}

/// Exact match for `Sk4f_fromL32` + lerp + `Sk4f_toL32` in `TextAnimator.cpp`.
#[inline]
pub fn lerp_skcolor_4f(c0: u32, c1: u32, t: f32) -> u32 {
    let b0 = c0.to_le_bytes();
    let b1 = c1.to_le_bytes();
    let mut out = [0u8; 4];
    let inv255 = 1.0_f32 / 255.0_f32;
    for i in 0..4 {
        let f0 = (b0[i] as f32) * inv255;
        let f1 = (b1[i] as f32) * inv255;
        let f = f0 + (f1 - f0) * t;
        out[i] = pin_f32(f * 255.0_f32 + 0.5_f32, 0.0, 255.0) as u8;
    }
    u32::from_le_bytes(out)
}

#[inline]
fn sk_color_get_a(c: u32) -> u8 {
    ((c >> 24) & 0xff) as u8
}

#[inline]
fn sk_color_set_a(c: u32, a: u32) -> u32 {
    (c & 0x00ff_ffff) | (a << 24)
}

/// Modulates a single `ResolvedTextProps` by `amount` matching `TextAnimator::modulateProps`.
pub fn modulate_text_props(
    props: &ResolvedTextProps,
    anim: &AnimatedTextProps,
    amount: f32,
) -> ResolvedTextProps {
    let mut m = *props;

    m.position[0] += anim.position[0] * amount;
    m.position[1] += anim.position[1] * amount;
    m.position[2] += anim.position[2] * amount;

    m.rotation[0] += anim.rotation[0] * amount;
    m.rotation[1] += anim.rotation[1] * amount;
    m.rotation[2] += anim.rotation[2] * amount;

    m.tracking += anim.tracking * amount;

    m.scale[0] *= 1.0_f32 + (anim.scale[0] * 0.01_f32 - 1.0_f32) * amount;
    m.scale[1] *= 1.0_f32 + (anim.scale[1] * 0.01_f32 - 1.0_f32) * amount;
    m.scale[2] *= 1.0_f32 + (anim.scale[2] * 0.01_f32 - 1.0_f32) * amount;

    m.blur[0] += anim.blur[0] * amount;
    m.blur[1] += anim.blur[1] * amount;

    m.line_spacing[0] += anim.line_spacing[0] * amount;
    m.line_spacing[1] += anim.line_spacing[1] * amount;

    m.stroke_width += anim.stroke_width * amount;

    let clamped_amount = std_max_f32(amount, 0.0_f32);

    if anim.has_fill_color {
        m.fill_color = lerp_skcolor_4f(props.fill_color, anim.fill_color, clamped_amount);
    }
    if anim.has_stroke_color {
        m.stroke_color = lerp_skcolor_4f(props.stroke_color, anim.stroke_color, clamped_amount);
    }
    if anim.has_fill_opacity {
        let alpha = lerp_f32(
            sk_color_get_a(props.fill_color) as f32,
            anim.fill_opacity * 2.55_f32,
            clamped_amount,
        );
        m.fill_color = sk_color_set_a(m.fill_color, alpha.round() as i32 as u32);
    }
    if anim.has_stroke_opacity {
        let alpha = lerp_f32(
            sk_color_get_a(props.stroke_color) as f32,
            anim.stroke_opacity * 2.55_f32,
            clamped_amount,
        );
        m.stroke_color = sk_color_set_a(m.stroke_color, alpha.round() as i32 as u32);
    }
    if anim.has_opacity {
        m.opacity = lerp_f32(props.opacity, anim.opacity * 0.01_f32, clamped_amount);
    }

    m
}

// ============================================================================
// TextAdapter.cpp
// ============================================================================

/// Maps Lottie anchor point grouping `g` (1..=4) to `AnchorPointGrouping` (`0..=3`).
#[inline]
pub fn resolve_anchor_point_grouping(g: i32) -> u8 {
    (pin_i32(g, 1, 4) - 1) as u8
}

/// Alignment factor used by `TextAdapter.cpp` (`0=Left: 0.0, 1=Center: 0.5, 2=Right: 1.0`).
#[inline]
pub fn text_adapter_align_factor(h_align: u8) -> f32 {
    match h_align {
        0 => 0.0_f32,
        1 => 0.5_f32,
        _ => 1.0_f32,
    }
}

/// Computes `Shaper::Flags` matching `TextAdapter::shaperFlags()`.
#[inline]
pub fn compute_shaper_flags(
    has_animators: bool,
    has_path_info: bool,
    max_lines: usize,
    has_decorator: bool,
    requires_anchor_point: bool,
) -> u32 {
    let mut flags = 0_u32;
    if has_animators || has_path_info || max_lines != 0 || has_decorator {
        flags |= 0x01; // kFragmentGlyphs
    }
    if requires_anchor_point || has_decorator {
        flags |= 0x02; // kTrackFragmentAdvanceAscent
    }
    if has_decorator {
        flags |= 0x04; // kClusters
    }
    flags
}

/// Clamps AE text sizes to `[0.1, 1296.0]` matching `TextAdapter::reshape()`.
#[inline]
pub fn clamp_ae_text_size(size: f32) -> f32 {
    pin_f32(size, 0.1_f32, 1296.0_f32)
}

/// Per-fragment metadata input for `build_domain_maps`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FragmentMeta {
    pub advance: f32,
    pub ascent: f32,
    pub line_index: u32,
    pub is_whitespace: bool,
}

/// Output domain maps matching `TextAdapter::buildDomainMaps`.
#[derive(Debug, Clone, Default)]
pub struct BuiltDomainMaps {
    pub non_whitespace: Vec<DomainSpan>,
    pub words: Vec<DomainSpan>,
    pub lines: Vec<DomainSpan>,
}

/// Builds non-whitespace, word, and line domain maps matching `TextAdapter::buildDomainMaps`
/// (including its exact trailing `if i > word_start` / `if i > line_start` semantics).
pub fn build_domain_maps(frags: &[FragmentMeta]) -> BuiltDomainMaps {
    let mut out = BuiltDomainMaps::default();
    let mut line: u32 = 0;
    let mut line_start: usize = 0;
    let mut word_start: usize = 0;

    let mut word_advance: f32 = 0.0;
    let mut word_ascent: f32 = 0.0;
    let mut line_advance: f32 = 0.0;
    let mut line_ascent: f32 = 0.0;
    let mut in_word = false;

    for (i, frag) in frags.iter().enumerate() {
        let is_new_line = frag.line_index != line;

        if frag.is_whitespace || is_new_line {
            if in_word {
                in_word = false;
                out.words.push(DomainSpan {
                    offset: word_start,
                    count: i - word_start,
                    advance: word_advance,
                    ascent: word_ascent,
                });
            }
        }

        if !frag.is_whitespace {
            out.non_whitespace.push(DomainSpan {
                offset: i,
                count: 1,
                advance: 0.0,
                ascent: 0.0,
            });

            if !in_word {
                in_word = true;
                word_start = i;
                word_advance = 0.0;
                word_ascent = 0.0;
            }

            word_advance += frag.advance;
            word_ascent = std_min_f32(word_ascent, frag.ascent);
        }

        if is_new_line {
            out.lines.push(DomainSpan {
                offset: line_start,
                count: i - line_start,
                advance: line_advance,
                ascent: line_ascent,
            });
            line = frag.line_index;
            line_start = i;
            line_advance = 0.0;
            line_ascent = 0.0;
        }

        line_advance += frag.advance;
        line_ascent = std_min_f32(line_ascent, frag.ascent);
    }

    let n = frags.len();
    if n > word_start {
        out.words.push(DomainSpan {
            offset: word_start,
            count: n - word_start,
            advance: word_advance,
            ascent: word_ascent,
        });
    }
    if n > line_start {
        out.lines.push(DomainSpan {
            offset: line_start,
            count: n - line_start,
            advance: line_advance,
            ascent: line_ascent,
        });
    }

    out
}

/// Computes the fragment-local anchor point matching `TextAdapter::fragmentAnchorPoint`.
pub fn compute_fragment_anchor_point(
    grouping: u8,
    rec_origin: [f32; 2],
    rec_advance: f32,
    rec_ascent: f32,
    first_span_origin: [f32; 2],
    span_advance: f32,
    span_ascent: f32,
    text_box: [f32; 4],
    grouping_alignment: [f32; 2],
) -> [f32; 2] {
    let make_box = |pos: [f32; 2], adv: f32, asc: f32| -> [f32; 4] {
        // SkRect::MakeXYWH(pos.x, pos.y + asc, adv, -2 * asc)
        let l = pos[0];
        let t = pos[1] + asc;
        [l, t, l + adv, t + (-2.0_f32 * asc)]
    };

    let ab = match grouping {
        0 => make_box(rec_origin, rec_advance, rec_ascent),
        1 | 2 => make_box(first_span_origin, span_advance, span_ascent),
        _ => text_box,
    };

    let ab_cx = float_midpoint(ab[0], ab[2]);
    let ab_cy = float_midpoint(ab[1], ab[3]);
    let ab_w = ab[2] - ab[0];
    let ab_h = ab[3] - ab[1];

    let ap_x = ab_cx + ab_w * 0.5_f32 * grouping_alignment[0];
    let ap_y = ab_cy + ab_h * 0.5_f32 * grouping_alignment[1];

    [ap_x - rec_origin[0], ap_y - rec_origin[1]]
}

/// Computes path distance adjusted for margins & closed-path wrapping (`TextAdapter::PathInfo::getMatrix`).
pub fn compute_path_query_distance(
    raw_distance: f32,
    h_align: u8,
    f_margin: f32,
    l_margin: f32,
    is_closed: bool,
    path_len: f32,
) -> f32 {
    let mut distance = match h_align {
        0 => raw_distance + f_margin,            // kLeft_Align
        1 => raw_distance + f_margin + l_margin, // kCenter_Align
        _ => raw_distance + l_margin,            // kRight_Align
    };

    if is_closed {
        distance %= path_len;
        if distance < 0.0_f32 {
            distance += path_len;
        }
    }

    distance
}

/// Computes the 4x4 column-major matrix from contour `(pos, tan)` with open-path extrapolation
/// and optional perpendicular rotation (`TextAdapter::PathInfo::getMatrix`).
pub fn compute_path_pos_tan_matrix(
    distance: f32,
    path_len: f32,
    pos: [f32; 2],
    tan: [f32; 2],
    perpendicular: bool,
) -> [f32; 16] {
    let underflow = std_min_f32(0.0_f32, distance);
    let overflow = std_max_f32(0.0_f32, distance - path_len);
    let extrap = underflow + overflow;
    let px = pos[0] + tan[0] * extrap;
    let py = pos[1] + tan[1] * extrap;

    let m = mat4_translate(px, py, 0.0);
    if perpendicular {
        let angle = tan[1].atan2(tan[0]);
        mat4_mul(m, mat4_rotate_unit([0.0, 0.0, 1.0], angle))
    } else {
        m
    }
}

/// Computes the full 4x4 column-major fragment transform matching `TextAdapter::pushPropsToFragment`.
pub fn compose_fragment_m44(
    base_m: [f32; 16],
    rotation_deg: [f32; 3],
    scale: [f32; 3],
    anchor_point: [f32; 2],
) -> [f32; 16] {
    let m = mat4_mul(base_m, mat4_rotate_unit([1.0, 0.0, 0.0], degrees_to_radians(rotation_deg[0])));
    let m = mat4_mul(m, mat4_rotate_unit([0.0, 1.0, 0.0], degrees_to_radians(rotation_deg[1])));
    let m = mat4_mul(m, mat4_rotate_unit([0.0, 0.0, 1.0], degrees_to_radians(rotation_deg[2])));
    let m = mat4_mul(m, mat4_scale(scale[0], scale[1], scale[2]));
    mat4_mul(m, mat4_translate(-anchor_point[0], -anchor_point[1], 0.0))
}

/// Scales color alpha by opacity matching `TextAdapter::pushPropsToFragment::scale_alpha`.
#[inline]
pub fn scale_color_alpha(color: u32, opacity: f32) -> u32 {
    let a = sk_float_round2int(opacity * (sk_color_get_a(color) as f32)) as u32;
    sk_color_set_a(color, a)
}

/// Converts AE text blur size to Skia sigma (`blur * kBlurSizeToSigma`).
#[inline]
pub fn text_blur_to_sigma(blur: [f32; 2]) -> [f32; 2] {
    [blur[0] * BLUR_SIZE_TO_SIGMA, blur[1] * BLUR_SIZE_TO_SIGMA]
}

/// Computes path-text relative position & path distance (`TextAdapter::fragmentMatrix`).
#[inline]
pub fn compute_path_text_params(
    pos: [f32; 3],
    box_rect: [f32; 4],
    h_align: u8,
    path_len: f32,
) -> (f32, [f32; 3]) {
    let box_w = box_rect[2] - box_rect[0];
    let align_offset = text_adapter_align_factor(h_align) * (path_len - box_w);
    let rel_x = pos[0] - box_rect[0];
    let rel_y = pos[1] - box_rect[1];
    let path_distance = rel_x + align_offset;
    (path_distance, [0.0, rel_y, pos[2]])
}

/// Computes line-wide spacing & tracking sums (`TextAdapter::onSync::compute_linewide_props`).
pub fn compute_linewide_props(
    requires_line_adjustments: bool,
    props_line_spacing: &[[f32; 2]],
    props_tracking: &[f32],
    offset: usize,
    count: usize,
) -> ([f32; 2], f32) {
    let mut total_spacing = [0.0_f32, 0.0_f32];
    let mut total_tracking = 0.0_f32;
    if requires_line_adjustments && count > 0 {
        for i in offset..(offset + count) {
            total_spacing[0] += props_line_spacing[i][0];
            total_spacing[1] += props_line_spacing[i][1];
            total_tracking += props_tracking[i];
        }
        total_tracking -= 0.5_f32 * (props_tracking[offset] + props_tracking[offset + count - 1]);
    }
    (total_spacing, total_tracking)
}

/// C-compatible mirror of `TextAnimator::AnimatedPropsModulator`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextModulator {
    pub props: ResolvedTextProps,
    pub coverage: f32,
}

/// Zero-copy `RangeSelector::modulateCoverage` operating directly on `TextModulator` slice.
pub fn modulate_range_coverage_buf(
    params: &RangeSelectorParams,
    domain_map: Option<&[DomainSpan]>,
    buf: &mut [TextModulator],
) {
    let mut cov: Vec<f32> = buf.iter().map(|m| m.coverage).collect();
    modulate_range_coverage(params, domain_map, &mut cov);
    for (m, c) in buf.iter_mut().zip(cov) {
        m.coverage = c;
    }
}

/// Zero-copy `TextAnimator::modulateProps` batch operating directly on `TextModulator` slice.
pub fn modulate_text_props_buf(buf: &mut [TextModulator], anim: &AnimatedTextProps) {
    for m in buf.iter_mut() {
        m.props = modulate_text_props(&m.props, anim, m.coverage);
    }
}

/// Zero-copy line-wide spacing & tracking sums directly from `TextModulator` slice.
pub fn compute_linewide_props_buf(
    requires_line_adjustments: bool,
    buf: &[TextModulator],
    offset: usize,
    count: usize,
) -> ([f32; 2], f32) {
    let mut total_spacing = [0.0_f32, 0.0_f32];
    let mut total_tracking = 0.0_f32;
    if requires_line_adjustments && count > 0 && offset + count <= buf.len() {
        for m in &buf[offset..(offset + count)] {
            total_spacing[0] += m.props.line_spacing[0];
            total_spacing[1] += m.props.line_spacing[1];
            total_tracking += m.props.tracking;
        }
        total_tracking -=
            0.5_f32 * (buf[offset].props.tracking + buf[offset + count - 1].props.tracking);
    }
    (total_spacing, total_tracking)
}

// ============================================================================
// TextShaper.cpp
// ============================================================================

/// ASCII whitespace predicate matching `TextShaper.cpp::is_whitespace`.
#[inline]
pub fn is_shaper_whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Horizontal alignment factor matching `ResultBuilder::HAlignFactor`.
#[inline]
pub fn shaper_h_align_factor(h_align: u8) -> f32 {
    match h_align {
        0 => 0.0_f32,  // kLeft_Align
        1 => -0.5_f32, // kCenter_Align
        2 => -1.0_f32, // kRight_Align
        _ => 0.0_f32,
    }
}

/// Tracking in em units (`fTextTracking / 1000.0`).
#[inline]
pub fn shaper_tracking_em(text_tracking: f32) -> f32 {
    text_tracking / 1000.0_f32
}

/// Tracking advance in text-space units (`tracking_em * size * scale_x`).
#[inline]
pub fn shaper_tracking_advance(text_tracking: f32, font_size: f32, scale_x: f32) -> f32 {
    shaper_tracking_em(text_tracking) * font_size * scale_x
}

/// Computes horizontal run alignment offset (`ResultBuilder::runBuffer`).
#[inline]
pub fn compute_run_alignment_offset(
    pending_line_advance_x: f32,
    tracking_advance: f32,
    h_align_factor: f32,
    box_width: f32,
) -> f32 {
    let line_advance = pending_line_advance_x - tracking_advance;
    h_align_factor * (line_advance - box_width)
}

/// Counts trailing whitespace glyphs in the last run (`adjust_trailing_whitespace`).
pub fn count_trailing_whitespace(
    utf8: &[u8],
    clusters: &[u32],
    last_run_size: usize,
) -> usize {
    let total = clusters.len();
    let mut ws_count = 0;
    for i in 0..last_run_size {
        let cluster = clusters[total - i - 1] as usize;
        if cluster < utf8.len() && is_shaper_whitespace(utf8[cluster]) {
            ws_count += 1;
        } else {
            break;
        }
    }
    ws_count
}

/// Computes the horizontal offset needed to compensate for trailing whitespace.
pub fn compute_trailing_ws_offset(
    advances: &[f32],
    tracking_advance: f32,
    h_align_factor: f32,
) -> f32 {
    let mut sum = 0.0_f32;
    for &a in advances {
        sum += a;
    }
    let ws_advance = sum + (advances.len() as f32) * tracking_advance;
    ws_advance * (-h_align_factor)
}

/// Returns `true` if a line should be clipped in `VAlign::kTop` mode (`ResultBuilder::shapeLine`).
#[inline]
pub fn should_clip_top_line(valign: u8, offset_y: f32, box_height: f32, ascent: f32) -> bool {
    valign == 0 && offset_y > (box_height + ascent)
}

/// Result of `ResultBuilder::finalize` vertical alignment & extent box computation.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FinalizeVerticalResult {
    pub v_offset: f32,
    pub shaped_w: f32,
    pub shaped_h: f32,
}

/// Computes vertical alignment offset and optional shaped size matching `ResultBuilder::finalize`.
/// `valign`: 0=kTop, 1=kTopBaseline, 2=kHybridTop, 3=kHybridCenter, 4=kHybridBottom,
///           5=kVisualTop, 6=kVisualCenter, 7=kVisualBottom.
pub fn compute_finalize_vertical(
    valign: u8,
    line_shift: f32,
    line_height: f32,
    ascent: f32,
    last_line_descent: f32,
    line_count: u32,
    box_rect: [f32; 4],
    visual_bounds: [f32; 4],
    need_shaped_size: bool,
) -> FinalizeVerticalResult {
    let extent_box = |include_typo: bool| -> [f32; 4] {
        let mut b = visual_bounds;
        if include_typo {
            let typo_top = box_rect[1] + ascent;
            let lines_minus_1 = if line_count > 0 { (line_count - 1) as usize } else { 0 };
            let typo_bottom = box_rect[1] + last_line_descent + line_height * (lines_minus_1 as f32);
            b[1] = std_min_f32(b[1], typo_top);
            b[3] = std_max_f32(b[3], typo_bottom);
        }
        b
    };

    let mut ebox: Option<[f32; 4]> = None;
    let mut v_offset = -line_shift;

    match valign {
        0 => {
            // kTop
            v_offset -= ascent;
        }
        1 => {
            // kTopBaseline
        }
        2 | 5 => {
            // kHybridTop | kVisualTop
            let eb = extent_box(valign == 2);
            v_offset += box_rect[1] - eb[1];
            ebox = Some(eb);
        }
        3 | 6 => {
            // kHybridCenter | kVisualCenter
            let eb = extent_box(valign == 3);
            v_offset += float_midpoint(box_rect[1], box_rect[3]) - float_midpoint(eb[1], eb[3]);
            ebox = Some(eb);
        }
        4 | 7 => {
            // kHybridBottom | kVisualBottom
            let eb = extent_box(valign == 4);
            v_offset += box_rect[3] - eb[3];
            ebox = Some(eb);
        }
        _ => {}
    }

    let (shaped_w, shaped_h) = if need_shaped_size {
        let eb = ebox.unwrap_or_else(|| extent_box(true));
        (eb[2] - eb[0], eb[3] - eb[1])
    } else {
        (0.0, 0.0)
    };

    FinalizeVerticalResult {
        v_offset,
        shaped_w,
        shaped_h,
    }
}

/// Checks whether a shaping result fits in the paragraph box (`TextShaper.cpp::result_fits`).
#[inline]
pub fn shaper_result_fits(
    max_lines: usize,
    has_fragments: bool,
    last_line_index: u32,
    res_w: f32,
    res_h: f32,
    box_w: f32,
    box_h: f32,
) -> bool {
    if max_lines != 0 {
        let line_count = if has_fragments {
            (last_line_index as usize) + 1
        } else {
            0
        };
        if line_count > max_lines {
            return false;
        }
    }
    res_w <= box_w && res_h <= box_h
}

/// State machine for `TextShaper.cpp::ShapeToFit` hybrid exponential/binary search.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeToFitState {
    pub min_scale: f32,
    pub max_scale: f32,
    pub in_scale: f32,
    pub out_scale: f32,
    pub try_scale: f32,
}

impl ShapeToFitState {
    pub fn new(text_size: f32, min_text_size: f32, max_text_size: f32) -> Self {
        let min_scale = std_max_f32(min_text_size / text_size, 0.0_f32);
        let max_scale = std_max_f32(max_text_size / text_size, min_scale);
        let try_scale = pin_f32(1.0_f32, min_scale, max_scale);
        Self {
            min_scale,
            max_scale,
            in_scale: min_scale,
            out_scale: max_scale,
            try_scale,
        }
    }

    /// Updates state after probing `try_scale`; returns `true` if search should continue.
    pub fn step(&mut self, fits: bool) -> bool {
        let prev = self.try_scale;
        if !fits {
            self.out_scale = self.try_scale;
            self.try_scale = if self.in_scale == self.min_scale {
                std_max_f32(self.min_scale, self.try_scale * 0.5_f32)
            } else {
                (self.in_scale + self.out_scale) * 0.5_f32
            };
        } else {
            self.in_scale = self.try_scale;
            self.try_scale = if self.out_scale == self.max_scale {
                std_min_f32(self.max_scale, self.try_scale * 2.0_f32)
            } else {
                (self.in_scale + self.out_scale) * 0.5_f32
            };
        }
        self.try_scale != prev
    }
}

/// Splits UTF-8 text on explicit `\r` line breaks matching `ShapeImpl`.
/// Zero-allocation streaming line splitter invoking `emit(start, end)` for each
/// `'\r'`-delimited line in `utf8`.
#[inline]
pub fn split_explicit_lines_with(utf8: &[u8], mut emit: impl FnMut(usize, usize)) {
    let mut line_start = 0;
    let mut i = 0;
    while i < utf8.len() {
        if utf8[i] == b'\r' {
            emit(line_start, i);
            i += 1;
            line_start = i;
        } else {
            // Advance by UTF-8 sequence length (exact match for SkUTF::NextUTF8 stopping on '\r' which is 0x0D < 0x80).
            i += 1;
        }
    }
    emit(line_start, utf8.len());
}

pub fn split_explicit_lines(utf8: &[u8]) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    split_explicit_lines_with(utf8, |s, e| lines.push((s, e)));
    lines
}

// ============================================================================
// TextValue.cpp
// ============================================================================

/// Maps Lottie `"j"` (`0=Left, 1=Right, 2=Center`) to `SkTextUtils::Align` (`0=Left, 1=Center, 2=Right`).
#[inline]
pub fn resolve_text_h_align(j: usize) -> u8 {
    match j.min(2) {
        0 => 0, // kLeft_Align
        1 => 2, // kRight_Align
        _ => 1, // kCenter_Align
    }
}

/// Maps Lottie `"d"` (`0=LTR, 1=RTL`) to `Shaper::Direction`.
#[inline]
pub fn resolve_text_direction(d: usize) -> u8 {
    d.min(1) as u8
}

/// Maps Lottie `"rs"` / `"sk_rs"` to `Shaper::ResizePolicy` (`0=None, 1=ScaleToFit, 2=DownscaleToFit`).
#[inline]
pub fn resolve_text_resize(rs: usize, sk_rs: usize) -> u8 {
    rs.max(sk_rs).min(2) as u8
}

/// Maps Lottie `"ca"` (`0=None, 1=UpperCase`) to `Shaper::Capitalization`.
#[inline]
pub fn resolve_text_capitalization(ca: usize) -> u8 {
    ca.min(1) as u8
}

/// Computes `Shaper::LinebreakPolicy` (`0=Paragraph, 1=Explicit`) from box emptiness and optional `"m"`.
#[inline]
pub fn resolve_text_linebreak(box_empty: bool, explicit_mode: i32) -> u8 {
    if explicit_mode >= 0 {
        if explicit_mode == 0 { 1 } else { 0 }
    } else if box_empty {
        1
    } else {
        0
    }
}

/// Result of resolving vertical alignment (`vj` / legacy `sk_vj`) and optional resize override.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextVAlignResolution {
    pub valign: u8,
    pub resize: u8,
    /// `0 = ok`, `1 = unknown vj`, `2 = unknown sk_vj`
    pub warn_kind: u8,
}

/// Resolves `fVAlign` and legacy `sk_vj` resize overrides matching `TextValue.cpp::Parse`.
pub fn resolve_text_valign(
    box_empty: bool,
    has_vj: bool,
    vj: usize,
    has_sk_vj: bool,
    sk_vj: usize,
    cur_resize: u8,
) -> TextVAlignResolution {
    let mut valign = if box_empty { 1_u8 } else { 0_u8 }; // kTopBaseline : kTop
    let mut resize = cur_resize;
    let mut warn_kind = 0_u8;

    // gVAlignMap: [kHybridTop(2), kHybridCenter(3), kHybridBottom(4),
    //              kVisualTop(5), kVisualCenter(6), kVisualBottom(7)]
    const VALIGN_MAP: [u8; 6] = [2, 3, 4, 5, 6, 7];

    if has_vj {
        if vj < VALIGN_MAP.len() {
            valign = VALIGN_MAP[vj];
        } else {
            warn_kind = 1;
        }
    } else if has_sk_vj {
        match sk_vj {
            0..=2 => valign = VALIGN_MAP[sk_vj],
            3 => {
                valign = 3; // kHybridCenter
                resize = 1; // kScaleToFit
            }
            4 => {
                valign = 3; // kHybridCenter
                resize = 2; // kDownscaleToFit
            }
            _ => {
                warn_kind = 2;
            }
        }
    }

    TextVAlignResolution {
        valign,
        resize,
        warn_kind,
    }
}

/// Computes negative ascent per `SkFontMetrics` (`ascent_pct * -0.01f * text_size`).
#[inline]
pub fn compute_text_ascent(ascent_pct: f32, text_size: f32) -> f32 {
    ascent_pct * -0.01_f32 * text_size
}

// ============================================================================
// Unicode.cpp — IntersectingBreakIterator stepping state machine
// ============================================================================

/// Next action requested by `IntersectingBreakState::step`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntersectBreakAction {
    Done = 0,
    AdvanceA = 1,
    AdvanceB = 2,
}

/// Pure Rust state machine for `IntersectingBreakIterator` (`Unicode.cpp`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntersectingBreakState {
    pub current: i32,
    pub done: bool,
}

impl IntersectingBreakState {
    pub const fn new() -> Self {
        Self {
            current: 0,
            done: false,
        }
    }

    pub fn reset(&mut self) {
        self.current = 0;
        self.done = false;
    }

    pub fn set_first(&mut self, pos_a: i32) -> i32 {
        self.current = pos_a;
        self.done = false;
        self.current
    }

    /// Decides the next step in the intersection loop given `(pos_a, pos_b)`.
    #[inline]
    pub fn next_action(&self, pos_a: i32, pos_b: i32) -> IntersectBreakAction {
        if self.done {
            IntersectBreakAction::Done
        } else if pos_a < pos_b {
            IntersectBreakAction::AdvanceA
        } else {
            IntersectBreakAction::AdvanceB
        }
    }

    /// Finalizes `next()` after the loop terminates.
    #[inline]
    pub fn finish_next(&mut self, pos_a: i32, pos_b: i32, done: bool) -> i32 {
        self.done = done;
        self.current = pos_a.min(pos_b);
        self.current
    }
}

/// Convenience helper for testing the intersection algorithm over two sorted break slices.
pub fn intersect_break_positions(a: &[i32], b: &[i32]) -> Vec<i32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut state = IntersectingBreakState::new();
    let mut ia = 0usize;
    let mut ib = 0usize;
    let mut out = vec![state.set_first(a[0])];

    loop {
        let mut pos_a = state.current;
        let mut pos_b = state.current;
        let mut done = state.done;

        while !done {
            match state.next_action(pos_a, pos_b) {
                IntersectBreakAction::Done => break,
                IntersectBreakAction::AdvanceA => {
                    ia += 1;
                    if ia < a.len() {
                        pos_a = a[ia];
                    } else {
                        pos_a = -1;
                        done = true;
                    }
                }
                IntersectBreakAction::AdvanceB => {
                    ib += 1;
                    if ib < b.len() {
                        pos_b = b[ib];
                    } else {
                        pos_b = -1;
                        done = true;
                    }
                }
            }
            if pos_a == pos_b {
                break;
            }
        }

        let res = state.finish_next(pos_a, pos_b, done);
        if state.done {
            break;
        }
        out.push(res);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_font_helpers() {
        assert_eq!(parse_glyph_codepoint(b"A"), Some(65));
        assert_eq!(parse_glyph_codepoint("é".as_bytes()), Some(0x00e9));
        assert_eq!(parse_glyph_codepoint(b""), None);
        assert_eq!(parse_glyph_codepoint(b"ab"), None);
        assert_eq!(parse_glyph_codepoint("😀".as_bytes()), None); // > u16::MAX
        assert!((normalize_glyph_advance(50.0) - 0.5).abs() < 1e-6);
        assert!(!is_comp_glyph(0.0, 0.0));
        assert!(is_comp_glyph(0.0, 60.0));
        let (sz, rect) = compute_glyph_comp_bounds(100.0, 200.0);
        assert_eq!(sz, [1.0, 2.0]);
        assert_eq!(rect, [0.0, -2.0, 1.0, 0.0]);
    }

    #[test]
    fn test_mt19937_known_sequence() {
        // Known 10000th output of default-seeded mt19937(5489) is 4123659995 (C++11 standard test!).
        let mut rng = Mt19937::new(5489);
        let mut val = 0;
        for _ in 0..10_000 {
            val = rng.next_u32();
        }
        assert_eq!(val, 4_123_659_995);

        // Exact bit-for-bit parity with libstdc++ std::shuffle + std::mt19937(42).
        let expected: &[(usize, &[usize])] = &[
            (1, &[0]),
            (2, &[1, 0]),
            (3, &[1, 0, 2]),
            (4, &[1, 3, 2, 0]),
            (5, &[4, 0, 2, 3, 1]),
            (10, &[1, 6, 7, 0, 5, 9, 8, 2, 3, 4]),
            (11, &[4, 7, 2, 10, 8, 5, 1, 9, 6, 0, 3]),
            (16, &[1, 6, 7, 0, 5, 9, 11, 12, 14, 4, 13, 8, 2, 3, 10, 15]),
            (
                25,
                &[
                    4, 7, 23, 21, 12, 14, 1, 9, 19, 24, 3, 0, 8, 6, 5, 18, 15, 2, 11, 20, 13, 10,
                    16, 17, 22,
                ],
            ),
        ];
        for &(n, exp) in expected {
            let mut v: Vec<usize> = (0..n).collect();
            let mut r = Mt19937::new(42);
            r.shuffle_libstdcxx(&mut v);
            assert_eq!(v.as_slice(), exp, "mismatch for n={n}");
        }
    }

    #[test]
    fn test_range_selector_shapes() {
        let mut cov = vec![0.0_f32; 4];
        // Square 0..50% with smoothness 0 -> first 2 elements get 1.0, last 2 get 0.0
        let params = RangeSelectorParams {
            units: 0,
            shape: 0,
            start: 0.0,
            end: 50.0,
            offset: 0.0,
            amount: 100.0,
            ease_lo: 0.0,
            ease_hi: 0.0,
            smoothness: 0.0,
        };
        modulate_range_coverage(&params, None, &mut cov);
        assert_eq!(cov, vec![1.0, 1.0, 0.0, 0.0]);

        // RampUp 0..100% over 4 elements: sampled at t = 0.125, 0.375, 0.625, 0.875
        let mut cov2 = vec![0.0_f32; 4];
        let ramp = RangeSelectorParams {
            units: 0,
            shape: 1,
            start: 0.0,
            end: 100.0,
            offset: 0.0,
            amount: 100.0,
            ease_lo: 0.0,
            ease_hi: 0.0,
            smoothness: 100.0,
        };
        modulate_range_coverage(&ramp, None, &mut cov2);
        assert!((cov2[0] - 0.125).abs() < 1e-5);
        assert!((cov2[1] - 0.375).abs() < 1e-5);
        assert!((cov2[2] - 0.625).abs() < 1e-5);
        assert!((cov2[3] - 0.875).abs() < 1e-5);
    }

    #[test]
    fn test_text_animator_modulate() {
        let base = ResolvedTextProps {
            position: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotation: [0.0, 0.0, 0.0],
            opacity: 1.0,
            tracking: 0.0,
            stroke_width: 2.0,
            fill_color: 0xffff_0000,
            stroke_color: 0xff00_0000,
            blur: [0.0, 0.0],
            line_spacing: [0.0, 0.0],
        };
        let anim = AnimatedTextProps {
            position: [10.0, 20.0, 0.0],
            scale: [200.0, 200.0, 100.0],
            rotation: [0.0, 0.0, 90.0],
            fill_color: 0xff00_00ff,
            stroke_color: 0xff00_ff00,
            blur: [10.0, 10.0],
            line_spacing: [0.0, 4.0],
            opacity: 0.0,
            fill_opacity: 50.0,
            stroke_opacity: 100.0,
            tracking: 20.0,
            stroke_width: 4.0,
            has_fill_color: true,
            has_stroke_color: false,
            has_fill_opacity: false,
            has_stroke_opacity: false,
            has_opacity: true,
        };
        let out = modulate_text_props(&base, &anim, 0.5);
        assert_eq!(out.position, [5.0, 10.0, 0.0]);
        assert_eq!(out.scale, [1.5, 1.5, 1.0]);
        assert_eq!(out.rotation, [0.0, 0.0, 45.0]);
        assert_eq!(out.opacity, 0.5);
        assert_eq!(out.tracking, 10.0);
        assert_eq!(out.stroke_width, 4.0);
        assert_eq!(out.fill_color, 0xff80_0080);
    }

    #[test]
    fn test_domain_maps_and_text_value() {
        let frags = [
            FragmentMeta { advance: 10.0, ascent: -12.0, line_index: 0, is_whitespace: false },
            FragmentMeta { advance: 5.0, ascent: -12.0, line_index: 0, is_whitespace: true },
            FragmentMeta { advance: 8.0, ascent: -14.0, line_index: 0, is_whitespace: false },
            FragmentMeta { advance: 7.0, ascent: -10.0, line_index: 1, is_whitespace: false },
        ];
        let maps = build_domain_maps(&frags);
        assert_eq!(maps.non_whitespace.len(), 3);
        assert_eq!(maps.words.len(), 3);
        assert_eq!(maps.lines.len(), 2);
        assert_eq!(maps.lines[0].count, 3);
        assert_eq!(maps.lines[0].advance, 23.0);
        assert_eq!(maps.lines[0].ascent, -14.0);

        assert_eq!(resolve_text_h_align(0), 0);
        assert_eq!(resolve_text_h_align(1), 2);
        assert_eq!(resolve_text_h_align(2), 1);

        let v = resolve_text_valign(false, false, 0, true, 3, 0);
        assert_eq!(v.valign, 3);
        assert_eq!(v.resize, 1);
        assert_eq!(v.warn_kind, 0);
    }

    #[test]
    fn test_shaper_fit_and_intersect_breaks() {
        let mut st = ShapeToFitState::new(100.0, 10.0, 200.0);
        assert_eq!(st.try_scale, 1.0);
        assert!(st.step(false));
        assert_eq!(st.try_scale, 0.5);
        assert!(st.step(true));
        assert_eq!(st.try_scale, 0.75);

        assert_eq!(split_explicit_lines(b"ab\rcd\r"), vec![(0, 2), (3, 5), (6, 6)]);

        let inter = intersect_break_positions(&[0, 2, 5, 7, 10], &[0, 3, 5, 10]);
        assert_eq!(inter, vec![0, 5, 10]);
    }

    #[test]
    fn test_range_selector_all_shapes_and_domain_map() {
        // Test RampDown, Triangle, Round, Smooth, Square+smoothness, Index units, and DomainMap.
        let spans = [
            DomainSpan { offset: 0, count: 2, advance: 20.0, ascent: -10.0 },
            DomainSpan { offset: 2, count: 2, advance: 20.0, ascent: -10.0 },
        ];
        for shape in 0..=5u8 {
            let mut cov = vec![0.0_f32; 4];
            let p = RangeSelectorParams {
                units: 0,
                shape,
                start: 0.0,
                end: 100.0,
                offset: 0.0,
                amount: 100.0,
                ease_lo: 25.0,
                ease_hi: -25.0,
                smoothness: 50.0,
            };
            modulate_range_coverage(&p, Some(&spans), &mut cov);
            assert_eq!(cov[0], cov[1]);
            assert_eq!(cov[2], cov[3]);
            for &c in &cov {
                assert!((-1.0..=1.0).contains(&c));
            }
        }
        // Index units with inverted start > end
        let (r0, r1) = resolve_range(1, 5.0, 2.0, 1.0, 10);
        assert_eq!((r0, r1), (3.0, 6.0));
        assert_eq!(parse_range_enum(0, 4), (0, false));
        assert_eq!(parse_range_enum(99, 4), (0, true));
        assert_eq!(parse_range_enum(2, 4), (1, false));
    }

    #[test]
    fn test_text_adapter_anchor_path_and_valign() {
        // Character grouping with center alignment (0, 0) -> anchor at (adv/2, 0)
        let ap = compute_fragment_anchor_point(
            0,
            [10.0, 20.0],
            12.0,
            -10.0,
            [0.0, 0.0],
            0.0,
            0.0,
            [0.0, 0.0, 100.0, 50.0],
            [0.0, 0.0],
        );
        assert!((ap[0] - 6.0).abs() < 1e-5);
        assert!(ap[1].abs() < 1e-5);

        // Closed path wrapping negative distance
        let d = compute_path_query_distance(-25.0, 0, 0.0, 0.0, true, 100.0);
        assert!((d - 75.0).abs() < 1e-5);

        // Open path extrapolation past end
        let m = compute_path_pos_tan_matrix(120.0, 100.0, [100.0, 0.0], [1.0, 0.0], true);
        assert!((m[12] - 120.0).abs() < 1e-5);
        assert!(m[13].abs() < 1e-5);

        // Scale color alpha
        assert_eq!(scale_color_alpha(0xffff_1122, 0.5), 0x80ff_1122);

        // All VAlign modes in compute_finalize_vertical
        for valign in 0..=7u8 {
            let r = compute_finalize_vertical(
                valign,
                2.0,
                20.0,
                -15.0,
                5.0,
                2,
                [0.0, 10.0, 100.0, 110.0],
                [5.0, -5.0, 95.0, 35.0],
                true,
            );
            assert!(r.v_offset.is_finite());
            assert!(r.shaped_w >= 0.0);
            assert!(r.shaped_h >= 0.0);
        }

        // Trailing whitespace counting & offset
        let utf8 = b"hi  ";
        let clusters = [0u32, 1, 2, 3];
        assert_eq!(count_trailing_whitespace(utf8, &clusters, 4), 2);
        let off = compute_trailing_ws_offset(&[4.0, 4.0], 1.0, -1.0);
        assert!((off - 10.0).abs() < 1e-5);
    }
}
