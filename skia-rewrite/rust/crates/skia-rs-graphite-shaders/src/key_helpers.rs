//! Safe Rust port of `src/gpu/graphite/KeyHelpers.cpp`.
//!
//! Covers all algorithmic uniform math, snippet selection, color-space-transform stage planning,
//! gradient stop packing/padding, image/YUV tiling & inset calculations, clip encoding, and
//! blend-mode dispatch.

use skia_rs_gpu_shared::blend::{
    get_porter_duff_blend_constants, get_reduced_blend_mode_info, BlendMode,
};

use crate::types::{key_gen_flags, BuiltInCodeSnippetID};

pub const SK_SCALAR_NEARLY_ZERO: f32 = 1.0 / (1 << 12) as f32;
pub const INSET_EPSILON: f32 = 1.0 / 512.0;
pub const LINEAR_INSET: f32 = 0.5 + INSET_EPSILON;
pub const LEGACY_IMAGE_LINEAR_INSET: f32 = 0.5 + 0.00001;
pub const LEGACY_YUV_LINEAR_INSET: f32 = 0.5;

/// Max finite IEEE 754 binary16 value (`65504.0f`) used by unclamped `MatrixColorFilterBlock`.
pub const MATRIX_CF_UNCLAMPED_HALF_MAX: f32 = 65504.0;

// ============================================================================
// Gradients
// ============================================================================

/// Discriminants matching `SkShaderBase::GradientType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GradientType {
    None = 0,
    Conical = 1,
    Linear = 2,
    Radial = 3,
    Sweep = 4,
}

impl GradientType {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Conical),
            2 => Some(Self::Linear),
            3 => Some(Self::Radial),
            4 => Some(Self::Sweep),
            _ => None,
        }
    }
}

pub const GRADIENT_INTERNAL_STORAGE_STOPS: usize = 8;

/// Selects the exact `BuiltInCodeSnippetID` for a gradient shader (`GradientShaderBlocks::AddBlock`).
pub const fn select_gradient_snippet(
    grad_type: GradientType,
    num_stops: i32,
    use_storage_buffer: bool,
) -> BuiltInCodeSnippetID {
    match grad_type {
        GradientType::Linear => {
            if num_stops <= 4 {
                BuiltInCodeSnippetID::LinearGradientShader4
            } else if num_stops <= 8 {
                BuiltInCodeSnippetID::LinearGradientShader8
            } else if use_storage_buffer {
                BuiltInCodeSnippetID::LinearGradientShaderBuffer
            } else {
                BuiltInCodeSnippetID::LinearGradientShaderTexture
            }
        }
        GradientType::Radial => {
            if num_stops <= 4 {
                BuiltInCodeSnippetID::RadialGradientShader4
            } else if num_stops <= 8 {
                BuiltInCodeSnippetID::RadialGradientShader8
            } else if use_storage_buffer {
                BuiltInCodeSnippetID::RadialGradientShaderBuffer
            } else {
                BuiltInCodeSnippetID::RadialGradientShaderTexture
            }
        }
        GradientType::Sweep => {
            if num_stops <= 4 {
                BuiltInCodeSnippetID::SweepGradientShader4
            } else if num_stops <= 8 {
                BuiltInCodeSnippetID::SweepGradientShader8
            } else if use_storage_buffer {
                BuiltInCodeSnippetID::SweepGradientShaderBuffer
            } else {
                BuiltInCodeSnippetID::SweepGradientShaderTexture
            }
        }
        GradientType::Conical => {
            if num_stops <= 4 {
                BuiltInCodeSnippetID::ConicalGradientShader4
            } else if num_stops <= 8 {
                BuiltInCodeSnippetID::ConicalGradientShader8
            } else if use_storage_buffer {
                BuiltInCodeSnippetID::ConicalGradientShaderBuffer
            } else {
                BuiltInCodeSnippetID::ConicalGradientShaderTexture
            }
        }
        GradientType::None => BuiltInCodeSnippetID::SolidColorShader,
    }
}

/// Output of `compute_conical_gradient_params` (`add_conical_gradient_uniform_data`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ConicalGradientUniforms {
    pub radius0: f32,
    pub d_radius: f32,
    pub a: f32,
    pub inv_a: f32,
}

