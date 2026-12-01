//! Safe Rust port of Ganesh Gradient Shaders & Bitmap Cache:
//! - `src/gpu/ganesh/gradients/GrGradientBitmapCache.cpp`
//! - `src/gpu/ganesh/gradients/GrGradientShader.cpp`

use std::collections::VecDeque;
use std::fmt::Write;

const SCALAR_NEARLY_ZERO: f32 = 1.0 / 4096.0;

#[inline]
fn nearly_zero(x: f32, tolerance: f32) -> bool {
    x.abs() <= tolerance
}

#[inline]
fn nearly_equal(x: f32, y: f32, tolerance: f32) -> bool {
    (x - y).abs() <= tolerance
}

// ============================================================================
// Constants matching `GrGradientShader.cpp`
// ============================================================================

pub const LOW_PRECISION_INTERVAL_LIMIT: f32 = 0.01;
pub const MAX_NUM_CACHED_GRADIENT_BITMAPS: usize = 32;
pub const GRADIENT_TEXTURE_SIZE: usize = 256;

pub const MAX_UNROLLED_COLOR_COUNT: usize = 16;
pub const MAX_UNROLLED_INTERVAL_COUNT: usize = MAX_UNROLLED_COLOR_COUNT / 2;
pub const MAX_LOOPING_COLOR_COUNT: usize = 128;
pub const MAX_LOOPING_INTERVAL_COUNT: usize = MAX_LOOPING_COLOR_COUNT / 2;
pub const MAX_BUFFERED_LOOP_COUNT: usize = 24;

// ============================================================================
// 1. GrGradientBitmapCache (`GrGradientBitmapCache.cpp`)
// ============================================================================

/// Exact port of `GrGradientBitmapCache::getGradient` key serialization.
/// Layout (array of `i32`):
/// `[count, colors[0..count*4], positions[1..count-1], alpha_type, color_type,
///   in_premul, color_space, hue_method, (optional dst_xyz_hash, dst_tf_hash)]`
#[allow(clippy::too_many_arguments)]
pub fn build_gradient_cache_key(
    colors: &[[f32; 4]],
    positions: &[f32],
    alpha_type: i32,
    color_type: i32,
    in_premul: i32,
    interp_color_space: i32,
    hue_method: i32,
    dst_cs_hashes: Option<(u32, u32)>,
) -> Vec<u8> {
    let count = colors.len();
    let key_i32_count = 1
        + count * 4
        + count.saturating_sub(2)
        + 1
        + 1
        + 3
        + if dst_cs_hashes.is_some() { 2 } else { 0 };
    let mut out = Vec::with_capacity(key_i32_count * 4);

    out.extend_from_slice(&(count as i32).to_ne_bytes());
    for c in colors {
        for &comp in c {
            out.extend_from_slice(&comp.to_ne_bytes());
        }
    }
    if count > 2 {
        for &pos in &positions[1..count - 1] {
            // Matches SkFloat2Bits(positions[i]) (sign-magnitude -> two's complement)
            out.extend_from_slice(&float_to_bits(pos).to_ne_bytes());
        }
    }
    out.extend_from_slice(&alpha_type.to_ne_bytes());
    out.extend_from_slice(&color_type.to_ne_bytes());
    out.extend_from_slice(&in_premul.to_ne_bytes());
    out.extend_from_slice(&interp_color_space.to_ne_bytes());
    out.extend_from_slice(&hue_method.to_ne_bytes());
    if let Some((xyz_hash, tf_hash)) = dst_cs_hashes {
        out.extend_from_slice(&(xyz_hash as i32).to_ne_bytes());
        out.extend_from_slice(&(tf_hash as i32).to_ne_bytes());
    }
    out
}

/// Exact port of `SkFloat2Bits` (`src/core/SkFloatBits.h`): raw IEEE-754 bit pattern.
#[inline]
pub fn float_to_bits(x: f32) -> i32 {
    x.to_bits() as i32
}

