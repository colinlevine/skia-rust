//! Safe Rust implementation for `src/android/SkAnimatedImage.cpp`.
//!
//! Ports:
//! - Crop rectangle validation (`SkIRect::contains`) and EXIF orientation dimension/matrix setup.
//! - `[crop] X [origin] X [scale]` 3x3 affine matrix composition and `simple()` predicate.
//! - `Frame::init` pixel-ref ownership decision logic.
//! - Complete 3-slot (`Display`, `Decoding`, `Restore`) animation state machine:
//!   `computeNextFrame`, `reset`, `finish`, `decodeNextFrame` planning & completion,
//!   repetition counting (`kRepetitionCountInfinite`, `kFinished`), disposal-method
//!   (`kRestorePrevious`) frame preservation, and HEIF post-decode duration update.
//! - `onDraw` and `getCurrentFrame` rendering plans.

/// Returned by `decodeNextFrame` and `currentFrameDuration` when the animation is not running.
pub const ANIMATED_IMAGE_FINISHED: i32 = -1;
/// Matches `SkCodec::kNoFrame`.
pub const CODEC_NO_FRAME: i32 = -1;
/// Matches `SkCodec::kRepetitionCountInfinite`.
pub const REPETITION_COUNT_INFINITE: i32 = -1;

/// Matches `SkCodecAnimation::DisposalMethod`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisposalMethod {
    Keep = 1,
    RestoreBGColor = 2,
    RestorePrevious = 3,
}

impl DisposalMethod {
    pub const fn from_raw(raw: i32) -> Self {
        match raw {
            2 => Self::RestoreBGColor,
            3 => Self::RestorePrevious,
            _ => Self::Keep,
        }
    }

    pub const fn is_restore_previous(self) -> bool {
        matches!(self, Self::RestorePrevious)
    }
}

/// Integer rectangle matching `SkIRect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const fn make_wh(w: i32, h: i32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }

    pub const fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub const fn width(self) -> i32 {
        self.right.wrapping_sub(self.left)
    }

    pub const fn height(self) -> i32 {
        self.bottom.wrapping_sub(self.top)
    }

    /// Matches `SkIRect::contains(const SkIRect& r)` exactly.
    pub const fn contains(self, r: IRect) -> bool {
        !r.is_empty()
            && !self.is_empty()
            && self.left <= r.left
            && self.top <= r.top
            && self.right >= r.right
            && self.bottom >= r.bottom
    }
}

/// Float rectangle matching `SkRect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Row-major 3x3 matrix matching `SkMatrix` (`[scaleX, skewX, transX, skewY, scaleY, transY, persp0, persp1, persp2]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix3x3 {
    pub m: [f32; 9],
}

impl Matrix3x3 {
    pub const fn identity() -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    pub const fn is_identity(self) -> bool {
        self.m[0] == 1.0
            && self.m[1] == 0.0
            && self.m[2] == 0.0
            && self.m[3] == 0.0
            && self.m[4] == 1.0
            && self.m[5] == 0.0
            && self.m[6] == 0.0
            && self.m[7] == 0.0
            && self.m[8] == 1.0
    }

    /// Computes `self * Scale(sx, sy)` matching `SkMatrix::preConcat(SkMatrix::Scale(sx, sy))`.
    pub fn pre_scale(mut self, sx: f32, sy: f32) -> Self {
        self.m[0] *= sx;
        self.m[3] *= sx;
        self.m[6] *= sx;
        self.m[1] *= sy;
        self.m[4] *= sy;
        self.m[7] *= sy;
        self
    }

    /// Computes `Translate(tx, ty) * self` matching `SkMatrix::postConcat(SkMatrix::Translate(tx, ty))`.
    pub fn post_translate(mut self, tx: f32, ty: f32) -> Self {
        self.m[0] += tx * self.m[6];
        self.m[1] += tx * self.m[7];
        self.m[2] += tx * self.m[8];
        self.m[3] += ty * self.m[6];
        self.m[4] += ty * self.m[7];
        self.m[5] += ty * self.m[8];
        self
    }
}

/// Returns true if EXIF `SkEncodedOrigin` (1..=8) includes a 90-degree rotation
/// (`kLeftTop_SkEncodedOrigin = 5` ..= `kLeftBottom_SkEncodedOrigin = 8`).
pub const fn encoded_origin_swaps_width_height(origin: i32) -> bool {
    origin >= 5
}