/// Exact port of conical gradient parameter math in `add_conical_gradient_uniform_data`.
pub fn compute_conical_gradient_params(
    p0: [f32; 2],
    p1: [f32; 2],
    radius0: f32,
    radius1: f32,
) -> ConicalGradientUniforms {
    let mut d_radius = radius1 - radius0;
    let dx = p1[0] - p0[0];
    let dy = p1[1] - p0[1];
    let dist = (dx * dx + dy * dy).sqrt();
    let is_radial = dist < SK_SCALAR_NEARLY_ZERO;

    let mut a: f32 = 0.0;
    let mut inv_a: f32 = 1.0;
    if !is_radial {
        a = 1.0 - d_radius * d_radius;
        if a.abs() > SK_SCALAR_NEARLY_ZERO {
            inv_a = (1.0f64 / (2.0f64 * (a as f64))) as f32;
        } else {
            a = 0.0;
            inv_a = 0.0;
        }
    } else {
        d_radius = if radius0 > 0.0 { 1.0 } else { -1.0 };
    }

    ConicalGradientUniforms {
        radius0,
        d_radius,
        a,
        inv_a,
    }
}

/// Exact port of internal gradient stop padding in `GradientData` constructor.
/// Copies `colors` and `offsets` (generating uniform offsets if `offsets` is `None`),
/// and extends the remaining slots up to 8 with the last stop's color/offset.
pub fn pad_internal_gradient_stops(
    colors: &[[f32; 4]],
    offsets: Option<&[f32]>,
) -> ([[f32; 4]; 8], [f32; 8]) {
    let num_stops = colors.len().min(GRADIENT_INTERNAL_STORAGE_STOPS);
    let mut out_colors = [[0.0f32; 4]; 8];
    let mut out_offsets = [0.0f32; 8];
    if num_stops == 0 {
        return (out_colors, out_offsets);
    }

    out_colors[..num_stops].copy_from_slice(&colors[..num_stops]);
    if let Some(offs) = offsets {
        out_offsets[..num_stops].copy_from_slice(&offs[..num_stops]);
    } else if num_stops > 1 {
        let denom = (num_stops - 1) as f32;
        for i in 0..num_stops {
            out_offsets[i] = (i as f32) / denom;
        }
    } else {
        out_offsets[0] = 0.0;
    }

    let last_color = out_colors[num_stops - 1];
    let last_offset = out_offsets[num_stops - 1];
    for i in num_stops..GRADIENT_INTERNAL_STORAGE_STOPS {
        out_colors[i] = last_color;
        out_offsets[i] = last_offset;
    }
    (out_colors, out_offsets)
}

/// Exact port of `write_color_and_offset_bufdata`: packs all offsets contiguously followed by
/// all RGBA color floats (total length `5 * num_stops`).
pub fn pack_gradient_buffer_data(
    colors: &[[f32; 4]],
    offsets: Option<&[f32]>,
    dst: &mut [f32],
) {
    let num_stops = colors.len();
    debug_assert!(dst.len() >= num_stops * 5);
    let denom = if num_stops > 1 {
        (num_stops - 1) as f32
    } else {
        1.0
    };
    for i in 0..num_stops {
        let offset = match offsets {
            Some(o) => o[i],
            None => (i as f32) / denom,
        };
        let color_idx = num_stops + i * 4;
        dst[i] = offset;
        dst[color_idx] = colors[i][0];
        dst[color_idx + 1] = colors[i][1];
        dst[color_idx + 2] = colors[i][2];
        dst[color_idx + 3] = colors[i][3];
    }
}

/// Exact port of `make_interpolated_to_dst` intermediate premul check.
/// ColorSpace discriminants matching `SkGradient::Interpolation::ColorSpace`:
/// 2=kLab, 3=kOKLab, 4=kOKLabGamutMap, 5=kLCH, 6=kOKLCH, 7=kOKLCHGamutMap, 9=kHSL, 10=kHWB.
pub const fn gradient_intermediate_is_premul(interp_color_space: i32, in_premul: bool) -> bool {
    match interp_color_space {
        2 | 3 | 4 | 5 | 6 | 7 | 9 | 10 => false,
        _ => in_premul,
    }
}

// ============================================================================
// Image & YUV Image Helpers
// ============================================================================

pub const TILE_MODE_CLAMP: i32 = 0;
pub const TILE_MODE_REPEAT: i32 = 1;
pub const TILE_MODE_MIRROR: i32 = 2;
pub const TILE_MODE_DECAL: i32 = 3;