/// Safe Rust LRU cache managing opaque entry handles (`usize` / token IDs) keyed by arbitrary byte
/// buffers, mirroring `GrGradientBitmapCache`'s doubly-linked MRU/LRU semantics.
#[derive(Debug)]
pub struct GradientBitmapCache {
    max_entries: usize,
    resolution: i32,
    // Front = MRU (head), Back = LRU (tail)
    entries: VecDeque<(Vec<u8>, u64)>,
}

impl GradientBitmapCache {
    pub fn new(max_entries: usize, resolution: i32) -> Self {
        Self {
            max_entries,
            resolution,
            entries: VecDeque::with_capacity(max_entries),
        }
    }

    #[inline]
    pub fn resolution(&self) -> i32 {
        self.resolution
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Searches for `key`, promoting it to the head (MRU) on hit and returning its stored token.
    pub fn find(&mut self, key: &[u8]) -> Option<u64> {
        let pos = self.entries.iter().position(|(k, _)| k.as_slice() == key)?;
        let entry = self.entries.remove(pos)?;
        let token = entry.1;
        self.entries.push_front(entry);
        Some(token)
    }

    /// Inserts `(key, token)` at the head (MRU). If the cache was already full, evicts the tail
    /// (LRU) entry and returns its evicted token so the caller can drop its associated bitmap.
    pub fn add(&mut self, key: &[u8], token: u64) -> Option<u64> {
        if self.max_entries == 0 {
            return Some(token);
        }
        let evicted = if self.entries.len() == self.max_entries {
            self.entries.pop_back().map(|(_, t)| t)
        } else {
            None
        };
        self.entries.push_front((key.to_vec(), token));
        evicted
    }

    /// Drains all stored tokens (for cleanup on destruction).
    pub fn drain_all(&mut self) -> Vec<u64> {
        self.entries.drain(..).map(|(_, t)| t).collect()
    }
}

// ============================================================================
// 2. GrGradientShader (`GrGradientShader.cpp`)
// ============================================================================

/// Exact port of `SkNextLog2(uint32_t)` (ceiling of log2).
#[inline]
pub const fn next_log2(value: u32) -> i32 {
    if value <= 1 {
        0
    } else {
        (32 - (value - 1).leading_zeros()) as i32
    }
}

/// Exact port of `SkNextPow2(int)`.
#[inline]
pub const fn next_pow2(value: i32) -> i32 {
    if value <= 1 {
        1
    } else {
        1i32 << next_log2(value as u32)
    }
}

/// Exact port of `build_intervals` in `GrGradientShader.cpp`.
/// Returns number of intervals built, or `0` if the gradient overflows `max_intervals`.
pub fn build_intervals(
    colors: &[[f32; 4]],
    positions: &[f32],
    max_intervals: usize,
) -> Option<(Vec<[f32; 4]>, Vec<[f32; 4]>, Vec<f32>)> {
    if colors.len() < 2 || positions.len() < colors.len() {
        return None;
    }
    let mut scales = Vec::with_capacity(max_intervals);
    let mut biases = Vec::with_capacity(max_intervals);
    let mut thresholds = Vec::with_capacity(max_intervals);

    for i in 0..(colors.len() - 1) {
        if thresholds.len() >= max_intervals {
            return None;
        }
        let t0 = positions[i];
        let t1 = positions[i + 1];
        let dt = t1 - t0;
        if nearly_zero(dt, SCALAR_NEARLY_ZERO) {
            continue;
        }
        let c0 = colors[i];
        let c1 = colors[i + 1];
        let scale = [
            (c1[0] - c0[0]) / dt,
            (c1[1] - c0[1]) / dt,
            (c1[2] - c0[2]) / dt,
            (c1[3] - c0[3]) / dt,
        ];
        let bias = [
            c0[0] - t0 * scale[0],
            c0[1] - t0 * scale[1],
            c0[2] - t0 * scale[2],
            c0[3] - t0 * scale[3],
        ];
        scales.push(scale);
        biases.push(bias);
        thresholds.push(t1);
    }

    if thresholds.is_empty() {
        None
    } else {
        Some((scales, biases, thresholds))
    }
}

/// Selected colorizer strategy and precomputed uniform payloads for `make_uniform_colorizer`.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorizerPlan {
    SingleInterval {
        start: [f32; 4],
        end: [f32; 4],
    },
    DualInterval {
        scale: [[f32; 4]; 2],
        bias: [[f32; 4]; 2],
        threshold: f32,
    },
    UnrolledBinary {
        interval_count: usize,
        scales: Vec<[f32; 4]>,
        biases: Vec<[f32; 4]>,
        thresholds1_7: [f32; 4],
        thresholds9_13: [f32; 4],
    },
    LoopingBinary {
        interval_count: usize,
        scales: Vec<[f32; 4]>,
        biases: Vec<[f32; 4]>,
        thresholds: Vec<f32>,
    },
    Buffered {
        start_idx: usize,
        count: usize,
        loop_count: i32,
    },
    TexturedFallback,
}

