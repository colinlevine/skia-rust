//! C++/Rust FFI bindings for `skia-rs-resources` (`P5.4`: `modules/skresources/` +
//! `modules/audioplayer/`).

use std::ffi::{c_char, CStr};
use std::ptr;
use std::slice;

use skia_rs_resources::{
    anim_player::{
        AnimCodecPlayerState, AnimFrameInput, DisposalMethod, EncodedOrigin, FrameAlphaType,
    },
    audio_player::{self, AudioState},
    resources::{self, ImageDecodeStrategy, PreDecodeAction, VideoWindowState},
};

// ============================================================================
// Owned byte buffer helper
// ============================================================================

#[repr(C)]
pub struct SkiaRsResourcesBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsResourcesBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_res_free_bytes(buf: SkiaRsResourcesBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const c_char) -> Option<&'a [u8]> {
    if ptr.is_null() {
        None
    } else {
        Some(CStr::from_ptr(ptr).to_bytes())
    }
}

// ============================================================================
// `modules/skresources/src/SkResources.cpp` FFI shims
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_res_join_path(
    base_dir: *const c_char,
    resource_path: *const c_char,
    resource_name: *const c_char,
    separator: u8,
    out: *mut SkiaRsResourcesBytes,
) {
    if out.is_null() {
        return;
    }
    let base = cstr_bytes(base_dir).unwrap_or(&[]);
    let rpath = cstr_bytes(resource_path).unwrap_or(&[]);
    let rname = cstr_bytes(resource_name).unwrap_or(&[]);
    let joined = resources::join_resource_path(base, rpath, rname, separator);
    *out = SkiaRsResourcesBytes::from_vec(joined);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_res_decode_data_uri(
    prefix: *const c_char,
    uri: *const c_char,
    out: *mut SkiaRsResourcesBytes,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = SkiaRsResourcesBytes::empty();

    let (Some(prefix_bytes), Some(uri_bytes)) = (cstr_bytes(prefix), cstr_bytes(uri)) else {
        return false;
    };

    match resources::decode_data_uri(prefix_bytes, uri_bytes) {
        Some(decoded) => {
            *out = SkiaRsResourcesBytes::from_vec(decoded);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_res_normalize_cache_key(
    resource_id: *const c_char,
    out: *mut SkiaRsResourcesBytes,
) {
    if out.is_null() {
        return;
    }
    let key = resources::normalize_cache_key(cstr_bytes(resource_id));
    *out = SkiaRsResourcesBytes::from_vec(key);
}

#[no_mangle]
pub extern "C" fn skia_rs_res_is_multi_frame(duration_ms: u32) -> bool {
    resources::is_multi_frame(duration_ms)
}

#[no_mangle]
pub extern "C" fn skia_rs_res_should_generate_frame(
    has_cached_frame: bool,
    duration_ms: u32,
) -> bool {
    resources::should_generate_frame(has_cached_frame, duration_ms)
}

#[no_mangle]
pub extern "C" fn skia_rs_res_seconds_to_msec(t_secs: f32) -> u32 {
    resources::seconds_to_msec(t_secs)
}

/// Returns:
/// - `0`: `KeepAsIs`
/// - `1`: `MakeRaster`
/// - `2`: `Downscale` (writes target dimensions to `out_width` / `out_height`)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_res_plan_predecode(
    strategy: u8,
    is_lazy: bool,
    width: i32,
    height: i32,
    out_width: *mut i32,
    out_height: *mut i32,
) -> u8 {
    match resources::plan_predecode(
        ImageDecodeStrategy::from_u8(strategy),
        is_lazy,
        width,
        height,
    ) {
        PreDecodeAction::KeepAsIs => 0,
        PreDecodeAction::MakeRaster => 1,
        PreDecodeAction::Downscale {
            width: dst_w,
            height: dst_h,
        } => {
            if !out_width.is_null() {
                *out_width = dst_w;
            }
            if !out_height.is_null() {
                *out_height = dst_h;
            }
            2
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_res_video_pin_time(t_float: f32, duration: f64) -> f64 {
    VideoWindowState::pin_time(t_float, duration)
}

#[no_mangle]
pub extern "C" fn skia_rs_res_video_needs_rewind(stamp0: f64, t: f64) -> bool {
    let win = VideoWindowState {
        stamp0,
        stamp1: 0.0,
        eof: false,
    };
    win.needs_rewind(t)
}

#[no_mangle]
pub extern "C" fn skia_rs_res_video_should_advance(eof: bool, stamp1: f64, t: f64) -> bool {
    let win = VideoWindowState {
        stamp0: 0.0,
        stamp1,
        eof,
    };
    win.should_advance(t)
}

// ============================================================================
// `modules/skresources/src/SkAnimCodecPlayer.cpp` FFI shims
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsAnimFrameInput {
    pub duration_ms: i32,
    pub required_frame: i32,
    pub alpha_type: i32,
    pub disposal_method: i32,
}

#[repr(C)]
pub struct SkiaRsAnimDecodePlan {
    pub use_cached: bool,
    pub frame_index: i32,
    pub promote_to_premul: bool,
    pub copy_prior_frame: i32,
    pub apply_origin: bool,
    pub oriented_width: i32,
    pub oriented_height: i32,
    pub origin_matrix: [f32; 9],
    pub inverse_origin_matrix: [f32; 9],
}

pub struct SkiaRsAnimPlayer {
    inner: AnimCodecPlayerState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_new(
    width: i32,
    height: i32,
    origin: i32,
    is_opaque: bool,
    frames_ptr: *const SkiaRsAnimFrameInput,
    frame_count: usize,
) -> *mut SkiaRsAnimPlayer {
    let raw_frames = if frames_ptr.is_null() || frame_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(frames_ptr, frame_count)
    };

    let mut inputs = Vec::with_capacity(raw_frames.len());
    for f in raw_frames {
        inputs.push(AnimFrameInput {
            duration_ms: f.duration_ms,
            required_frame: f.required_frame,
            alpha_type: FrameAlphaType::from_i32(f.alpha_type),
            disposal_method: DisposalMethod::from_i32(f.disposal_method),
        });
    }

    let state = AnimCodecPlayerState::new(
        width,
        height,
        EncodedOrigin::from_i32(origin),
        is_opaque,
        &inputs,
    );
    Box::into_raw(Box::new(SkiaRsAnimPlayer { inner: state }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_destroy(player: *mut SkiaRsAnimPlayer) {
    if !player.is_null() {
        drop(Box::from_raw(player));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_duration(player: *const SkiaRsAnimPlayer) -> u32 {
    if player.is_null() {
        return 0;
    }
    (*player).inner.total_duration()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_is_static(player: *const SkiaRsAnimPlayer) -> bool {
    if player.is_null() {
        return true;
    }
    (*player).inner.is_static()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_frame_count(
    player: *const SkiaRsAnimPlayer,
) -> usize {
    if player.is_null() {
        return 0;
    }
    (*player).inner.frame_count()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_frame_end_time(
    player: *const SkiaRsAnimPlayer,
    index: usize,
) -> u32 {
    if player.is_null() {
        return 0;
    }
    (*player).inner.frame_end_time(index).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_current_index(
    player: *const SkiaRsAnimPlayer,
) -> i32 {
    if player.is_null() {
        return 0;
    }
    (*player).inner.current_index() as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_dimensions(
    player: *const SkiaRsAnimPlayer,
    out_width: *mut i32,
    out_height: *mut i32,
) {
    let (w, h) = if player.is_null() {
        (0, 0)
    } else {
        (*player).inner.dimensions()
    };
    if !out_width.is_null() {
        *out_width = w;
    }
    if !out_height.is_null() {
        *out_height = h;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_seek(
    player: *mut SkiaRsAnimPlayer,
    msec: u32,
) -> bool {
    if player.is_null() {
        return false;
    }
    (*player).inner.seek(msec)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_plan_frame(
    player: *const SkiaRsAnimPlayer,
    index: i32,
    out_plan: *mut SkiaRsAnimDecodePlan,
) -> bool {
    if player.is_null() || out_plan.is_null() || index < 0 {
        return false;
    }
    match (*player).inner.plan_frame_at(index as usize) {
        Some(plan) => {
            *out_plan = SkiaRsAnimDecodePlan {
                use_cached: plan.use_cached,
                frame_index: plan.frame_index,
                promote_to_premul: plan.promote_to_premul,
                copy_prior_frame: plan.copy_prior_frame,
                apply_origin: plan.apply_origin,
                oriented_width: plan.oriented_width,
                oriented_height: plan.oriented_height,
                origin_matrix: plan.origin_matrix,
                inverse_origin_matrix: plan.inverse_origin_matrix,
            };
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_anim_player_mark_cached(
    player: *mut SkiaRsAnimPlayer,
    index: i32,
) {
    if player.is_null() || index < 0 {
        return;
    }
    (*player).inner.mark_frame_cached(index as usize);
}

// ============================================================================
// `modules/audioplayer/SkAudioPlayer.cpp` + `SkAudioPlayer_none.cpp` FFI shims
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_audio_prepare_set_time(
    requested: f64,
    duration: f64,
    current_time: f64,
    out_time: *mut f64,
) -> bool {
    let (should_update, target) = audio_player::prepare_set_time(requested, duration, current_time);
    if !out_time.is_null() {
        *out_time = target;
    }
    should_update
}

#[no_mangle]
pub extern "C" fn skia_rs_audio_normalized_to_time(normalized: f64, duration: f64) -> f64 {
    audio_player::normalized_to_time(normalized, duration)
}

#[no_mangle]
pub extern "C" fn skia_rs_audio_time_to_normalized(time: f64, duration: f64) -> f64 {
    audio_player::time_to_normalized(time, duration)
}

#[no_mangle]
pub extern "C" fn skia_rs_audio_should_set_state(
    current_state: u8,
    requested_state: u8,
) -> bool {
    audio_player::should_set_state(
        AudioState::from_u8(current_state),
        AudioState::from_u8(requested_state),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_audio_prepare_set_rate(
    requested: f32,
    current_rate: f32,
    out_rate: *mut f32,
) -> bool {
    let (should_update, target) = audio_player::prepare_set_rate(requested, current_rate);
    if !out_rate.is_null() {
        *out_rate = target;
    }
    should_update
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_audio_prepare_set_volume(
    requested: f32,
    current_volume: f32,
    out_volume: *mut f32,
) -> bool {
    let (should_update, target) = audio_player::prepare_set_volume(requested, current_volume);
    if !out_volume.is_null() {
        *out_volume = target;
    }
    should_update
}

#[no_mangle]
pub extern "C" fn skia_rs_audio_default_backend_available() -> bool {
    audio_player::default_backend_available()
}