pub const FILTER_MODE_NEAREST: i32 = 0;
pub const FILTER_MODE_LINEAR: i32 = 1;

/// Exact port of `should_substitute_decal`.
#[inline]
pub const fn should_substitute_decal(
    tile_x: i32,
    tile_y: i32,
    clamp_to_border_support: bool,
) -> bool {
    !clamp_to_border_support && (tile_x == TILE_MODE_DECAL || tile_y == TILE_MODE_DECAL)
}

#[inline]
fn rect_contains_img_size(subset: [f32; 4], img_w: i32, img_h: i32) -> bool {
    // Matches SkRect::contains(SkRect::Make(imgSize)):
    // !r.isEmpty() && !this->isEmpty() && fLeft <= r.fLeft && fTop <= r.fTop &&
    // fRight >= r.fRight && fBottom >= r.fBottom
    let rw = img_w as f32;
    let rh = img_h as f32;
    subset[0] < subset[2]
        && subset[1] < subset[3]
        && rw > 0.0
        && rh > 0.0
        && subset[0] <= 0.0
        && subset[1] <= 0.0
        && subset[2] >= rw
        && subset[3] >= rh
}

/// Exact port of `can_do_tiling_in_hw`.
pub fn can_do_tiling_in_hw(
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    subset: [f32; 4],
    clamp_to_border_support: bool,
) -> bool {
    !should_substitute_decal(tile_x, tile_y, clamp_to_border_support)
        && rect_contains_img_size(subset, img_w, img_h)
}

/// Selects the exact `BuiltInCodeSnippetID` for `ImageShaderBlock::AddBlock`.
pub fn select_image_snippet(
    use_cubic: bool,
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    subset: [f32; 4],
    clamp_to_border_support: bool,
) -> (BuiltInCodeSnippetID, bool) {
    let do_tiling_in_hw =
        !use_cubic && can_do_tiling_in_hw(tile_x, tile_y, img_w, img_h, subset, clamp_to_border_support);
    let id = if do_tiling_in_hw {
        BuiltInCodeSnippetID::HWImageShader
    } else if use_cubic {
        BuiltInCodeSnippetID::CubicImageShader
    } else if tile_x == TILE_MODE_CLAMP && tile_y == TILE_MODE_CLAMP {
        BuiltInCodeSnippetID::ImageShaderClamp
    } else {
        BuiltInCodeSnippetID::ImageShader
    };
    (id, do_tiling_in_hw)
}

/// Exact port of subset inset calculation in `add_clamp_image_uniform_data`.
pub fn compute_clamp_subset_inset(
    subset: [f32; 4],
    filter_mode: i32,
    legacy_linear_inset: bool,
) -> [f32; 4] {
    let inset = if legacy_linear_inset {
        LEGACY_IMAGE_LINEAR_INSET
    } else {
        LINEAR_INSET
    };
    let mut r = subset;
    if filter_mode == FILTER_MODE_NEAREST {
        r[0] = r[0].floor();
        r[1] = r[1].floor();
        r[2] = r[2].ceil();
        r[3] = r[3].ceil();
    }
    [r[0] + inset, r[1] + inset, r[2] - inset, r[3] - inset]
}

/// Exact port of `can_do_yuv_tiling_in_hw`.
pub fn can_do_yuv_tiling_in_hw(
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    uv_w: i32,
    uv_h: i32,
    subset: [f32; 4],
    clamp_to_border_support: bool,
) -> bool {
    if should_substitute_decal(tile_x, tile_y, clamp_to_border_support) {
        return false;
    }
    (rect_contains_img_size(subset, img_w, img_h) && img_w == uv_w && img_h == uv_h)
        || (tile_x == TILE_MODE_CLAMP && tile_y == TILE_MODE_CLAMP)
}

/// Exact port of `no_yuv_swizzle`.
pub fn no_yuv_swizzle(channel_select: &[[f32; 4]; 4]) -> bool {
    channel_select[0][0] == 1.0
        && channel_select[1][0] == 1.0
        && channel_select[2][0] == 1.0
        && channel_select[3][0] == 1.0
}