/// Exact port of `make_uniform_colorizer` stop analysis and colorizer selection.
pub fn select_uniform_colorizer(
    colors: &[[f32; 4]],
    positions: &[f32],
    float_is_32_bits: bool,
    nonconstant_array_index_support: bool,
    max_texture_size: i32,
) -> ColorizerPlan {
    if colors.len() < 2 || positions.len() < colors.len() {
        return ColorizerPlan::TexturedFallback;
    }

    let mut start_idx = 0usize;
    let mut count = colors.len();

    let bottom_hard_stop = nearly_equal(positions[0], positions[1], SCALAR_NEARLY_ZERO);
    let top_hard_stop = nearly_equal(
        positions[count - 2],
        positions[count - 1],
        SCALAR_NEARLY_ZERO,
    );

    if bottom_hard_stop {
        start_idx += 1;
        count -= 1;
    }
    if top_hard_stop {
        count -= 1;
    }

    let c = &colors[start_idx..start_idx + count];
    let p = &positions[start_idx..start_idx + count];

    if count == 2 {
        return ColorizerPlan::SingleInterval {
            start: c[0],
            end: c[1],
        };
    }

    let intervals_exceed_precision_limit = || -> bool {
        if !float_is_32_bits {
            for i in 0..(count - 1) {
                let dt = (p[i] - p[i + 1]).abs();
                if dt <= LOW_PRECISION_INTERVAL_LIMIT && dt > SCALAR_NEARLY_ZERO {
                    return true;
                }
            }
        }
        false
    };

    let make_dual = |c0: [f32; 4], c1: [f32; 4], c2: [f32; 4], c3: [f32; 4], threshold: f32| {
        let s0 = [
            (c1[0] - c0[0]) / threshold,
            (c1[1] - c0[1]) / threshold,
            (c1[2] - c0[2]) / threshold,
            (c1[3] - c0[3]) / threshold,
        ];
        let inv1 = 1.0 - threshold;
        let s1 = [
            (c3[0] - c2[0]) / inv1,
            (c3[1] - c2[1]) / inv1,
            (c3[2] - c2[2]) / inv1,
            (c3[3] - c2[3]) / inv1,
        ];
        let b0 = c0;
        let b1 = [
            c2[0] - threshold * s1[0],
            c2[1] - threshold * s1[1],
            c2[2] - threshold * s1[2],
            c2[3] - threshold * s1[3],
        ];
        ColorizerPlan::DualInterval {
            scale: [s0, s1],
            bias: [b0, b1],
            threshold,
        }
    };

    let binary_limit = if nonconstant_array_index_support {
        MAX_LOOPING_COLOR_COUNT
    } else {
        MAX_UNROLLED_COLOR_COUNT
    };

    if count <= binary_limit && !intervals_exceed_precision_limit() {
        if count == 3 {
            return make_dual(c[0], c[1], c[1], c[2], p[1]);
        }
        if count == 4 && nearly_equal(p[1], p[2], SCALAR_NEARLY_ZERO) {
            return make_dual(c[0], c[1], c[2], c[3], p[1]);
        }

        if nonconstant_array_index_support {
            if count <= MAX_LOOPING_COLOR_COUNT {
                if let Some((mut scales, mut biases, mut thresholds)) =
                    build_intervals(c, p, MAX_LOOPING_INTERVAL_COUNT)
                {
                    let rounded = next_pow2(thresholds.len() as i32).max(4) as usize;
                    while thresholds.len() < rounded {
                        let last_t = *thresholds.last().unwrap();
                        let last_s = *scales.last().unwrap();
                        let last_b = *biases.last().unwrap();
                        thresholds.push(last_t);
                        scales.push(last_s);
                        biases.push(last_b);
                    }
                    return ColorizerPlan::LoopingBinary {
                        interval_count: rounded,
                        scales,
                        biases,
                        thresholds,
                    };
                }
            }
        } else if count <= MAX_UNROLLED_COLOR_COUNT {
            if let Some((scales, biases, mut thresholds)) =
                build_intervals(c, p, MAX_UNROLLED_INTERVAL_COUNT)
            {
                let interval_count = thresholds.len();
                thresholds.resize(MAX_UNROLLED_INTERVAL_COUNT, 0.0);
                return ColorizerPlan::UnrolledBinary {
                    interval_count,
                    scales,
                    biases,
                    thresholds1_7: [thresholds[0], thresholds[1], thresholds[2], thresholds[3]],
                    thresholds9_13: [thresholds[4], thresholds[5], thresholds[6], 0.0],
                };
            }
        }
    }

    if count > MAX_LOOPING_COLOR_COUNT
        && nonconstant_array_index_support
        && !intervals_exceed_precision_limit()
        && count >= 2
        && (count as i32) <= max_texture_size
    {
        let loop_count = next_log2(count as u32);
        if loop_count <= MAX_BUFFERED_LOOP_COUNT as i32 {
            return ColorizerPlan::Buffered {
                start_idx,
                count,
                loop_count,
            };
        }
    }

    ColorizerPlan::TexturedFallback
}

