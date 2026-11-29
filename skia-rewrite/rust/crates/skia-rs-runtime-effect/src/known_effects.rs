//! Safe Rust implementation of `SkKnownRuntimeEffects` key validation,
//! stable-key ranges, and exact byte-for-byte SkSL shader/filter/blender sources.

use crate::types::{stable_key_ranges, RuntimeEffectTarget, StableKey};

/// Mirrors `kMaxBlurSamples` in `SkKnownRuntimeEffects.cpp` (kept in sync with `BlurUtils.h`).
pub const MAX_BLUR_SAMPLES: i32 = 28;

/// Mirrors `MatrixConvolutionImageFilter` kernel size limits.
pub const MATRIX_CONV_MAX_UNIFORM_KERNEL_SIZE: i32 = 28;
pub const MATRIX_CONV_SMALL_KERNEL_SIZE: i32 = 64;
pub const MATRIX_CONV_LARGE_KERNEL_SIZE: i32 = 256;

/// Specification of a Skia-internal known runtime effect.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct KnownRuntimeEffectSpec {
    pub stable_key: StableKey,
    pub target: RuntimeEffectTarget,
    /// Exact NUL-terminated SkSL source string matching `SkKnownRuntimeEffects.cpp`.
    pub sksl_cstr: &'static [u8],
}

impl KnownRuntimeEffectSpec {
    /// Returns the SkSL source string without the trailing NUL byte.
    pub fn sksl_str(&self) -> &'static str {
        let bytes = &self.sksl_cstr[..self.sksl_cstr.len() - 1];
        core::str::from_utf8(bytes).expect("known runtime effect SkSL is valid UTF-8")
    }
}

/// Mirrors `SkKnownRuntimeEffects::IsSkiaKnownRuntimeEffect(int candidate)`.
/// Note: includes `StableKey::Invalid` (`kStart == 500`), matching C++.
#[inline]
pub const fn is_skia_known_runtime_effect(candidate: i32) -> bool {
    candidate >= (StableKey::START as i32) && candidate <= (StableKey::LAST as i32)
}

/// Mirrors `SkKnownRuntimeEffects::IsUserDefinedRuntimeEffect(int candidate)`.
#[inline]
pub const fn is_user_defined_runtime_effect(candidate: i32) -> bool {
    candidate >= stable_key_ranges::UNKNOWN_RUNTIME_EFFECT_ID_START
}

/// Mirrors `SkKnownRuntimeEffects::IsViableUserDefinedKnownRuntimeEffect(int candidate)`.
#[inline]
pub const fn is_viable_user_defined_known_runtime_effect(candidate: i32) -> bool {
    candidate >= stable_key_ranges::USER_DEFINED_KNOWN_RUNTIME_EFFECTS_START
        && candidate < stable_key_ranges::USER_DEFINED_KNOWN_RUNTIME_EFFECTS_END
}

/// Validates `candidate` for `SkKnownRuntimeEffects::MaybeGetKnownRuntimeEffect`.
/// Returns `Some(key)` only if `is_skia_known_runtime_effect(candidate as i32)` is true
/// and `key != StableKey::Invalid`.
#[inline]
pub const fn maybe_known_runtime_effect_key(candidate: u32) -> Option<StableKey> {
    if !is_skia_known_runtime_effect(candidate as i32) {
        return None;
    }
    match StableKey::from_raw(candidate) {
        Some(StableKey::Invalid) | None => None,
        Some(k) => Some(k),
    }
}

macro_rules! blur_1d_sksl {
    ($kernel_width:literal) => {
        concat!(
            "const int kMaxUniformKernelSize = 28 / 2;",
            "const int kMaxLoopLimit = ",
            $kernel_width,
            " / 2;",
            "uniform half4 offsetsAndKernel[kMaxUniformKernelSize];",
            "uniform half2 dir;",
            "uniform shader child;",
            "half4 main(float2 coord) {",
            "half4 sum = half4(0);",
            "for (int i = 0; i < kMaxLoopLimit; ++i) {",
            "half4 s = offsetsAndKernel[i];",
            "sum += s.y * child.eval(coord + s.x*dir);",
            "sum += s.w * child.eval(coord + s.z*dir);",
            "}",
            "return sum;",
            "}\0"
        )
        .as_bytes()
    };
}

