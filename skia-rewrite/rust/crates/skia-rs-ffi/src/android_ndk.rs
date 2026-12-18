//! C++/Rust FFI bindings for `skia-rs-android-ndk` (Sub-Phase 6B `P6B.7`).
//!
//! `unsafe` is strictly confined to this FFI boundary; all logic executes in
//! `#![forbid(unsafe_code)]` Rust inside `skia-rs-android-ndk`.
//!
//! Every `pub` type in this file uses the `AndroidNdk*` prefix so
//! `tools/gen_ffi_headers` has zero global type-name collisions.

use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::slice;

use skia_rs_android_ndk::{
    ahb::{self, AhbFormat},
    audio_oboe::{self, OboeAudioState, OboeCallbackAction, OboePlayerState, OboeStreamCommand},
    fontmgr_ndk::{
        self, ALanguage, AutoAxis, NdkFontRegistry, NdkFontStyle, TypefaceLruCache, VariationCoord,
    },
    gpu_android::{
        self, GaneshAhbSurfaceUsageStatus, GaneshBackendKind, GlBackendFormatKind,
        VkAhbImagePlanError, VkFormatPlanKind,
    },
    log,
    ndk_conversions::{self, Matrix3x3, NdkBitmapFormat, NdkDataSpace, TransferFunction},
    ndk_images::{
        self, AlphaAction, DataSpaceAction, ImageGeneratorNdkState, NdkCompressFormat,
        NdkDecodeStatus, TargetSizePlan,
    },
};

// ============================================================================
// Common slice / byte buffer helpers
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkStrSlice {
    pub ptr: *const u8,
    pub len: usize,
}