/// Selects the exact `BuiltInCodeSnippetID` for `YUVImageShaderBlock::AddBlock`.
pub fn select_yuv_image_snippet(
    packed: bool,
    use_cubic: bool,
    do_tiling_in_hw: bool,
    no_swizzle: bool,
) -> BuiltInCodeSnippetID {
    if packed {
        BuiltInCodeSnippetID::PackedYUVImageShader
    } else if do_tiling_in_hw && no_swizzle {
        BuiltInCodeSnippetID::HWYUVNoSwizzleImageShader
    } else if do_tiling_in_hw {
        BuiltInCodeSnippetID::HWYUVImageShader
    } else if use_cubic {
        BuiltInCodeSnippetID::CubicYUVImageShader
    } else {
        BuiltInCodeSnippetID::YUVImageShader
    }
}

/// Exact port of sign-encoded `linearFilterUVInset` in `add_hw_yuv_image_uniform_data` and
/// `add_hw_yuv_no_swizzle_image_uniform_data`.
pub fn encode_hw_yuv_linear_filter_inset(
    mut inset: [f32; 2],
    filter_mode: i32,
    subset: [f32; 4],
    img_w: i32,
    img_h: i32,
    uv_w: i32,
    uv_h: i32,
) -> [f32; 2] {
    if filter_mode == FILTER_MODE_NEAREST {
        inset[0] = -inset[0];
    }
    if !rect_contains_img_size(subset, img_w, img_h) || img_w != uv_w || img_h != uv_h {
        inset[1] = -inset[1];
    }
    inset
}

/// Exact port of subsampled YUV linear filter UV inset calculation in `add_yuv_image_to_key`.
pub fn compute_yuv_subsample_linear_inset(
    subset: [f32; 4],
    ssx: i32,
    ssy: i32,
    legacy_linear_inset: bool,
) -> [f32; 2] {
    let k_inset = if legacy_linear_inset {
        LEGACY_YUV_LINEAR_INSET
    } else {
        LINEAR_INSET
    };
    let scale_x = 1.0f32 / (ssx as f32);
    let scale_y = 1.0f32 / (ssy as f32);
    let subset_uv = [
        subset[0] * scale_x,
        subset[1] * scale_y,
        subset[2] * scale_x,
        subset[3] * scale_y,
    ];
    let i_left = subset_uv[0].floor();
    let i_top = subset_uv[1].floor();
    let i_right = subset_uv[2].ceil();
    let i_bottom = subset_uv[3].ceil();

    let inset_uv = [
        (i_left + k_inset) * (ssx as f32),
        (i_top + k_inset) * (ssy as f32),
        (i_right - k_inset) * (ssx as f32),
        (i_bottom - k_inset) * (ssy as f32),
    ];
    let mut inset_rect = [
        subset[0] + k_inset,
        subset[1] + k_inset,
        subset[2] - k_inset,
        subset[3] - k_inset,
    ];
    // SkRect::intersect: if intersection is non-empty, update inset_rect
    let il = inset_rect[0].max(inset_uv[0]);
    let it = inset_rect[1].max(inset_uv[1]);
    let ir = inset_rect[2].min(inset_uv[2]);
    let ib = inset_rect[3].min(inset_uv[3]);
    if il < ir && it < ib {
        inset_rect = [il, it, ir, ib];
    }
    [
        (inset_rect[0] - subset[0]).max(subset[2] - inset_rect[2]),
        (inset_rect[1] - subset[1]).max(subset[3] - inset_rect[3]),
    ]
}

/// Channel selector vector for a YUVA plane swizzle character (`'r'`, `'g'`, `'b'`, `'a'`).
pub const fn yuv_channel_select_vec(swizzle_ch: u8) -> [f32; 4] {
    match swizzle_ch {
        b'r' => [1.0, 0.0, 0.0, 0.0],
        b'g' => [0.0, 1.0, 0.0, 0.0],
        b'b' => [0.0, 0.0, 1.0, 0.0],
        b'a' => [0.0, 0.0, 0.0, 1.0],
        _ => [0.0, 0.0, 0.0, 0.0],
    }
}

/// Flips a subset vertically for `Origin::kBottomLeft` textures (`add_image_to_key`).
pub fn flip_bottom_left_subset(subset: [f32; 4], height: i32) -> [f32; 4] {
    let h = height as f32;
    [subset[0], h - subset[3], subset[2], h - subset[1]]
}

// ============================================================================
// ColorSpaceTransformBlock (`KeyHelpers.cpp`)
// ============================================================================