macro_rules! blur_2d_sksl {
    ($max_kernel_size:literal) => {
        concat!(
            "const int kMaxUniformKernelSize = 28 / 4;",
            "const int kMaxUniformOffsetsSize = 2*kMaxUniformKernelSize;",
            "const int kMaxLoopLimit = ",
            $max_kernel_size,
            " / 4;",
            "uniform half4 kernel[kMaxUniformKernelSize];",
            "uniform half4 offsets[kMaxUniformOffsetsSize];",
            "uniform shader child;",
            "half4 main(float2 coord) {",
            "half4 sum = half4(0);",
            "for (int i = 0; i < kMaxLoopLimit; ++i) {",
            "half4 k = kernel[i];",
            "half4 o = offsets[2*i];",
            "sum += k.x * child.eval(coord + o.xy);",
            "sum += k.y * child.eval(coord + o.zw);",
            "o = offsets[2*i + 1];",
            "sum += k.z * child.eval(coord + o.xy);",
            "sum += k.w * child.eval(coord + o.zw);",
            "}",
            "return sum;",
            "}\0"
        )
        .as_bytes()
    };
}

macro_rules! matrix_conv_header_sksl {
    () => {
        concat!(
            "uniform int2 size;",
            "uniform int2 offset;",
            "uniform half2 gainAndBias;",
            "uniform int convolveAlpha;",
            "uniform shader child;",
            "half4 main(float2 coord) {",
            "half4 sum = half4(0);",
            "half origAlpha = 0;",
            "int2 kernelPos = int2(0);",
            "for (int i = 0; i < kMaxKernelSize; ++i) {",
            "if (kernelPos.y >= size.y) { break; }"
        )
    };
}

macro_rules! matrix_conv_accumulate_sksl {
    () => {
        concat!(
            "half4 c = child.eval(coord + half2(kernelPos) - half2(offset));",
            "if (convolveAlpha == 0) {",
            "if (kernelPos == offset) {",
            "origAlpha = c.a;",
            "}",
            "c = unpremul(c);",
            "}",
            "sum += c*k;",
            "kernelPos.x += 1;",
            "if (kernelPos.x >= size.x) {",
            "kernelPos.x = 0;",
            "kernelPos.y += 1;",
            "}"
        )
    };
}

macro_rules! matrix_conv_footer_sksl {
    () => {
        concat!(
            "}",
            "half4 color = sum*gainAndBias.x + gainAndBias.y;",
            "if (convolveAlpha == 0) {",
            "color = half4(color.rgb*origAlpha, origAlpha);",
            "} else {",
            "color.a = saturate(color.a);",
            "}",
            "color.rgb = clamp(color.rgb, 0, color.a);",
            "return color;",
            "}\0"
        )
    };
}

macro_rules! matrix_conv_tex_sksl {
    ($max_tex_kernel_size:literal) => {
        concat!(
            "const int kMaxKernelSize = ",
            $max_tex_kernel_size,
            ";",
            "uniform shader kernel;",
            "uniform half2 innerGainAndBias;",
            matrix_conv_header_sksl!(),
            "half k = kernel.eval(half2(half(i) + 0.5, 0.5)).a;",
            "k = k * innerGainAndBias.x + innerGainAndBias.y;",
            matrix_conv_accumulate_sksl!(),
            matrix_conv_footer_sksl!()
        )
        .as_bytes()
    };
}

const SKSL_1D_BLUR_4: &[u8] = blur_1d_sksl!("4");
const SKSL_1D_BLUR_8: &[u8] = blur_1d_sksl!("8");
const SKSL_1D_BLUR_12: &[u8] = blur_1d_sksl!("12");
const SKSL_1D_BLUR_16: &[u8] = blur_1d_sksl!("16");
const SKSL_1D_BLUR_20: &[u8] = blur_1d_sksl!("20");
const SKSL_1D_BLUR_28: &[u8] = blur_1d_sksl!("28");

const SKSL_2D_BLUR_4: &[u8] = blur_2d_sksl!("4");
const SKSL_2D_BLUR_8: &[u8] = blur_2d_sksl!("8");
const SKSL_2D_BLUR_12: &[u8] = blur_2d_sksl!("12");
const SKSL_2D_BLUR_16: &[u8] = blur_2d_sksl!("16");
const SKSL_2D_BLUR_20: &[u8] = blur_2d_sksl!("20");
const SKSL_2D_BLUR_28: &[u8] = blur_2d_sksl!("28");

const SKSL_BLEND: &[u8] = concat!(
    "uniform shader s, d;",
    "uniform blender b;",
    "half4 main(float2 xy) {",
    "return b.eval(s.eval(xy), d.eval(xy));",
    "}\0"
)
.as_bytes();