impl AndroidNdkStrSlice {
    fn from_str(s: &str) -> Self {
        Self {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null(),
            len: 0,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl AndroidNdkBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_free_bytes(buf: AndroidNdkBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn str_from_ptr_len<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    let bytes = slice::from_raw_parts(ptr, len);
    std::str::from_utf8(bytes).unwrap_or("")
}

#[inline]
unsafe fn str_from_cstr<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    CStr::from_ptr(ptr).to_str().unwrap_or("")
}

// ============================================================================
// 1. Android Logging (`src/ports/SkLog_android.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkLogDispatchPlan {
    pub echo_to_stdout: bool,
    pub android_priority: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_plan_log_dispatch(
    sk_priority: i32,
    debug_to_stdout: bool,
    in_render_engine: bool,
) -> AndroidNdkLogDispatchPlan {
    let p = log::plan_log_dispatch(sk_priority, debug_to_stdout, in_render_engine);
    AndroidNdkLogDispatchPlan {
        echo_to_stdout: p.echo_to_stdout,
        android_priority: p.android_priority,
    }
}

// ============================================================================
// 2. NDK Conversions (`src/ports/SkNDKConversions.cpp`)
// ============================================================================

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkDataSpace {
    Unknown = 0,
    Srgb = 1,
    Scrgb = 2,
    ScrgbLinear = 3,
    SrgbLinear = 4,
    AdobeRgb = 5,
    DisplayP3 = 6,
    Bt2020 = 7,
    Bt709 = 8,
    DciP3 = 9,
}

impl From<NdkDataSpace> for AndroidNdkDataSpace {
    fn from(ds: NdkDataSpace) -> Self {
        match ds {
            NdkDataSpace::Unknown => Self::Unknown,
            NdkDataSpace::Srgb => Self::Srgb,
            NdkDataSpace::Scrgb => Self::Scrgb,
            NdkDataSpace::ScrgbLinear => Self::ScrgbLinear,
            NdkDataSpace::SrgbLinear => Self::SrgbLinear,
            NdkDataSpace::AdobeRgb => Self::AdobeRgb,
            NdkDataSpace::DisplayP3 => Self::DisplayP3,
            NdkDataSpace::Bt2020 => Self::Bt2020,
            NdkDataSpace::Bt709 => Self::Bt709,
            NdkDataSpace::DciP3 => Self::DciP3,
        }
    }
}

impl From<AndroidNdkDataSpace> for NdkDataSpace {
    fn from(ds: AndroidNdkDataSpace) -> Self {
        NdkDataSpace::from_raw(ds as i32)
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AndroidNdkTransferFn {
    pub g: f32,
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AndroidNdkMatrix3x3 {
    pub m00: f32,
    pub m01: f32,
    pub m02: f32,
    pub m10: f32,
    pub m11: f32,
    pub m12: f32,
    pub m20: f32,
    pub m21: f32,
    pub m22: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkAlphaFlagsOut {
    pub flags: u32,
    pub valid: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_to_bitmap_format(sk_color_type: i32) -> i32 {
    ndk_conversions::to_android_bitmap_format(sk_color_type) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_to_color_type(android_bitmap_format: i32) -> i32 {
    ndk_conversions::to_sk_color_type(NdkBitmapFormat::from_raw(android_bitmap_format))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_to_bitmap_alpha_flags(
    sk_alpha_type: i32,
) -> AndroidNdkAlphaFlagsOut {
    let (flags, valid) = ndk_conversions::to_android_bitmap_alpha_flags(sk_alpha_type);
    AndroidNdkAlphaFlagsOut { flags, valid }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_to_data_space(
    is_null: bool,
    has_numerical_and_xyz: bool,
    tf: AndroidNdkTransferFn,
    gamut: AndroidNdkMatrix3x3,
) -> AndroidNdkDataSpace {
    let rtf = TransferFunction {
        g: tf.g,
        a: tf.a,
        b: tf.b,
        c: tf.c,
        d: tf.d,
        e: tf.e,
        f: tf.f,
    };
    let rgamut = Matrix3x3 {
        vals: [
            [gamut.m00, gamut.m01, gamut.m02],
            [gamut.m10, gamut.m11, gamut.m12],
            [gamut.m20, gamut.m21, gamut.m22],
        ],
    };
    ndk_conversions::to_data_space(is_null, has_numerical_and_xyz, &rtf, &rgamut).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_to_color_space(
    data_space: AndroidNdkDataSpace,
    out_tf: *mut AndroidNdkTransferFn,
    out_gamut: *mut AndroidNdkMatrix3x3,
) -> bool {
    if out_tf.is_null() || out_gamut.is_null() {
        return false;
    }
    match ndk_conversions::to_color_space(data_space.into()) {
        Some((tf, gamut)) => {
            *out_tf = AndroidNdkTransferFn {
                g: tf.g,
                a: tf.a,
                b: tf.b,
                c: tf.c,
                d: tf.d,
                e: tf.e,
                f: tf.f,
            };
            *out_gamut = AndroidNdkMatrix3x3 {
                m00: gamut.vals[0][0],
                m01: gamut.vals[0][1],
                m02: gamut.vals[0][2],
                m10: gamut.vals[1][0],
                m11: gamut.vals[1][1],
                m12: gamut.vals[1][2],
                m20: gamut.vals[2][0],
                m21: gamut.vals[2][1],
                m22: gamut.vals[2][2],
            };
            true
        }
        None => false,
    }
}

// ============================================================================
// 3. NDK Image Encoder & Generator (`SkImageEncoder_NDK`, `SkImageGeneratorNDK`)
// ============================================================================

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkCompressFormat {
    Jpeg = 0,
    Png = 1,
    WebpLossy = 2,
    WebpLossless = 3,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkBitmapInfoSpec {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: i32,
    pub alpha_flags: u32,
    pub alpha_valid: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_build_encoder_bitmap_info(
    width: i32,
    height: i32,
    row_bytes: usize,
    sk_color_type: i32,
    sk_alpha_type: i32,
) -> AndroidNdkBitmapInfoSpec {
    let spec = ndk_images::build_encoder_bitmap_info(
        width,
        height,
        row_bytes,
        sk_color_type,
        sk_alpha_type,
    );
    AndroidNdkBitmapInfoSpec {
        width: spec.width,
        height: spec.height,
        stride: spec.stride,
        format: spec.format as i32,
        alpha_flags: spec.alpha_flags,
        alpha_valid: spec.alpha_valid,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_select_webp_compress_format(
    is_lossless: bool,
) -> AndroidNdkCompressFormat {
    match ndk_images::select_webp_compress_format(is_lossless) {
        NdkCompressFormat::Jpeg => AndroidNdkCompressFormat::Jpeg,
        NdkCompressFormat::Png => AndroidNdkCompressFormat::Png,
        NdkCompressFormat::WebpLossy => AndroidNdkCompressFormat::WebpLossy,
        NdkCompressFormat::WebpLossless => AndroidNdkCompressFormat::WebpLossless,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_png_encode_quality() -> i32 {
    ndk_images::PNG_ENCODE_QUALITY
}

/// Opaque Rust state handle for `ImageGeneratorNDK`.
pub struct AndroidNdkImageGeneratorState(ImageGeneratorNdkState);

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkDataSpaceAction {
    KeepCurrent = 0,
    SetRequested = 1,
    RecreateDecoder = 2,
    ResetToDefault = 3,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkAlphaAction {
    Reject = 0,
    KeepDefault = 1,
    RequireUnpremultiplied = 2,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkTargetSizePlan {
    ExactMatch = 0,
    CheckJpegSampleSizes = 1,
    AllowWebpDownscale = 2,
    Reject = 3,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkDecodeStatus {
    Success = 0,
    Incomplete = 1,
    Error = 2,
    Other = 3,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_create() -> *mut AndroidNdkImageGeneratorState {
    Box::into_raw(Box::new(AndroidNdkImageGeneratorState(
        ImageGeneratorNdkState::new(),
    )))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_destroy(
    state: *mut AndroidNdkImageGeneratorState,
) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_plan_data_space(
    state: *const AndroidNdkImageGeneratorState,
    has_requested_color_space: bool,
    default_data_space: AndroidNdkDataSpace,
) -> AndroidNdkDataSpaceAction {
    if state.is_null() {
        return AndroidNdkDataSpaceAction::KeepCurrent;
    }
    match (*state)
        .0
        .plan_data_space(has_requested_color_space, default_data_space.into())
    {
        DataSpaceAction::KeepCurrent => AndroidNdkDataSpaceAction::KeepCurrent,
        DataSpaceAction::SetRequested => AndroidNdkDataSpaceAction::SetRequested,
        DataSpaceAction::RecreateDecoder => AndroidNdkDataSpaceAction::RecreateDecoder,
        DataSpaceAction::ResetToDefault => AndroidNdkDataSpaceAction::ResetToDefault,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_commit_data_space(
    state: *mut AndroidNdkImageGeneratorState,
    was_set: bool,
) {
    if state.is_null() {
        return;
    }
    if was_set {
        (*state).0.commit_data_space_set();
    } else {
        (*state).0.commit_data_space_reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_initial_alpha_type(
    alpha_flags: u32,
) -> i32 {
    ndk_images::initial_alpha_type_from_header(alpha_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_plan_alpha(
    requested_alpha: i32,
    image_alpha: i32,
) -> AndroidNdkAlphaAction {
    match ndk_images::plan_alpha_action(requested_alpha, image_alpha) {
        AlphaAction::Reject => AndroidNdkAlphaAction::Reject,
        AlphaAction::KeepDefault => AndroidNdkAlphaAction::KeepDefault,
        AlphaAction::RequireUnpremultiplied => AndroidNdkAlphaAction::RequireUnpremultiplied,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_plan_target_size(
    src_width: i32,
    src_height: i32,
    dst_width: i32,
    dst_height: i32,
    mime_type: *const c_char,
) -> AndroidNdkTargetSizePlan {
    let mime = str_from_cstr(mime_type);
    match ndk_images::plan_target_size(src_width, src_height, dst_width, dst_height, mime) {
        TargetSizePlan::ExactMatch => AndroidNdkTargetSizePlan::ExactMatch,
        TargetSizePlan::CheckJpegSampleSizes => AndroidNdkTargetSizePlan::CheckJpegSampleSizes,
        TargetSizePlan::AllowWebpDownscale => AndroidNdkTargetSizePlan::AllowWebpDownscale,
        TargetSizePlan::Reject => AndroidNdkTargetSizePlan::Reject,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_image_gen_is_decode_acceptable(
    status: AndroidNdkDecodeStatus,
) -> bool {
    let s = match status {
        AndroidNdkDecodeStatus::Success => NdkDecodeStatus::Success,
        AndroidNdkDecodeStatus::Incomplete => NdkDecodeStatus::Incomplete,
        AndroidNdkDecodeStatus::Error => NdkDecodeStatus::Error,
        AndroidNdkDecodeStatus::Other => NdkDecodeStatus::Other,
    };
    ndk_images::is_decode_status_acceptable(s)
}

// ============================================================================
// 4. Android NDK Font Manager (`src/ports/SkFontMgr_android_ndk.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl From<AndroidNdkFontStyle> for NdkFontStyle {
    fn from(s: AndroidNdkFontStyle) -> Self {
        NdkFontStyle::new(s.weight, s.width, s.slant)
    }
}

impl From<NdkFontStyle> for AndroidNdkFontStyle {
    fn from(s: NdkFontStyle) -> Self {
        Self {
            weight: s.weight,
            width: s.width,
            slant: s.slant,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AndroidNdkVariationCoord {
    pub axis: u32,
    pub value: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkFontCompatHack {
    pub inject_und_zsym_locale: bool,
    pub inject_roboto_family_alias: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkCharMatchResult {
    pub found: bool,
    pub face_id: u32,
    pub matched_family_face: bool,
}

pub type AndroidNdkHasGlyphFn = Option<unsafe extern "C" fn(ctx: *mut c_void, face_id: u32) -> bool>;

pub struct AndroidNdkFontRegistry(NdkFontRegistry);
pub struct AndroidNdkTypefaceCache(TypefaceLruCache);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_api_supported(device_api_level: i32) -> bool {
    fontmgr_ndk::is_ndk_font_api_supported(device_api_level)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_normalize_sort_variations(
    coords: *mut AndroidNdkVariationCoord,
    count: usize,
) {
    if coords.is_null() || count == 0 {
        return;
    }
    let slice_in = slice::from_raw_parts_mut(coords, count);
    let mut vec: Vec<VariationCoord> = slice_in
        .iter()
        .map(|c| VariationCoord {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    fontmgr_ndk::normalize_and_sort_variations(&mut vec);
    for (dst, src) in slice_in.iter_mut().zip(vec.iter()) {
        dst.axis = src.axis;
        dst.value = src.value;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_variations_equal(
    a: *const AndroidNdkVariationCoord,
    a_len: usize,
    b: *const AndroidNdkVariationCoord,
    b_len: usize,
) -> bool {
    if a_len != b_len {
        return false;
    }
    if a_len == 0 {
        return true;
    }
    if a.is_null() || b.is_null() {
        return false;
    }
    let sa = slice::from_raw_parts(a, a_len);
    let sb = slice::from_raw_parts(b, b_len);
    let va: Vec<VariationCoord> = sa
        .iter()
        .map(|c| VariationCoord {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    let vb: Vec<VariationCoord> = sb
        .iter()
        .map(|c| VariationCoord {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    fontmgr_ndk::variations_equal(&va, &vb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_compute_auto_axis(
    proxy_coords: *const AndroidNdkVariationCoord,
    proxy_count: usize,
    requested_coords: *const AndroidNdkVariationCoord,
    requested_count: usize,
) -> u8 {
    let p_vec: Vec<VariationCoord> = if !proxy_coords.is_null() && proxy_count > 0 {
        slice::from_raw_parts(proxy_coords, proxy_count)
            .iter()
            .map(|c| VariationCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    let r_vec: Vec<VariationCoord> = if !requested_coords.is_null() && requested_count > 0 {
        slice::from_raw_parts(requested_coords, requested_count)
            .iter()
            .map(|c| VariationCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    let auto_all = AutoAxis::from_coords(&p_vec);
    let fixed = AutoAxis::from_coords(&r_vec);
    auto_all.remove(fixed).0
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_compute_style_adjustment(
    typeface_style: AndroidNdkFontStyle,
    requested_style: AndroidNdkFontStyle,
    auto_axis_flags: u8,
    out_coords: *mut AndroidNdkVariationCoord,
    out_capacity: usize,
) -> usize {
    let (coords, count) = fontmgr_ndk::compute_style_adjustment_coords(
        typeface_style.into(),
        requested_style.into(),
        AutoAxis(auto_axis_flags),
    );
    if !out_coords.is_null() && out_capacity > 0 {
        let to_write = count.min(out_capacity);
        let out_slice = slice::from_raw_parts_mut(out_coords, to_write);
        for i in 0..to_write {
            out_slice[i] = AndroidNdkVariationCoord {
                axis: coords[i].axis,
                value: coords[i].value,
            };
        }
    }
    count
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_compute_font_style(
    proxy_style: AndroidNdkFontStyle,
    afont_weight: u16,
    afont_is_italic: bool,
    requested_coords: *const AndroidNdkVariationCoord,
    requested_count: usize,
) -> AndroidNdkFontStyle {
    let r_vec: Vec<VariationCoord> = if !requested_coords.is_null() && requested_count > 0 {
        slice::from_raw_parts(requested_coords, requested_count)
            .iter()
            .map(|c| VariationCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    fontmgr_ndk::compute_ndk_font_style(
        proxy_style.into(),
        afont_weight,
        afont_is_italic,
        &r_vec,
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_eval_compat_hacks(
    postscript_name: *const u8,
    postscript_len: usize,
    a_langs_empty: bool,
    has_snowman_glyph: bool,
    already_has_roboto_extra: bool,
) -> AndroidNdkFontCompatHack {
    let ps = str_from_ptr_len(postscript_name, postscript_len);
    let h = fontmgr_ndk::evaluate_android_font_compat_hacks(
        ps,
        a_langs_empty,
        has_snowman_glyph,
        already_has_roboto_extra,
    );
    AndroidNdkFontCompatHack {
        inject_und_zsym_locale: h.inject_und_zsym_locale,
        inject_roboto_family_alias: h.inject_roboto_family_alias,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_simple_case_fold(
    input: *const u8,
    input_len: usize,
) -> AndroidNdkBytes {
    let s = str_from_ptr_len(input, input_len);
    let folded = fontmgr_ndk::simple_case_fold_utf8(s);
    AndroidNdkBytes::from_vec(folded.into_bytes())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_create() -> *mut AndroidNdkFontRegistry {
    Box::into_raw(Box::new(AndroidNdkFontRegistry(NdkFontRegistry::new())))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_destroy(
    reg: *mut AndroidNdkFontRegistry,
) {
    if !reg.is_null() {
        drop(Box::from_raw(reg));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_register_face(
    reg: *mut AndroidNdkFontRegistry,
    style: AndroidNdkFontStyle,
    auto_axis_flags: u8,
    locale_csv: *const u8,
    locale_csv_len: usize,
) -> u32 {
    if reg.is_null() {
        return 0;
    }
    let csv = str_from_ptr_len(locale_csv, locale_csv_len);
    let langs: Vec<ALanguage> = if csv.is_empty() {
        Vec::new()
    } else {
        fontmgr_ndk::parse_locale_list(csv)
    };
    (*reg)
        .0
        .register_face(style.into(), AutoAxis(auto_axis_flags), langs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_add_system_typeface(
    reg: *mut AndroidNdkFontRegistry,
    face_id: u32,
    name: *const u8,
    name_len: usize,
    normalized_name: *const u8,
    normalized_name_len: usize,
    is_fallback: bool,
) {
    if reg.is_null() {
        return;
    }
    let name_s = str_from_ptr_len(name, name_len);
    let norm_s = str_from_ptr_len(normalized_name, normalized_name_len);
    (*reg)
        .0
        .add_system_typeface(face_id, name_s, norm_s, is_fallback);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_apply_sans_serif_alias(
    reg: *mut AndroidNdkFontRegistry,
    norm_sans_serif: *const u8,
    norm_sans_serif_len: usize,
    norm_roboto: *const u8,
    norm_roboto_len: usize,
    xml_names: *const AndroidNdkStrSlice,
    xml_norm_names: *const AndroidNdkStrSlice,
    count: usize,
) -> bool {
    if reg.is_null() || xml_names.is_null() || xml_norm_names.is_null() || count == 0 {
        return false;
    }
    let ns = str_from_ptr_len(norm_sans_serif, norm_sans_serif_len);
    let nr = str_from_ptr_len(norm_roboto, norm_roboto_len);
    let names_s = slice::from_raw_parts(xml_names, count);
    let norms_s = slice::from_raw_parts(xml_norm_names, count);
    let pairs: Vec<(String, String)> = names_s
        .iter()
        .zip(norms_s.iter())
        .map(|(n, nn)| {
            (
                str_from_ptr_len(n.ptr, n.len).to_string(),
                str_from_ptr_len(nn.ptr, nn.len).to_string(),
            )
        })
        .collect();
    (*reg).0.apply_sans_serif_roboto_alias(ns, nr, &pairs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_finalize(
    reg: *mut AndroidNdkFontRegistry,
    norm_sans_serif: *const u8,
    norm_sans_serif_len: usize,
    norm_roboto: *const u8,
    norm_roboto_len: usize,
) {
    if reg.is_null() {
        return;
    }
    let ns = str_from_ptr_len(norm_sans_serif, norm_sans_serif_len);
    let nr = str_from_ptr_len(norm_roboto, norm_roboto_len);
    (*reg).0.finalize(ns, nr);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_count_families(
    reg: *const AndroidNdkFontRegistry,
) -> usize {
    if reg.is_null() {
        return 0;
    }
    (*reg).0.count_families()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_family_name(
    reg: *const AndroidNdkFontRegistry,
    index: usize,
) -> AndroidNdkStrSlice {
    if reg.is_null() {
        return AndroidNdkStrSlice::empty();
    }
    match (*reg).0.family_name(index) {
        Some(s) => AndroidNdkStrSlice::from_str(s),
        None => AndroidNdkStrSlice::empty(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_style_set_for_family(
    reg: *const AndroidNdkFontRegistry,
    index: usize,
) -> i32 {
    if reg.is_null() {
        return -1;
    }
    (*reg)
        .0
        .style_set_index_for_family(index)
        .map_or(-1, |i| i as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_match_family(
    reg: *const AndroidNdkFontRegistry,
    normalized_name: *const u8,
    normalized_name_len: usize,
) -> i32 {
    if reg.is_null() {
        return -1;
    }
    let s = str_from_ptr_len(normalized_name, normalized_name_len);
    (*reg).0.match_family_index(s).map_or(-1, |i| i as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_default_style_set(
    reg: *const AndroidNdkFontRegistry,
) -> i32 {
    if reg.is_null() {
        return -1;
    }
    (*reg).0.default_style_set().map_or(-1, |i| i as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_style_set_count(
    reg: *const AndroidNdkFontRegistry,
) -> usize {
    if reg.is_null() {
        return 0;
    }
    (*reg).0.style_set_count()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_style_set_face_count(
    reg: *const AndroidNdkFontRegistry,
    style_set_index: usize,
) -> usize {
    if reg.is_null() {
        return 0;
    }
    (*reg).0.style_set_face_count(style_set_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_style_set_face(
    reg: *const AndroidNdkFontRegistry,
    style_set_index: usize,
    face_pos: usize,
) -> i32 {
    if reg.is_null() {
        return -1;
    }
    (*reg)
        .0
        .style_set_face(style_set_index, face_pos)
        .map_or(-1, |id| id as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_match_style(
    reg: *const AndroidNdkFontRegistry,
    style_set_index: usize,
    pattern: AndroidNdkFontStyle,
) -> i32 {
    if reg.is_null() {
        return -1;
    }
    (*reg)
        .0
        .match_style_in_set(style_set_index, pattern.into())
        .map_or(-1, |id| id as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_font_registry_match_character(
    reg: *const AndroidNdkFontRegistry,
    has_family_face: bool,
    family_face_id: u32,
    style: AndroidNdkFontStyle,
    bcp47: *const *const c_char,
    bcp47_count: usize,
    has_glyph_fn: AndroidNdkHasGlyphFn,
    ctx: *mut c_void,
) -> AndroidNdkCharMatchResult {
    let empty = AndroidNdkCharMatchResult {
        found: false,
        face_id: 0,
        matched_family_face: false,
    };
    if reg.is_null() {
        return empty;
    }
    let Some(cb) = has_glyph_fn else {
        return empty;
    };
    let mut tags: Vec<&str> = Vec::with_capacity(bcp47_count);
    if !bcp47.is_null() && bcp47_count > 0 {
        let ptrs = slice::from_raw_parts(bcp47, bcp47_count);
        for &p in ptrs {
            tags.push(str_from_cstr(p));
        }
    }
    let ff = if has_family_face {
        Some(family_face_id)
    } else {
        None
    };
    match (*reg)
        .0
        .find_character_match(ff, style.into(), &tags, |fid| cb(ctx, fid))
    {
        Some((face_id, matched_family_face)) => AndroidNdkCharMatchResult {
            found: true,
            face_id,
            matched_family_face,
        },
        None => empty,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_create(
    capacity: usize,
) -> *mut AndroidNdkTypefaceCache {
    Box::into_raw(Box::new(AndroidNdkTypefaceCache(TypefaceLruCache::new(
        capacity,
    ))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_destroy(
    cache: *mut AndroidNdkTypefaceCache,
) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_find_request(
    cache: *mut AndroidNdkTypefaceCache,
    typeface_id: u32,
    style: AndroidNdkFontStyle,
    out_handle: *mut u64,
) -> bool {
    if cache.is_null() || out_handle.is_null() {
        return false;
    }
    match (*cache).0.find_request(typeface_id, style.into()) {
        Some(h) => {
            *out_handle = h;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_add_request(
    cache: *mut AndroidNdkTypefaceCache,
    typeface_id: u32,
    style: AndroidNdkFontStyle,
    handle: u64,
    out_evicted: *mut u64,
) -> bool {
    if cache.is_null() {
        return false;
    }
    match (*cache).0.add_request(typeface_id, style.into(), handle) {
        Some(evicted) => {
            if !out_evicted.is_null() {
                *out_evicted = evicted;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_find_match(
    cache: *mut AndroidNdkTypefaceCache,
    typeface_id: u32,
    coords: *const AndroidNdkVariationCoord,
    coord_count: usize,
    out_handle: *mut u64,
) -> bool {
    if cache.is_null() || out_handle.is_null() {
        return false;
    }
    let vec: Vec<VariationCoord> = if !coords.is_null() && coord_count > 0 {
        slice::from_raw_parts(coords, coord_count)
            .iter()
            .map(|c| VariationCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    match (*cache).0.find_match(typeface_id, &vec) {
        Some(h) => {
            *out_handle = h;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_add_match(
    cache: *mut AndroidNdkTypefaceCache,
    typeface_id: u32,
    coords: *const AndroidNdkVariationCoord,
    coord_count: usize,
    handle: u64,
    out_evicted: *mut u64,
) -> bool {
    if cache.is_null() {
        return false;
    }
    let vec: Vec<VariationCoord> = if !coords.is_null() && coord_count > 0 {
        slice::from_raw_parts(coords, coord_count)
            .iter()
            .map(|c| VariationCoord {
                axis: c.axis,
                value: c.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    match (*cache).0.add_match(typeface_id, &vec, handle) {
        Some(evicted) => {
            if !out_evicted.is_null() {
                *out_evicted = evicted;
            }
            true
        }
        None => false,
    }
}

pub type AndroidNdkReleaseHandleFn = Option<unsafe extern "C" fn(ctx: *mut c_void, handle: u64)>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_typeface_cache_drain(
    cache: *mut AndroidNdkTypefaceCache,
    release_fn: AndroidNdkReleaseHandleFn,
    ctx: *mut c_void,
) {
    if cache.is_null() {
        return;
    }
    let handles = (*cache).0.drain_all_handles();
    if let Some(cb) = release_fn {
        for h in handles {
            cb(ctx, h);
        }
    }
}

// ============================================================================
// 5. Oboe Audio Player (`modules/audioplayer/SkAudioPlayer_oboe.cpp`)
// ============================================================================

pub struct AndroidNdkOboePlayer(OboePlayerState);

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkOboeStreamCommand {
    Start = 0,
    Close = 1,
    Pause = 2,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkOboeCallbackAction {
    Continue = 0,
    LoopWrapAndContinue = 1,
    SilenceAndStop = 2,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkOboeCallbackPlan {
    pub action: AndroidNdkOboeCallbackAction,
    pub remaining_frames: i32,
    pub tail_sample_offset: usize,
    pub tail_sample_count: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_create(
    num_sample_frames: i32,
    sample_rate: i32,
    channel_count: i32,
) -> *mut AndroidNdkOboePlayer {
    Box::into_raw(Box::new(AndroidNdkOboePlayer(OboePlayerState::new(
        num_sample_frames,
        sample_rate,
        channel_count,
    ))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_destroy(player: *mut AndroidNdkOboePlayer) {
    if !player.is_null() {
        drop(Box::from_raw(player));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_on_frames_read(
    player: *mut AndroidNdkOboePlayer,
    requested_frames: i32,
    frames_read: i32,
    reader_channels: i32,
) -> AndroidNdkOboeCallbackPlan {
    if player.is_null() {
        return AndroidNdkOboeCallbackPlan {
            action: AndroidNdkOboeCallbackAction::SilenceAndStop,
            remaining_frames: 0,
            tail_sample_offset: 0,
            tail_sample_count: 0,
        };
    }
    let p = (*player)
        .0
        .on_frames_read(requested_frames, frames_read, reader_channels);
    AndroidNdkOboeCallbackPlan {
        action: match p.action {
            OboeCallbackAction::Continue => AndroidNdkOboeCallbackAction::Continue,
            OboeCallbackAction::LoopWrapAndContinue => {
                AndroidNdkOboeCallbackAction::LoopWrapAndContinue
            }
            OboeCallbackAction::SilenceAndStop => AndroidNdkOboeCallbackAction::SilenceAndStop,
        },
        remaining_frames: p.remaining_frames,
        tail_sample_offset: p.tail_sample_offset,
        tail_sample_count: p.tail_sample_count,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_render_silence(
    samples: *mut f32,
    sample_count: usize,
) {
    if samples.is_null() || sample_count == 0 {
        return;
    }
    let s = slice::from_raw_parts_mut(samples, sample_count);
    audio_oboe::render_silence(s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_duration(
    player: *const AndroidNdkOboePlayer,
    stream_channels: i32,
    stream_sample_rate: i32,
) -> f64 {
    if player.is_null() {
        return 0.0;
    }
    (*player).0.duration(stream_channels, stream_sample_rate)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_time(
    player: *const AndroidNdkOboePlayer,
    stream_channels: i32,
    stream_sample_rate: i32,
) -> f64 {
    if player.is_null() {
        return 0.0;
    }
    (*player).0.time(stream_channels, stream_sample_rate)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_set_time(
    player: *mut AndroidNdkOboePlayer,
    t: f64,
    stream_channels: i32,
    stream_sample_rate: i32,
) -> f64 {
    if player.is_null() {
        return 0.0;
    }
    (*player)
        .0
        .set_time(t, stream_channels, stream_sample_rate)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_set_state(
    player: *mut AndroidNdkOboePlayer,
    state_raw: i32,
) -> AndroidNdkOboeStreamCommand {
    if player.is_null() {
        return AndroidNdkOboeStreamCommand::Close;
    }
    match (*player).0.set_state(OboeAudioState::from_raw(state_raw)) {
        OboeStreamCommand::Start => AndroidNdkOboeStreamCommand::Start,
        OboeStreamCommand::Close => AndroidNdkOboeStreamCommand::Close,
        OboeStreamCommand::Pause => AndroidNdkOboeStreamCommand::Pause,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_set_rate(
    player: *mut AndroidNdkOboePlayer,
    r: f32,
) -> f32 {
    if player.is_null() {
        return r;
    }
    (*player).0.set_rate(r)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_oboe_set_volume(
    player: *mut AndroidNdkOboePlayer,
    v: f32,
) -> f32 {
    if player.is_null() {
        return v;
    }
    (*player).0.set_volume(v)
}

// ============================================================================
// 6. AHardwareBuffer Shared & Graphite (`AHardwareBufferUtils`, `VMA`, `Graphite`)
// ============================================================================

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkAhbFormat {
    Unknown = 0,
    R8G8B8A8Unorm = 1,
    R8G8B8X8Unorm = 2,
    R8G8B8Unorm = 3,
    R5G6B5Unorm = 4,
    B8G8R8A8Unorm = 5,
    R16G16B16A16Float = 6,
    R10G10B10A2Unorm = 7,
    R8Unorm = 8,
    R10G10B10A10Unorm = 9,
}

impl From<AndroidNdkAhbFormat> for AhbFormat {
    fn from(f: AndroidNdkAhbFormat) -> Self {
        AhbFormat::from_canonical(f as i32)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_ahb_to_sk_color_type(
    format: AndroidNdkAhbFormat,
    api_level: u32,
    has_bgra8: bool,
) -> i32 {
    ahb::ahb_format_to_sk_color_type(format.into(), api_level, has_bgra8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_vma_resolve_thread_safe(opt_thread_safe: bool) -> bool {
    ahb::vma_resolve_thread_safe(opt_thread_safe)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkGraphiteAhbSurfacePlan {
    pub valid: bool,
    pub invoke_release_on_early_fail: bool,
    pub is_protected: bool,
    pub effective_from_window: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_plan_graphite_ahb_surface(
    has_recorder: bool,
    has_buffer: bool,
    has_color_output: bool,
    has_sampled_image: bool,
    is_protected: bool,
    format: AndroidNdkAhbFormat,
    from_window: bool,
    is_android_framework: bool,
) -> AndroidNdkGraphiteAhbSurfacePlan {
    let p = ahb::plan_graphite_ahb_surface(
        has_recorder,
        has_buffer,
        has_color_output,
        has_sampled_image,
        is_protected,
        format.into(),
        from_window,
        is_android_framework,
    );
    AndroidNdkGraphiteAhbSurfacePlan {
        valid: p.valid,
        invoke_release_on_early_fail: p.invoke_release_on_early_fail,
        is_protected: p.is_protected,
        effective_from_window: p.effective_from_window,
    }
}

// ============================================================================
// 7. Android Ganesh AHardwareBuffer GL/Vulkan/Image/Surface
// ============================================================================

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkGaneshBackendKind {
    OpenGL = 0,
    Vulkan = 1,
    Other = 2,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkAhbGenerateTexturePlan {
    pub return_direct_view: bool,
    pub copy_budgeted: bool,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkGaneshAhbSurfaceUsageStatus {
    Ok = 0,
    MissingColorOutput = 1,
    MissingSampledImage = 2,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkGlBackendFormatKind {
    Invalid = 0,
    Texture2D = 1,
    External = 2,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkGlBackendFormatPlan {
    pub kind: AndroidNdkGlBackendFormatKind,
    pub gl_format_enum: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkGlTextureTargetPlan {
    pub supported_texture_type: bool,
    pub gl_target: u32,
    pub allow_external_fallback_retry: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkEglImageAttribs {
    pub a0: i32,
    pub a1: i32,
    pub a2: i32,
    pub a3: i32,
    pub a4: i32,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkVkFormatPlanKind {
    Invalid = 0,
    KnownVkFormat = 1,
    ExternalYcbcr = 2,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkVkInitialFormatPlan {
    pub kind: AndroidNdkVkFormatPlanKind,
    pub vk_format: u32,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AndroidNdkVkAhbImagePlanError {
    Ok = 0,
    NoExternalMemorySupport = 1,
    FormatMismatch = 2,
    NotRenderable = 3,
    InvalidYcbcrForExternal = 4,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AndroidNdkVkAhbImageCreatePlan {
    pub error: AndroidNdkVkAhbImagePlanError,
    pub import_as_external_format: bool,
    pub external_format: u64,
    pub usage_flags: u32,
    pub create_flags: u32,
    pub handle_types: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_is_ahb_generator_valid(
    is_ganesh_recorder: bool,
    backend: AndroidNdkGaneshBackendKind,
) -> bool {
    gpu_android::is_ahb_generator_valid(
        is_ganesh_recorder,
        GaneshBackendKind::from_raw(backend as i32),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_plan_ahb_generate_texture(
    policy_is_draw: bool,
    is_mipmapped: bool,
    policy_is_new_uncached_unbudgeted: bool,
) -> AndroidNdkAhbGenerateTexturePlan {
    let p = gpu_android::plan_ahb_generate_texture(
        policy_is_draw,
        is_mipmapped,
        policy_is_new_uncached_unbudgeted,
    );
    AndroidNdkAhbGenerateTexturePlan {
        return_direct_view: p.return_direct_view,
        copy_budgeted: p.copy_budgeted,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_validate_ganesh_ahb_surface_usage(
    has_color_output: bool,
    has_sampled_image: bool,
) -> AndroidNdkGaneshAhbSurfaceUsageStatus {
    match gpu_android::validate_ganesh_ahb_surface_usage(has_color_output, has_sampled_image) {
        GaneshAhbSurfaceUsageStatus::Ok => AndroidNdkGaneshAhbSurfaceUsageStatus::Ok,
        GaneshAhbSurfaceUsageStatus::MissingColorOutput => {
            AndroidNdkGaneshAhbSurfaceUsageStatus::MissingColorOutput
        }
        GaneshAhbSurfaceUsageStatus::MissingSampledImage => {
            AndroidNdkGaneshAhbSurfaceUsageStatus::MissingSampledImage
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_effective_from_window(
    from_window: bool,
    is_android_framework: bool,
) -> bool {
    gpu_android::effective_from_window(from_window, is_android_framework)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_ahb_to_gl_backend_format(
    format: AndroidNdkAhbFormat,
    api_level: u32,
    has_bgra8: bool,
    require_known_format: bool,
) -> AndroidNdkGlBackendFormatPlan {
    let p = gpu_android::ahb_format_to_gl_backend_format(
        format.into(),
        api_level,
        has_bgra8,
        require_known_format,
    );
    AndroidNdkGlBackendFormatPlan {
        kind: match p.kind {
            GlBackendFormatKind::Invalid => AndroidNdkGlBackendFormatKind::Invalid,
            GlBackendFormatKind::Texture2D => AndroidNdkGlBackendFormatKind::Texture2D,
            GlBackendFormatKind::External => AndroidNdkGlBackendFormatKind::External,
        },
        gl_format_enum: p.gl_format_enum,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_egl_has_protected_content(
    extensions: *const c_char,
) -> bool {
    let s = str_from_cstr(extensions);
    gpu_android::egl_extensions_has_protected_content(s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_build_egl_image_attribs(
    is_protected_content: bool,
) -> AndroidNdkEglImageAttribs {
    let a = gpu_android::build_egl_image_attribs(is_protected_content);
    AndroidNdkEglImageAttribs {
        a0: a[0],
        a1: a[1],
        a2: a[2],
        a3: a[3],
        a4: a[4],
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_plan_gl_texture_target(
    is_2d: bool,
    is_external: bool,
    external_texture_support: bool,
    is_renderable: bool,
) -> AndroidNdkGlTextureTargetPlan {
    let p = gpu_android::plan_gl_texture_target(
        is_2d,
        is_external,
        external_texture_support,
        is_renderable,
    );
    AndroidNdkGlTextureTargetPlan {
        supported_texture_type: p.supported_texture_type,
        gl_target: p.gl_target,
        allow_external_fallback_retry: p.allow_external_fallback_retry,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_ahb_to_vk_format(
    format: AndroidNdkAhbFormat,
    api_level: u32,
    require_known_format: bool,
) -> AndroidNdkVkInitialFormatPlan {
    let p = gpu_android::ahb_format_to_vk_format(format.into(), api_level, require_known_format);
    AndroidNdkVkInitialFormatPlan {
        kind: match p.kind {
            VkFormatPlanKind::Invalid => AndroidNdkVkFormatPlanKind::Invalid,
            VkFormatPlanKind::KnownVkFormat => AndroidNdkVkFormatPlanKind::KnownVkFormat,
            VkFormatPlanKind::ExternalYcbcr => AndroidNdkVkFormatPlanKind::ExternalYcbcr,
        },
        vk_format: p.vk_format,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_resolve_vk_backend_format_step(
    initial_vk_format: u32,
    is_texturable: bool,
    supports_android_hwb_external_memory: bool,
) -> AndroidNdkVkFormatPlanKind {
    match gpu_android::resolve_vk_backend_format_step(
        initial_vk_format,
        is_texturable,
        supports_android_hwb_external_memory,
    ) {
        VkFormatPlanKind::Invalid => AndroidNdkVkFormatPlanKind::Invalid,
        VkFormatPlanKind::KnownVkFormat => AndroidNdkVkFormatPlanKind::KnownVkFormat,
        VkFormatPlanKind::ExternalYcbcr => AndroidNdkVkFormatPlanKind::ExternalYcbcr,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_android_ndk_plan_vk_ahb_image_create(
    supports_android_hwb_external_memory: bool,
    gr_backend_vk_format: u32,
    hwb_vk_format: u32,
    hwb_external_format: u64,
    ycbcr_is_valid: bool,
    is_renderable: bool,
    is_format_renderable: bool,
    is_protected_content: bool,
) -> AndroidNdkVkAhbImageCreatePlan {
    let p = gpu_android::plan_vk_ahb_image_create(
        supports_android_hwb_external_memory,
        gr_backend_vk_format,
        hwb_vk_format,
        hwb_external_format,
        ycbcr_is_valid,
        is_renderable,
        is_format_renderable,
        is_protected_content,
    );
    AndroidNdkVkAhbImageCreatePlan {
        error: match p.error {
            VkAhbImagePlanError::Ok => AndroidNdkVkAhbImagePlanError::Ok,
            VkAhbImagePlanError::NoExternalMemorySupport => {
                AndroidNdkVkAhbImagePlanError::NoExternalMemorySupport
            }
            VkAhbImagePlanError::FormatMismatch => AndroidNdkVkAhbImagePlanError::FormatMismatch,
            VkAhbImagePlanError::NotRenderable => AndroidNdkVkAhbImagePlanError::NotRenderable,
            VkAhbImagePlanError::InvalidYcbcrForExternal => {
                AndroidNdkVkAhbImagePlanError::InvalidYcbcrForExternal
            }
        },
        import_as_external_format: p.import_as_external_format,
        external_format: p.external_format,
        usage_flags: p.usage_flags,
        create_flags: p.create_flags,
        handle_types: p.handle_types,
    }
}