/// Exact port of `swizzle_ootf` in `KeyHelpers.cpp`.
pub fn swizzle_ootf(ootf_swizzle: [u8; 4], ootf: Option<[f32; 4]>) -> [f32; 4] {
    let mut encoded = [0.0f32; 4];
    if let Some(o) = ootf {
        encoded[3] = o[3];
        for i in 0..3 {
            match ootf_swizzle[i] {
                b'r' => encoded[i] += o[0],
                b'g' => encoded[i] += o[1],
                b'b' => encoded[i] += o[2],
                b'0' => {}
                _ => {}
            }
        }
    }
    encoded
}

/// Exact port of `swizzle_gamut_transform` in `KeyHelpers.cpp`.
/// Returns a 3x3 row-major matrix `[m00, m01, m02, m10, m11, m12, m20, m21, m22]` matching
/// `SkMatrix::MakeAll(...)`.
pub fn swizzle_gamut_transform(gamut: &[f32; 9], read_swizzle: [u8; 4]) -> [f32; 9] {
    let mut gt = [0.0f32; 9];
    for i in 0..3 {
        let ci = 3 * i;
        match read_swizzle[i] {
            b'r' => {
                gt[0] += gamut[ci];
                gt[1] += gamut[ci + 1];
                gt[2] += gamut[ci + 2];
            }
            b'g' => {
                gt[3] += gamut[ci];
                gt[4] += gamut[ci + 1];
                gt[5] += gamut[ci + 2];
            }
            b'b' => {
                gt[6] += gamut[ci];
                gt[7] += gamut[ci + 1];
                gt[8] += gamut[ci + 2];
            }
            b'0' => {}
            _ => {}
        }
    }
    [
        gt[0], gt[3], gt[6], gt[1], gt[4], gt[7], gt[2], gt[5], gt[8],
    ]
}

/// Transfer function type discriminants matching `skcms_TFType`.
pub const SKCMS_TF_SRGBISH: i32 = 1;
pub const SKCMS_TF_PQISH: i32 = 2;
pub const SKCMS_TF_HLGISH: i32 = 3;
pub const SKCMS_TF_HLGINVISH: i32 = 4;
pub const SKCMS_TF_PQ: i32 = 5;
pub const SKCMS_TF_HLG: i32 = 6;

/// `SkNamedTransferFn::kLinear` coefficients `(g, a, b, c, d, e, f)`.
pub const LINEAR_TF: [f32; 7] = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// Planned single stage of a `ColorSpaceTransformBlock`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum CsXformStage {
    AlphaOnly { mode: f32 },
    PreAlpha { mode: f32 },
    Unpremul,
    ForceOpaque,
    SRGB { gabc: [f32; 4], def: [f32; 3] },
    PQ { abc: [f32; 3], def: [f32; 3] },
    HLG { ootf: [f32; 4], abc: [f32; 3], def: [f32; 3] },
    HLGInv { ootf: [f32; 4], abc: [f32; 3], def: [f32; 3] },
    Gamut { matrix_row_major: [f32; 9] },
    PostAlpha { mode: f32 },
    Premul,
}

impl CsXformStage {
    pub const fn snippet_id(self) -> BuiltInCodeSnippetID {
        match self {
            Self::AlphaOnly { .. } => BuiltInCodeSnippetID::CSXformAlphaOnly,
            Self::PreAlpha { .. } => BuiltInCodeSnippetID::CSXformPreAlpha,
            Self::Unpremul => BuiltInCodeSnippetID::CSXformUnpremul,
            Self::ForceOpaque => BuiltInCodeSnippetID::CSXformForceOpaque,
            Self::SRGB { .. } => BuiltInCodeSnippetID::CSXformSRGB,
            Self::PQ { .. } => BuiltInCodeSnippetID::CSXformPQ,
            Self::HLG { .. } => BuiltInCodeSnippetID::CSXformHLG,
            Self::HLGInv { .. } => BuiltInCodeSnippetID::CSXformHLGInv,
            Self::Gamut { .. } => BuiltInCodeSnippetID::CSXformGamut,
            Self::PostAlpha { .. } => BuiltInCodeSnippetID::CSXformPostAlpha,
            Self::Premul => BuiltInCodeSnippetID::CSXformPremul,
        }
    }
}