/// Matches `SkEncodedOriginToMatrix(origin, w, h)` in `include/codec/SkEncodedOrigin.h`.
pub fn encoded_origin_to_matrix(origin: i32, w: i32, h: i32) -> Matrix3x3 {
    let wf = w as f32;
    let hf = h as f32;
    match origin {
        1 => Matrix3x3::identity(),
        2 => Matrix3x3 {
            m: [-1.0, 0.0, wf, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        },
        3 => Matrix3x3 {
            m: [-1.0, 0.0, wf, 0.0, -1.0, hf, 0.0, 0.0, 1.0],
        },
        4 => Matrix3x3 {
            m: [1.0, 0.0, 0.0, 0.0, -1.0, hf, 0.0, 0.0, 1.0],
        },
        5 => Matrix3x3 {
            m: [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        },
        6 => Matrix3x3 {
            m: [0.0, -1.0, wf, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        },
        7 => Matrix3x3 {
            m: [0.0, -1.0, wf, -1.0, 0.0, hf, 0.0, 0.0, 1.0],
        },
        8 => Matrix3x3 {
            m: [0.0, 1.0, 0.0, -1.0, 0.0, hf, 0.0, 0.0, 1.0],
        },
        _ => Matrix3x3::identity(),
    }
}

/// Validates `SkAnimatedImage::Make(codec, requestedInfo, cropRect, postProcess)`.
pub const fn validate_make_bounds(
    has_codec: bool,
    requested_width: i32,
    requested_height: i32,
    crop_rect: IRect,
) -> bool {
    has_codec && IRect::make_wh(requested_width, requested_height).contains(crop_rect)
}

/// Computes the default dimensions and crop rect for `SkAnimatedImage::Make(codec)`.
pub const fn default_make_dimensions(
    codec_width: i32,
    codec_height: i32,
    origin: i32,
) -> (i32, i32, IRect) {
    let (w, h) = if encoded_origin_swaps_width_height(origin) {
        (codec_height, codec_width)
    } else {
        (codec_width, codec_height)
    };
    (w, h, IRect::make_wh(w, h))
}

/// Output of the pre-sampling setup step in `SkAnimatedImage::SkAnimatedImage`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreSampleSetup {
    pub origin_matrix: Matrix3x3,
    pub pre_rotation_width: i32,
    pub pre_rotation_height: i32,
    pub swap_decode_info_wh: bool,
}

/// First stage of `SkAnimatedImage` constructor: computes origin matrix and pre-rotation size.
pub fn compute_pre_sample_setup(
    requested_width: i32,
    requested_height: i32,
    origin: i32,
) -> PreSampleSetup {
    if origin != 1 {
        let origin_matrix = encoded_origin_to_matrix(origin, requested_width, requested_height);
        if encoded_origin_swaps_width_height(origin) {
            return PreSampleSetup {
                origin_matrix,
                pre_rotation_width: requested_height,
                pre_rotation_height: requested_width,
                swap_decode_info_wh: true,
            };
        }
        return PreSampleSetup {
            origin_matrix,
            pre_rotation_width: requested_width,
            pre_rotation_height: requested_height,
            swap_decode_info_wh: false,
        };
    }
    PreSampleSetup {
        origin_matrix: Matrix3x3::identity(),
        pre_rotation_width: requested_width,
        pre_rotation_height: requested_height,
        swap_decode_info_wh: false,
    }
}

/// Second stage of `SkAnimatedImage` constructor: composes `[crop] X [origin] X [scale]`.
pub fn finalize_matrix(
    origin_matrix: Matrix3x3,
    pre_rotation_width: i32,
    pre_rotation_height: i32,
    decode_width: i32,
    decode_height: i32,
    crop_rect: IRect,
) -> Matrix3x3 {
    let mut mat = origin_matrix;
    if pre_rotation_width != decode_width || pre_rotation_height != decode_height {
        let scale_x = (pre_rotation_width as f32) / (decode_width as f32);
        let scale_y = (pre_rotation_height as f32) / (decode_height as f32);
        mat = mat.pre_scale(scale_x, scale_y);
    }
    mat.post_translate(
        crop_rect.left.wrapping_neg() as f32,
        crop_rect.top.wrapping_neg() as f32,
    )
}

/// Matches `SkAnimatedImage::onGetBounds()`.
pub const fn compute_bounds(crop_rect: IRect) -> Rect {
    Rect {
        left: 0.0,
        top: 0.0,
        right: crop_rect.width() as f32,
        bottom: crop_rect.height() as f32,
    }
}

/// Matches `SkAnimatedImage::simple()`.
pub const fn is_simple(
    matrix: Matrix3x3,
    has_post_process: bool,
    crop_rect: IRect,
    decode_width: i32,
    decode_height: i32,
) -> bool {
    let decode_bounds = IRect::make_wh(decode_width, decode_height);
    matrix.is_identity()
        && !has_post_process
        && crop_rect.left == decode_bounds.left
        && crop_rect.top == decode_bounds.top
        && crop_rect.right == decode_bounds.right
        && crop_rect.bottom == decode_bounds.bottom
}

/// Matches `SkAnimatedImage::Frame::OnInit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOnInit {
    RestoreIfNecessary = 0,
    NoRestore = 1,
}

/// Decision produced for `SkAnimatedImage::Frame::init`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameInitAction {
    /// Existing bitmap pixels are uniquely owned; update alphaType in place and return true.
    ReuseSetAlphaType = 0,
    /// Existing bitmap pixels are shared and `RestoreIfNecessary` was requested:
    /// allocate a temporary bitmap, memcpy old pixels, and swap into `fBitmap`.
    AllocCopyAndSwap = 1,
    /// Allocate fresh pixels via `fBitmap.tryAllocPixels(info)`.
    AllocFresh = 2,
}

/// Pure decision function for `SkAnimatedImage::Frame::init`.
pub const fn plan_frame_init(
    has_pixels: bool,
    pixel_ref_unique: bool,
    on_init: FrameOnInit,
) -> FrameInitAction {
    if has_pixels {
        if pixel_ref_unique {
            FrameInitAction::ReuseSetAlphaType
        } else if matches!(on_init, FrameOnInit::RestoreIfNecessary) {
            FrameInitAction::AllocCopyAndSwap
        } else {
            FrameInitAction::AllocFresh
        }
    } else {
        FrameInitAction::AllocFresh
    }
}

// ============================================================================
// 3-slot Animation State Machine
// ============================================================================

/// Metadata tracked for each of the 3 frame slots (`fDisplayFrame`, `fDecodingFrame`, `fRestoreFrame`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSlotMeta {
    pub index: i32,
    pub disposal: DisposalMethod,
}