/// Checks whether all gradient colors are opaque (`nearly_equal(a, 1.0)`).
pub fn gradient_all_opaque(colors: &[[f32; 4]]) -> bool {
    for c in colors {
        if !nearly_equal(c[3], 1.0, SCALAR_NEARLY_ZERO) {
            return false;
        }
    }
    true
}

/// Plan for `make_interpolated_to_dst`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InterpolatedToDstPlan {
    pub need_exotic_cs_fp: bool,
    pub do_unpremul: bool,
    pub intermediate_alpha_type: i32, // 2 = Premul, 3 = Unpremul
    pub dst_alpha_type: i32,          // 2 = Premul, 3 = Unpremul
}

/// Exact port of `make_interpolated_to_dst` decision logic.
/// `interp_color_space`: `SkGradient::Interpolation::ColorSpace` integer value (0..=10).
pub const fn plan_interpolated_to_dst(
    interp_color_space: i32,
    in_premul: bool,
    all_opaque: bool,
) -> InterpolatedToDstPlan {
    const K_PREMUL: i32 = 2;
    const K_UNPREMUL: i32 = 3;

    // Exotic spaces: Lab(2), OKLab(3), OKLabGamutMap(4), LCH(5), OKLCH(6), OKLCHGamutMap(7),
    // HSL(9), HWB(10)
    let is_exotic = matches!(interp_color_space, 2 | 3 | 4 | 5 | 6 | 7 | 9 | 10);
    let do_unpremul = is_exotic && in_premul && !all_opaque;
    let effective_input_premul = if is_exotic { false } else { in_premul };

    let (intermediate_at, dst_at) = if all_opaque {
        (K_UNPREMUL, K_UNPREMUL)
    } else {
        (
            if effective_input_premul {
                K_PREMUL
            } else {
                K_UNPREMUL
            },
            K_PREMUL,
        )
    };

    InterpolatedToDstPlan {
        need_exotic_cs_fp: is_exotic,
        do_unpremul,
        intermediate_alpha_type: intermediate_at,
        dst_alpha_type: dst_at,
    }
}