/// Input parameters for `plan_csxform_stages` (unpacked `ColorSpaceTransformData`).
#[derive(Copy, Clone, Debug)]
pub struct CsXformInput {
    pub is_alpha_only: bool,
    pub read_swizzle: [u8; 4],
    pub key_gen_flags: u8,
    pub unpremul: bool,
    pub linearize: bool,
    pub src_ootf_flag: bool,
    pub gamut_transform: bool,
    pub dst_ootf_flag: bool,
    pub encode: bool,
    pub premul: bool,
    pub src_tf_type: i32,
    pub src_tf: [f32; 7],
    pub dst_tf_inv_type: i32,
    pub dst_tf_inv: [f32; 7],
    pub src_ootf: [f32; 4],
    pub dst_ootf: [f32; 4],
    pub src_to_dst_matrix: [f32; 9],
}

fn build_xfer_stage(
    tf_type: i32,
    tf: [f32; 7],
    ootf_swizzle: [u8; 4],
    ootf: Option<[f32; 4]>,
) -> CsXformStage {
    match tf_type {
        SKCMS_TF_SRGBISH => {
            let is_linear = tf
                .iter()
                .zip(LINEAR_TF.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits());
            let g = if is_linear { 0.0 } else { tf[0] };
            CsXformStage::SRGB {
                gabc: [g, tf[1], tf[2], tf[3]],
                def: [tf[4], tf[5], tf[6]],
            }
        }
        SKCMS_TF_PQ | SKCMS_TF_PQISH => CsXformStage::PQ {
            abc: [tf[1], tf[2], tf[3]],
            def: [tf[4], tf[5], tf[6]],
        },
        SKCMS_TF_HLG | SKCMS_TF_HLGISH => CsXformStage::HLG {
            ootf: swizzle_ootf(ootf_swizzle, ootf),
            abc: [tf[1], tf[2], tf[3]],
            def: [tf[4], tf[5], tf[6]],
        },
        SKCMS_TF_HLGINVISH => CsXformStage::HLGInv {
            ootf: swizzle_ootf(ootf_swizzle, ootf),
            abc: [tf[1], tf[2], tf[3]],
            def: [tf[4], tf[5], 1.0 / (tf[6] + 1.0)],
        },
        _ => CsXformStage::SRGB {
            gabc: [0.0, 1.0, 0.0, 0.0],
            def: [0.0, 0.0, 0.0],
        },
    }
}

/// Exact port of `ColorSpaceTransformBlock::AddBlock` stage planning & uniform preparation.
/// If the returned Vec is empty, the caller must emit `BuiltInCodeSnippetID::kPriorOutput`.
pub fn plan_csxform_stages(input: &CsXformInput) -> Vec<CsXformStage> {
    if input.is_alpha_only {
        let r_to_alpha = input.read_swizzle[3] == b'r';
        return vec![CsXformStage::AlphaOnly {
            mode: if r_to_alpha { 1.0 } else { 0.0 },
        }];
    }

    let has_rgb_swizzle = input.read_swizzle[0] != b'r'
        || input.read_swizzle[1] != b'g'
        || input.read_swizzle[2] != b'b';
    let specialize = (input.key_gen_flags & key_gen_flags::SPECIALIZE_COLOR_SPACE_XFORM) != 0;
    let identity_conversion =
        !input.linearize && !input.gamut_transform && !input.encode && !has_rgb_swizzle;

    let mut stages = Vec::with_capacity(5);

    // 1. Pre-alpha
    if specialize {
        if input.read_swizzle[3] == b'1' {
            stages.push(CsXformStage::ForceOpaque);
        } else if input.unpremul {
            stages.push(CsXformStage::Unpremul);
        }
    } else {
        let inline_premul = identity_conversion && input.premul;
        let mode = if input.read_swizzle[3] == b'1' {
            2.0
        } else if input.unpremul {
            -1.0
        } else if inline_premul {
            1.0
        } else {
            0.0
        };
        stages.push(CsXformStage::PreAlpha { mode });
    }

    // 2. Linear transfer function
    if input.linearize {
        stages.push(build_xfer_stage(
            input.src_tf_type,
            input.src_tf,
            input.read_swizzle,
            if input.src_ootf_flag {
                Some(input.src_ootf)
            } else {
                None
            },
        ));
    } else if !specialize && !identity_conversion {
        stages.push(build_xfer_stage(
            SKCMS_TF_SRGBISH,
            LINEAR_TF,
            input.read_swizzle,
            None,
        ));
    }

    // 3. Gamut transform & RGB swizzle
    let specialize_gamut = specialize || identity_conversion;
    if !specialize_gamut || has_rgb_swizzle || input.gamut_transform {
        const IDENTITY_GAMUT: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let src_gamut = if input.gamut_transform {
            &input.src_to_dst_matrix
        } else {
            &IDENTITY_GAMUT
        };
        stages.push(CsXformStage::Gamut {
            matrix_row_major: swizzle_gamut_transform(src_gamut, input.read_swizzle),
        });
    }

    // 4. Encode transfer function
    if input.encode {
        stages.push(build_xfer_stage(
            input.dst_tf_inv_type,
            input.dst_tf_inv,
            *b"rgba",
            if input.dst_ootf_flag {
                Some(input.dst_ootf)
            } else {
                None
            },
        ));
    } else if !specialize && !identity_conversion {
        stages.push(build_xfer_stage(
            SKCMS_TF_SRGBISH,
            LINEAR_TF,
            *b"rgba",
            None,
        ));
    }

    // 5. Post-alpha
    if specialize {
        if input.premul {
            stages.push(CsXformStage::Premul);
        }
    } else if !identity_conversion {
        stages.push(CsXformStage::PostAlpha {
            mode: if input.premul { 0.0 } else { 1.0 },
        });
    }

    stages
}

