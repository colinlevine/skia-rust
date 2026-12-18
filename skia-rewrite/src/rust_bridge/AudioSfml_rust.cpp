/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - modules/audioplayer/SkAudioPlayer_sfml.cpp

#include "include/core/SkData.h"
#include "modules/audioplayer/SkAudioPlayer.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

#include <SFML/Audio.hpp>
#include <cstdint>
#include <memory>
#include <utility>

namespace {

uint8_t state_to_u8(SkAudioPlayer::State state) {
    switch (state) {
        case SkAudioPlayer::State::kPlaying: return 0;
        case SkAudioPlayer::State::kStopped: return 1;
        case SkAudioPlayer::State::kPaused:  return 2;
    }
    return 1;
}

class SFMLAudioPlayer final : public SkAudioPlayer {
public:
    explicit SFMLAudioPlayer(sk_sp<SkData> data)
            : fData(std::move(data))
            , fSession(skia_rs_fontconfig_opt_sfml_session_create()) {
        fMusic.openFromMemory(fData->data(), fData->size());
    }

    ~SFMLAudioPlayer() override {
        skia_rs_fontconfig_opt_sfml_session_destroy(fSession);
    }

private:
    double onGetDuration() const override {
        return static_cast<double>(fMusic.getDuration().asSeconds());
    }

    double onGetTime() const override {
        return static_cast<double>(fMusic.getPlayingOffset().asSeconds());
    }

    double onSetTime(double t) override {
        float secs = skia_rs_fontconfig_opt_sfml_prepare_set_time(fSession, t);
        fMusic.setPlayingOffset(sf::seconds(secs));
        return this->onGetTime();
    }

    State onSetState(State state) override {
        uint8_t cmd = skia_rs_fontconfig_opt_sfml_set_state(fSession, state_to_u8(state));
        switch (cmd) {
            case 0: fMusic.play();  break;
            case 1: fMusic.stop();  break;
            case 2: fMusic.pause(); break;
            default: break;
        }
        return state;
    }

    float onSetRate(float r) override {
        float pitch = skia_rs_fontconfig_opt_sfml_set_rate(fSession, r);
        fMusic.setPitch(pitch);
        return r;
    }

    float onSetVolume(float v) override {
        float pct = skia_rs_fontconfig_opt_sfml_set_volume(fSession, v);
        fMusic.setVolume(pct);
        return v;
    }

    const sk_sp<SkData> fData;
    sf::Music fMusic;
    FontconfigOptSfmlSession* fSession;
};

}  // namespace

std::unique_ptr<SkAudioPlayer> SkAudioPlayer::Make(sk_sp<SkData> src) {
    auto player = std::make_unique<SFMLAudioPlayer>(std::move(src));
    return skia_rs_fontconfig_opt_sfml_is_valid_duration(player->duration())
                   ? std::move(player)
                   : nullptr;
}
