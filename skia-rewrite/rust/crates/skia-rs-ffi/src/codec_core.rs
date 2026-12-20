//! C++/Rust FFI bindings for `skia-rs-codec-core` (`P2.1`).

use std::ffi::{c_char, c_void};

use skia_rs_codec_core::{
    android_codec::{
        self, AndroidPixelsValidation, NativeScalingPlan, SampledDecodeParams, ScaledSubsetPlan,
    },
    codec::{self, ColorXformPlan, FillIncompletePlan, GeneratorInfoAdjust, ZeroRectPlan},
    encoded_info, encoder,
    frame_holder::{self, FrameDependencyResult, FrameInfoFields, FrameSummary},
    mask_swizzler::{self, MaskSwizzleProcId},
    palette, pixmap_utils, sampler,
    swizzler::{self, SwizzleProcId, SwizzlerSampleXResult},
    types::{
        CodecResult, DisposalMethod, EncodedAlpha, EncodedColor, EncodedImageFormat, EncodedOrigin,
        ScanlineOrder, ZeroInitialized,
    },
};
use skia_rs_color::image_info::{AlphaType, ColorType};
use skia_rs_color::masks::Masks;
use skia_rs_geometry::{IRect, ISize};

#[inline]
unsafe fn opt_irect(ptr: *const IRect) -> Option<IRect> {
    if ptr.is_null() {
        None
    } else {
        Some(*ptr)
    }
}

// ============================================================================
// SkColorPalette
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_color_palette_copy(
    dst: *mut u32,
    src: *const u32,
    count: i32,
) -> bool {
    if count <= 0 {
        return count == 0;
    }
    if dst.is_null() || src.is_null() {
        return false;
    }
    let n = count as usize;
    let dst_slice = std::slice::from_raw_parts_mut(dst, n);
    let src_slice = std::slice::from_raw_parts(src, n);
    palette::copy_palette(dst_slice, src_slice, n)
}