// ============================================================================
// Analytic Clip & Atlas Clip Helpers
// ============================================================================

/// Exact port of `radiiWithInverse` calculation in `add_analytic_clip_data`.
pub fn encode_analytic_clip_radii(radii: [f32; 4], inverted: bool) -> [f32; 4] {
    let enc = if inverted {
        [1.0f32, 1.0, -1.0, 1.0]
    } else {
        [-1.0f32, 1.0, 1.0, 1.0]
    };
    [
        (radii[0] + 1.0) * enc[0],
        (radii[1] + 1.0) * enc[1],
        (radii[2] + 1.0) * enc[2],
        (radii[3] + 1.0) * enc[3],
    ]
}

/// Exact port of `add_atlas_clip_data` geometry math.
pub fn compute_atlas_clip_uniforms(
    mask_bounds: [i32; 4],
    out_pos: [i32; 2],
    atlas_dims: [i32; 2],
) -> ([f32; 4], [f32; 2], [f32; 2]) {
    let mask_w = (mask_bounds[2] - mask_bounds[0]) as f32;
    let mask_h = (mask_bounds[3] - mask_bounds[1]) as f32;
    let ox = out_pos[0] as f32;
    let oy = out_pos[1] as f32;
    let tex_mask_bounds = [ox - 0.5, oy - 0.5, ox + mask_w + 0.5, oy + mask_h + 0.5];
    let tex_coord_offset = [
        (out_pos[0] - mask_bounds[0]) as f32,
        (out_pos[1] - mask_bounds[1]) as f32,
    ];
    let inv_atlas_size = [1.0 / (atlas_dims[0] as f32), 1.0 / (atlas_dims[1] as f32)];
    (tex_mask_bounds, tex_coord_offset, inv_atlas_size)
}

// ============================================================================
// Blend Mode Dispatch (`AddBlendMode`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum BlendModeSnippet {
    PorterDuff([f32; 4]),
    Hslc([f32; 2]),
    Fixed(BuiltInCodeSnippetID),
}