impl Default for FrameSlotMeta {
    fn default() -> Self {
        Self {
            index: CODEC_NO_FRAME,
            disposal: DisposalMethod::Keep,
        }
    }
}

/// Full animation state machine matching `SkAnimatedImage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimatedImageState {
    pub frame_count: i32,
    pub repetition_count: i32,
    pub repetitions_completed: i32,
    pub finished: bool,
    pub current_frame_duration: i32,
    pub display: FrameSlotMeta,
    pub decoding: FrameSlotMeta,
    pub restore: FrameSlotMeta,
}

impl AnimatedImageState {
    pub const fn new(frame_count: i32, repetition_count: i32) -> Self {
        Self {
            frame_count,
            repetition_count,
            repetitions_completed: 0,
            finished: false,
            current_frame_duration: 0,
            display: FrameSlotMeta {
                index: CODEC_NO_FRAME,
                disposal: DisposalMethod::Keep,
            },
            decoding: FrameSlotMeta {
                index: CODEC_NO_FRAME,
                disposal: DisposalMethod::Keep,
            },
            restore: FrameSlotMeta {
                index: CODEC_NO_FRAME,
                disposal: DisposalMethod::Keep,
            },
        }
    }

    /// Matches `SkAnimatedImage::finish()`.
    pub fn finish(&mut self) -> i32 {
        self.finished = true;
        self.current_frame_duration = ANIMATED_IMAGE_FINISHED;
        ANIMATED_IMAGE_FINISHED
    }

    /// Matches `SkAnimatedImage::reset()`.
    ///
    /// Returns `true` if `decodeNextFrame()` must be invoked immediately.
    pub fn reset(&mut self) -> bool {
        self.finished = false;
        self.repetitions_completed = 0;
        if self.display.index != 0 {
            self.display.index = CODEC_NO_FRAME;
            true
        } else {
            false
        }
    }

    /// Matches `SkAnimatedImage::setRepetitionCount(int newCount)`.
    pub fn set_repetition_count(&mut self, new_count: i32) {
        self.repetition_count = new_count;
    }

    /// Matches `SkAnimatedImage::computeNextFrame(int current, bool* animationEnded)`.
    pub fn compute_next_frame(&mut self, current: i32) -> (i32, bool) {
        let mut animation_ended = false;
        let frame_to_decode = current + 1;
        if frame_to_decode == self.frame_count - 1 {
            // Final frame. Check to determine whether to stop.
            self.repetitions_completed += 1;
            if self.repetition_count != REPETITION_COUNT_INFINITE
                && self.repetitions_completed > self.repetition_count
            {
                animation_ended = true;
            }
        } else if frame_to_decode == self.frame_count {
            return (0, false);
        }
        (frame_to_decode, animation_ended)
    }

    /// Phase 1 of `decodeNextFrame`: check finished & compute target frame index.
    pub fn begin_decode_next_frame(&mut self) -> DecodeBeginResult {
        if self.finished {
            return DecodeBeginResult::AlreadyFinished;
        }
        let (frame_to_decode, animation_ended) = self.compute_next_frame(self.display.index);
        DecodeBeginResult::NeedFrameInfo {
            frame_to_decode,
            animation_ended,
        }
    }

