//! `modules/audioplayer/SkAudioPlayer_sfml.cpp` playback state machine and parameter mapping
//! in safe Rust.

/// Mirrors `SkAudioPlayer::State` (`modules/audioplayer/SkAudioPlayer.h`).
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum SfmlAudioState {
    Playing = 0,
    Stopped = 1,
    Paused = 2,
}

impl SfmlAudioState {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Playing,
            2 => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Command emitted by `SfmlAudioSession` for the thin `sf::Music` C++ adapter.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum SfmlPlaybackCommand {
    Play = 0,
    Stop = 1,
    Pause = 2,
}

/// Pure-Rust state machine tracking an `SFMLAudioPlayer` session.
#[derive(Debug, Clone)]
pub struct SfmlAudioSession {
    state: SfmlAudioState,
    rate: f32,
    volume: f32,
    last_requested_time: f64,
}

impl Default for SfmlAudioSession {
    fn default() -> Self {
        Self::new()
    }
}

impl SfmlAudioSession {
    pub const fn new() -> Self {
        Self {
            state: SfmlAudioState::Stopped,
            rate: 1.0,
            volume: 1.0,
            last_requested_time: 0.0,
        }
    }

    /// Returns `true` when `duration_secs` indicates a validly opened audio stream (`> 0.0`).
    #[inline]
    pub fn is_valid_duration(duration_secs: f64) -> bool {
        duration_secs > 0.0
    }

    /// Transitions to `next` and returns the corresponding `sf::Music` command.
    pub fn set_state(&mut self, next: SfmlAudioState) -> SfmlPlaybackCommand {
        self.state = next;
        match next {
            SfmlAudioState::Playing => SfmlPlaybackCommand::Play,
            SfmlAudioState::Stopped => SfmlPlaybackCommand::Stop,
            SfmlAudioState::Paused => SfmlPlaybackCommand::Pause,
        }
    }

    /// Records a seek request and converts `seconds` to the `f32` expected by `sf::seconds`.
    pub fn prepare_set_time(&mut self, seconds: f64) -> f32 {
        self.last_requested_time = seconds;
        seconds as f32
    }

    /// Updates playback rate and returns the `sf::Music::setPitch` argument.
    pub fn set_rate(&mut self, rate: f32) -> f32 {
        self.rate = rate;
        rate
    }

    /// Updates normalized volume (`0.0..=1.0`) and returns SFML's `0.0..=100.0` volume percent.
    pub fn set_volume(&mut self, volume: f32) -> f32 {
        self.volume = volume;
        volume * 100.0
    }

    pub const fn state(&self) -> SfmlAudioState {
        self.state
    }

    pub const fn rate(&self) -> f32 {
        self.rate
    }

    pub const fn volume(&self) -> f32 {
        self.volume
    }

    pub const fn last_requested_time(&self) -> f64 {
        self.last_requested_time
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_state_transitions_and_parameter_scaling() {
        assert!(!SfmlAudioSession::is_valid_duration(0.0));
        assert!(!SfmlAudioSession::is_valid_duration(-1.0));
        assert!(!SfmlAudioSession::is_valid_duration(f64::NAN));
        assert!(SfmlAudioSession::is_valid_duration(3.5));

        let mut sess = SfmlAudioSession::new();
        assert_eq!(sess.state(), SfmlAudioState::Stopped);
        assert_eq!(
            sess.set_state(SfmlAudioState::Playing),
            SfmlPlaybackCommand::Play
        );
        assert_eq!(sess.state(), SfmlAudioState::Playing);
        assert_eq!(
            sess.set_state(SfmlAudioState::Paused),
            SfmlPlaybackCommand::Pause
        );
        assert_eq!(
            sess.set_state(SfmlAudioState::Stopped),
            SfmlPlaybackCommand::Stop
        );

        assert!((sess.prepare_set_time(12.25) - 12.25f32).abs() < 1e-6);
        assert!((sess.last_requested_time() - 12.25).abs() < 1e-9);
        assert!((sess.set_rate(1.5) - 1.5).abs() < 1e-6);
        assert!((sess.set_volume(0.75) - 75.0).abs() < 1e-6);
        assert!((sess.volume() - 0.75).abs() < 1e-6);
    }
}