/// Exact SkSL source generator for `make_unrolled_colorizer` (`interval_count` in 1..=8).
pub fn emit_unrolled_colorizer_sksl(interval_count: usize) -> String {
    let mut sksl = String::with_capacity(1024);
    sksl.push_str("uniform half4 thresholds1_7, thresholds9_13;");
    let _ = write!(sksl, "uniform float4 scale[{interval_count}];");
    let _ = write!(sksl, "uniform float4 bias[{interval_count}];");

    let s = |idx: usize| -> &'static str {
        if interval_count <= idx {
            ""
        } else {
            match idx {
                0 => "s = scale[0]; b = bias[0];",
                1 => "s = scale[1]; b = bias[1];",
                2 => "s = scale[2]; b = bias[2];",
                3 => "s = scale[3]; b = bias[3];",
                4 => "s = scale[4]; b = bias[4];",
                5 => "s = scale[5]; b = bias[5];",
                6 => "s = scale[6]; b = bias[6];",
                7 => "s = scale[7]; b = bias[7];",
                _ => "",
            }
        }
    };

    let _ = write!(
        sksl,
        "half4 main(float2 coord) {{\
            half t = half(coord.x);\
            float4 s, b;\
            if ({ic} <= 4 || t < thresholds1_7.w) {{\
                if ({ic} <= 2 || t < thresholds1_7.y) {{\
                    if ({ic} <= 1 || t < thresholds1_7.x) {{\
                        {s0}\
                    }} else {{\
                        {s1}\
                    }}\
                }} else {{\
                    if ({ic} <= 3 || t < thresholds1_7.z) {{\
                        {s2}\
                    }} else {{\
                        {s3}\
                    }}\
                }}\
            }} else {{\
                if ({ic} <= 6 || t < thresholds9_13.y) {{\
                    if ({ic} <= 5 || t < thresholds9_13.x) {{\
                        {s4}\
                    }} else {{\
                        {s5}\
                    }}\
                }} else {{\
                    if ({ic} <= 7 || t < thresholds9_13.z) {{\
                        {s6}\
                    }} else {{\
                        {s7}\
                    }}\
                }}\
            }}\
            return t * s + b;\
        }}",
        ic = interval_count,
        s0 = s(0),
        s1 = s(1),
        s2 = s(2),
        s3 = s(3),
        s4 = s(4),
        s5 = s(5),
        s6 = s(6),
        s7 = s(7),
    );
    sksl
}

/// Exact SkSL source generator for `make_looping_colorizer`.
pub fn emit_looping_colorizer_sksl(interval_count: usize) -> String {
    let interval_chunks = interval_count / 4;
    let loop_count = next_log2(interval_chunks as u32);
    format!(
        "#version 300\n\
         uniform float4 thresholds[{chunks}];\
         uniform float4 scale[{ic}];\
         uniform float4 bias[{ic}];\
         half4 main(float2 coord) {{\
             float t = coord.x;\
             int low = 0;\
             int high = {high};\
             int chunk = {chunk};\
             for (int loop = 0; loop < {lc}; ++loop) {{\
                 if (t < thresholds[chunk].w) {{\
                     high = chunk;\
                 }} else {{\
                     low = chunk + 1;\
                 }}\
                 chunk = (low + high) / 2;\
             }}\
             int pos;\
             if (t < thresholds[chunk].y) {{\
                 pos = (t < thresholds[chunk].x) ? 0 : 1;\
             }} else {{\
                 pos = (t < thresholds[chunk].z) ? 2 : 3;\
             }}\
             if ({lc} > 0) {{\
                 pos += 4 * chunk;\
             }}\
             return t * scale[pos] + bias[pos];\
         }}",
        chunks = interval_chunks,
        ic = interval_count,
        high = interval_chunks - 1,
        chunk = (interval_chunks - 1) / 2,
        lc = loop_count,
    )
}

