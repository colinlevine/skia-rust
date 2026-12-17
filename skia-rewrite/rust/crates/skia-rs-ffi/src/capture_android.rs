//! FFI exports for `skia-rs-capture-android` (Phase 6A.7):
//! - `SkCapture`, `SkCaptureCanvas`, `SkCaptureManager`
//! - `SkAndroidFrameworkTraceUtils`, `SkAndroidFrameworkUtils`
//! - `SkAnimatedImage`
//! - `SkImage_AndroidFactories`
//! - `GrVkSecondaryCBDrawContext`
//!
//! `unsafe` is strictly confined to this FFI boundary; all logic executes in
//! `#![forbid(unsafe_code)]` Rust inside `skia-rs-capture-android`.

use std::ffi::c_void;
use std::ptr;
use std::slice;

use skia_rs_capture_android::{
    android_image, android_trace, android_utils,
    animated_image::{
        self, AnimatedImageState, CodecFrameInfoInput, DecodeBeginResult, DecodePlanOutcome,
        DisposalMethod, FrameInitAction, FrameOnInit, FramePrepOp, FrameSlotMeta, IRect, Matrix3x3,
    },
    capture::{
        self, CanvasPollAction, CaptureEncoder, CaptureParseError, ManagerToggleAction,
        ParsedCaptureArchive,
    },
    vk_secondary_cb::{self, VkSecondaryCBCompatInput},
};

// ============================================================================
// Owned byte buffer handle (`CaptureAndroidBytes`)
// ============================================================================

