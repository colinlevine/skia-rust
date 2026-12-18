//! Safe Rust state machine for `modules/audioplayer/SkAudioPlayer_oboe.cpp`.

/// Mirrors `SkAudioPlayer::State`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum OboeAudioState {
    Playing = 0,
    Stopped = 1,
    Paused = 2,
}

impl OboeAudioState {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::Playing,
            2 => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Stream lifecycle command to dispatch onto `oboe::AudioStream`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum OboeStreamCommand {
    Start = 0,
    Close = 1,
    Pause = 2,
}

/// Outcome of `OboeAudioPlayer::onAudioReady` after reading from `WavStreamReader`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum OboeCallbackAction {
    /// All requested frames were read; return `DataCallbackResult::Continue`.
    Continue = 0,
    /// Looping enabled: rewind reader and read `remaining_frames` at `tail_sample_offset`,
    /// then return `DataCallbackResult::Continue`.
    LoopWrapAndContinue = 1,
    /// Not looping: zero-fill `remaining_frames` starting at `tail_sample_offset`
    /// and return `DataCallbackResult::Stop`.
    SilenceAndStop = 2,
}

/// Complete instruction plan returned from Rust to the Oboe audio callback.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OboeCallbackPlan {
    pub action: OboeCallbackAction,
    pub remaining_frames: i32,
    pub tail_sample_offset: usize,
    pub tail_sample_count: usize,
}

/// Safe Rust-owned state for `OboeAudioPlayer`.
#[derive(Clone, Debug)]
pub struct OboePlayerState {
    num_sample_frames: i32,
    sample_rate: i32,
    channel_count: i32,
    read_frame_index: i32,
    is_looping: bool,
    state: OboeAudioState,
    rate: f32,
    volume: f32,
}

impl OboePlayerState {
    pub fn new(num_sample_frames: i32, sample_rate: i32, channel_count: i32) -> Self {
        Self {
            num_sample_frames,
            sample_rate,
            channel_count,
            read_frame_index: 0,
            is_looping: false,
            state: OboeAudioState::Stopped,
            rate: 1.0,
            volume: 1.0,
        }
    }

    pub fn update_stream_format(&mut self, sample_rate: i32, channel_count: i32) {
        self.sample_rate = sample_rate;
        self.channel_count = channel_count;
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.is_looping = looping;
    }

    pub fn is_looping(&self) -> bool {
        self.is_looping
    }

    pub fn read_frame_index(&self) -> i32 {
        self.read_frame_index
    }

    /// Mirrors `OboeAudioPlayer::onAudioReady` frame tracking and wrap/silence planning.
    pub fn on_frames_read(
        &mut self,
        requested_frames: i32,
        frames_read: i32,
        reader_channels: i32,
    ) -> OboeCallbackPlan {
        self.read_frame_index = self.read_frame_index.saturating_add(frames_read);
        let remaining_frames = requested_frames - frames_read;
        let channels = reader_channels.max(0) as usize;
        let tail_sample_offset = (frames_read.max(0) as usize).saturating_mul(channels);

        if remaining_frames > 0 {
            let tail_sample_count = (remaining_frames as usize).saturating_mul(channels);
            if self.is_looping {
                self.read_frame_index = self.read_frame_index.saturating_add(remaining_frames);
                OboeCallbackPlan {
                    action: OboeCallbackAction::LoopWrapAndContinue,
                    remaining_frames,
                    tail_sample_offset,
                    tail_sample_count,
                }
            } else {
                OboeCallbackPlan {
                    action: OboeCallbackAction::SilenceAndStop,
                    remaining_frames,
                    tail_sample_offset,
                    tail_sample_count,
                }
            }
        } else {
            OboeCallbackPlan {
                action: OboeCallbackAction::Continue,
                remaining_frames: 0,
                tail_sample_offset,
                tail_sample_count: 0,
            }
        }
    }

    /// Mirrors `OboeAudioPlayer::onGetDuration`.
    /// Note: upstream integer division `fNumSampleFrames * channelCount / sampleRate`.
    pub fn duration(&self, stream_channels: i32, stream_sample_rate: i32) -> f64 {
        let ch = if stream_channels > 0 {
            stream_channels
        } else {
            self.channel_count
        };
        let sr = if stream_sample_rate > 0 {
            stream_sample_rate
        } else {
            self.sample_rate
        };
        if sr == 0 {
            return 0.0;
        }
        ((self.num_sample_frames.saturating_mul(ch)) / sr) as f64
    }