/// Exact SkSL source generator for `make_buffered_colorizer`.
pub fn emit_buffered_colorizer_sksl(loop_count: i32) -> String {
    format!(
        "uniform shader coefData;\
         uniform float numStops;\
         half4 main(float2 coord) {{\
             float t = coord.x;\
             if (t >= 1) {{\
                 return half4(coefData.eval(float2(numStops - 0.5, 0.5)));\
             }}\
             float low = 0;\
             float high = numStops;\
             for (int loop = 0; loop < {loop_count}; ++loop) {{\
                 float mid = floor((low + high) * 0.5);\
                 float2 enc = float2(coefData.eval(float2(mid + 0.5, 1.5)).xy);\
                 float offset = enc.x * exp2(enc.y);\
                 if (t < offset) {{\
                     high = mid;\
                 }} else {{\
                     low = mid;\
                 }}\
             }}\
             float4 color0 = float4(coefData.eval(float2(low + 0.5, 0.5)));\
             float4 color1 = float4(coefData.eval(float2(low + 1.5, 0.5)));\
             float2 enc0 = float2(coefData.eval(float2(low + 0.5, 1.5)).xy);\
             float2 enc1 = float2(coefData.eval(float2(low + 1.5, 1.5)).xy);\
             float offset0 = enc0.x * exp2(enc0.y);\
             float offset1 = enc1.x * exp2(enc1.y);\
             return half4(mix(color0, color1, (t - offset0) / (offset1 - offset0)));\
         }}"
    )
}

pub const SKSL_SINGLE_INTERVAL_COLORIZER: &str = "\
uniform half4 start;\
uniform half4 end;\
half4 main(float2 coord) {\
    return mix(start, end, half(coord.x));\
}";

pub const SKSL_DUAL_INTERVAL_COLORIZER: &str = "\
uniform float4 scale[2];\
uniform float4 bias[2];\
uniform half threshold;\
half4 main(float2 coord) {\
    half t = half(coord.x);\
    float4 s, b;\
    if (t < threshold) {\
        s = scale[0];\
        b = bias[0];\
    } else {\
        s = scale[1];\
        b = bias[1];\
    }\
    return half4(t * s + b);\
}";

pub const SKSL_CLAMPED_GRADIENT: &str = "\
uniform shader colorizer;\
uniform shader gradLayout;\
uniform half4 leftBorderColor;\
uniform half4 rightBorderColor;\
uniform int layoutPreservesOpacity;\
half4 main(float2 coord) {\
    half4 t = gradLayout.eval(coord);\
    half4 outColor;\
    if (!bool(layoutPreservesOpacity) && t.y < 0) {\
        outColor = half4(0);\
    } else if (t.x < 0) {\
        outColor = leftBorderColor;\
    } else if (t.x > 1.0) {\
        outColor = rightBorderColor;\
    } else {\
        outColor = colorizer.eval(t.x0);\
    }\
    return outColor;\
}";

pub const SKSL_TILED_GRADIENT: &str = "\
uniform shader colorizer;\
uniform shader gradLayout;\
uniform int mirror;\
uniform int layoutPreservesOpacity;\
uniform int useFloorAbsWorkaround;\
half4 main(float2 coord) {\
    float4 t = gradLayout.eval(coord);\
    if (!bool(layoutPreservesOpacity) && t.y < 0) {\
        return half4(0);\
    } else {\
        if (bool(mirror)) {\
            float t_1 = t.x - 1;\
            float tiled_t = t_1 - 2 * floor(t_1 * 0.5) - 1;\
            if (bool(useFloorAbsWorkaround)) {\
                tiled_t = clamp(tiled_t, -1, 1);\
            }\
            t.x = abs(tiled_t);\
        } else {\
            t.x = fract(t.x);\
        }\
        half4 outColor = colorizer.eval(t.x0);\
        return outColor;\
    }\
}";

pub const SKSL_INTERPOLATED_TO_DST: &str = "\
uniform int colorSpace;\
uniform int do_unpremul;\
half4 main(half4 color) {\
    return $interpolated_to_rgb_unpremul(color, colorSpace, do_unpremul);\
}";