const SKSL_LERP: &[u8] = concat!(
    "uniform colorFilter cf0;",
    "uniform colorFilter cf1;",
    "uniform half weight;",
    "half4 main(half4 color) {",
    "return mix(cf0.eval(color), cf1.eval(color), weight);",
    "}\0"
)
.as_bytes();

const SKSL_MATRIX_CONV_UNIFORMS: &[u8] = concat!(
    "const int kMaxKernelSize = 28 / 4;",
    "uniform half4 kernel[kMaxKernelSize];",
    matrix_conv_header_sksl!(),
    "half4 k4 = kernel[i];",
    "for (int j = 0; j < 4; ++j) {",
    "if (kernelPos.y >= size.y) { break; }",
    "half k = k4[j];",
    matrix_conv_accumulate_sksl!(),
    "}",
    matrix_conv_footer_sksl!()
)
.as_bytes();

const SKSL_MATRIX_CONV_TEX_SM: &[u8] = matrix_conv_tex_sksl!("64");
const SKSL_MATRIX_CONV_TEX_LG: &[u8] = matrix_conv_tex_sksl!("256");

const SKSL_DECAL: &[u8] = concat!(
    "uniform shader image;",
    "uniform float4 decalBounds;",
    "half4 main(float2 coord) {",
    "return sk_decal(image, coord, decalBounds);",
    "}\0"
)
.as_bytes();

const SKSL_DISPLACEMENT: &[u8] = concat!(
    "uniform shader displMap;",
    "uniform shader colorMap;",
    "uniform float2 scale;",
    "uniform half4 xSelect;",
    "uniform half4 ySelect;",
    "half4 main(float2 coord) {",
    "return sk_displacement(displMap, colorMap, coord, scale, xSelect, ySelect);",
    "}\0"
)
.as_bytes();

const SKSL_LIGHTING: &[u8] = concat!(
    "uniform shader normalMap;",
    "uniform half4 materialAndLightType;",
    "uniform half4 lightPosAndSpotFalloff;",
    "uniform half4 lightDirAndSpotCutoff;",
    "uniform half3 lightColor;",
    "half4 main(float2 coord) {",
    "return sk_lighting(normalMap, coord,",
    "materialAndLightType.x,",
    "materialAndLightType.y,",
    "materialAndLightType.z,",
    "materialAndLightType.w,",
    "lightPosAndSpotFalloff.xyz,",
    "lightPosAndSpotFalloff.w,",
    "lightDirAndSpotCutoff.xyz,",
    "lightDirAndSpotCutoff.w,",
    "lightColor);",
    "}\0"
)
.as_bytes();

const SKSL_LINEAR_MORPHOLOGY: &[u8] = concat!(
    "uniform shader child;",
    "uniform half2 offset;",
    "uniform half flip;",
    "uniform int radius;",
    "half4 main(float2 coord) {",
    "return sk_linear_morphology(child, coord, offset, flip, radius);",
    "}\0"
)
.as_bytes();

const SKSL_MAGNIFIER: &[u8] = concat!(
    "uniform shader src;",
    "uniform float4 lensBounds;",
    "uniform float4 zoomXform;",
    "uniform float2 invInset;",
    "half4 main(float2 coord) {",
    "return sk_magnifier(src, coord, lensBounds, zoomXform, invInset);",
    "}\0"
)
.as_bytes();

const SKSL_NORMAL: &[u8] = concat!(
    "uniform shader alphaMap;",
    "uniform float4 edgeBounds;",
    "uniform half negSurfaceDepth;",
    "half4 main(float2 coord) {",
    "return sk_normal(alphaMap, coord, edgeBounds, negSurfaceDepth);",
    "}\0"
)
.as_bytes();

const SKSL_SPARSE_MORPHOLOGY: &[u8] = concat!(
    "uniform shader child;",
    "uniform half2 offset;",
    "uniform half flip;",
    "half4 main(float2 coord) {",
    "return sk_sparse_morphology(child, coord, offset, flip);",
    "}\0"
)
.as_bytes();

const SKSL_ARITHMETIC: &[u8] = concat!(
    "uniform half4 k;",
    "uniform half pmClamp;",
    "half4 main(half4 src, half4 dst) {",
    "return sk_arithmetic_blend(src, dst, k, pmClamp);",
    "}\0"
)
.as_bytes();

