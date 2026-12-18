//! macOS / iOS executable path normalization, AVAudioPlayer state machine,
//! and OpenGL dynamic library / symbol validation helpers
//! (`SkGetExecutablePath_mac.cpp`, `SkAudioPlayer_mac.mm`,
//!  `GrGLMakeNativeInterface_mac.cpp`, `GrGLMakeNativeInterface_iOS.cpp`).

/// Path to Apple's OpenGL framework `libGL.dylib` (used by both macOS and iOS
/// `GrGLMakeNativeInterface`).
pub const APPLE_OPENGL_DYLIB_PATH: &str =
    "/System/Library/Frameworks/OpenGL.framework/Versions/A/Libraries/libGL.dylib";

/// Validate a C OpenGL symbol name before passing it to `dlsym`.
pub fn is_valid_gl_symbol_name(name: &[u8]) -> bool {
    if name.is_empty() {
        return false;
    }
    let first = name[0];
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    name.iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Determine final executable path length after `_NSGetExecutablePath(buf, &size)`.
///
/// Matches upstream `SkGetExecutablePath_mac.cpp`: if `_NSGetExecutablePath` returns `0`,
/// keep the `size`-byte buffer; otherwise return `0` (clear the result).
pub fn resolve_dyld_executable_path_len(ns_status: i32, buf_len: usize) -> usize {
    if ns_status == 0 {
        buf_len
    } else {
        0
    }
}

/// Playback action emitted for `AVAudioPlayer` on macOS/iOS.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioAction {
    Play = 0,
    Stop = 1,
    Pause = 2,
}

/// Rust-owned state tracker for `SkAudioPlayer_Mac`.
#[derive(Debug, Clone)]
pub struct AppleAudioState {
    state: AudioAction,
    rate: f32,
    volume: f32,
}

impl Default for AppleAudioState {
    fn default() -> Self {
        Self {
            state: AudioAction::Stop,
            rate: 1.0,
            volume: 1.0,
        }
    }
}

impl AppleAudioState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> AudioAction {
        self.state
    }

    pub fn set_state(&mut self, state_u8: u8) -> AudioAction {
        let action = match state_u8 {
            0 => AudioAction::Play,
            2 => AudioAction::Pause,
            _ => AudioAction::Stop,
        };
        self.state = action;
        action
    }

    /// Returns `true` if `AVAudioPlayer` should be paused before seeking and resumed after.
    pub fn should_pause_around_seek(&self, is_playing: bool) -> bool {
        is_playing
    }

    pub fn set_rate(&mut self, r: f32) -> f32 {
        self.rate = r;
        r
    }

    pub fn set_volume(&mut self, v: f32) -> f32 {
        self.volume = v;
        v
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gl_symbol_validation_and_dylib_path() {
        assert!(APPLE_OPENGL_DYLIB_PATH.ends_with("libGL.dylib"));
        assert!(is_valid_gl_symbol_name(b"glBindTexture"));
        assert!(is_valid_gl_symbol_name(b"_glDrawArrays"));
        assert!(!is_valid_gl_symbol_name(b""));
        assert!(!is_valid_gl_symbol_name(b"123gl"));
        assert!(!is_valid_gl_symbol_name(b"gl\0bad"));
    }

    #[test]
    fn dyld_exec_path_status_resolution() {
        assert_eq!(resolve_dyld_executable_path_len(0, 42), 42);
        assert_eq!(resolve_dyld_executable_path_len(-1, 42), 0);
    }

    #[test]
    fn audio_state_transitions() {
        let mut st = AppleAudioState::new();
        assert_eq!(st.state(), AudioAction::Stop);
        assert_eq!(st.set_state(0), AudioAction::Play);
        assert!(st.should_pause_around_seek(true));
        assert!(!st.should_pause_around_seek(false));
        assert_eq!(st.set_state(2), AudioAction::Pause);
        assert_eq!(st.set_rate(1.5), 1.5);
        assert_eq!(st.set_volume(0.75), 0.75);
    }
}