    /// Mirrors `OboeAudioPlayer::onGetTime`.
    pub fn time(&self, stream_channels: i32, stream_sample_rate: i32) -> f64 {
        let ch = if stream_channels > 0 {
            stream_channels
        } else {
            self.channel_count
        };
        let sr = if stream_sample_rate > 0 {
            stream_sample_rate
        } else {
            self.sample_rate
        };
        if sr == 0 {
            return 0.0;
        }
        ((self.read_frame_index.saturating_mul(ch)) / sr) as f64
    }

    /// Mirrors `OboeAudioPlayer::onSetTime`.
    pub fn set_time(&mut self, t: f64, stream_channels: i32, stream_sample_rate: i32) -> f64 {
        let ch = if stream_channels > 0 {
            stream_channels
        } else {
            self.channel_count
        };
        let sr = if stream_sample_rate > 0 {
            stream_sample_rate
        } else {
            self.sample_rate
        };
        if ch != 0 {
            self.read_frame_index = ((t * (sr as f64)) / (ch as f64)) as i32;
        }
        self.time(ch, sr)
    }

    /// Mirrors `OboeAudioPlayer::onSetState`.
    pub fn set_state(&mut self, state: OboeAudioState) -> OboeStreamCommand {
        self.state = state;
        match state {
            OboeAudioState::Playing => OboeStreamCommand::Start,
            OboeAudioState::Stopped => OboeStreamCommand::Close,
            OboeAudioState::Paused => OboeStreamCommand::Pause,
        }
    }

    pub fn state(&self) -> OboeAudioState {
        self.state
    }

    /// Mirrors `OboeAudioPlayer::onSetRate`.
    pub fn set_rate(&mut self, r: f32) -> f32 {
        self.rate = r;
        r
    }

    /// Mirrors `OboeAudioPlayer::onSetVolume`.
    pub fn set_volume(&mut self, v: f32) -> f32 {
        self.volume = v;
        v
    }
}

/// Safe zero-fill matching `OboeAudioPlayer::renderSilence`.
pub fn render_silence(samples: &mut [f32]) {
    samples.fill(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_callback_continue_silence_and_loop() {
        let mut p = OboePlayerState::new(48000, 48000, 2);

        let full = p.on_frames_read(256, 256, 2);
        assert_eq!(full.action, OboeCallbackAction::Continue);
        assert_eq!(full.remaining_frames, 0);
        assert_eq!(p.read_frame_index(), 256);

        let partial = p.on_frames_read(256, 100, 2);
        assert_eq!(partial.action, OboeCallbackAction::SilenceAndStop);
        assert_eq!(partial.remaining_frames, 156);
        assert_eq!(partial.tail_sample_offset, 200);
        assert_eq!(partial.tail_sample_count, 312);
        assert_eq!(p.read_frame_index(), 356);

        p.set_looping(true);
        let looped = p.on_frames_read(256, 64, 2);
        assert_eq!(looped.action, OboeCallbackAction::LoopWrapAndContinue);
        assert_eq!(looped.remaining_frames, 192);
        assert_eq!(looped.tail_sample_offset, 128);
        assert_eq!(looped.tail_sample_count, 384);
        assert_eq!(p.read_frame_index(), 356 + 256);
    }

    #[test]
    fn duration_time_state_and_silence() {
        let mut p = OboePlayerState::new(96000, 48000, 2);
        assert_eq!(p.duration(2, 48000), 4.0);
        assert_eq!(p.time(2, 48000), 0.0);

        let t = p.set_time(2.0, 2, 48000);
        assert_eq!(p.read_frame_index(), 48000);
        assert_eq!(t, 2.0);

        assert_eq!(p.set_state(OboeAudioState::Playing), OboeStreamCommand::Start);
        assert_eq!(p.set_state(OboeAudioState::Paused), OboeStreamCommand::Pause);
        assert_eq!(p.set_state(OboeAudioState::Stopped), OboeStreamCommand::Close);
        assert_eq!(p.set_rate(1.5), 1.5);
        assert_eq!(p.set_volume(0.75), 0.75);

        let mut buf = [1.0f32, -0.5, 0.25, 0.75];
        render_silence(&mut buf);
        assert_eq!(buf, [0.0; 4]);
    }

    #[test]
    fn zero_sample_rate_and_channels_do_not_panic() {
        let mut p = OboePlayerState::new(1000, 0, 0);
        assert_eq!(p.duration(0, 0), 0.0);
        assert_eq!(p.time(0, 0), 0.0);
        assert_eq!(p.set_time(1.5, 0, 0), 0.0);
        p.update_stream_format(44100, 1);
        assert_eq!(p.duration(0, 0), 0.0);
    }
}
