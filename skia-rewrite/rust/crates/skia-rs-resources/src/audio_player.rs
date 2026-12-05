//! Safe Rust implementation of `SkAudioPlayer` (`modules/audioplayer/SkAudioPlayer.cpp`
//! and `SkAudioPlayer_none.cpp`).

/// Playback state matching `SkAudioPlayer::State`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioState {
    Playing = 0,
    Stopped = 1,
    Paused = 2,
}

impl AudioState {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Playing,
            2 => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Exact C++ `std::max(a, b)` semantics (`(a < b) ? b : a`) for `f64`.
#[inline]
fn cpp_max_f64(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// Exact C++ `std::min(a, b)` semantics (`(b < a) ? b : a`) for `f64`.
#[inline]
fn cpp_min_f64(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// Exact C++ `std::max(a, b)` semantics (`(a < b) ? b : a`) for `f32`.
#[inline]
fn cpp_max_f32(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// Exact C++ `std::min(a, b)` semantics (`(b < a) ? b : a`) for `f32`.
#[inline]
fn cpp_min_f32(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

// ============================================================================
// Stateless transition helpers matching `SkAudioPlayer.cpp`
// ============================================================================

/// Clamps `requested` into `[0.0, duration]`, falls back to `current_time` if non-finite,
/// and reports `(should_call_on_set_time, target_time)`.
///
/// Matches `SkAudioPlayer::setTime(double t)`.
pub fn prepare_set_time(requested: f64, duration: f64, current_time: f64) -> (bool, f64) {
    let mut t = cpp_min_f64(cpp_max_f64(requested, 0.0), duration);
    if !t.is_finite() {
        t = current_time;
    }
    let should_update = t != current_time;
    (should_update, t)
}

/// Converts normalized time `[0..1]` to seconds (`t * duration`).
#[inline]
pub fn normalized_to_time(normalized: f64, duration: f64) -> f64 {
    normalized * duration
}

/// Converts seconds to normalized time (`time / duration`).
#[inline]
pub fn time_to_normalized(time: f64, duration: f64) -> f64 {
    time / duration
}

/// Returns true iff `setState` should dispatch to `onSetState(requested)`.
#[inline]
pub fn should_set_state(current: AudioState, requested: AudioState) -> bool {
    requested != current
}

/// Clamps `requested` rate into `[0.0, 1.0]`, falls back to `current_rate` if non-finite,
/// and reports `(should_call_on_set_rate, target_rate)`.
///
/// Matches `SkAudioPlayer::setRate(float r)`.
pub fn prepare_set_rate(requested: f32, current_rate: f32) -> (bool, f32) {
    let mut r = cpp_min_f32(cpp_max_f32(requested, 0.0), 1.0);
    if !r.is_finite() {
        r = current_rate;
    }
    let should_update = r != current_rate;
    (should_update, r)
}

/// Clamps `requested` volume into `[0.0, 1.0]`, falls back to `current_volume` if non-finite,
/// and reports `(should_call_on_set_volume, target_volume)`.
///
/// Matches `SkAudioPlayer::setVolume(float v)`.
pub fn prepare_set_volume(requested: f32, current_volume: f32) -> (bool, f32) {
    let mut v = cpp_min_f32(cpp_max_f32(requested, 0.0), 1.0);
    if !v.is_finite() {
        v = current_volume;
    }
    let should_update = v != current_volume;
    (should_update, v)
}

/// Returns whether a default platform audio backend is available (`false` for
/// `SkAudioPlayer_none`).
#[inline]
pub const fn default_backend_available() -> bool {
    false
}

// ============================================================================
// Safe Rust AudioPlayer<B> state machine & NullAudioBackend
// ============================================================================

/// Backend callbacks mirroring `SkAudioPlayer`'s protected virtual methods.
pub trait AudioBackend {
    fn on_get_duration(&self) -> f64;
    fn on_get_time(&self) -> f64;
    fn on_set_time(&mut self, t: f64) -> f64;
    fn on_set_state(&mut self, s: AudioState) -> AudioState;
    fn on_set_rate(&mut self, r: f32) -> f32;
    fn on_set_volume(&mut self, v: f32) -> f32;
}

/// Null fallback backend matching `SkAudioPlayer_none.cpp`.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullAudioBackend;

impl NullAudioBackend {
    /// Mirrors `SkAudioPlayer::Make` in `SkAudioPlayer_none.cpp`, always returning `None`.
    pub fn make(_data: &[u8]) -> Option<AudioPlayer<Self>> {
        if default_backend_available() {
            Some(AudioPlayer::new(Self))
        } else {
            None
        }
    }
}

impl AudioBackend for NullAudioBackend {
    fn on_get_duration(&self) -> f64 {
        0.0
    }
    fn on_get_time(&self) -> f64 {
        0.0
    }
    fn on_set_time(&mut self, _t: f64) -> f64 {
        0.0
    }
    fn on_set_state(&mut self, _s: AudioState) -> AudioState {
        AudioState::Stopped
    }
    fn on_set_rate(&mut self, _r: f32) -> f32 {
        1.0
    }
    fn on_set_volume(&mut self, _v: f32) -> f32 {
        1.0
    }
}

/// Complete safe Rust `SkAudioPlayer` state machine parameterized over an [`AudioBackend`].
#[derive(Debug, Clone)]
pub struct AudioPlayer<B: AudioBackend> {
    backend: B,
    state: AudioState,
    rate: f32,
    volume: f32,
}

impl<B: AudioBackend> AudioPlayer<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            state: AudioState::Stopped,
            rate: 1.0,
            volume: 1.0,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn duration(&self) -> f64 {
        self.backend.on_get_duration()
    }

    pub fn time(&self) -> f64 {
        self.backend.on_get_time()
    }

    pub fn set_time(&mut self, t: f64) -> f64 {
        let (should_update, clamped) = prepare_set_time(t, self.duration(), self.time());
        if should_update {
            self.backend.on_set_time(clamped)
        } else {
            clamped
        }
    }

    pub fn normalized_time(&self) -> f64 {
        time_to_normalized(self.time(), self.duration())
    }

    pub fn set_normalized_time(&mut self, t: f64) -> f64 {
        let target = normalized_to_time(t, self.duration());
        self.set_time(target);
        self.normalized_time()
    }

    pub const fn state(&self) -> AudioState {
        self.state
    }

    pub const fn volume(&self) -> f32 {
        self.volume
    }

    pub const fn rate(&self) -> f32 {
        self.rate
    }

    pub fn set_state(&mut self, s: AudioState) -> AudioState {
        if should_set_state(self.state, s) {
            self.state = self.backend.on_set_state(s);
        }
        self.state
    }

    pub fn set_rate(&mut self, r: f32) -> f32 {
        let (should_update, clamped) = prepare_set_rate(r, self.rate);
        if should_update {
            self.rate = self.backend.on_set_rate(clamped);
        }
        self.rate
    }

    pub fn set_volume(&mut self, v: f32) -> f32 {
        let (should_update, clamped) = prepare_set_volume(v, self.volume);
        if should_update {
            self.volume = self.backend.on_set_volume(clamped);
        }
        self.volume
    }

    pub fn play(&mut self) {
        self.set_state(AudioState::Playing);
    }

    pub fn pause(&mut self) {
        self.set_state(AudioState::Paused);
    }

    pub fn stop(&mut self) {
        self.set_state(AudioState::Stopped);
    }

    pub const fn is_playing(&self) -> bool {
        matches!(self.state, AudioState::Playing)
    }

    pub const fn is_paused(&self) -> bool {
        matches!(self.state, AudioState::Paused)
    }

    pub const fn is_stopped(&self) -> bool {
        matches!(self.state, AudioState::Stopped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockBackend {
        duration: f64,
        time: f64,
        set_time_calls: usize,
        set_state_calls: usize,
        set_rate_calls: usize,
        set_volume_calls: usize,
    }

    impl MockBackend {
        fn new(duration: f64) -> Self {
            Self {
                duration,
                time: 0.0,
                set_time_calls: 0,
                set_state_calls: 0,
                set_rate_calls: 0,
                set_volume_calls: 0,
            }
        }
    }

    impl AudioBackend for MockBackend {
        fn on_get_duration(&self) -> f64 {
            self.duration
        }
        fn on_get_time(&self) -> f64 {
            self.time
        }
        fn on_set_time(&mut self, t: f64) -> f64 {
            self.set_time_calls += 1;
            self.time = t;
            self.time
        }
        fn on_set_state(&mut self, s: AudioState) -> AudioState {
            self.set_state_calls += 1;
            if s == AudioState::Stopped {
                self.time = 0.0;
            }
            s
        }
        fn on_set_rate(&mut self, r: f32) -> f32 {
            self.set_rate_calls += 1;
            r
        }
        fn on_set_volume(&mut self, v: f32) -> f32 {
            self.set_volume_calls += 1;
            v
        }
    }

    #[test]
    fn null_backend_make_returns_none() {
        assert!(!default_backend_available());
        assert!(NullAudioBackend::make(b"RIFF....WAVE").is_none());
        assert!(NullAudioBackend::make(&[]).is_none());
    }

    #[test]
    fn state_transitions_and_deduplication() {
        let mut player = AudioPlayer::new(MockBackend::new(10.0));
        assert!(player.is_stopped());
        assert!(!player.is_playing());
        assert!(!player.is_paused());

        // Redundant stop does not notify backend.
        player.stop();
        assert_eq!(player.backend().set_state_calls, 0);

        player.play();
        assert!(player.is_playing());
        assert_eq!(player.backend().set_state_calls, 1);

        // Redundant play does not notify backend.
        player.play();
        assert_eq!(player.backend().set_state_calls, 1);

        player.pause();
        assert!(player.is_paused());
        assert_eq!(player.backend().set_state_calls, 2);

        player.stop();
        assert!(player.is_stopped());
        assert_eq!(player.backend().set_state_calls, 3);
    }

    #[test]
    fn time_clamping_nan_inf_and_normalized_time() {
        let mut player = AudioPlayer::new(MockBackend::new(20.0));
        assert_eq!(player.time(), 0.0);

        // Setting 0 when already 0 does not call backend.
        assert_eq!(player.set_time(0.0), 0.0);
        assert_eq!(player.backend().set_time_calls, 0);

        // Negative clamps to 0 -> still no change.
        assert_eq!(player.set_time(-5.0), 0.0);
        assert_eq!(player.backend().set_time_calls, 0);

        // Normal seek.
        assert_eq!(player.set_time(5.0), 5.0);
        assert_eq!(player.backend().set_time_calls, 1);
        assert_eq!(player.normalized_time(), 0.25);

        // NaN preserves current time without calling backend.
        assert_eq!(player.set_time(f64::NAN), 5.0);
        assert_eq!(player.backend().set_time_calls, 1);

        // +Inf clamps to duration (20.0).
        assert_eq!(player.set_time(f64::INFINITY), 20.0);
        assert_eq!(player.backend().set_time_calls, 2);

        // -Inf clamps to 0.0.
        assert_eq!(player.set_time(f64::NEG_INFINITY), 0.0);
        assert_eq!(player.backend().set_time_calls, 3);

        // Normalized seek.
        assert_eq!(player.set_normalized_time(0.5), 0.5);
        assert_eq!(player.time(), 10.0);
        assert_eq!(player.set_normalized_time(2.0), 1.0);
        assert_eq!(player.time(), 20.0);
    }

    #[test]
    fn rate_and_volume_clamping_and_nan() {
        let mut player = AudioPlayer::new(MockBackend::new(10.0));
        assert_eq!(player.rate(), 1.0);
        assert_eq!(player.volume(), 1.0);

        // Clamping above 1.0 stays 1.0 -> no backend call.
        assert_eq!(player.set_rate(2.5), 1.0);
        assert_eq!(player.backend().set_rate_calls, 0);
        assert_eq!(player.set_volume(1.5), 1.0);
        assert_eq!(player.backend().set_volume_calls, 0);

        // Valid updates.
        assert_eq!(player.set_rate(0.5), 0.5);
        assert_eq!(player.backend().set_rate_calls, 1);
        assert_eq!(player.set_volume(0.25), 0.25);
        assert_eq!(player.backend().set_volume_calls, 1);

        // NaN keeps previous value and does not call backend.
        assert_eq!(player.set_rate(f32::NAN), 0.5);
        assert_eq!(player.backend().set_rate_calls, 1);
        assert_eq!(player.set_volume(f32::NAN), 0.25);
        assert_eq!(player.backend().set_volume_calls, 1);

        // Negative clamps to 0.0.
        assert_eq!(player.set_rate(-1.0), 0.0);
        assert_eq!(player.set_volume(-0.1), 0.0);
        assert_eq!(player.backend().set_rate_calls, 2);
        assert_eq!(player.backend().set_volume_calls, 2);
    }
}