// ============================================================================
// SkEncodedInfo
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_encoded_info_make_image_info_types(
    color: i32,
    alpha: i32,
    pmcolor_is_bgra: bool,
    out_ct: *mut i32,
    out_at: *mut i32,
) -> bool {
    let (Some(c), Some(a)) = (EncodedColor::from_i32(color), EncodedAlpha::from_i32(alpha)) else {
        return false;
    };
    let (ct, at) = encoded_info::make_image_info_types(c, a, pmcolor_is_bgra);
    if !out_ct.is_null() {
        *out_ct = ct as i32;
    }
    if !out_at.is_null() {
        *out_at = at as i32;
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_encoded_info_verify_color(
    color: i32,
    alpha: i32,
    bits_per_component: i32,
) -> bool {
    let (Some(c), Some(a)) = (EncodedColor::from_i32(color), EncodedAlpha::from_i32(alpha)) else {
        return false;
    };
    encoded_info::verify_color(c, a, bits_per_component)
}

// ============================================================================
// SkSampler
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sampler_fill(
    color_type: i32,
    width: i32,
    num_rows: i32,
    dst: *mut u8,
    row_bytes: usize,
    zero_init: i32,
) {
    if dst.is_null() || width <= 0 || num_rows <= 0 {
        return;
    }
    let Some(ct) = ColorType::from_i32(color_type) else {
        return;
    };
    let zi = ZeroInitialized::from_i32(zero_init).unwrap_or(ZeroInitialized::No);
    if zi == ZeroInitialized::Yes && sampler::fill_is_zero_bytes(ct) {
        return;
    }
    let row_fill = sampler::fill_row_bytes(ct, width as usize);
    let total_len = ((num_rows as usize) - 1) * row_bytes + row_fill;
    let slice = std::slice::from_raw_parts_mut(dst, total_len);
    sampler::fill(ct, width, num_rows, slice, row_bytes, zi);
}

// ============================================================================
// SkSwizzler
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsSwizzlerInit {
    pub fast_proc_id: i32,
    pub slow_proc_id: i32,
    pub src_offset: i32,
    pub src_width: i32,
    pub dst_offset: i32,
    pub dst_width: i32,
    pub src_bpp: i32,
    pub dst_bpp: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsMaskSwizzlerInit {
    pub proc_id: i32,
    pub src_offset: i32,
    pub subset_width: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_swizzler_select_simple(
    src_bpp: i32,
    dst_ct: i32,
    dst_width: i32,
    subset: *const IRect,
    frame: *const IRect,
    out_init: *mut SkiaRsSwizzlerInit,
) -> bool {
    let Some(ct) = ColorType::from_i32(dst_ct) else {
        return false;
    };
    let Some(init) = swizzler::select_simple_swizzler(
        src_bpp,
        ct,
        dst_width,
        opt_irect(subset),
        opt_irect(frame),
    ) else {
        return false;
    };
    if !out_init.is_null() {
        *out_init = SkiaRsSwizzlerInit {
            fast_proc_id: init.fast_proc_id,
            slow_proc_id: init.slow_proc_id,
            src_offset: init.src_offset,
            src_width: init.src_width,
            dst_offset: init.dst_offset,
            dst_width: init.dst_width,
            src_bpp: init.src_bpp,
            dst_bpp: init.dst_bpp,
        };
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_swizzler_select(
    encoded_color: i32,
    encoded_alpha: i32,
    encoded_bpc: u8,
    has_ctable: bool,
    dst_ct: i32,
    dst_at: i32,
    dst_width: i32,
    zero_init: i32,
    subset: *const IRect,
    frame: *const IRect,
    out_init: *mut SkiaRsSwizzlerInit,
) -> bool {
    let (Some(ec), Some(ea), Some(ct), Some(at), Some(zi)) = (
        EncodedColor::from_i32(encoded_color),
        EncodedAlpha::from_i32(encoded_alpha),
        ColorType::from_i32(dst_ct),
        AlphaType::from_i32(dst_at),
        ZeroInitialized::from_i32(zero_init),
    ) else {
        return false;
    };
    let Some(init) = swizzler::select_swizzler(
        ec,
        ea,
        encoded_bpc,
        has_ctable,
        ct,
        at,
        dst_width,
        zi,
        opt_irect(subset),
        opt_irect(frame),
    ) else {
        return false;
    };
    if !out_init.is_null() {
        *out_init = SkiaRsSwizzlerInit {
            fast_proc_id: init.fast_proc_id,
            slow_proc_id: init.slow_proc_id,
            src_offset: init.src_offset,
            src_width: init.src_width,
            dst_offset: init.dst_offset,
            dst_width: init.dst_width,
            src_bpp: init.src_bpp,
            dst_bpp: init.dst_bpp,
        };
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_swizzler_compute_sample_x(
    sample_x: i32,
    src_offset: i32,
    dst_offset: i32,
    src_width: i32,
    dst_width: i32,
    src_bpp: i32,
    dst_bpp: i32,
    has_fast_proc: bool,
) -> SwizzlerSampleXResult {
    swizzler::compute_sample_x(
        sample_x,
        src_offset,
        dst_offset,
        src_width,
        dst_width,
        src_bpp,
        dst_bpp,
        has_fast_proc,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_swizzler_run(
    proc_id: i32,
    dst: *mut u8,
    src: *const u8,
    dst_width: i32,
    bpp: i32,
    delta_src: i32,
    offset: i32,
    ctable: *const u32,
    pmcolor_is_bgra: bool,
) {
    if dst.is_null() || src.is_null() || dst_width <= 0 || bpp <= 0 {
        return;
    }
    let Some(proc) = SwizzleProcId::from_i32(proc_id) else {
        return;
    };
    let w = dst_width as usize;
    let bpp_u = bpp as usize;
    let delta_u = delta_src as usize;
    let off_u = offset as usize;

    let dst_len = w * proc.dst_bytes_per_pixel(bpp_u);
    let src_len = if proc.is_bit_packed() {
        (off_u + (w - 1) * delta_u + bpp_u - 1) / 8 + 1
    } else {
        off_u + (w - 1) * delta_u + bpp_u
    };

    let dst_slice = std::slice::from_raw_parts_mut(dst, dst_len);
    let src_slice = std::slice::from_raw_parts(src, src_len);
    let ct_len = proc.ctable_len(bpp_u);
    let ctable_slice = if ct_len > 0 && !ctable.is_null() {
        std::slice::from_raw_parts(ctable, ct_len)
    } else {
        &[]
    };

    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        swizzler::swizzle_row_avx2(
            proc,
            dst_slice,
            src_slice,
            w,
            bpp_u,
            delta_u,
            off_u,
            ctable_slice,
            pmcolor_is_bgra,
        );
        return;
    }

    swizzler::swizzle_row(
        proc,
        dst_slice,
        src_slice,
        w,
        bpp_u,
        delta_u,
        off_u,
        ctable_slice,
        pmcolor_is_bgra,
    );
}

// ============================================================================
// SkMaskSwizzler
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mask_swizzler_select(
    dst_ct: i32,
    dst_at: i32,
    dst_width: i32,
    src_is_opaque: bool,
    bits_per_pixel: u32,
    subset: *const IRect,
    out_init: *mut SkiaRsMaskSwizzlerInit,
) -> bool {
    let (Some(ct), Some(at)) = (ColorType::from_i32(dst_ct), AlphaType::from_i32(dst_at)) else {
        return false;
    };
    let Some(init) = mask_swizzler::select_mask_swizzler(
        ct,
        at,
        dst_width,
        src_is_opaque,
        bits_per_pixel,
        opt_irect(subset),
    ) else {
        return false;
    };
    if !out_init.is_null() {
        *out_init = SkiaRsMaskSwizzlerInit {
            proc_id: init.proc_id,
            src_offset: init.src_offset,
            subset_width: init.subset_width,
        };
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mask_swizzler_compute_sample_x(
    src_offset: i32,
    subset_width: i32,
    sample_x: i32,
    out_x0: *mut i32,
    out_dst_width: *mut i32,
) {
    let (x0, dst_w) = mask_swizzler::compute_mask_sample_x(src_offset, subset_width, sample_x);
    if !out_x0.is_null() {
        *out_x0 = x0;
    }
    if !out_dst_width.is_null() {
        *out_dst_width = dst_w;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mask_swizzler_run(
    proc_id: i32,
    dst: *mut u8,
    src: *const u8,
    width: i32,
    masks: *const Masks,
    start_x: u32,
    sample_x: u32,
) {
    if dst.is_null() || src.is_null() || masks.is_null() || width <= 0 {
        return;
    }
    let Some(proc) = MaskSwizzleProcId::from_i32(proc_id) else {
        return;
    };
    let w = width as usize;
    let sx = start_x as usize;
    let step = sample_x as usize;
    let dst_len = w * proc.dst_bytes_per_pixel();
    let src_bpp = proc.src_bytes_per_pixel();
    let src_len = (sx + (w - 1) * step) * src_bpp + src_bpp;

    let dst_slice = std::slice::from_raw_parts_mut(dst, dst_len);
    let src_slice = std::slice::from_raw_parts(src, src_len);
    #[cfg(target_arch = "x86_64")]
    if step == 1 && std::is_x86_feature_detected!("avx2") {
        mask_swizzler::swizzle_mask_row_avx2(proc, dst_slice, src_slice, w, &*masks, sx, step);
        return;
    }
    mask_swizzler::swizzle_mask_row(proc, dst_slice, src_slice, w, &*masks, sx, step);
}

// ============================================================================
// SkCodec / SkFrame / SkFrameHolder / SkCodecImageGenerator
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_codec_result_to_string(result: i32) -> *const c_char {
    codec::result_to_cstr(result).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_is_valid_selection_policy(policy: i32) -> bool {
    codec::is_valid_selection_policy(policy)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_codec_classify_decoder_id(id: *const u8, len: usize) -> i32 {
    let bytes = if id.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(id, len)
    };
    codec::classify_decoder_id(bytes) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_no_decoder_match_result(bytes_read: usize) -> i32 {
    codec::no_decoder_match_result(bytes_read) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_conversion_supported(
    encoded_color: i32,
    dst_ct: i32,
    dst_at: i32,
    src_is_opaque: bool,
) -> bool {
    let (Some(ec), Some(ct), Some(at)) = (
        EncodedColor::from_i32(encoded_color),
        ColorType::from_i32(dst_ct),
        AlphaType::from_i32(dst_at),
    ) else {
        return false;
    };
    codec::conversion_supported(ec, ct, at, src_is_opaque)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_codec_select_xform_format(
    color_type: i32,
    for_color_table: bool,
    pmcolor_is_rgba: bool,
    out_format: *mut i32,
) -> bool {
    let Some(ct) = ColorType::from_i32(color_type) else {
        return false;
    };
    let Some(fmt) = codec::select_xform_format(ct, for_color_table, pmcolor_is_rgba) else {
        return false;
    };
    if !out_format.is_null() {
        *out_format = fmt;
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_color_type_forces_xform(dst_ct: i32) -> bool {
    ColorType::from_i32(dst_ct).is_some_and(codec::color_type_forces_xform)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_finalize_color_xform(
    encoded_color: i32,
    encoded_alpha: i32,
    dst_ct: i32,
    dst_at: i32,
    pmcolor_is_rgba: bool,
) -> ColorXformPlan {
    let (Some(ec), Some(ea), Some(ct), Some(at)) = (
        EncodedColor::from_i32(encoded_color),
        EncodedAlpha::from_i32(encoded_alpha),
        ColorType::from_i32(dst_ct),
        AlphaType::from_i32(dst_at),
    ) else {
        return ColorXformPlan {
            success: false,
            xform_time: 0,
            dst_xform_format: 0,
            dst_xform_alpha_format: 1,
        };
    };
    codec::finalize_color_xform(ec, ea, ct, at, pmcolor_is_rgba)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_codec_allocate_from_budget(
    budget: *mut usize,
    num_bytes: usize,
) -> bool {
    if budget.is_null() {
        return false;
    }
    codec::allocate_from_budget(&mut *budget, num_bytes)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_compute_zero_rect(
    dst_dims: ISize,
    src_dims: ISize,
    prev_rect: IRect,
    bpp: usize,
    row_bytes: usize,
) -> ZeroRectPlan {
    codec::compute_zero_rect(dst_dims, src_dims, prev_rect, bpp, row_bytes)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_validate_get_pixels(
    dst_ct: i32,
    has_pixels: bool,
    row_bytes: usize,
    min_row_bytes: usize,
) -> i32 {
    let ct = ColorType::from_i32(dst_ct).unwrap_or(ColorType::Unknown);
    codec::validate_get_pixels_params(ct, has_pixels, row_bytes, min_row_bytes) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_codec_validate_start_incremental(
    supports_incremental: bool,
    dst_ct: i32,
    has_pixels: bool,
    dst_dims: ISize,
    subset: *const IRect,
) -> i32 {
    let ct = ColorType::from_i32(dst_ct).unwrap_or(ColorType::Unknown);
    codec::validate_start_incremental_decode(
        supports_incremental,
        ct,
        has_pixels,
        dst_dims,
        opt_irect(subset),
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_codec_validate_start_scanline(
    dst_dims: ISize,
    subset: *const IRect,
    frame_index: i32,
) -> i32 {
    codec::validate_start_scanline_decode(dst_dims, opt_irect(subset), frame_index) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_validate_get_scanlines(
    curr_scanline: i32,
    dst_height: i32,
    count_lines: i32,
) -> bool {
    codec::validate_get_scanlines(curr_scanline, dst_height, count_lines)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_validate_skip_scanlines(
    curr_scanline: i32,
    dst_height: i32,
    count_lines: i32,
) -> bool {
    codec::validate_skip_scanlines(curr_scanline, dst_height, count_lines)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_output_scanline(
    order: i32,
    encoded_height: i32,
    input_scanline: i32,
) -> i32 {
    let Some(ord) = ScanlineOrder::from_i32(order) else {
        return 0;
    };
    codec::output_scanline(ord, encoded_height, input_scanline)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_validate_nonzero_frame_index(
    frame_index: i32,
    has_subset: bool,
    frame_count: i32,
) -> i32 {
    codec::validate_nonzero_frame_index(frame_index, has_subset, frame_count) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_validate_prior_frame_range(
    prior_frame: i32,
    required_frame: i32,
    frame_index: i32,
) -> bool {
    codec::validate_prior_frame_range(prior_frame, required_frame, frame_index)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_classify_prior_frame_disposal(
    disposal: i32,
    prepped_frame_id: i32,
    required_frame: i32,
) -> i32 {
    let disp = DisposalMethod::from_i32(disposal).unwrap_or(DisposalMethod::Keep);
    codec::classify_prior_frame_disposal(disp, prepped_frame_id, required_frame) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_plan_fill_incomplete_image(
    dst_ct: i32,
    dst_width: i32,
    row_bytes: usize,
    zero_init: i32,
    lines_requested: i32,
    lines_decoded: i32,
    has_frame: bool,
    frame_required: i32,
    frame_rect_matches_bounds: bool,
    sampler_fill_width: i32,
    subset_width: i32,
    scanline_order: i32,
) -> FillIncompletePlan {
    let ct = ColorType::from_i32(dst_ct).unwrap_or(ColorType::Unknown);
    let zi = ZeroInitialized::from_i32(zero_init).unwrap_or(ZeroInitialized::No);
    let ord = ScanlineOrder::from_i32(scanline_order).unwrap_or(ScanlineOrder::TopDown);
    codec::plan_fill_incomplete_image(
        ct,
        dst_width,
        row_bytes,
        zi,
        lines_requested,
        lines_decoded,
        has_frame,
        frame_required,
        frame_rect_matches_bounds,
        sampler_fill_width,
        subset_width,
        ord,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_frame_fill_in(
    required_frame: i32,
    duration: i32,
    fully_received: bool,
    has_alpha: bool,
    reported_alpha: i32,
    disposal_method: i32,
    blend: i32,
    frame_rect: IRect,
) -> FrameInfoFields {
    let ra = EncodedAlpha::from_i32(reported_alpha).unwrap_or(EncodedAlpha::Opaque);
    frame_holder::fill_frame_info(
        required_frame,
        duration,
        fully_received,
        has_alpha,
        ra,
        disposal_method,
        blend,
        frame_rect,
    )
}

pub type GetFrameSummaryFn = extern "C" fn(ctx: *const c_void, id: i32) -> FrameSummary;

#[no_mangle]
pub extern "C" fn skia_rs_frame_holder_compute_dependency(
    screen_width: i32,
    screen_height: i32,
    frame: FrameSummary,
    ctx: *const c_void,
    get_frame: GetFrameSummaryFn,
) -> FrameDependencyResult {
    frame_holder::compute_alpha_and_required_frame(screen_width, screen_height, frame, |id| {
        get_frame(ctx, id)
    })
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_adjust_generator_info(
    width: i32,
    height: i32,
    alpha_type: i32,
    origin: i32,
    has_requested_alpha: bool,
    requested_alpha: i32,
) -> GeneratorInfoAdjust {
    let at = AlphaType::from_i32(alpha_type).unwrap_or(AlphaType::Unknown);
    let req = AlphaType::from_i32(requested_alpha).unwrap_or(AlphaType::Unknown);
    let org = EncodedOrigin::from_i32(origin).unwrap_or(EncodedOrigin::TopLeft);
    codec::adjust_generator_info(width, height, at, org, has_requested_alpha, req)
}

#[no_mangle]
pub extern "C" fn skia_rs_codec_is_partial_or_full_success(result: i32) -> bool {
    CodecResult::from_i32(result).is_some_and(codec::is_partial_or_full_success)
}

// ============================================================================
// SkPixmapUtils
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_pixmap_utils_validate_orient(
    src_ct: i32,
    dst_ct: i32,
    src_w: i32,
    src_h: i32,
    dst_w: i32,
    dst_h: i32,
    origin: i32,
    same_addr: bool,
) -> i32 {
    let (Some(sct), Some(dct), Some(org)) = (
        ColorType::from_i32(src_ct),
        ColorType::from_i32(dst_ct),
        EncodedOrigin::from_i32(origin),
    ) else {
        return pixmap_utils::OrientAction::Invalid as i32;
    };
    pixmap_utils::validate_orient(sct, dct, src_w, src_h, dst_w, dst_h, org, same_addr) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_pixmap_utils_swap_wh(size: ISize) -> ISize {
    pixmap_utils::swap_wh(size)
}

// ============================================================================
// SkEncoder
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_encoder_clamp_rows(
    curr_row: i32,
    height: i32,
    num_rows: i32,
    out_clamped: *mut i32,
) -> bool {
    let Some(clamped) = encoder::clamp_encode_rows(curr_row, height, num_rows) else {
        return false;
    };
    if !out_clamped.is_null() {
        *out_clamped = clamped;
    }
    true
}

// ============================================================================
// SkAndroidCodec / SkAndroidCodecAdapter / SkSampledCodec
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_select_kind(format: i32) -> i32 {
    let Some(fmt) = EncodedImageFormat::from_i32(format) else {
        return android_codec::AndroidCodecKind::Unsupported as i32;
    };
    android_codec::select_android_codec_kind(fmt) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_compute_output_color_type(
    requested_ct: i32,
    info_ct: i32,
    info_at: i32,
    bits_per_component: u8,
    color_depth: u8,
    pmcolor_is_bgra: bool,
) -> i32 {
    let req = ColorType::from_i32(requested_ct).unwrap_or(ColorType::Unknown);
    let ict = ColorType::from_i32(info_ct).unwrap_or(ColorType::Unknown);
    let iat = AlphaType::from_i32(info_at).unwrap_or(AlphaType::Unknown);
    android_codec::compute_output_color_type(
        req,
        ict,
        iat,
        bits_per_component,
        color_depth,
        pmcolor_is_bgra,
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_compute_output_alpha_type(
    info_at: i32,
    requested_unpremul: bool,
) -> i32 {
    let iat = AlphaType::from_i32(info_at).unwrap_or(AlphaType::Unknown);
    android_codec::compute_output_alpha_type(iat, requested_unpremul) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_supports_output_color_space(output_ct: i32) -> bool {
    ColorType::from_i32(output_ct).is_some_and(android_codec::supports_output_color_space)
}

pub type IsAnimatedWebpFn = extern "C" fn(ctx: *const c_void) -> bool;
pub type GetSampledDimsFn = extern "C" fn(ctx: *const c_void, sample_size: i32) -> ISize;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_codec_compute_sample_size(
    orig_dims: ISize,
    desired_size: *mut ISize,
    is_webp: bool,
    ctx: *const c_void,
    is_animated_webp: IsAnimatedWebpFn,
    get_sampled_dims: GetSampledDimsFn,
) -> i32 {
    if desired_size.is_null() {
        return 1;
    }
    android_codec::compute_sample_size(
        orig_dims,
        &mut *desired_size,
        is_webp,
        || is_animated_webp(ctx),
        |ss| get_sampled_dims(ctx, ss),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_is_valid_sample_size(sample_size: i32) -> bool {
    android_codec::is_valid_sample_size(sample_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_get_sampled_dimension(
    src_dimension: i32,
    sample_size: i32,
) -> i32 {
    sampler::get_sampled_dimension(src_dimension, sample_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_get_scale_from_sample_size(sample_size: i32) -> f32 {
    sampler::get_scale_from_sample_size(sample_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_android_codec_is_valid_subset(subset: IRect, image_dims: ISize) -> bool {
    sampler::is_valid_subset(subset, image_dims)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_codec_validate_pixels(
    has_pixels: bool,
    row_bytes: usize,
    min_row_bytes: usize,
    codec_dims: ISize,
    subset: *const IRect,
) -> AndroidPixelsValidation {
    android_codec::validate_android_pixels(
        has_pixels,
        row_bytes,
        min_row_bytes,
        codec_dims,
        opt_irect(subset),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_sampled_codec_plan_native_scaling(
    format: i32,
    sample_size: i32,
) -> NativeScalingPlan {
    let fmt = EncodedImageFormat::from_i32(format).unwrap_or(EncodedImageFormat::Png);
    android_codec::plan_native_scaling(fmt, sample_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_sampled_codec_compute_scaled_subset(
    subset: IRect,
    sample_size: i32,
    dst_dims: ISize,
    scaled_size: ISize,
) -> ScaledSubsetPlan {
    android_codec::compute_scaled_subset(subset, sample_size, dst_dims, scaled_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sampled_codec_compute_decode_params(
    native_size: ISize,
    dst_dims: ISize,
    native_sample_size: i32,
    subset: *const IRect,
) -> SampledDecodeParams {
    android_codec::compute_sampled_decode_params(
        native_size,
        dst_dims,
        native_sample_size,
        opt_irect(subset),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_sampled_codec_is_coord_necessary(
    src_coord: i32,
    sample_factor: i32,
    scaled_dim: i32,
) -> bool {
    sampler::is_coord_necessary(src_coord, sample_factor, scaled_dim)
}

#[no_mangle]
pub extern "C" fn skia_rs_sampled_codec_get_dst_coord(src_coord: i32, sample_factor: i32) -> i32 {
    sampler::get_dst_coord(src_coord, sample_factor)
}

#[cfg(all(test, target_arch = "x86_64"))]
mod swizzler_avx2_tests {
    use super::*;
    use skia_rs_color::masks::InputMasks;

    fn pattern_u8(len: usize, seed: u32) -> Vec<u8> {
        let mut s = seed ^ 0xA5A5_1234;
        (0..len)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s >> 16) as u8
            })
            .collect()
    }

    fn src_bpp_for(proc: SwizzleProcId) -> usize {
        match proc {
            SwizzleProcId::BitToGrayscale
            | SwizzleProcId::BitToN32
            | SwizzleProcId::BitTo565
            | SwizzleProcId::BitToF16 => 1,
            SwizzleProcId::SmallIndexTo565 | SwizzleProcId::SmallIndexToN32 => 4,
            SwizzleProcId::Sample1
            | SwizzleProcId::IndexToN32
            | SwizzleProcId::IndexToN32SkipZ
            | SwizzleProcId::IndexTo565
            | SwizzleProcId::GrayToN32
            | SwizzleProcId::FastGrayToN32
            | SwizzleProcId::GrayTo565 => 1,
            SwizzleProcId::Sample2
            | SwizzleProcId::GrayAlphaToN32Unpremul
            | SwizzleProcId::FastGrayAlphaToN32Unpremul
            | SwizzleProcId::GrayAlphaToN32Premul
            | SwizzleProcId::FastGrayAlphaToN32Premul
            | SwizzleProcId::GrayAlphaToN32UnpremulSkipZ
            | SwizzleProcId::FastGrayAlphaToN32UnpremulSkipZ
            | SwizzleProcId::GrayAlphaToN32PremulSkipZ
            | SwizzleProcId::FastGrayAlphaToN32PremulSkipZ
            | SwizzleProcId::GrayAlphaToA8 => 2,
            SwizzleProcId::BgrTo565
            | SwizzleProcId::RgbToRgba
            | SwizzleProcId::RgbToBgra
            | SwizzleProcId::FastRgbToRgba
            | SwizzleProcId::FastRgbToBgra
            | SwizzleProcId::RgbTo565 => 3,
            SwizzleProcId::Copy
            | SwizzleProcId::Sample4
            | SwizzleProcId::RgbaToRgbaPremul
            | SwizzleProcId::RgbaToBgraPremul
            | SwizzleProcId::FastRgbaToRgbaPremul
            | SwizzleProcId::FastRgbaToBgraPremul
            | SwizzleProcId::RgbaToBgraUnpremul
            | SwizzleProcId::FastRgbaToBgraUnpremul
            | SwizzleProcId::RgbaToRgbaPremulSkipZ
            | SwizzleProcId::FastRgbaToRgbaPremulSkipZ
            | SwizzleProcId::RgbaToBgraPremulSkipZ
            | SwizzleProcId::FastRgbaToBgraPremulSkipZ
            | SwizzleProcId::RgbaToBgraUnpremulSkipZ
            | SwizzleProcId::FastRgbaToBgraUnpremulSkipZ
            | SwizzleProcId::Sample4SkipZ
            | SwizzleProcId::CopySkipZ
            | SwizzleProcId::CmykToRgba
            | SwizzleProcId::CmykToBgra
            | SwizzleProcId::FastCmykToRgba
            | SwizzleProcId::FastCmykToBgra
            | SwizzleProcId::CmykTo565 => 4,
            SwizzleProcId::Sample6
            | SwizzleProcId::Rgb16ToRgba
            | SwizzleProcId::Rgb16ToBgra
            | SwizzleProcId::Rgb16To565 => 6,
            SwizzleProcId::Sample8
            | SwizzleProcId::Rgba16ToRgbaUnpremul
            | SwizzleProcId::Rgba16ToRgbaPremul
            | SwizzleProcId::Rgba16ToBgraUnpremul
            | SwizzleProcId::Rgba16ToBgraPremul => 8,
        }
    }

    #[test]
    fn swizzler_all_59_procs_lengths_0_to_67_avx2_parity() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let ctable: Vec<u32> = (0u32..256)
            .map(|i| {
                if i % 17 == 0 {
                    0
                } else {
                    (0xFFu32 << 24) | ((i * 3 & 0xFF) << 16) | ((i * 5 & 0xFF) << 8) | i
                }
            })
            .collect();

        for proc_id in 0..59 {
            let proc = SwizzleProcId::from_i32(proc_id).unwrap();
            let bpp = src_bpp_for(proc);
            let dst_bpp = proc.dst_bytes_per_pixel(bpp);

            for len in 0usize..=67 {
                for &sample_x in &[1usize, 2usize] {
                    let is_fast = matches!(
                        proc,
                        SwizzleProcId::Copy
                            | SwizzleProcId::CopySkipZ
                            | SwizzleProcId::FastGrayToN32
                            | SwizzleProcId::FastGrayAlphaToN32Unpremul
                            | SwizzleProcId::FastGrayAlphaToN32Premul
                            | SwizzleProcId::FastGrayAlphaToN32UnpremulSkipZ
                            | SwizzleProcId::FastGrayAlphaToN32PremulSkipZ
                            | SwizzleProcId::FastRgbToRgba
                            | SwizzleProcId::FastRgbToBgra
                            | SwizzleProcId::FastRgbaToRgbaPremul
                            | SwizzleProcId::FastRgbaToBgraPremul
                            | SwizzleProcId::FastRgbaToBgraUnpremul
                            | SwizzleProcId::FastRgbaToRgbaPremulSkipZ
                            | SwizzleProcId::FastRgbaToBgraPremulSkipZ
                            | SwizzleProcId::FastRgbaToBgraUnpremulSkipZ
                            | SwizzleProcId::FastCmykToRgba
                            | SwizzleProcId::FastCmykToBgra
                    );
                    if is_fast && sample_x != 1 {
                        continue;
                    }
                    let delta_src = bpp * sample_x;
                    let offset = if proc.is_bit_packed() { 0 } else { bpp };
                    let src_len = if len == 0 {
                        offset + bpp + 16
                    } else if proc.is_bit_packed() {
                        (offset + (len - 1) * delta_src + bpp - 1) / 8 + 2
                    } else {
                        offset + (len - 1) * delta_src + bpp + 16
                    };
                    let mut src = pattern_u8(src_len, (proc_id as u32) * 131 + len as u32);
                    // Inject leading zero pixels for SkipZ coverage (0, 1, 7, 8, 9, 17, all-zero)
                    if !proc.is_bit_packed() && len > 0 {
                        let zero_px = (len / 3).min(len);
                        for z in 0..zero_px {
                            let p = offset + z * delta_src;
                            for k in 0..bpp {
                                src[p + k] = 0;
                            }
                        }
                    }

                    let mut dst_scalar = vec![0x5Au8; len * dst_bpp];
                    let mut dst_avx2 = vec![0x5Au8; len * dst_bpp];

                    swizzler::swizzle_row(
                        proc,
                        &mut dst_scalar,
                        &src,
                        len,
                        bpp,
                        delta_src,
                        offset,
                        &ctable,
                        false,
                    );
                    unsafe {
                        swizzler::swizzle_row_avx2(
                            proc,
                            &mut dst_avx2,
                            &src,
                            len,
                            bpp,
                            delta_src,
                            offset,
                            &ctable,
                            false,
                        );
                    }
                    assert_eq!(
                        dst_avx2, dst_scalar,
                        "mismatch proc={proc:?} len={len} sample_x={sample_x}"
                    );
                }
            }
        }

        // Also test BGRX (bpp=4, delta_src=4) with RgbToRgba / RgbToBgra / BgrTo565
        for proc in [
            SwizzleProcId::RgbToRgba,
            SwizzleProcId::RgbToBgra,
            SwizzleProcId::BgrTo565,
        ] {
            let dst_bpp = proc.dst_bytes_per_pixel(4);
            for len in 0usize..=67 {
                let src = pattern_u8(len * 4 + 8, len as u32 + 777);
                let mut dst_scalar = vec![0xA5u8; len * dst_bpp];
                let mut dst_avx2 = vec![0xA5u8; len * dst_bpp];
                swizzler::swizzle_row(proc, &mut dst_scalar, &src, len, 4, 4, 4, &[], false);
                unsafe {
                    swizzler::swizzle_row_avx2(proc, &mut dst_avx2, &src, len, 4, 4, 4, &[], false);
                }
                assert_eq!(dst_avx2, dst_scalar, "BGRX mismatch proc={proc:?} len={len}");
            }
        }
    }

    #[test]
    fn mask_swizzler_all_21_procs_lengths_0_to_67_and_exhaustive_16bit_avx2_parity() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let masks16_list = [
            // RGB565
            Masks::create(
                InputMasks {
                    red: 0xF800,
                    green: 0x07E0,
                    blue: 0x001F,
                    alpha: 0,
                },
                2,
            )
            .unwrap(),
            // RGB555
            Masks::create(
                InputMasks {
                    red: 0x7C00,
                    green: 0x03E0,
                    blue: 0x001F,
                    alpha: 0,
                },
                2,
            )
            .unwrap(),
            // ARGB4444
            Masks::create(
                InputMasks {
                    red: 0x0F00,
                    green: 0x00F0,
                    blue: 0x000F,
                    alpha: 0xF000,
                },
                2,
            )
            .unwrap(),
        ];
        let masks24_list = [
            // BGR
            Masks::create(
                InputMasks {
                    red: 0xFF0000,
                    green: 0x00FF00,
                    blue: 0x0000FF,
                    alpha: 0,
                },
                3,
            )
            .unwrap(),
            // RGB
            Masks::create(
                InputMasks {
                    red: 0x0000FF,
                    green: 0x00FF00,
                    blue: 0xFF0000,
                    alpha: 0,
                },
                3,
            )
            .unwrap(),
        ];
        let masks32_list = [
            // ARGB
            Masks::create(
                InputMasks {
                    red: 0x00FF0000,
                    green: 0x0000FF00,
                    blue: 0x000000FF,
                    alpha: 0xFF000000,
                },
                4,
            )
            .unwrap(),
            // RGBA (no alpha)
            Masks::create(
                InputMasks {
                    red: 0x000000FF,
                    green: 0x0000FF00,
                    blue: 0x00FF0000,
                    alpha: 0,
                },
                4,
            )
            .unwrap(),
            // 10-10-10-2 non-byte-aligned fallback check
            Masks::create(
                InputMasks {
                    red: 0x3FF00000,
                    green: 0x000FFC00,
                    blue: 0x000003FF,
                    alpha: 0xC0000000,
                },
                4,
            )
            .unwrap(),
        ];

        for proc_id in 0..21 {
            let proc = MaskSwizzleProcId::from_i32(proc_id).unwrap();
            let src_bpp = proc.src_bytes_per_pixel();
            let dst_bpp = proc.dst_bytes_per_pixel();
            let mlist: &[Masks] = match src_bpp {
                2 => &masks16_list,
                3 => &masks24_list,
                _ => &masks32_list,
            };
            for masks in mlist {
                for len in 0usize..=67 {
                    let start_x = 1usize;
                    let src = pattern_u8((start_x + len + 4) * src_bpp, proc_id as u32 * 53 + len as u32);
                    let mut dst_scalar = vec![0x3Cu8; len * dst_bpp];
                    let mut dst_avx2 = vec![0x3Cu8; len * dst_bpp];

                    mask_swizzler::swizzle_mask_row(proc, &mut dst_scalar, &src, len, masks, start_x, 1);
                    unsafe {
                        mask_swizzler::swizzle_mask_row_avx2(
                            proc,
                            &mut dst_avx2,
                            &src,
                            len,
                            masks,
                            start_x,
                            1,
                        );
                    }
                    assert_eq!(
                        dst_avx2, dst_scalar,
                        "mask mismatch proc={proc:?} len={len} masks={masks:?}"
                    );
                }
            }
        }

        // Exhaustive all 65,536 u16 values for RGB565 and RGB555!
        let mut all_u16 = Vec::with_capacity(65536 * 2);
        for v in 0u16..=u16::MAX {
            all_u16.extend_from_slice(&v.to_ne_bytes());
        }
        for masks in &masks16_list[..2] {
            for proc in [
                MaskSwizzleProcId::Mask16ToRgbaOpaque,
                MaskSwizzleProcId::Mask16ToBgraOpaque,
                MaskSwizzleProcId::Mask16To565,
            ] {
                let dst_bpp = proc.dst_bytes_per_pixel();
                let mut dst_scalar = vec![0u8; 65536 * dst_bpp];
                let mut dst_avx2 = vec![0u8; 65536 * dst_bpp];
                mask_swizzler::swizzle_mask_row(proc, &mut dst_scalar, &all_u16, 65536, masks, 0, 1);
                unsafe {
                    mask_swizzler::swizzle_mask_row_avx2(
                        proc,
                        &mut dst_avx2,
                        &all_u16,
                        65536,
                        masks,
                        0,
                        1,
                    );
                }
                assert_eq!(dst_avx2, dst_scalar, "exhaustive 16-bit proc={proc:?}");
            }
        }
    }
}