pub struct CaptureAndroidBytes(Vec<u8>);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_bytes_data(
    b: *const CaptureAndroidBytes,
) -> *const u8 {
    if b.is_null() {
        return ptr::null();
    }
    let b = &*b;
    b.0.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_bytes_len(
    b: *const CaptureAndroidBytes,
) -> usize {
    if b.is_null() {
        return 0;
    }
    let b = &*b;
    b.0.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_bytes_free(b: *mut CaptureAndroidBytes) {
    if !b.is_null() {
        drop(Box::from_raw(b));
    }
}

// ============================================================================
// 1. Capture (`SkCapture`, `SkCaptureCanvas`, `SkCaptureManager`)
// ============================================================================

pub struct CaptureAndroidParsedArchive(ParsedCaptureArchive);
pub struct CaptureAndroidEncoder(CaptureEncoder);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidMetadata {
    pub version: u32,
    pub num_assets: u32,
    pub num_recording_captures: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidAssetSpan {
    pub offset: usize,
    pub len: usize,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidParseErrorCode {
    Ok = 0,
    InvalidMagic = 1,
    UnsupportedVersion = 2,
    TruncatedCounts = 3,
    TruncatedAssetSize = 4,
    TruncatedAssetData = 5,
    TruncatedTaskCount = 6,
    TruncatedTaskAssetIndex = 7,
    OutOfBoundsAssetIndex = 8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct CaptureAndroidParseErrorInfo {
    pub code: CaptureAndroidParseErrorCode,
    pub value0: u32,
    pub value1: u32,
    pub value2: u32,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidCanvasPollAction {
    None = 0,
    AttachRecording = 1,
    DetachRecording = 2,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidManagerToggleAction {
    NoChange = 0,
    StartCapture = 1,
    StopCapture = 2,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_parse_capt(
    data: *const u8,
    len: usize,
    out_err: *mut CaptureAndroidParseErrorInfo,
) -> *mut CaptureAndroidParsedArchive {
    let bytes = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    match capture::parse_capt(bytes) {
        Ok(parsed) => {
            if !out_err.is_null() {
                *out_err = CaptureAndroidParseErrorInfo {
                    code: CaptureAndroidParseErrorCode::Ok,
                    value0: 0,
                    value1: 0,
                    value2: 0,
                };
            }
            Box::into_raw(Box::new(CaptureAndroidParsedArchive(parsed)))
        }
        Err(err) => {
            if !out_err.is_null() {
                *out_err = match err {
                    CaptureParseError::InvalidMagic => CaptureAndroidParseErrorInfo {
                        code: CaptureAndroidParseErrorCode::InvalidMagic,
                        value0: 0,
                        value1: 0,
                        value2: 0,
                    },
                    CaptureParseError::UnsupportedVersion(v) => CaptureAndroidParseErrorInfo {
                        code: CaptureAndroidParseErrorCode::UnsupportedVersion,
                        value0: v,
                        value1: 0,
                        value2: 0,
                    },
                    CaptureParseError::TruncatedCounts => CaptureAndroidParseErrorInfo {
                        code: CaptureAndroidParseErrorCode::TruncatedCounts,
                        value0: 0,
                        value1: 0,
                        value2: 0,
                    },
                    CaptureParseError::TruncatedAssetSize { index } => {
                        CaptureAndroidParseErrorInfo {
                            code: CaptureAndroidParseErrorCode::TruncatedAssetSize,
                            value0: index,
                            value1: 0,
                            value2: 0,
                        }
                    }
                    CaptureParseError::TruncatedAssetData { index } => {
                        CaptureAndroidParseErrorInfo {
                            code: CaptureAndroidParseErrorCode::TruncatedAssetData,
                            value0: index,
                            value1: 0,
                            value2: 0,
                        }
                    }
                    CaptureParseError::TruncatedTaskCount { recording_index } => {
                        CaptureAndroidParseErrorInfo {
                            code: CaptureAndroidParseErrorCode::TruncatedTaskCount,
                            value0: recording_index,
                            value1: 0,
                            value2: 0,
                        }
                    }
                    CaptureParseError::TruncatedTaskAssetIndex {
                        recording_index,
                        task_index,
                    } => CaptureAndroidParseErrorInfo {
                        code: CaptureAndroidParseErrorCode::TruncatedTaskAssetIndex,
                        value0: recording_index,
                        value1: task_index,
                        value2: 0,
                    },
                    CaptureParseError::OutOfBoundsAssetIndex {
                        recording_index,
                        task_index,
                        asset_index,
                    } => CaptureAndroidParseErrorInfo {
                        code: CaptureAndroidParseErrorCode::OutOfBoundsAssetIndex,
                        value0: recording_index,
                        value1: task_index,
                        value2: asset_index,
                    },
                };
            }
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_parsed_metadata(
    archive: *const CaptureAndroidParsedArchive,
) -> CaptureAndroidMetadata {
    if archive.is_null() {
        return CaptureAndroidMetadata::default();
    }
    let archive = &*archive;
    let m = archive.0.metadata;
    CaptureAndroidMetadata {
        version: m.version,
        num_assets: m.num_assets,
        num_recording_captures: m.num_recording_captures,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_parsed_asset_span(
    archive: *const CaptureAndroidParsedArchive,
    index: u32,
    out_span: *mut CaptureAndroidAssetSpan,
) -> bool {
    if archive.is_null() || out_span.is_null() {
        return false;
    }
    let archive = &*archive;
    match archive.0.asset_spans.get(index as usize) {
        Some(span) => {
            *out_span = CaptureAndroidAssetSpan {
                offset: span.offset,
                len: span.len,
            };
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_parsed_recording_task_count(
    archive: *const CaptureAndroidParsedArchive,
    rec_index: u32,
) -> u32 {
    if archive.is_null() {
        return 0;
    }
    let archive = &*archive;
    archive
        .0
        .recordings
        .get(rec_index as usize)
        .map(|r| r.len() as u32)
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_parsed_recording_tasks(
    archive: *const CaptureAndroidParsedArchive,
    rec_index: u32,
) -> *const u32 {
    if archive.is_null() {
        return ptr::null();
    }
    let archive = &*archive;
    archive
        .0
        .recordings
        .get(rec_index as usize)
        .map(|r| r.as_ptr())
        .unwrap_or(ptr::null())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_parsed_free(
    archive: *mut CaptureAndroidParsedArchive,
) {
    if !archive.is_null() {
        drop(Box::from_raw(archive));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_empty_metadata() -> CaptureAndroidMetadata {
    let m = capture::CaptureMetadata::empty();
    CaptureAndroidMetadata {
        version: m.version,
        num_assets: m.num_assets,
        num_recording_captures: m.num_recording_captures,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_is_valid_index(index: i32, len: usize) -> bool {
    capture::is_valid_index(index, len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_placeholder_image_bytes(out_bytes: *mut u8) {
    if out_bytes.is_null() {
        return;
    }
    let bytes = capture::serialize_image_placeholder();
    ptr::copy_nonoverlapping(bytes.as_ptr(), out_bytes, bytes.len());
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_placeholder_image_dim() -> i32 {
    capture::PLACEHOLDER_IMAGE_DIM
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_encoder_new() -> *mut CaptureAndroidEncoder {
    Box::into_raw(Box::new(CaptureAndroidEncoder(CaptureEncoder::new())))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_encoder_push_asset(
    enc: *mut CaptureAndroidEncoder,
    data: *const u8,
    len: usize,
) {
    if enc.is_null() {
        return;
    }
    let bytes = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    let enc = &mut *enc;
    enc.0.push_asset_bytes(bytes);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_encoder_push_recording(
    enc: *mut CaptureAndroidEncoder,
    indices: *const u32,
    count: usize,
) {
    if enc.is_null() {
        return;
    }
    let slice_ids = if indices.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(indices, count)
    };
    let enc = &mut *enc;
    enc.0.push_recording_tasks(slice_ids);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_encoder_finish(
    enc: *const CaptureAndroidEncoder,
) -> *mut CaptureAndroidBytes {
    if enc.is_null() {
        return ptr::null_mut();
    }
    let enc = &*enc;
    let out = enc.0.finish();
    Box::into_raw(Box::new(CaptureAndroidBytes(out)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_encoder_free(enc: *mut CaptureAndroidEncoder) {
    if !enc.is_null() {
        drop(Box::from_raw(enc));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_canvas_poll_status(
    io_capturing: *mut bool,
    manager_capturing: bool,
) -> CaptureAndroidCanvasPollAction {
    if io_capturing.is_null() {
        return CaptureAndroidCanvasPollAction::None;
    }
    let (new_capturing, action) = capture::poll_capture_status(*io_capturing, manager_capturing);
    *io_capturing = new_capturing;
    match action {
        CanvasPollAction::None => CaptureAndroidCanvasPollAction::None,
        CanvasPollAction::AttachRecording => CaptureAndroidCanvasPollAction::AttachRecording,
        CanvasPollAction::DetachRecording => CaptureAndroidCanvasPollAction::DetachRecording,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_canvas_snap_picture(
    io_capturing: *mut bool,
) -> bool {
    if io_capturing.is_null() {
        return false;
    }
    let (new_capturing, should_snap) = capture::snap_picture_transition(*io_capturing);
    *io_capturing = new_capturing;
    should_snap
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_manager_toggle(
    currently_capturing: bool,
    desired_capturing: bool,
) -> CaptureAndroidManagerToggleAction {
    match capture::manager_toggle_action(currently_capturing, desired_capturing) {
        ManagerToggleAction::NoChange => CaptureAndroidManagerToggleAction::NoChange,
        ManagerToggleAction::StartCapture => CaptureAndroidManagerToggleAction::StartCapture,
        ManagerToggleAction::StopCapture => CaptureAndroidManagerToggleAction::StopCapture,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_manager_filter_storage_ids(
    is_capturing: bool,
    has_storage: *const bool,
    candidate_ids: *const u32,
    candidate_count: usize,
    filter_ids: *const u32,
    filter_count: usize,
    out_indices: *mut usize,
    out_cap: usize,
) -> usize {
    let has_s = if has_storage.is_null() || candidate_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(has_storage, candidate_count)
    };
    let cand_s = if candidate_ids.is_null() || candidate_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(candidate_ids, candidate_count)
    };
    let filt_s = if filter_ids.is_null() || filter_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(filter_ids, filter_count)
    };
    let matched = capture::filter_matching_storage_indices(is_capturing, has_s, cand_s, filt_s);
    let n = matched.len().min(out_cap);
    if !out_indices.is_null() && n > 0 {
        ptr::copy_nonoverlapping(matched.as_ptr(), out_indices, n);
    }
    matched.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_manager_plan_insert_recording(
    current_asset_count: u32,
    valid_flags: *const bool,
    count: usize,
    out_indices: *mut u32,
    out_cap: usize,
) -> usize {
    let flags = if valid_flags.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(valid_flags, count)
    };
    let (_, indices) = capture::build_recording_task_indices(current_asset_count, flags);
    let n = indices.len().min(out_cap);
    if !out_indices.is_null() && n > 0 {
        ptr::copy_nonoverlapping(indices.as_ptr(), out_indices, n);
    }
    indices.len()
}

// ============================================================================
// 2. Android Framework TraceUtils, Utils, and Image Factories
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_trace_should_init_perfetto(
    desired_use: bool,
    prev_use: bool,
    built_with_perfetto: bool,
) -> bool {
    android_trace::should_init_perfetto(desired_use, prev_use, built_with_perfetto)
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_safetynet_log_tag() -> u32 {
    android_utils::SAFETY_NET_LOG_TAG
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_unwrap_canvas(
    start: *mut c_void,
    next_fn: extern "C" fn(*mut c_void) -> *mut c_void,
) -> *mut c_void {
    if start.is_null() {
        return ptr::null_mut();
    }
    android_utils::unwrap_canvas_chain(start, |cur| {
        let next = next_fn(cur);
        if next.is_null() {
            None
        } else {
            Some(next)
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_shader_linear_gradient_flags(
    gradient_type_raw: i32,
    premul_interp: bool,
    out_flags: *mut u32,
) -> bool {
    let kind = android_utils::ShaderGradientKind::from_raw(gradient_type_raw);
    match android_utils::linear_gradient_legacy_flags(kind, premul_interp) {
        Some(flags) => {
            if !out_flags.is_null() {
                *out_flags = flags;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_raster_no_copy_mode() -> i32 {
    android_image::raster_from_bitmap_no_copy_mode() as i32
}

// ============================================================================
// 3. Animated Image (`SkAnimatedImage`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidMatrix {
    pub mat: [f32; 9],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidPreSampleSetup {
    pub origin_matrix: CaptureAndroidMatrix,
    pub pre_rotation_width: i32,
    pub pre_rotation_height: i32,
    pub swap_decode_info_wh: bool,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidFrameOnInit {
    RestoreIfNecessary = 0,
    NoRestore = 1,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidFrameInitAction {
    ReuseSetAlphaType = 0,
    AllocCopyAndSwap = 1,
    AllocFresh = 2,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidDecodePlanOutcome {
    FinishError = 0,
    CacheHitDisplay = 1,
    CacheHitSwapRestore = 2,
    CacheHitSwapDecoding = 3,
    NeedDecode = 4,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaptureAndroidFramePrepOp {
    None = 0,
    SwapDecodingRestore = 1,
    CopyDecodingToRestoreIgnoreFailure = 2,
    CopyDisplayToDecoding = 3,
    CopyRestoreToDecoding = 4,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidAnimState {
    pub frame_count: i32,
    pub repetition_count: i32,
    pub repetitions_completed: i32,
    pub finished: bool,
    pub current_frame_duration: i32,
    pub display_index: i32,
    pub display_disposal: i32,
    pub decoding_index: i32,
    pub decoding_disposal: i32,
    pub restore_index: i32,
    pub restore_disposal: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidCodecFrameInfo {
    pub required_frame: i32,
    pub duration: i32,
    pub fully_received: bool,
    pub is_opaque_alpha: bool,
    pub disposal: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct CaptureAndroidDecodeStepPlan {
    pub outcome: CaptureAndroidDecodePlanOutcome,
    pub return_duration: i32,
    pub prep_op: CaptureAndroidFramePrepOp,
    pub prior_frame: i32,
    pub use_opaque_alpha: bool,
    pub animation_ended: bool,
    pub disposal: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidDrawPlan {
    pub simple: bool,
    pub bounds: CaptureAndroidRect,
    pub use_save_layer: bool,
    pub use_post_process: bool,
    pub force_premul_for_snapshot: bool,
    pub snapshot_width: i32,
    pub snapshot_height: i32,
}

impl From<CaptureAndroidIRect> for IRect {
    fn from(r: CaptureAndroidIRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<IRect> for CaptureAndroidIRect {
    fn from(r: IRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<CaptureAndroidAnimState> for AnimatedImageState {
    fn from(s: CaptureAndroidAnimState) -> Self {
        Self {
            frame_count: s.frame_count,
            repetition_count: s.repetition_count,
            repetitions_completed: s.repetitions_completed,
            finished: s.finished,
            current_frame_duration: s.current_frame_duration,
            display: FrameSlotMeta {
                index: s.display_index,
                disposal: DisposalMethod::from_raw(s.display_disposal),
            },
            decoding: FrameSlotMeta {
                index: s.decoding_index,
                disposal: DisposalMethod::from_raw(s.decoding_disposal),
            },
            restore: FrameSlotMeta {
                index: s.restore_index,
                disposal: DisposalMethod::from_raw(s.restore_disposal),
            },
        }
    }
}

impl From<AnimatedImageState> for CaptureAndroidAnimState {
    fn from(s: AnimatedImageState) -> Self {
        Self {
            frame_count: s.frame_count,
            repetition_count: s.repetition_count,
            repetitions_completed: s.repetitions_completed,
            finished: s.finished,
            current_frame_duration: s.current_frame_duration,
            display_index: s.display.index,
            display_disposal: s.display.disposal as i32,
            decoding_index: s.decoding.index,
            decoding_disposal: s.decoding.disposal as i32,
            restore_index: s.restore.index,
            restore_disposal: s.restore.disposal as i32,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_anim_validate_make(
    has_codec: bool,
    requested_width: i32,
    requested_height: i32,
    crop_rect: CaptureAndroidIRect,
) -> bool {
    animated_image::validate_make_bounds(
        has_codec,
        requested_width,
        requested_height,
        crop_rect.into(),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_default_dims(
    codec_width: i32,
    codec_height: i32,
    origin: i32,
    out_width: *mut i32,
    out_height: *mut i32,
    out_crop: *mut CaptureAndroidIRect,
) {
    let (w, h, crop) = animated_image::default_make_dimensions(codec_width, codec_height, origin);
    if !out_width.is_null() {
        *out_width = w;
    }
    if !out_height.is_null() {
        *out_height = h;
    }
    if !out_crop.is_null() {
        *out_crop = crop.into();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_anim_pre_sample_setup(
    requested_width: i32,
    requested_height: i32,
    origin: i32,
) -> CaptureAndroidPreSampleSetup {
    let s = animated_image::compute_pre_sample_setup(requested_width, requested_height, origin);
    CaptureAndroidPreSampleSetup {
        origin_matrix: CaptureAndroidMatrix {
            mat: s.origin_matrix.m,
        },
        pre_rotation_width: s.pre_rotation_width,
        pre_rotation_height: s.pre_rotation_height,
        swap_decode_info_wh: s.swap_decode_info_wh,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_anim_finalize_matrix(
    origin_matrix: CaptureAndroidMatrix,
    pre_rot_w: i32,
    pre_rot_h: i32,
    decode_w: i32,
    decode_h: i32,
    crop_rect: CaptureAndroidIRect,
) -> CaptureAndroidMatrix {
    let mat = animated_image::finalize_matrix(
        Matrix3x3 {
            m: origin_matrix.mat,
        },
        pre_rot_w,
        pre_rot_h,
        decode_w,
        decode_h,
        crop_rect.into(),
    );
    CaptureAndroidMatrix { mat: mat.m }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_anim_compute_bounds(
    crop_rect: CaptureAndroidIRect,
) -> CaptureAndroidRect {
    let b = animated_image::compute_bounds(crop_rect.into());
    CaptureAndroidRect {
        left: b.left,
        top: b.top,
        right: b.right,
        bottom: b.bottom,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_anim_plan_frame_init(
    has_pixels: bool,
    pixel_ref_unique: bool,
    on_init: CaptureAndroidFrameOnInit,
) -> CaptureAndroidFrameInitAction {
    let mode = match on_init {
        CaptureAndroidFrameOnInit::RestoreIfNecessary => FrameOnInit::RestoreIfNecessary,
        CaptureAndroidFrameOnInit::NoRestore => FrameOnInit::NoRestore,
    };
    match animated_image::plan_frame_init(has_pixels, pixel_ref_unique, mode) {
        FrameInitAction::ReuseSetAlphaType => CaptureAndroidFrameInitAction::ReuseSetAlphaType,
        FrameInitAction::AllocCopyAndSwap => CaptureAndroidFrameInitAction::AllocCopyAndSwap,
        FrameInitAction::AllocFresh => CaptureAndroidFrameInitAction::AllocFresh,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_reset(
    state: *mut CaptureAndroidAnimState,
) -> bool {
    if state.is_null() {
        return false;
    }
    let mut st: AnimatedImageState = (*state).into();
    let should_decode = st.reset();
    *state = st.into();
    should_decode
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_finish(
    state: *mut CaptureAndroidAnimState,
) -> i32 {
    if state.is_null() {
        return animated_image::ANIMATED_IMAGE_FINISHED;
    }
    let mut st: AnimatedImageState = (*state).into();
    let res = st.finish();
    *state = st.into();
    res
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_compute_next_frame(
    state: *mut CaptureAndroidAnimState,
    current: i32,
    out_animation_ended: *mut bool,
) -> i32 {
    if state.is_null() {
        if !out_animation_ended.is_null() {
            *out_animation_ended = true;
        }
        return 0;
    }
    let mut st: AnimatedImageState = (*state).into();
    let (frame, ended) = st.compute_next_frame(current);
    *state = st.into();
    if !out_animation_ended.is_null() {
        *out_animation_ended = ended;
    }
    frame
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_begin_decode(
    state: *mut CaptureAndroidAnimState,
    out_frame_to_decode: *mut i32,
    out_animation_ended: *mut bool,
) -> bool {
    if state.is_null() {
        return false;
    }
    let mut st: AnimatedImageState = (*state).into();
    match st.begin_decode_next_frame() {
        DecodeBeginResult::AlreadyFinished => {
            *state = st.into();
            false
        }
        DecodeBeginResult::NeedFrameInfo {
            frame_to_decode,
            animation_ended,
        } => {
            *state = st.into();
            if !out_frame_to_decode.is_null() {
                *out_frame_to_decode = frame_to_decode;
            }
            if !out_animation_ended.is_null() {
                *out_animation_ended = animation_ended;
            }
            true
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_plan_decode(
    state: *mut CaptureAndroidAnimState,
    frame_to_decode: i32,
    animation_ended: bool,
    frame_info_found: bool,
    frame_info: CaptureAndroidCodecFrameInfo,
    codec_is_opaque: bool,
) -> CaptureAndroidDecodeStepPlan {
    if state.is_null() {
        return CaptureAndroidDecodeStepPlan {
            outcome: CaptureAndroidDecodePlanOutcome::FinishError,
            return_duration: animated_image::ANIMATED_IMAGE_FINISHED,
            prep_op: CaptureAndroidFramePrepOp::None,
            prior_frame: animated_image::CODEC_NO_FRAME,
            use_opaque_alpha: false,
            animation_ended: true,
            disposal: DisposalMethod::Keep as i32,
        };
    }
    let mut st: AnimatedImageState = (*state).into();
    let plan = st.plan_decode_step(
        frame_to_decode,
        animation_ended,
        frame_info_found,
        CodecFrameInfoInput {
            required_frame: frame_info.required_frame,
            duration: frame_info.duration,
            fully_received: frame_info.fully_received,
            is_opaque_alpha: frame_info.is_opaque_alpha,
            disposal: DisposalMethod::from_raw(frame_info.disposal),
        },
        codec_is_opaque,
    );
    *state = st.into();
    CaptureAndroidDecodeStepPlan {
        outcome: match plan.outcome {
            DecodePlanOutcome::FinishError => CaptureAndroidDecodePlanOutcome::FinishError,
            DecodePlanOutcome::CacheHitDisplay => CaptureAndroidDecodePlanOutcome::CacheHitDisplay,
            DecodePlanOutcome::CacheHitSwapRestore => {
                CaptureAndroidDecodePlanOutcome::CacheHitSwapRestore
            }
            DecodePlanOutcome::CacheHitSwapDecoding => {
                CaptureAndroidDecodePlanOutcome::CacheHitSwapDecoding
            }
            DecodePlanOutcome::NeedDecode => CaptureAndroidDecodePlanOutcome::NeedDecode,
        },
        return_duration: plan.return_duration,
        prep_op: match plan.prep_op {
            FramePrepOp::None => CaptureAndroidFramePrepOp::None,
            FramePrepOp::SwapDecodingRestore => CaptureAndroidFramePrepOp::SwapDecodingRestore,
            FramePrepOp::CopyDecodingToRestoreIgnoreFailure => {
                CaptureAndroidFramePrepOp::CopyDecodingToRestoreIgnoreFailure
            }
            FramePrepOp::CopyDisplayToDecoding => CaptureAndroidFramePrepOp::CopyDisplayToDecoding,
            FramePrepOp::CopyRestoreToDecoding => CaptureAndroidFramePrepOp::CopyRestoreToDecoding,
        },
        prior_frame: plan.prior_frame,
        use_opaque_alpha: plan.use_opaque_alpha,
        animation_ended: plan.animation_ended,
        disposal: plan.disposal as i32,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_anim_complete_decode(
    state: *mut CaptureAndroidAnimState,
    decode_succeeded: bool,
    frame_to_decode: i32,
    disposal: i32,
    animation_ended: bool,
    has_heif_duration: bool,
    heif_duration: i32,
) -> i32 {
    if state.is_null() {
        return animated_image::ANIMATED_IMAGE_FINISHED;
    }
    let mut st: AnimatedImageState = (*state).into();
    let heif_opt = if has_heif_duration {
        Some(heif_duration)
    } else {
        None
    };
    let dur = st.complete_decode_step(
        decode_succeeded,
        frame_to_decode,
        DisposalMethod::from_raw(disposal),
        animation_ended,
        heif_opt,
    );
    *state = st.into();
    dur
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_anim_draw_plan(
    matrix: CaptureAndroidMatrix,
    has_post_process: bool,
    crop_rect: CaptureAndroidIRect,
    decode_w: i32,
    decode_h: i32,
) -> CaptureAndroidDrawPlan {
    let p = animated_image::compute_draw_plan(
        Matrix3x3 { m: matrix.mat },
        has_post_process,
        crop_rect.into(),
        decode_w,
        decode_h,
    );
    CaptureAndroidDrawPlan {
        simple: p.simple,
        bounds: CaptureAndroidRect {
            left: p.bounds.left,
            top: p.bounds.top,
            right: p.bounds.right,
            bottom: p.bounds.bottom,
        },
        use_save_layer: p.use_save_layer,
        use_post_process: p.use_post_process,
        force_premul_for_snapshot: p.force_premul_for_snapshot,
        snapshot_width: p.snapshot_width,
        snapshot_height: p.snapshot_height,
    }
}

// ============================================================================
// 4. Ganesh Vulkan Secondary CB (`GrVkSecondaryCBDrawContext`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidVkFlushResult {
    pub success: bool,
    pub semaphores_submitted: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidVkCharFlags {
    pub valid: bool,
    pub textureable: bool,
    pub mipmapped: bool,
    pub uses_gl_fbo0: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub vulkan_secondary_cb_compatible: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct CaptureAndroidVkCompatInput {
    pub has_direct_context: bool,
    pub char_is_valid: bool,
    pub char_vk_secondary_cb_compatible: bool,
    pub char_is_textureable: bool,
    pub char_uses_gl_fbo0: bool,
    pub device_is_unknown_color_type: bool,
    pub char_has_context_info: bool,
    pub char_context_matches: bool,
    pub char_cache_max_resource_bytes: usize,
    pub device_max_resource_bytes: usize,
    pub char_origin: i32,
    pub device_origin: i32,
    pub backend_format_matches: bool,
    pub char_width: i32,
    pub device_width: i32,
    pub char_height: i32,
    pub device_height: i32,
    pub char_color_type: i32,
    pub device_color_type: i32,
    pub char_sample_count: i32,
    pub device_sample_count: i32,
    pub color_space_equals: bool,
    pub char_is_protected: bool,
    pub device_is_protected: bool,
    pub surface_props_equals: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_vk_secondary_cb_validate_make_ctx(
    has_rcontext: bool,
    is_vulkan: bool,
    is_abandoned: bool,
    has_resource_provider: bool,
) -> bool {
    vk_secondary_cb::validate_make_context(
        has_rcontext,
        is_vulkan,
        is_abandoned,
        has_resource_provider,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_vk_secondary_cb_validate_make_target(
    has_rt: bool,
    is_format_renderable: bool,
) -> bool {
    vk_secondary_cb::validate_make_target(has_rt, is_format_renderable)
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_vk_secondary_cb_sample_count() -> i32 {
    vk_secondary_cb::VK_SECONDARY_CB_CREATE_POLICY.sample_count
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_vk_secondary_cb_combine_flush(
    has_dcontext: bool,
    flush_success: bool,
    flush_semaphores_submitted: bool,
    submit_success: bool,
) -> CaptureAndroidVkFlushResult {
    let res = vk_secondary_cb::combine_flush_result(
        has_dcontext,
        flush_success,
        flush_semaphores_submitted,
        submit_success,
    );
    CaptureAndroidVkFlushResult {
        success: res.success,
        semaphores_submitted: res.semaphores_submitted,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_vk_secondary_cb_characterize_flags(
    has_dcontext: bool,
    is_unknown_color_type: bool,
) -> CaptureAndroidVkCharFlags {
    match vk_secondary_cb::characterize_flags(has_dcontext, is_unknown_color_type) {
        Some(flags) => CaptureAndroidVkCharFlags {
            valid: true,
            textureable: flags.textureable,
            mipmapped: flags.mipmapped,
            uses_gl_fbo0: flags.uses_gl_fbo0,
            vk_rt_supports_input_attachment: flags.vk_rt_supports_input_attachment,
            vulkan_secondary_cb_compatible: flags.vulkan_secondary_cb_compatible,
        },
        None => CaptureAndroidVkCharFlags::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_capture_android_vk_secondary_cb_is_compatible(
    input: *const CaptureAndroidVkCompatInput,
) -> bool {
    if input.is_null() {
        return false;
    }
    let i = *input;
    vk_secondary_cb::is_compatible(&VkSecondaryCBCompatInput {
        has_direct_context: i.has_direct_context,
        char_is_valid: i.char_is_valid,
        char_vk_secondary_cb_compatible: i.char_vk_secondary_cb_compatible,
        char_is_textureable: i.char_is_textureable,
        char_uses_gl_fbo0: i.char_uses_gl_fbo0,
        device_is_unknown_color_type: i.device_is_unknown_color_type,
        char_has_context_info: i.char_has_context_info,
        char_context_matches: i.char_context_matches,
        char_cache_max_resource_bytes: i.char_cache_max_resource_bytes,
        device_max_resource_bytes: i.device_max_resource_bytes,
        char_origin: i.char_origin,
        device_origin: i.device_origin,
        backend_format_matches: i.backend_format_matches,
        char_width: i.char_width,
        device_width: i.device_width,
        char_height: i.char_height,
        device_height: i.device_height,
        char_color_type: i.char_color_type,
        device_color_type: i.device_color_type,
        char_sample_count: i.char_sample_count,
        device_sample_count: i.device_sample_count,
        color_space_equals: i.color_space_equals,
        char_is_protected: i.char_is_protected,
        device_is_protected: i.device_is_protected,
        surface_props_equals: i.surface_props_equals,
    })
}

#[no_mangle]
pub extern "C" fn skia_rs_capture_android_vk_secondary_cb_can_draw(
    has_ddl: bool,
    is_compatible: bool,
    has_dcontext: bool,
) -> bool {
    vk_secondary_cb::can_draw_ddl(has_ddl, is_compatible, has_dcontext)
}
