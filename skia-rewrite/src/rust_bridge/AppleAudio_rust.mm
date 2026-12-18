/*
 * Safe Rust thin bridge for `modules/audioplayer/SkAudioPlayer_mac.mm`
 * (Phase 6B.9 `skia-rs-apple-ports`).
 */

#include "include/core/SkData.h"
#include "modules/audioplayer/SkAudioPlayer.h"

#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)

#include "src/rust_bridge/gen/skia_rs_apple_ports.h"

#ifdef SK_BUILD_FOR_MAC
#include <AVFoundation/AVFoundation.h>
#endif

#ifdef SK_BUILD_FOR_IOS
#include <AVFoundation/AVFoundation.h>
#endif

#include <cstdint>
#include <utility>

namespace {

uint8_t audio_state_to_u8(SkAudioPlayer::State state) {
    switch (state) {
        case SkAudioPlayer::State::kPlaying: return 0;
        case SkAudioPlayer::State::kStopped: return 1;
        case SkAudioPlayer::State::kPaused:  return 2;
    }
    return 1;
}

}  // namespace

class SkAudioPlayer_Mac : public SkAudioPlayer {
public:
    SkAudioPlayer_Mac(AVAudioPlayer* player, sk_sp<SkData> data)
            : fPlayer(player)
            , fData(std::move(data))
            , fRustState(skia_rs_apple_ports_audio_state_create()) {
        fPlayer.enableRate = YES;
        [fPlayer prepareToPlay];
    }

    ~SkAudioPlayer_Mac() override {
        skia_rs_apple_ports_audio_state_destroy(fRustState);
    }

    double onGetDuration() const override { return [fPlayer duration]; }

    double onGetTime() const override { return fPlayer.currentTime; }

    double onSetTime(double t) override {
        bool shouldPause = skia_rs_apple_ports_audio_state_should_pause_around_seek(
                fRustState, this->isPlaying());
        if (shouldPause) {
            [fPlayer pause];
        }
        fPlayer.currentTime = t;
        if (shouldPause) {
            [fPlayer play];
        }
        return fPlayer.currentTime;
    }

    State onSetState(State state) override {
        uint8_t action = skia_rs_apple_ports_audio_state_set_state(
                fRustState, audio_state_to_u8(state));
        switch (action) {
            case 0:  [fPlayer play];  break;
            case 2:  [fPlayer pause]; break;
            default: [fPlayer stop];  break;
        }
        return state;
    }

    float onSetRate(float r) override {
        float actual = skia_rs_apple_ports_audio_state_set_rate(fRustState, r);
        fPlayer.rate = actual;
        return actual;
    }

    float onSetVolume(float v) override {
        float actual = skia_rs_apple_ports_audio_state_set_volume(fRustState, v);
        fPlayer.volume = actual;
        return actual;
    }

private:
    AVAudioPlayer*        fPlayer;
    sk_sp<SkData>         fData;
    ApplePortsAudioState* fRustState;
};

std::unique_ptr<SkAudioPlayer> SkAudioPlayer::Make(sk_sp<SkData> src) {
    NSData* data = [[NSData alloc] initWithBytesNoCopy:const_cast<void*>(src->data())
                                                length:src->size()
                                          freeWhenDone:NO];
    AVAudioPlayer* player = [[AVAudioPlayer alloc] initWithData:data error:nil];
#if !__has_feature(objc_arc)
    [data release];
#endif

    if (player) {
        return std::unique_ptr<SkAudioPlayer>(new SkAudioPlayer_Mac(player, std::move(src)));
    }
    return nullptr;
}

#endif  // defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