    /// Phase 2 of `decodeNextFrame`: process `getFrameInfo` result, check 3-slot cache hits,
    /// and plan frame preservation + prior-frame dependency before invoking `getAndroidPixels`.
    pub fn plan_decode_step(
        &mut self,
        frame_to_decode: i32,
        mut animation_ended: bool,
        frame_info_found: bool,
        frame_info: CodecFrameInfoInput,
        codec_is_opaque: bool,
    ) -> DecodeStepPlan {
        let effective_info = if frame_info_found {
            if !frame_info.fully_received {
                let dur = self.finish();
                return DecodeStepPlan {
                    outcome: DecodePlanOutcome::FinishError,
                    return_duration: dur,
                    prep_op: FramePrepOp::None,
                    prior_frame: CODEC_NO_FRAME,
                    use_opaque_alpha: false,
                    animation_ended: true,
                    disposal: DisposalMethod::Keep,
                };
            }
            self.current_frame_duration = frame_info.duration;
            frame_info
        } else {
            animation_ended = true;
            if frame_to_decode == 0 {
                // Static image. This is okay.
                self.current_frame_duration = ANIMATED_IMAGE_FINISHED;
                CodecFrameInfoInput {
                    required_frame: CODEC_NO_FRAME,
                    duration: i32::MAX,
                    fully_received: true,
                    is_opaque_alpha: codec_is_opaque,
                    disposal: DisposalMethod::Keep,
                }
            } else {
                let dur = self.finish();
                return DecodeStepPlan {
                    outcome: DecodePlanOutcome::FinishError,
                    return_duration: dur,
                    prep_op: FramePrepOp::None,
                    prior_frame: CODEC_NO_FRAME,
                    use_opaque_alpha: false,
                    animation_ended: true,
                    disposal: DisposalMethod::Keep,
                };
            }
        };

        // Already displaying this frame.
        if frame_to_decode == self.display.index {
            let dur = if animation_ended {
                self.finish()
            } else {
                self.current_frame_duration
            };
            return DecodeStepPlan {
                outcome: DecodePlanOutcome::CacheHitDisplay,
                return_duration: dur,
                prep_op: FramePrepOp::None,
                prior_frame: CODEC_NO_FRAME,
                use_opaque_alpha: false,
                animation_ended,
                disposal: effective_info.disposal,
            };
        }

        // Cached in fRestoreFrame -> swap(fDisplayFrame, fRestoreFrame).
        if frame_to_decode == self.restore.index {
            std::mem::swap(&mut self.display, &mut self.restore);
            let dur = if animation_ended {
                self.finish()
            } else {
                self.current_frame_duration
            };
            return DecodeStepPlan {
                outcome: DecodePlanOutcome::CacheHitSwapRestore,
                return_duration: dur,
                prep_op: FramePrepOp::None,
                prior_frame: CODEC_NO_FRAME,
                use_opaque_alpha: false,
                animation_ended,
                disposal: effective_info.disposal,
            };
        }

        // Cached in fDecodingFrame -> swap(fDisplayFrame, fDecodingFrame).
        if frame_to_decode == self.decoding.index {
            std::mem::swap(&mut self.display, &mut self.decoding);
            let dur = if animation_ended {
                self.finish()
            } else {
                self.current_frame_duration
            };
            return DecodeStepPlan {
                outcome: DecodePlanOutcome::CacheHitSwapDecoding,
                return_duration: dur,
                prep_op: FramePrepOp::None,
                prior_frame: CODEC_NO_FRAME,
                use_opaque_alpha: false,
                animation_ended,
                disposal: effective_info.disposal,
            };
        }

        // Frame dependency & preservation plan.
        let mut prep_op = FramePrepOp::None;
        let mut prior_frame = CODEC_NO_FRAME;

        if effective_info.required_frame == CODEC_NO_FRAME {
            if effective_info.disposal.is_restore_previous()
                && self.decoding.index != CODEC_NO_FRAME
                && !self.decoding.disposal.is_restore_previous()
            {
                std::mem::swap(&mut self.decoding, &mut self.restore);
                prep_op = FramePrepOp::SwapDecodingRestore;
            }
        } else {
            let req = effective_info.required_frame;
            let valid_prior = |f: FrameSlotMeta| -> bool {
                f.index != CODEC_NO_FRAME
                    && !f.disposal.is_restore_previous()
                    && f.index >= req
                    && f.index < frame_to_decode
            };

            if valid_prior(self.decoding) {
                if effective_info.disposal.is_restore_previous() {
                    // Best-effort copy: C++ ignores copyTo failure here, updating restore metadata
                    // only if copy succeeds (handled via sync after C++ copyTo).
                    prep_op = FramePrepOp::CopyDecodingToRestoreIgnoreFailure;
                }
                prior_frame = self.decoding.index;
            } else if valid_prior(self.display) {
                prep_op = FramePrepOp::CopyDisplayToDecoding;
                prior_frame = self.display.index;
            } else if valid_prior(self.restore) {
                if !effective_info.disposal.is_restore_previous() {
                    std::mem::swap(&mut self.decoding, &mut self.restore);
                    prep_op = FramePrepOp::SwapDecodingRestore;
                    prior_frame = self.decoding.index;
                } else {
                    prep_op = FramePrepOp::CopyRestoreToDecoding;
                    prior_frame = self.restore.index;
                }
            }
        }

        DecodeStepPlan {
            outcome: DecodePlanOutcome::NeedDecode,
            return_duration: self.current_frame_duration,
            prep_op,
            prior_frame,
            use_opaque_alpha: effective_info.is_opaque_alpha,
            animation_ended,
            disposal: effective_info.disposal,
        }
    }

    /// Phase 3 of `decodeNextFrame`: finalize state after `getAndroidPixels` returns.
    ///
    /// If `decode_succeeded` is true, updates `fDecodingFrame`, swaps it with `fDisplayFrame`,
    /// handles `animation_ended`, and optionally updates HEIF duration.
    pub fn complete_decode_step(
        &mut self,
        decode_succeeded: bool,
        frame_to_decode: i32,
        disposal: DisposalMethod,
        animation_ended: bool,
        heif_updated_duration: Option<i32>,
    ) -> i32 {
        if !decode_succeeded {
            return self.finish();
        }
        self.decoding.index = frame_to_decode;
        self.decoding.disposal = disposal;
        std::mem::swap(&mut self.decoding, &mut self.display);

        if animation_ended {
            return self.finish();
        }
        if let Some(dur) = heif_updated_duration {
            self.current_frame_duration = dur;
        }
        self.current_frame_duration
    }
}

/// Phase 1 output of `AnimatedImageState::begin_decode_next_frame`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeBeginResult {
    AlreadyFinished,
    NeedFrameInfo {
        frame_to_decode: i32,
        animation_ended: bool,
    },
}

/// Simplified `SkCodec::FrameInfo` fields consumed by the state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecFrameInfoInput {
    pub required_frame: i32,
    pub duration: i32,
    pub fully_received: bool,
    pub is_opaque_alpha: bool,
    pub disposal: DisposalMethod,
}

/// High-level outcome of `plan_decode_step`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodePlanOutcome {
    /// Animation finished due to incomplete frame or missing frame info.
    FinishError = 0,
    /// Target frame is already in `fDisplayFrame`.
    CacheHitDisplay = 1,
    /// Target frame was in `fRestoreFrame`: swap `fDisplayFrame` and `fRestoreFrame`.
    CacheHitSwapRestore = 2,
    /// Target frame was in `fDecodingFrame`: swap `fDisplayFrame` and `fDecodingFrame`.
    CacheHitSwapDecoding = 3,
    /// Need to prepare buffers per `prep_op` and call `fCodec->getAndroidPixels`.
    NeedDecode = 4,
}

