//! Safe Rust state machine for `SkAnimCodecPlayer`:
//! - Cumulative frame end-time accumulation and total duration calculation.
//! - Static vs. animated mode detection (`total_duration == 0`).
//! - Modulo wraparound + binary-search seeking (`std::lower_bound` semantics).
//! - EXIF orientation dimension swapping and forward/inverse 3x3 origin matrices.
//! - Per-frame alpha promotion (`Opaque` -> `Premul`) and cached prior-frame
//!   dependency resolution.

/// Sentinel value matching `SkCodec::kNoFrame`.
pub const NO_FRAME: i32 = -1;

/// EXIF encoded image orientation, matching `SkEncodedOrigin`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodedOrigin {
    TopLeft = 1,
    TopRight = 2,
    BottomRight = 3,
    BottomLeft = 4,
    LeftTop = 5,
    RightTop = 6,
    RightBottom = 7,
    LeftBottom = 8,
}

impl EncodedOrigin {
    #[inline]
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::TopLeft,
            2 => Self::TopRight,
            3 => Self::BottomRight,
            4 => Self::BottomLeft,
            5 => Self::LeftTop,
            6 => Self::RightTop,
            7 => Self::RightBottom,
            8 => Self::LeftBottom,
            _ => Self::TopLeft,
        }
    }

    /// Returns true iff this EXIF orientation swaps width and height (orientations 5..=8).
    #[inline]
    pub const fn swaps_width_height(self) -> bool {
        (self as i32) >= (Self::LeftTop as i32)
    }

    /// Returns oriented `(width, height)` given raw encoded `(width, height)`.
    #[inline]
    pub const fn oriented_dimensions(self, width: i32, height: i32) -> (i32, i32) {
        if self.swaps_width_height() {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// Returns the 3x3 row-major matrix matching `SkEncodedOriginToMatrix(origin, w, h)`
    /// where `(w, h)` are the oriented output dimensions.
    pub fn to_matrix(self, w: i32, h: i32) -> [f32; 9] {
        let wf = w as f32;
        let hf = h as f32;
        match self {
            Self::TopLeft => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            Self::TopRight => [-1.0, 0.0, wf, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            Self::BottomRight => [-1.0, 0.0, wf, 0.0, -1.0, hf, 0.0, 0.0, 1.0],
            Self::BottomLeft => [1.0, 0.0, 0.0, 0.0, -1.0, hf, 0.0, 0.0, 1.0],
            Self::LeftTop => [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            Self::RightTop => [0.0, -1.0, wf, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            Self::RightBottom => [0.0, -1.0, wf, -1.0, 0.0, hf, 0.0, 0.0, 1.0],
            Self::LeftBottom => [0.0, 1.0, 0.0, -1.0, 0.0, hf, 0.0, 0.0, 1.0],
        }
    }

    /// Returns the 3x3 row-major matrix matching `SkEncodedOriginToMatrixInverse(origin, w, h)`
    /// where `(w, h)` are the oriented output dimensions.
    pub fn to_matrix_inverse(self, w: i32, h: i32) -> [f32; 9] {
        let wf = w as f32;
        let hf = h as f32;
        match self {
            Self::TopLeft => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            Self::TopRight => [-1.0, 0.0, wf, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            Self::BottomRight => [-1.0, 0.0, wf, 0.0, -1.0, hf, 0.0, 0.0, 1.0],
            Self::BottomLeft => [1.0, 0.0, 0.0, 0.0, -1.0, hf, 0.0, 0.0, 1.0],
            Self::LeftTop => [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            Self::RightTop => [0.0, 1.0, 0.0, -1.0, 0.0, wf, 0.0, 0.0, 1.0],
            Self::RightBottom => [0.0, -1.0, hf, -1.0, 0.0, wf, 0.0, 0.0, 1.0],
            Self::LeftBottom => [0.0, -1.0, hf, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// Frame alpha type matching `SkAlphaType`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameAlphaType {
    Unknown = 0,
    Opaque = 1,
    Premul = 2,
    Unpremul = 3,
}

impl FrameAlphaType {
    #[inline]
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Opaque,
            2 => Self::Premul,
            3 => Self::Unpremul,
            _ => Self::Unknown,
        }
    }
}

/// Frame disposal method matching `SkCodecAnimation::DisposalMethod`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisposalMethod {
    Keep = 1,
    RestoreBgColor = 2,
    RestorePrevious = 3,
}

impl DisposalMethod {
    #[inline]
    pub fn from_i32(v: i32) -> Self {
        match v {
            2 => Self::RestoreBgColor,
            3 => Self::RestorePrevious,
            _ => Self::Keep,
        }
    }
}

/// Per-frame metadata supplied by `SkCodec::getFrameInfo()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimFrameInput {
    pub duration_ms: i32,
    pub required_frame: i32,
    pub alpha_type: FrameAlphaType,
    pub disposal_method: DisposalMethod,
}

/// Stored frame entry with cumulative end-time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimFrameEntry {
    pub end_time_ms: u32,
    pub required_frame: i32,
    pub alpha_type: FrameAlphaType,
    pub disposal_method: DisposalMethod,
}

/// Execution plan computed for `SkAnimCodecPlayer::getFrameAt(index)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameDecodePlan {
    /// True if frame `frame_index` is already cached and can be returned immediately.
    pub use_cached: bool,
    /// Target frame index to decode / return.
    pub frame_index: i32,
    /// True if the decode `SkImageInfo` must be promoted from `Opaque` to `Premul`.
    pub promote_to_premul: bool,
    /// Cached prior frame index to copy before calling `SkCodec::getPixels`, or `NO_FRAME` (-1).
    pub copy_prior_frame: i32,
    /// True if `origin != EncodedOrigin::TopLeft` (requires inverse transform on prior frame
    /// and forward transform on decoded frame).
    pub apply_origin: bool,
    /// Oriented image dimensions (`dimensions()`).
    pub oriented_width: i32,
    pub oriented_height: i32,
    /// Forward EXIF origin matrix `SkEncodedOriginToMatrix(origin, oriented_width, oriented_height)`.
    pub origin_matrix: [f32; 9],
    /// Inverse EXIF origin matrix `SkEncodedOriginToMatrixInverse(origin, oriented_width, oriented_height)`.
    pub inverse_origin_matrix: [f32; 9],
}

/// Full state machine for `SkAnimCodecPlayer`.
#[derive(Debug, Clone)]
pub struct AnimCodecPlayerState {
    raw_width: i32,
    raw_height: i32,
    origin: EncodedOrigin,
    base_is_opaque: bool,
    frames: Vec<AnimFrameEntry>,
    cached: Vec<bool>,
    curr_index: usize,
    total_duration: u32,
}

impl AnimCodecPlayerState {
    /// Constructs player state from codec dimensions, EXIF origin, base opacity, and frame infos.
    ///
    /// Matches `SkAnimCodecPlayer::SkAnimCodecPlayer`:
    /// - Converts each frame duration into a cumulative end-time.
    /// - If `total_duration == 0`, clears frame metadata (static single-frame image mode).
    pub fn new(
        raw_width: i32,
        raw_height: i32,
        origin: EncodedOrigin,
        base_is_opaque: bool,
        input_frames: &[AnimFrameInput],
    ) -> Self {
        let mut dur: u64 = 0;
        let mut frames = Vec::with_capacity(input_frames.len());
        for f in input_frames {
            // Mirrors C++: `size_t dur = 0; dur += f.fDuration; f.fDuration = dur;`
            dur = dur.wrapping_add(f.duration_ms as i64 as u64);
            frames.push(AnimFrameEntry {
                end_time_ms: dur as u32,
                required_frame: f.required_frame,
                alpha_type: f.alpha_type,
                disposal_method: f.disposal_method,
            });
        }

        let total_duration = dur as u32;
        let cached = if total_duration == 0 {
            frames.clear();
            Vec::new()
        } else {
            vec![false; frames.len()]
        };

        Self {
            raw_width,
            raw_height,
            origin,
            base_is_opaque,
            frames,
            cached,
            curr_index: 0,
            total_duration,
        }
    }

    #[inline]
    pub const fn total_duration(&self) -> u32 {
        self.total_duration
    }

    #[inline]
    pub const fn is_static(&self) -> bool {
        self.total_duration == 0
    }

    #[inline]
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    #[inline]
    pub const fn current_index(&self) -> usize {
        self.curr_index
    }

    #[inline]
    pub fn frame_end_time(&self, index: usize) -> Option<u32> {
        self.frames.get(index).map(|f| f.end_time_ms)
    }

    #[inline]
    pub fn frame_entry(&self, index: usize) -> Option<AnimFrameEntry> {
        self.frames.get(index).copied()
    }

    /// Oriented dimensions (`SkAnimCodecPlayer::dimensions()` when `fCodec` is present).
    #[inline]
    pub const fn dimensions(&self) -> (i32, i32) {
        self.origin
            .oriented_dimensions(self.raw_width, self.raw_height)
    }

    /// Seeks to `msec` (wrapped modulo `total_duration`) using binary search, returning
    /// `true` iff the current frame index changed.
    ///
    /// Exact match to `SkAnimCodecPlayer::seek(uint32_t msec)`.
    pub fn seek(&mut self, msec: u32) -> bool {
        if self.total_duration == 0 {
            return false;
        }

        let wrapped = msec % self.total_duration;
        // First frame whose cumulative end_time_ms > wrapped
        // (equivalent to `std::lower_bound` with predicate `info.fDuration <= wrapped`).
        let new_index = self.frames.partition_point(|f| f.end_time_ms <= wrapped);
        let prev_index = self.curr_index;
        self.curr_index = new_index;
        self.curr_index != prev_index
    }

    /// Records whether frame `index` has a decoded `SkImage` in the cache.
    pub fn mark_frame_cached(&mut self, index: usize) {
        if let Some(slot) = self.cached.get_mut(index) {
            *slot = true;
        }
    }

    /// Returns whether frame `index` is currently cached.
    pub fn is_frame_cached(&self, index: usize) -> bool {
        self.cached.get(index).copied().unwrap_or(false)
    }

    /// Computes the decode plan for `self.current_index()`.
    pub fn plan_current_frame(&self) -> Option<FrameDecodePlan> {
        self.plan_frame_at(self.curr_index)
    }

    /// Computes the decode plan for frame `index` (`SkAnimCodecPlayer::getFrameAt`).
    pub fn plan_frame_at(&self, index: usize) -> Option<FrameDecodePlan> {
        let entry = self.frames.get(index)?;
        let (oriented_width, oriented_height) = self.dimensions();
        let apply_origin = self.origin != EncodedOrigin::TopLeft;

        if self.is_frame_cached(index) {
            return Some(FrameDecodePlan {
                use_cached: true,
                frame_index: index as i32,
                promote_to_premul: false,
                copy_prior_frame: NO_FRAME,
                apply_origin,
                oriented_width,
                oriented_height,
                origin_matrix: self.origin.to_matrix(oriented_width, oriented_height),
                inverse_origin_matrix: self
                    .origin
                    .to_matrix_inverse(oriented_width, oriented_height),
            });
        }

        let promote_to_premul =
            entry.alpha_type != FrameAlphaType::Opaque && self.base_is_opaque;

        let copy_prior_frame = if entry.required_frame != NO_FRAME
            && entry.required_frame >= 0
            && self.is_frame_cached(entry.required_frame as usize)
        {
            entry.required_frame
        } else {
            NO_FRAME
        };

        Some(FrameDecodePlan {
            use_cached: false,
            frame_index: index as i32,
            promote_to_premul,
            copy_prior_frame,
            apply_origin,
            oriented_width,
            oriented_height,
            origin_matrix: self.origin.to_matrix(oriented_width, oriented_height),
            inverse_origin_matrix: self
                .origin
                .to_matrix_inverse(oriented_width, oriented_height),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mat3_mul(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
        let mut out = [0.0f32; 9];
        for r in 0..3 {
            for c in 0..3 {
                out[r * 3 + c] = a[r * 3] * b[c]
                    + a[r * 3 + 1] * b[3 + c]
                    + a[r * 3 + 2] * b[6 + c];
            }
        }
        out
    }

    fn make_frame(duration_ms: i32, required_frame: i32, alpha_type: FrameAlphaType) -> AnimFrameInput {
        AnimFrameInput {
            duration_ms,
            required_frame,
            alpha_type,
            disposal_method: DisposalMethod::Keep,
        }
    }

    #[test]
    fn static_image_empty_and_zero_duration_frames() {
        let mut p0 = AnimCodecPlayerState::new(100, 80, EncodedOrigin::TopLeft, true, &[]);
        assert!(p0.is_static());
        assert_eq!(p0.total_duration(), 0);
        assert_eq!(p0.frame_count(), 0);
        assert!(!p0.seek(500));
        assert_eq!(p0.dimensions(), (100, 80));

        let single_zero = [make_frame(0, NO_FRAME, FrameAlphaType::Opaque)];
        let mut p1 = AnimCodecPlayerState::new(8, 8, EncodedOrigin::TopLeft, true, &single_zero);
        assert!(p1.is_static());
        assert_eq!(p1.total_duration(), 0);
        assert_eq!(p1.frame_count(), 0);
        assert!(!p1.seek(100));
    }

    #[test]
    fn seek_binary_search_boundaries_and_looping() {
        let frames = [
            make_frame(100, NO_FRAME, FrameAlphaType::Opaque),
            make_frame(200, 0, FrameAlphaType::Premul),
            make_frame(300, 1, FrameAlphaType::Opaque),
        ];
        let mut player = AnimCodecPlayerState::new(100, 100, EncodedOrigin::TopLeft, true, &frames);
        assert!(!player.is_static());
        assert_eq!(player.total_duration(), 600);
        assert_eq!(player.frame_end_time(0), Some(100));
        assert_eq!(player.frame_end_time(1), Some(300));
        assert_eq!(player.frame_end_time(2), Some(600));
        assert_eq!(player.current_index(), 0);

        // Staying in frame 0 returns false.
        assert!(!player.seek(0));
        assert_eq!(player.current_index(), 0);
        assert!(!player.seek(99));
        assert_eq!(player.current_index(), 0);

        // Exact boundary transitions to frame 1.
        assert!(player.seek(100));
        assert_eq!(player.current_index(), 1);
        assert!(!player.seek(299));
        assert_eq!(player.current_index(), 1);

        // Boundary to frame 2.
        assert!(player.seek(300));
        assert_eq!(player.current_index(), 2);
        assert!(!player.seek(599));
        assert_eq!(player.current_index(), 2);

        // Looping modulo total_duration (600 -> 0).
        assert!(player.seek(600));
        assert_eq!(player.current_index(), 0);
        assert!(player.seek(1350)); // 1350 % 600 == 150 -> frame 1
        assert_eq!(player.current_index(), 1);
        assert!(player.seek(1799)); // 1799 % 600 == 599 -> frame 2
        assert_eq!(player.current_index(), 2);
    }

    #[test]
    fn seek_skips_zero_duration_frames() {
        let frames = [
            make_frame(0, NO_FRAME, FrameAlphaType::Opaque),
            make_frame(100, 0, FrameAlphaType::Opaque),
            make_frame(0, 1, FrameAlphaType::Opaque),
            make_frame(200, 2, FrameAlphaType::Opaque),
        ];
        let mut player = AnimCodecPlayerState::new(16, 16, EncodedOrigin::TopLeft, true, &frames);
        assert_eq!(player.total_duration(), 300);

        // At t=0, cumulative durations are [0, 100, 100, 300], lower_bound selects frame 1.
        assert!(player.seek(0));
        assert_eq!(player.current_index(), 1);

        // At t=100, lower_bound skips frame 2 (end=100) and selects frame 3 (end=300).
        assert!(player.seek(100));
        assert_eq!(player.current_index(), 3);
    }

    #[test]
    fn exif_orientation_dimensions_and_invertible_matrices() {
        let all_origins = [
            EncodedOrigin::TopLeft,
            EncodedOrigin::TopRight,
            EncodedOrigin::BottomRight,
            EncodedOrigin::BottomLeft,
            EncodedOrigin::LeftTop,
            EncodedOrigin::RightTop,
            EncodedOrigin::RightBottom,
            EncodedOrigin::LeftBottom,
        ];
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

        for origin in all_origins {
            let (ow, oh) = origin.oriented_dimensions(11, 29);
            if origin.swaps_width_height() {
                assert_eq!((ow, oh), (29, 11));
            } else {
                assert_eq!((ow, oh), (11, 29));
            }

            let m = origin.to_matrix(ow, oh);
            let inv = origin.to_matrix_inverse(ow, oh);
            assert_eq!(mat3_mul(m, inv), identity, "M * M^-1 != I for {origin:?}");
            assert_eq!(mat3_mul(inv, m), identity, "M^-1 * M != I for {origin:?}");
        }
    }

    #[test]
    fn frame_decode_plan_caching_alpha_and_prior_frame() {
        let frames = [
            make_frame(100, NO_FRAME, FrameAlphaType::Opaque),
            make_frame(100, 0, FrameAlphaType::Premul),
            make_frame(100, 1, FrameAlphaType::Unpremul),
        ];
        let mut player =
            AnimCodecPlayerState::new(11, 29, EncodedOrigin::RightTop, true, &frames);
        assert_eq!(player.dimensions(), (29, 11));

        // Seeking straight to frame 2 before frame 1 is cached: copy_prior_frame must be NO_FRAME.
        player.seek(250);
        let plan2_uncached = player.plan_current_frame().unwrap();
        assert!(!plan2_uncached.use_cached);
        assert_eq!(plan2_uncached.frame_index, 2);
        assert!(plan2_uncached.promote_to_premul);
        assert_eq!(plan2_uncached.copy_prior_frame, NO_FRAME);
        assert!(plan2_uncached.apply_origin);
        assert_eq!((plan2_uncached.oriented_width, plan2_uncached.oriented_height), (29, 11));

        // Decode frame 0: opaque frame on opaque image -> no alpha promotion.
        player.seek(0);
        let plan0 = player.plan_current_frame().unwrap();
        assert!(!plan0.use_cached);
        assert!(!plan0.promote_to_premul);
        assert_eq!(plan0.copy_prior_frame, NO_FRAME);
        player.mark_frame_cached(0);

        // Re-requesting frame 0 hits cache.
        let plan0_cached = player.plan_current_frame().unwrap();
        assert!(plan0_cached.use_cached);

        // Now frame 1 can reuse cached frame 0 as prior frame, and promotes alpha to Premul.
        player.seek(150);
        let plan1 = player.plan_current_frame().unwrap();
        assert!(!plan1.use_cached);
        assert!(plan1.promote_to_premul);
        assert_eq!(plan1.copy_prior_frame, 0);
        player.mark_frame_cached(1);

        // Frame 2 now sees cached frame 1.
        player.seek(250);
        let plan2 = player.plan_current_frame().unwrap();
        assert_eq!(plan2.copy_prior_frame, 1);
    }
}
