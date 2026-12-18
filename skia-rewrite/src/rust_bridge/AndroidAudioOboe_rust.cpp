/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-android-ndk` (Sub-Phase 6B P6B.7):
//   - modules/audioplayer/SkAudioPlayer_oboe.cpp

#include "include/private/SkFeatures.h"
#include "src/rust_bridge/gen/skia_rs_android_ndk.h"

#if defined(SK_BUILD_FOR_ANDROID)

#include "include/core/SkData.h"
#include "modules/audioplayer/SkAudioPlayer.h"
#include "oboe/Oboe.h"
#include "stream/MemInputStream.h"
#include "wav/WavStreamReader.h"

#include <cstdint>
#include <memory>
#include <utility>

namespace {

int32_t audio_state_to_raw(SkAudioPlayer::State state) {
    switch (state) {
        case SkAudioPlayer::State::kPlaying: return 0;
        case SkAudioPlayer::State::kStopped: return 1;
        case SkAudioPlayer::State::kPaused:  return 2;
    }
    return 1;
}

class OboeAudioPlayer final : public SkAudioPlayer, oboe::AudioStreamCallback {
public:
    explicit OboeAudioPlayer(sk_sp<SkData> data)
        : fData(std::move(data))
        , fMemInputStream(
                  const_cast<unsigned char*>(
                          static_cast<const unsigned char*>(fData->data())),
                  static_cast<int32_t>(fData->size())) {
        fReader = std::make_unique<parselib::WavStreamReader>(&fMemInputStream);
        fReader->parse();

        fState = skia_rs_android_ndk_oboe_create(
                fReader->getNumSampleFrames(),
                fReader->getSampleRate(),
                fReader->getNumChannels());

        oboe::AudioStreamBuilder builder;
        builder.setPerformanceMode(oboe::PerformanceMode::LowLatency);
        builder.setSharingMode(oboe::SharingMode::Exclusive);
        builder.setSampleRate(fReader->getSampleRate());
        builder.setChannelCount(fReader->getNumChannels());
        builder.setCallback(this);
        builder.setFormat(oboe::AudioFormat::Float);

        fStream = nullptr;
        builder.openStream(fStream);
    }

    ~OboeAudioPlayer() override {
        skia_rs_android_ndk_oboe_destroy(fState);
    }

private:
    oboe::DataCallbackResult onAudioReady(oboe::AudioStream* /*oboeStream*/,
                                          void* audioData,
                                          int32_t numFrames) override {
        float* outBuffer = static_cast<float*>(audioData);
        const int framesRead = fReader->getDataFloat(outBuffer, numFrames);
        const AndroidNdkOboeCallbackPlan plan = skia_rs_android_ndk_oboe_on_frames_read(
                fState, numFrames, framesRead, fReader->getNumChannels());
        switch (plan.action) {
            case AndroidNdkOboeCallbackAction_Continue:
                return oboe::DataCallbackResult::Continue;
            case AndroidNdkOboeCallbackAction_LoopWrapAndContinue:
                fReader->positionToAudio();
                fReader->getDataFloat(&outBuffer[plan.tail_sample_offset], plan.remaining_frames);
                return oboe::DataCallbackResult::Continue;
            case AndroidNdkOboeCallbackAction_SilenceAndStop:
                skia_rs_android_ndk_oboe_render_silence(
                        &outBuffer[plan.tail_sample_offset], plan.tail_sample_count);
                return oboe::DataCallbackResult::Stop;
        }
        return oboe::DataCallbackResult::Stop;
    }

    double onGetDuration() const override {
        return skia_rs_android_ndk_oboe_duration(
                fState, fStream->getChannelCount(), fStream->getSampleRate());
    }

    double onGetTime() const override {
        return skia_rs_android_ndk_oboe_time(
                fState, fStream->getChannelCount(), fStream->getSampleRate());
    }

    double onSetTime(double t) override {
        return skia_rs_android_ndk_oboe_set_time(
                fState, t, fStream->getChannelCount(), fStream->getSampleRate());
    }

    State onSetState(State state) override {
        const AndroidNdkOboeStreamCommand cmd =
                skia_rs_android_ndk_oboe_set_state(fState, audio_state_to_raw(state));
        switch (cmd) {
            case AndroidNdkOboeStreamCommand_Start: fStream->start(); break;
            case AndroidNdkOboeStreamCommand_Close: fStream->close(); break;
            case AndroidNdkOboeStreamCommand_Pause: fStream->pause(); break;
        }
        return state;
    }

    float onSetRate(float r) override {
        return skia_rs_android_ndk_oboe_set_rate(fState, r);
    }

    float onSetVolume(float v) override {
        return skia_rs_android_ndk_oboe_set_volume(fState, v);
    }

    const sk_sp<SkData>                        fData;
    std::shared_ptr<oboe::AudioStream>         fStream;
    std::unique_ptr<parselib::WavStreamReader> fReader;
    parselib::MemInputStream                   fMemInputStream;
    AndroidNdkOboePlayer*                      fState;
};

}  // anonymous namespace

std::unique_ptr<SkAudioPlayer> SkAudioPlayer::Make(sk_sp<SkData> src) {
    return std::unique_ptr<SkAudioPlayer>(new OboeAudioPlayer(std::move(src)));
}

#endif  // defined(SK_BUILD_FOR_ANDROID)