/// Buffer preparation operation before decoding into `fDecodingFrame`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePrepOp {
    None = 0,
    /// `std::swap(fDecodingFrame, fRestoreFrame)`.
    SwapDecodingRestore = 1,
    /// `fDecodingFrame.copyTo(&fRestoreFrame)` (failure ignored per upstream C++).
    CopyDecodingToRestoreIgnoreFailure = 2,
    /// `fDisplayFrame.copyTo(&fDecodingFrame)` (abort & finish on failure).
    CopyDisplayToDecoding = 3,
    /// `fRestoreFrame.copyTo(&fDecodingFrame)` (abort & finish on failure).
    CopyRestoreToDecoding = 4,
}

/// Complete execution plan returned by `AnimatedImageState::plan_decode_step`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeStepPlan {
    pub outcome: DecodePlanOutcome,
    pub return_duration: i32,
    pub prep_op: FramePrepOp,
    pub prior_frame: i32,
    pub use_opaque_alpha: bool,
    pub animation_ended: bool,
    pub disposal: DisposalMethod,
}

/// Render plan for `SkAnimatedImage::onDraw` and `getCurrentFrame`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimatedDrawPlan {
    pub simple: bool,
    pub bounds: Rect,
    pub use_save_layer: bool,
    pub use_post_process: bool,
    pub force_premul_for_snapshot: bool,
    pub snapshot_width: i32,
    pub snapshot_height: i32,
}