pub const SKSL_LINEAR_LAYOUT: &str = "\
half4 main(float2 coord) {\
    return half4(half(coord.x + 0.00001), 1, 0, 0);\
}";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_bitmap_cache_lru() {
        let mut cache = GradientBitmapCache::new(2, 256);
        assert_eq!(cache.resolution(), 256);
        assert_eq!(cache.add(b"k1", 10), None);
        assert_eq!(cache.add(b"k2", 20), None);
        // Touch k1 so k2 becomes LRU
        assert_eq!(cache.find(b"k1"), Some(10));
        // Inserting k3 evicts k2 (20)
        assert_eq!(cache.add(b"k3", 30), Some(20));
        assert_eq!(cache.find(b"k2"), None);
        assert_eq!(cache.find(b"k1"), Some(10));
        assert_eq!(cache.find(b"k3"), Some(30));
        assert_eq!(cache.drain_all().len(), 2);
        assert!(cache.is_empty());
    }

    #[test]
    fn gradient_cache_key_format() {
        let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        let positions = [0.0, 0.5, 1.0];
        let k = build_gradient_cache_key(&colors, &positions, 2, 4, 1, 0, 0, Some((11, 22)));
        // 1 + 12 + 1 + 1 + 1 + 3 + 2 = 21 i32s = 84 bytes
        assert_eq!(k.len(), 84);
        assert_eq!(float_to_bits(0.5), 0x3F00_0000);
        assert_eq!(float_to_bits(-0.0) as u32, 0x8000_0000);
    }

    #[test]
    fn colorizer_selection_paths() {
        // 2 stops -> SingleInterval
        let c2 = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        let p2 = [0.0, 1.0];
        assert!(matches!(
            select_uniform_colorizer(&c2, &p2, true, true, 4096),
            ColorizerPlan::SingleInterval { .. }
        ));

        // 4 stops with hard stop at start & end -> strips to 2 -> SingleInterval
        let c4 = [[0.0; 4], [1.0; 4], [0.5; 4], [0.2; 4]];
        let p4 = [0.0, 0.0, 1.0, 1.0];
        assert!(matches!(
            select_uniform_colorizer(&c4, &p4, true, true, 4096),
            ColorizerPlan::SingleInterval { .. }
        ));

        // 3 stops -> DualInterval
        let c3 = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        let p3 = [0.0, 0.25, 1.0];
        assert!(matches!(
            select_uniform_colorizer(&c3, &p3, true, true, 4096),
            ColorizerPlan::DualInterval { .. }
        ));

        // 6 stops with nonconstant indexing -> LoopingBinary padded to 8
        let c6 = [[0.0; 4]; 6];
        let p6 = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0];
        match select_uniform_colorizer(&c6, &p6, true, true, 4096) {
            ColorizerPlan::LoopingBinary { interval_count, .. } => assert_eq!(interval_count, 8),
            other => panic!("expected LoopingBinary, got {other:?}"),
        }

        // 6 stops without nonconstant indexing -> UnrolledBinary
        match select_uniform_colorizer(&c6, &p6, true, false, 4096) {
            ColorizerPlan::UnrolledBinary { interval_count, .. } => assert_eq!(interval_count, 5),
            other => panic!("expected UnrolledBinary, got {other:?}"),
        }

        // 150 stops -> Buffered
        let c150 = vec![[1.0, 0.0, 0.0, 1.0]; 150];
        let p150: Vec<f32> = (0..150).map(|i| i as f32 / 149.0).collect();
        match select_uniform_colorizer(&c150, &p150, true, true, 4096) {
            ColorizerPlan::Buffered { count, loop_count, .. } => {
                assert_eq!(count, 150);
                assert_eq!(loop_count, 8);
            }
            other => panic!("expected Buffered, got {other:?}"),
        }
    }

    #[test]
    fn sksl_generators_and_dst_plan() {
        let unrolled = emit_unrolled_colorizer_sksl(5);
        assert!(unrolled.contains("uniform float4 scale[5];"));
        assert!(unrolled.contains("s = scale[4]; b = bias[4];"));

        let looping = emit_looping_colorizer_sksl(8);
        assert!(looping.contains("#version 300\n"));
        assert!(looping.contains("uniform float4 thresholds[2];"));
        assert!(looping.contains("loop < 1;"));

        let buffered = emit_buffered_colorizer_sksl(8);
        assert!(buffered.contains("loop < 8;"));

        let p = plan_interpolated_to_dst(3, true, false); // OKLab, premul, not all opaque
        assert!(p.need_exotic_cs_fp);
        assert!(p.do_unpremul);
        assert_eq!(p.intermediate_alpha_type, 3);
        assert_eq!(p.dst_alpha_type, 2);
    }
}