const SKSL_HIGH_CONTRAST: &[u8] = concat!(
    "uniform half grayscale, invertStyle, contrast;",
    "half4 main(half4 color) {",
    "return half4(sk_high_contrast(color.rgb, grayscale, invertStyle, contrast), color.a);",
    "}\0"
)
.as_bytes();

const SKSL_LUMA: &[u8] = concat!(
    "half4 main(half4 color) {",
    "return sk_luma(color.rgb);",
    "}\0"
)
.as_bytes();

const SKSL_OVERDRAW: &[u8] = concat!(
    "uniform half4 color0, color1, color2, color3, color4, color5;",
    "half4 main(half4 color) {",
    "return sk_overdraw(color.a, color0, color1, color2, color3, color4, color5);",
    "}\0"
)
.as_bytes();

/// Returns the `KnownRuntimeEffectSpec` (target kind + exact SkSL source) for a `StableKey`.
/// Returns `None` for `StableKey::Invalid`.
pub const fn get_known_runtime_effect_spec(key: StableKey) -> Option<KnownRuntimeEffectSpec> {
    let (target, sksl_cstr) = match key {
        StableKey::Invalid => return None,

        // Shaders
        StableKey::Blur1D4 => (RuntimeEffectTarget::Shader, SKSL_1D_BLUR_4),
        StableKey::Blur1D8 => (RuntimeEffectTarget::Shader, SKSL_1D_BLUR_8),
        StableKey::Blur1D12 => (RuntimeEffectTarget::Shader, SKSL_1D_BLUR_12),
        StableKey::Blur1D16 => (RuntimeEffectTarget::Shader, SKSL_1D_BLUR_16),
        StableKey::Blur1D20 => (RuntimeEffectTarget::Shader, SKSL_1D_BLUR_20),
        StableKey::Blur1D28 => (RuntimeEffectTarget::Shader, SKSL_1D_BLUR_28),
        StableKey::Blur2D4 => (RuntimeEffectTarget::Shader, SKSL_2D_BLUR_4),
        StableKey::Blur2D8 => (RuntimeEffectTarget::Shader, SKSL_2D_BLUR_8),
        StableKey::Blur2D12 => (RuntimeEffectTarget::Shader, SKSL_2D_BLUR_12),
        StableKey::Blur2D16 => (RuntimeEffectTarget::Shader, SKSL_2D_BLUR_16),
        StableKey::Blur2D20 => (RuntimeEffectTarget::Shader, SKSL_2D_BLUR_20),
        StableKey::Blur2D28 => (RuntimeEffectTarget::Shader, SKSL_2D_BLUR_28),
        StableKey::Blend => (RuntimeEffectTarget::Shader, SKSL_BLEND),
        StableKey::Decal => (RuntimeEffectTarget::Shader, SKSL_DECAL),
        StableKey::Displacement => (RuntimeEffectTarget::Shader, SKSL_DISPLACEMENT),
        StableKey::Lighting => (RuntimeEffectTarget::Shader, SKSL_LIGHTING),
        StableKey::LinearMorphology => (RuntimeEffectTarget::Shader, SKSL_LINEAR_MORPHOLOGY),
        StableKey::Magnifier => (RuntimeEffectTarget::Shader, SKSL_MAGNIFIER),
        StableKey::MatrixConvUniforms => (RuntimeEffectTarget::Shader, SKSL_MATRIX_CONV_UNIFORMS),
        StableKey::MatrixConvTexSm => (RuntimeEffectTarget::Shader, SKSL_MATRIX_CONV_TEX_SM),
        StableKey::MatrixConvTexLg => (RuntimeEffectTarget::Shader, SKSL_MATRIX_CONV_TEX_LG),
        StableKey::Normal => (RuntimeEffectTarget::Shader, SKSL_NORMAL),
        StableKey::SparseMorphology => (RuntimeEffectTarget::Shader, SKSL_SPARSE_MORPHOLOGY),

        // Blenders
        StableKey::Arithmetic => (RuntimeEffectTarget::Blender, SKSL_ARITHMETIC),

        // Color Filters
        StableKey::HighContrast => (RuntimeEffectTarget::ColorFilter, SKSL_HIGH_CONTRAST),
        StableKey::Lerp => (RuntimeEffectTarget::ColorFilter, SKSL_LERP),
        StableKey::Luma => (RuntimeEffectTarget::ColorFilter, SKSL_LUMA),
        StableKey::Overdraw => (RuntimeEffectTarget::ColorFilter, SKSL_OVERDRAW),
    };

    Some(KnownRuntimeEffectSpec {
        stable_key: key,
        target,
        sksl_cstr,
    })
}