pub fn compute_draw_plan(
    matrix: Matrix3x3,
    has_post_process: bool,
    crop_rect: IRect,
    decode_width: i32,
    decode_height: i32,
) -> AnimatedDrawPlan {
    let simple = is_simple(matrix, has_post_process, crop_rect, decode_width, decode_height);
    AnimatedDrawPlan {
        simple,
        bounds: compute_bounds(crop_rect),
        use_save_layer: !simple && has_post_process,
        use_post_process: !simple && has_post_process,
        force_premul_for_snapshot: !simple && has_post_process,
        snapshot_width: crop_rect.width(),
        snapshot_height: crop_rect.height(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_rect_validation_matches_skia_animated_image_test() {
        // Mirrors all 15 cases in tests/AnimatedImageTest.cpp (AnimatedImage_invalidCrop)
        let cases = [
            (true, 100, 100, IRect { left: 0, top: 0, right: 100, bottom: 100 }),
            (true, 100, 100, IRect { left: 0, top: 0, right: 50, bottom: 50 }),
            (true, 100, 100, IRect { left: 10, top: 10, right: 100, bottom: 100 }),
            // unsorted cropRect
            (false, 100, 100, IRect { left: 0, top: 100, right: 100, bottom: 0 }),
            (false, 100, 100, IRect { left: 100, top: 0, right: 0, bottom: 100 }),
            // not contained
            (false, 100, 100, IRect { left: 0, top: 1, right: 100, bottom: 101 }),
            (false, 100, 100, IRect { left: 0, top: -1, right: 100, bottom: 99 }),
            (false, 100, 100, IRect { left: -1, top: 0, right: 99, bottom: 100 }),
            (false, 100, 100, IRect { left: 100, top: 100, right: 200, bottom: 200 }),
            // scaled
            (true, 50, 50, IRect { left: 0, top: 0, right: 50, bottom: 50 }),
            (true, 50, 50, IRect { left: 0, top: 0, right: 25, bottom: 25 }),
            (true, 200, 200, IRect { left: 0, top: 1, right: 100, bottom: 101 }),
            (false, 50, 50, IRect { left: 0, top: 0, right: 75, bottom: 25 }),
            (false, 50, 50, IRect { left: 0, top: 0, right: 25, bottom: 75 }),
        ];
        for (expected, w, h, crop) in cases {
            assert_eq!(validate_make_bounds(true, w, h, crop), expected);
        }
        assert!(!validate_make_bounds(
            false,
            100,
            100,
            IRect::make_wh(100, 100)
        ));
    }

    #[test]
    fn exif_orientations_and_matrix_composition() {
        // Origins 1..=4 do not swap; 5..=8 swap width and height.
        for origin in 1..=8 {
            let swapped = encoded_origin_swaps_width_height(origin);
            assert_eq!(swapped, origin >= 5);
            let (w, h, crop) = default_make_dimensions(80, 100, origin);
            if swapped {
                assert_eq!((w, h), (100, 80));
                assert_eq!(crop, IRect::make_wh(100, 80));
            } else {
                assert_eq!((w, h), (80, 100));
                assert_eq!(crop, IRect::make_wh(80, 100));
            }
        }

        // Default origin, no scale, no crop -> identity matrix -> simple == true.
        let setup = compute_pre_sample_setup(100, 80, 1);
        assert!(setup.origin_matrix.is_identity());
        assert!(!setup.swap_decode_info_wh);
        let mat = finalize_matrix(
            setup.origin_matrix,
            setup.pre_rotation_width,
            setup.pre_rotation_height,
            100,
            80,
            IRect::make_wh(100, 80),
        );
        assert!(mat.is_identity());
        assert!(is_simple(mat, false, IRect::make_wh(100, 80), 100, 80));
        assert!(!is_simple(mat, true, IRect::make_wh(100, 80), 100, 80));

        // 90 deg CW (origin=6) + scale 2x + crop offset (10, 5).
        let setup6 = compute_pre_sample_setup(100, 80, 6);
        assert!(setup6.swap_decode_info_wh);
        assert_eq!((setup6.pre_rotation_width, setup6.pre_rotation_height), (80, 100));
        // Suppose codec decoded at half resolution (40, 50) -> scaleX = 2, scaleY = 2.
        let mat6 = finalize_matrix(
            setup6.origin_matrix,
            setup6.pre_rotation_width,
            setup6.pre_rotation_height,
            40,
            50,
            IRect { left: 10, top: 5, right: 90, bottom: 75 },
        );
        // Origin 6 for (100, 80): [0, -1, 100; 1, 0, 0; 0, 0, 1]
        // pre_scale(2, 2): [0, -2, 100; 2, 0, 0; 0, 0, 1]
        // post_translate(-10, -5): [0, -2, 90; 2, 0, -5; 0, 0, 1]
        assert_eq!(mat6.m, [0.0, -2.0, 90.0, 2.0, 0.0, -5.0, 0.0, 0.0, 1.0]);
        assert!(!is_simple(
            mat6,
            false,
            IRect { left: 10, top: 5, right: 90, bottom: 75 },
            40,
            50
        ));
        assert_eq!(
            compute_bounds(IRect { left: 10, top: 5, right: 90, bottom: 75 }),
            Rect { left: 0.0, top: 0.0, right: 80.0, bottom: 70.0 }
        );
    }

    #[test]
    fn frame_init_decisions() {
        assert_eq!(
            plan_frame_init(false, false, FrameOnInit::RestoreIfNecessary),
            FrameInitAction::AllocFresh
        );
        assert_eq!(
            plan_frame_init(true, true, FrameOnInit::RestoreIfNecessary),
            FrameInitAction::ReuseSetAlphaType
        );
        assert_eq!(
            plan_frame_init(true, true, FrameOnInit::NoRestore),
            FrameInitAction::ReuseSetAlphaType
        );
        assert_eq!(
            plan_frame_init(true, false, FrameOnInit::RestoreIfNecessary),
            FrameInitAction::AllocCopyAndSwap
        );
        assert_eq!(
            plan_frame_init(true, false, FrameOnInit::NoRestore),
            FrameInitAction::AllocFresh
        );
    }

    #[test]
    fn finite_repetitions_and_reset() {
        // 3 frames, repetition_count = 0 (play once).
        let mut st = AnimatedImageState::new(3, 0);
        let fi = |req, dur, disp| CodecFrameInfoInput {
            required_frame: req,
            duration: dur,
            fully_received: true,
            is_opaque_alpha: false,
            disposal: disp,
        };

        // Frame 0
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode: f0, animation_ended: e0 } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((f0, e0), (0, false));
        let p0 = st.plan_decode_step(f0, e0, true, fi(CODEC_NO_FRAME, 100, DisposalMethod::Keep), false);
        assert_eq!(p0.outcome, DecodePlanOutcome::NeedDecode);
        assert_eq!(st.complete_decode_step(true, f0, p0.disposal, p0.animation_ended, None), 100);
        assert!(!st.finished);
        assert_eq!(st.display.index, 0);

        // Frame 1 (depends on 0, which is currently in display -> copy display to decoding)
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode: f1, animation_ended: e1 } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((f1, e1), (1, false));
        let p1 = st.plan_decode_step(f1, e1, true, fi(0, 150, DisposalMethod::Keep), false);
        assert_eq!(p1.outcome, DecodePlanOutcome::NeedDecode);
        assert_eq!(p1.prep_op, FramePrepOp::CopyDisplayToDecoding);
        assert_eq!(p1.prior_frame, 0);
        assert_eq!(st.complete_decode_step(true, f1, p1.disposal, p1.animation_ended, None), 150);
        assert_eq!(st.display.index, 1);
        assert_eq!(st.decoding.index, 0);

        // Frame 2 (final frame -> animation_ended == true -> returns kFinished!)
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode: f2, animation_ended: e2 } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((f2, e2), (2, true));
        let mut f2_info = fi(1, 200, DisposalMethod::Keep);
        f2_info.is_opaque_alpha = true;
        let p2 = st.plan_decode_step(f2, e2, true, f2_info, false);
        assert_eq!(p2.outcome, DecodePlanOutcome::NeedDecode);
        assert!(p2.use_opaque_alpha);
        assert_eq!(p2.prep_op, FramePrepOp::CopyDisplayToDecoding);
        assert_eq!(p2.prior_frame, 1);
        assert_eq!(
            st.complete_decode_step(true, f2, p2.disposal, p2.animation_ended, None),
            ANIMATED_IMAGE_FINISHED
        );
        assert!(st.finished);

        // Subsequent decode returns AlreadyFinished
        assert_eq!(st.begin_decode_next_frame(), DecodeBeginResult::AlreadyFinished);

        // Reset triggers re-decode because display.index == 2 != 0
        assert!(st.reset());
        assert!(!st.finished);
        assert_eq!(st.repetitions_completed, 0);
        assert_eq!(st.display.index, CODEC_NO_FRAME);

        // Calling reset when display.index == 0 does not re-decode
        st.display.index = 0;
        st.finished = true;
        assert!(!st.reset());
        assert!(!st.finished);
    }

    #[test]
    fn restore_previous_preservation_and_cache_hits() {
        // 2-frame infinite loop: frame 0 Keep, frame 1 RestorePrevious depending on 0.
        let mut st = AnimatedImageState::new(2, REPETITION_COUNT_INFINITE);
        let f0_info = CodecFrameInfoInput {
            required_frame: CODEC_NO_FRAME,
            duration: 50,
            fully_received: true,
            is_opaque_alpha: true,
            disposal: DisposalMethod::Keep,
        };
        let f1_info = CodecFrameInfoInput {
            required_frame: 0,
            duration: 75,
            fully_received: true,
            is_opaque_alpha: false,
            disposal: DisposalMethod::RestorePrevious,
        };

        // Decode frame 0
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode, animation_ended } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((frame_to_decode, animation_ended), (0, false));
        let p = st.plan_decode_step(0, false, true, f0_info, true);
        assert_eq!(p.outcome, DecodePlanOutcome::NeedDecode);
        assert_eq!(st.complete_decode_step(true, 0, p.disposal, false, None), 50);

        // Decode frame 1 (requires frame 0 in display)
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode, animation_ended } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((frame_to_decode, animation_ended), (1, false));
        let p = st.plan_decode_step(1, false, true, f1_info, true);
        assert_eq!(p.outcome, DecodePlanOutcome::NeedDecode);
        assert_eq!(p.prep_op, FramePrepOp::CopyDisplayToDecoding);
        assert_eq!(p.prior_frame, 0);
        assert_eq!(st.complete_decode_step(true, 1, p.disposal, false, None), 75);
        // Now display = frame 1, decoding = frame 0!

        // Loop back to frame 0 -> cache hit in decoding slot!
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode, animation_ended } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((frame_to_decode, animation_ended), (0, false));
        let p = st.plan_decode_step(0, false, true, f0_info, true);
        assert_eq!(p.outcome, DecodePlanOutcome::CacheHitSwapDecoding);
        assert_eq!(p.return_duration, 50);
        assert_eq!(st.display.index, 0);
        assert_eq!(st.decoding.index, 1);

        // Next loop to frame 1 -> cache hit in decoding slot again!
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode, animation_ended } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!((frame_to_decode, animation_ended), (1, false));
        let p = st.plan_decode_step(1, false, true, f1_info, true);
        assert_eq!(p.outcome, DecodePlanOutcome::CacheHitSwapDecoding);
        assert_eq!(p.return_duration, 75);
    }

    #[test]
    fn static_image_and_heif_duration_update() {
        // Static image: getFrameInfo(0) returns false -> still decodes frame 0 then finishes!
        let mut st = AnimatedImageState::new(1, 0);
        let DecodeBeginResult::NeedFrameInfo { frame_to_decode, animation_ended } =
            st.begin_decode_next_frame() else { panic!() };
        assert_eq!(frame_to_decode, 0);
        let dummy = CodecFrameInfoInput {
            required_frame: CODEC_NO_FRAME,
            duration: 0,
            fully_received: false,
            is_opaque_alpha: false,
            disposal: DisposalMethod::Keep,
        };
        let p = st.plan_decode_step(frame_to_decode, animation_ended, false, dummy, true);
        assert_eq!(p.outcome, DecodePlanOutcome::NeedDecode);
        assert!(p.use_opaque_alpha);
        assert!(p.animation_ended);
        assert_eq!(
            st.complete_decode_step(true, 0, p.disposal, p.animation_ended, None),
            ANIMATED_IMAGE_FINISHED
        );
        assert!(st.finished);

        // HEIF post-decode duration update on non-ending frame
        let mut heif = AnimatedImageState::new(3, REPETITION_COUNT_INFINITE);
        let info = CodecFrameInfoInput {
            required_frame: CODEC_NO_FRAME,
            duration: 0,
            fully_received: true,
            is_opaque_alpha: true,
            disposal: DisposalMethod::Keep,
        };
        let p = heif.plan_decode_step(0, false, true, info, true);
        assert_eq!(heif.complete_decode_step(true, 0, p.disposal, false, Some(333)), 333);
        assert_eq!(heif.current_frame_duration, 333);
    }

    #[test]
    fn draw_plan_simple_and_postprocess() {
        let simple_plan = compute_draw_plan(
            Matrix3x3::identity(),
            false,
            IRect::make_wh(64, 64),
            64,
            64,
        );
        assert!(simple_plan.simple);
        assert!(!simple_plan.use_save_layer);
        assert!(!simple_plan.force_premul_for_snapshot);

        let pp_plan = compute_draw_plan(
            Matrix3x3::identity(),
            true,
            IRect { left: 4, top: 6, right: 44, bottom: 56 },
            64,
            64,
        );
        assert!(!pp_plan.simple);
        assert!(pp_plan.use_save_layer);
        assert!(pp_plan.use_post_process);
        assert!(pp_plan.force_premul_for_snapshot);
        assert_eq!((pp_plan.snapshot_width, pp_plan.snapshot_height), (40, 50));
    }

    #[test]
    fn restore_slot_prior_frame_and_error_paths() {
        // Test independent RestorePrevious frame moving decoding -> restore
        let mut st = AnimatedImageState::new(5, REPETITION_COUNT_INFINITE);
        st.display = FrameSlotMeta {
            index: 1,
            disposal: DisposalMethod::Keep,
        };
        st.decoding = FrameSlotMeta {
            index: 0,
            disposal: DisposalMethod::Keep,
        };
        let p = st.plan_decode_step(
            2,
            false,
            true,
            CodecFrameInfoInput {
                required_frame: CODEC_NO_FRAME,
                duration: 40,
                fully_received: true,
                is_opaque_alpha: false,
                disposal: DisposalMethod::RestorePrevious,
            },
            false,
        );
        assert_eq!(p.outcome, DecodePlanOutcome::NeedDecode);
        assert_eq!(p.prep_op, FramePrepOp::SwapDecodingRestore);
        assert_eq!(p.prior_frame, CODEC_NO_FRAME);
        assert_eq!(st.restore.index, 0);

        // Cache hit in restore slot
        let p_hit = st.plan_decode_step(
            0,
            false,
            true,
            CodecFrameInfoInput {
                required_frame: CODEC_NO_FRAME,
                duration: 25,
                fully_received: true,
                is_opaque_alpha: false,
                disposal: DisposalMethod::Keep,
            },
            false,
        );
        assert_eq!(p_hit.outcome, DecodePlanOutcome::CacheHitSwapRestore);
        assert_eq!(p_hit.return_duration, 25);
        assert_eq!(st.display.index, 0);
        assert_eq!(st.restore.index, 1);

        // Valid prior in decoding with RestorePrevious disposal -> CopyDecodingToRestoreIgnoreFailure
        st.display = FrameSlotMeta {
            index: 2,
            disposal: DisposalMethod::RestorePrevious,
        };
        st.decoding = FrameSlotMeta {
            index: 1,
            disposal: DisposalMethod::Keep,
        };
        st.restore = FrameSlotMeta::default();
        let p_dec = st.plan_decode_step(
            3,
            false,
            true,
            CodecFrameInfoInput {
                required_frame: 1,
                duration: 60,
                fully_received: true,
                is_opaque_alpha: false,
                disposal: DisposalMethod::RestorePrevious,
            },
            false,
        );
        assert_eq!(p_dec.outcome, DecodePlanOutcome::NeedDecode);
        assert_eq!(p_dec.prep_op, FramePrepOp::CopyDecodingToRestoreIgnoreFailure);
        assert_eq!(p_dec.prior_frame, 1);

        // Valid prior in restore: non-RestorePrevious swaps; RestorePrevious copies
        st.display = FrameSlotMeta {
            index: 2,
            disposal: DisposalMethod::RestorePrevious,
        };
        st.decoding = FrameSlotMeta {
            index: 3,
            disposal: DisposalMethod::RestorePrevious,
        };
        st.restore = FrameSlotMeta {
            index: 1,
            disposal: DisposalMethod::Keep,
        };
        let p_copy = st.plan_decode_step(
            4,
            false,
            true,
            CodecFrameInfoInput {
                required_frame: 1,
                duration: 70,
                fully_received: true,
                is_opaque_alpha: false,
                disposal: DisposalMethod::RestorePrevious,
            },
            false,
        );
        assert_eq!(p_copy.prep_op, FramePrepOp::CopyRestoreToDecoding);
        assert_eq!(p_copy.prior_frame, 1);

        let p_swap = st.plan_decode_step(
            4,
            false,
            true,
            CodecFrameInfoInput {
                required_frame: 1,
                duration: 70,
                fully_received: true,
                is_opaque_alpha: false,
                disposal: DisposalMethod::Keep,
            },
            false,
        );
        assert_eq!(p_swap.prep_op, FramePrepOp::SwapDecodingRestore);
        assert_eq!(p_swap.prior_frame, 1);

        // Incomplete frame finishes animation
        let mut st_inc = AnimatedImageState::new(3, REPETITION_COUNT_INFINITE);
        let p_inc = st_inc.plan_decode_step(
            0,
            false,
            true,
            CodecFrameInfoInput {
                required_frame: CODEC_NO_FRAME,
                duration: 100,
                fully_received: false,
                is_opaque_alpha: false,
                disposal: DisposalMethod::Keep,
            },
            false,
        );
        assert_eq!(p_inc.outcome, DecodePlanOutcome::FinishError);
        assert_eq!(p_inc.return_duration, ANIMATED_IMAGE_FINISHED);
        assert!(st_inc.finished);

        // Missing non-zero frame info finishes animation
        let mut st_miss = AnimatedImageState::new(3, REPETITION_COUNT_INFINITE);
        let p_miss = st_miss.plan_decode_step(
            1,
            false,
            false,
            CodecFrameInfoInput {
                required_frame: CODEC_NO_FRAME,
                duration: 0,
                fully_received: false,
                is_opaque_alpha: false,
                disposal: DisposalMethod::Keep,
            },
            false,
        );
        assert_eq!(p_miss.outcome, DecodePlanOutcome::FinishError);
        assert!(st_miss.finished);

        // Failed pixel decode finishes animation
        let mut st_fail = AnimatedImageState::new(3, REPETITION_COUNT_INFINITE);
        assert_eq!(
            st_fail.complete_decode_step(false, 0, DisposalMethod::Keep, false, None),
            ANIMATED_IMAGE_FINISHED
        );
        assert!(st_fail.finished);
    }

    #[test]
    fn repetition_count_two_plays_three_times() {
        // repetition_count = 2 => plays 3 full loops (rep 1, rep 2, rep 3 ends)
        let mut st = AnimatedImageState::new(2, 2);
        let mut ended_flags = Vec::new();
        let mut frames = Vec::new();
        for _ in 0..6 {
            let DecodeBeginResult::NeedFrameInfo { frame_to_decode, animation_ended } =
                st.begin_decode_next_frame() else { panic!() };
            frames.push(frame_to_decode);
            ended_flags.push(animation_ended);
            st.display.index = frame_to_decode;
            if animation_ended {
                st.finish();
            }
        }
        assert_eq!(frames, vec![0, 1, 0, 1, 0, 1]);
        assert_eq!(ended_flags, vec![false, false, false, false, false, true]);
        assert_eq!(st.begin_decode_next_frame(), DecodeBeginResult::AlreadyFinished);
    }
}