/// Exact port of `AddBlendMode` dispatch in `KeyHelpers.cpp`.
pub fn classify_blend_mode_snippet(mode: BlendMode) -> BlendModeSnippet {
    let coeffs = get_porter_duff_blend_constants(mode);
    if coeffs.len() == 4 {
        return BlendModeSnippet::PorterDuff([coeffs[0], coeffs[1], coeffs[2], coeffs[3]]);
    }
    if (mode as i32) >= (BlendMode::Hue as i32) {
        let info = get_reduced_blend_mode_info(mode);
        if info.uniform_data.len() == 2 {
            return BlendModeSnippet::Hslc([info.uniform_data[0], info.uniform_data[1]]);
        }
    }
    BlendModeSnippet::Fixed(BuiltInCodeSnippetID::from_fixed_blend(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conical_gradient_cases() {
        // Radial case (p0 == p1)
        let r = compute_conical_gradient_params([0.0, 0.0], [0.0, 0.0], 2.0, 5.0);
        assert_eq!(r.d_radius, 1.0);
        assert_eq!(r.a, 0.0);
        assert_eq!(r.inv_a, 1.0);

        // Linear edge case (dRadius == 1 -> a == 0)
        let lin = compute_conical_gradient_params([0.0, 0.0], [1.0, 0.0], 0.0, 1.0);
        assert_eq!(lin.a, 0.0);
        assert_eq!(lin.inv_a, 0.0);

        // General case (dRadius == 0.5 -> a == 0.75, invA == 1/1.5)
        let gen = compute_conical_gradient_params([0.0, 0.0], [1.0, 0.0], 0.0, 0.5);
        assert!((gen.a - 0.75).abs() < 1e-6);
        assert!((gen.inv_a - (1.0 / 1.5)).abs() < 1e-6);
    }

    #[test]
    fn csxform_planning_specialized_vs_general() {
        let base = CsXformInput {
            is_alpha_only: false,
            read_swizzle: *b"rgba",
            key_gen_flags: 0,
            unpremul: false,
            linearize: false,
            src_ootf_flag: false,
            gamut_transform: false,
            dst_ootf_flag: false,
            encode: false,
            premul: false,
            src_tf_type: SKCMS_TF_SRGBISH,
            src_tf: LINEAR_TF,
            dst_tf_inv_type: SKCMS_TF_SRGBISH,
            dst_tf_inv: LINEAR_TF,
            src_ootf: [0.0; 4],
            dst_ootf: [0.0; 4],
            src_to_dst_matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        };
        // Non-specialized identity -> single PreAlpha(0.0)
        let s_gen = plan_csxform_stages(&base);
        assert_eq!(s_gen, vec![CsXformStage::PreAlpha { mode: 0.0 }]);

        // Specialized identity -> empty (caller emits kPriorOutput)
        let mut spec = base;
        spec.key_gen_flags = key_gen_flags::SPECIALIZE_COLOR_SPACE_XFORM;
        assert!(plan_csxform_stages(&spec).is_empty());

        // Non-specialized with linearize -> 5 stages: PreAlpha, sRGB, Gamut, sRGB(g=0), PostAlpha
        let mut with_lin = base;
        with_lin.linearize = true;
        with_lin.src_tf = [2.2, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let s5 = plan_csxform_stages(&with_lin);
        assert_eq!(s5.len(), 5);
        assert_eq!(s5[0].snippet_id(), BuiltInCodeSnippetID::CSXformPreAlpha);
        assert_eq!(s5[1].snippet_id(), BuiltInCodeSnippetID::CSXformSRGB);
        assert_eq!(s5[2].snippet_id(), BuiltInCodeSnippetID::CSXformGamut);
        assert_eq!(s5[3].snippet_id(), BuiltInCodeSnippetID::CSXformSRGB);
        assert_eq!(s5[4].snippet_id(), BuiltInCodeSnippetID::CSXformPostAlpha);
    }

    #[test]
    fn blend_mode_classification() {
        assert!(matches!(
            classify_blend_mode_snippet(BlendMode::SrcOver),
            BlendModeSnippet::PorterDuff(_)
        ));
        assert!(matches!(
            classify_blend_mode_snippet(BlendMode::Hue),
            BlendModeSnippet::Hslc(_)
        ));
        assert_eq!(
            classify_blend_mode_snippet(BlendMode::Multiply),
            BlendModeSnippet::Fixed(BuiltInCodeSnippetID::FixedBlendMultiply)
        );
    }

    #[test]
    fn analytic_clip_and_atlas_clip() {
        let r_diff = encode_analytic_clip_radii([1.0, 2.0, 3.0, 4.0], false);
        assert_eq!(r_diff, [-2.0, 3.0, 4.0, 5.0]);
        let r_int = encode_analytic_clip_radii([1.0, 2.0, 3.0, 4.0], true);
        assert_eq!(r_int, [2.0, 3.0, -4.0, 5.0]);

        let (bounds, offset, inv) = compute_atlas_clip_uniforms([10, 20, 30, 50], [4, 8], [100, 200]);
        assert_eq!(bounds, [3.5, 7.5, 24.5, 38.5]);
        assert_eq!(offset, [-6.0, -12.0]);
        assert!((inv[0] - 0.01).abs() < 1e-6);
        assert!((inv[1] - 0.005).abs() < 1e-6);
    }
}
