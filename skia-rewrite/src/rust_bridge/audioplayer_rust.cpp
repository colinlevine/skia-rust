/*
 * Safe Rust bridge for:
 *   modules/audioplayer/SkAudioPlayer.cpp
 *   modules/audioplayer/SkAudioPlayer_none.cpp
 * (Phase 5.4 skia-rs-resources, modules/audioplayer:audioplayer).
 *
 * All time/rate/volume clamping, NaN/Inf handling, normalized time conversion,
 * playback state transition checks, and null-backend factory selection are
 * executed in safe Rust (`skia-rs-resources`).
 */

#include "include/core/SkData.h"
#include "modules/audioplayer/SkAudioPlayer.h"

#include <cstdint>

namespace {

extern "C" {

bool skia_rs_audio_prepare_set_time(double requested,
                                    double duration,
                                    double current_time,
                                    double* out_time);

double skia_rs_audio_normalized_to_time(double normalized, double duration);
double skia_rs_audio_time_to_normalized(double time, double duration);

bool skia_rs_audio_should_set_state(uint8_t current_state, uint8_t requested_state);

bool skia_rs_audio_prepare_set_rate(float requested, float current_rate, float* out_rate);
bool skia_rs_audio_prepare_set_volume(float requested, float current_volume, float* out_volume);

bool skia_rs_audio_default_backend_available();

}  // extern "C"

uint8_t state_to_u8(SkAudioPlayer::State s) {
    switch (s) {
        case SkAudioPlayer::State::kPlaying: return 0;
        case SkAudioPlayer::State::kStopped: return 1;
        case SkAudioPlayer::State::kPaused:  return 2;
    }
    return 1;
}

}  // anonymous namespace

SkAudioPlayer::~SkAudioPlayer() {}

double SkAudioPlayer::setTime(double t) {
    double target = 0.0;
    if (skia_rs_audio_prepare_set_time(t, this->duration(), this->time(), &target)) {
        target = this->onSetTime(target);
    }
    return target;
}

double SkAudioPlayer::setNormalizedTime(double t) {
    this->setTime(skia_rs_audio_normalized_to_time(t, this->duration()));
    return skia_rs_audio_time_to_normalized(this->time(), this->duration());
}

SkAudioPlayer::State SkAudioPlayer::setState(State s) {
    if (skia_rs_audio_should_set_state(state_to_u8(fState), state_to_u8(s))) {
        fState = this->onSetState(s);
    }
    return fState;
}

float SkAudioPlayer::setRate(float r) {
    float target = fRate;
    if (skia_rs_audio_prepare_set_rate(r, fRate, &target)) {
        fRate = this->onSetRate(target);
    }
    return fRate;
}

float SkAudioPlayer::setVolume(float v) {
    float target = fVolume;
    if (skia_rs_audio_prepare_set_volume(v, fVolume, &target)) {
        fVolume = this->onSetVolume(target);
    }
    return fVolume;
}

std::unique_ptr<SkAudioPlayer> SkAudioPlayer::Make(sk_sp<SkData> /* src */) {
    if (skia_rs_audio_default_backend_available()) {
        return nullptr;
    }
    return nullptr;
}