/// Returns the 0-based cache slot index for a valid `StableKey` (`0..StableKey::COUNT`).
#[inline]
pub const fn stable_key_slot_index(key: StableKey) -> usize {
    (key as u32 - StableKey::START) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stable_key_ranges() {
        assert!(!is_skia_known_runtime_effect(499));
        assert!(is_skia_known_runtime_effect(500));
        assert!(is_skia_known_runtime_effect(528));
        assert!(!is_skia_known_runtime_effect(529));

        assert!(!is_viable_user_defined_known_runtime_effect(999));
        assert!(is_viable_user_defined_known_runtime_effect(1000));
        assert!(is_viable_user_defined_known_runtime_effect(1099));
        assert!(!is_viable_user_defined_known_runtime_effect(1100));

        assert!(!is_user_defined_runtime_effect(1099));
        assert!(is_user_defined_runtime_effect(1100));
        assert!(is_user_defined_runtime_effect(5000));
    }

    #[test]
    fn test_all_known_effects_have_valid_minified_sksl() {
        assert_eq!(StableKey::COUNT, 29);
        assert!(get_known_runtime_effect_spec(StableKey::Invalid).is_none());
        assert!(maybe_known_runtime_effect_key(StableKey::Invalid as u32).is_none());

        for raw in (StableKey::START + 1)..=StableKey::LAST {
            let key = StableKey::from_raw(raw).expect("valid StableKey");
            assert_eq!(maybe_known_runtime_effect_key(raw), Some(key));
            let spec = get_known_runtime_effect_spec(key).expect("spec exists");
            assert_eq!(spec.stable_key, key);
            assert_eq!(*spec.sksl_cstr.last().unwrap(), 0u8);
            let s = spec.sksl_str();
            // Matches SkMakeRuntimeEffect SK_DEBUG minification assertion:
            assert!(!s.contains("//"), "key {key:?} contains //");
            assert!(!s.contains("    "), "key {key:?} contains 4 spaces");
            assert!(s.contains("main("), "key {key:?} missing main(");
        }
    }

    #[test]
    fn test_blur_and_matrix_conv_formatting_exact() {
        let b1_16 = get_known_runtime_effect_spec(StableKey::Blur1D16).unwrap();
        assert_eq!(b1_16.target, RuntimeEffectTarget::Shader);
        assert!(b1_16.sksl_str().starts_with(
            "const int kMaxUniformKernelSize = 28 / 2;const int kMaxLoopLimit = 16 / 2;"
        ));

        let b2_28 = get_known_runtime_effect_spec(StableKey::Blur2D28).unwrap();
        assert_eq!(b2_28.target, RuntimeEffectTarget::Shader);
        assert!(b2_28.sksl_str().starts_with(
            "const int kMaxUniformKernelSize = 28 / 4;const int kMaxUniformOffsetsSize = 2*kMaxUniformKernelSize;const int kMaxLoopLimit = 28 / 4;"
        ));

        let mc_u = get_known_runtime_effect_spec(StableKey::MatrixConvUniforms).unwrap();
        assert!(mc_u.sksl_str().starts_with("const int kMaxKernelSize = 28 / 4;"));
        let mc_sm = get_known_runtime_effect_spec(StableKey::MatrixConvTexSm).unwrap();
        assert!(mc_sm.sksl_str().starts_with("const int kMaxKernelSize = 64;"));
        let mc_lg = get_known_runtime_effect_spec(StableKey::MatrixConvTexLg).unwrap();
        assert!(mc_lg.sksl_str().starts_with("const int kMaxKernelSize = 256;"));

        assert_eq!(
            get_known_runtime_effect_spec(StableKey::Arithmetic).unwrap().target,
            RuntimeEffectTarget::Blender
        );
        assert_eq!(
            get_known_runtime_effect_spec(StableKey::Lerp).unwrap().target,
            RuntimeEffectTarget::ColorFilter
        );
        assert_eq!(
            get_known_runtime_effect_spec(StableKey::HighContrast).unwrap().target,
            RuntimeEffectTarget::ColorFilter
        );
        assert_eq!(
            get_known_runtime_effect_spec(StableKey::Luma).unwrap().target,
            RuntimeEffectTarget::ColorFilter
        );
        assert_eq!(
            get_known_runtime_effect_spec(StableKey::Overdraw).unwrap().target,
            RuntimeEffectTarget::ColorFilter
        );
    }
}
