/*
 * Copyright 2015 Google Inc.
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

#ifndef SkWebpCodec_DEFINED
#define SkWebpCodec_DEFINED

#include "include/codec/SkEncodedImageFormat.h"
#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkData.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkTemplates.h"
#include "src/codec/SkFrameHolder.h"
#include "src/codec/SkScalingCodec.h"
#include "src/rust_bridge/gen/skia_rs_codec_webp.h"

#include <cstddef>
#include <memory>
#include <vector>

class SkCodec;
class SkStream;
struct SkIRect;
struct SkImageInfo;

class SkWebpCodec final : public SkScalingCodec {
public:
    static std::unique_ptr<SkCodec> MakeFromStream(std::unique_ptr<SkStream>, Result*);
    static bool IsWebp(const void*, size_t);

protected:
    Result onGetPixels(const SkImageInfo&, void*, size_t, const Options&, int*) override;
    SkEncodedImageFormat onGetEncodedFormat() const override { return SkEncodedImageFormat::kWEBP; }
    bool onGetValidSubset(SkIRect* desiredSubset) const override;
    int onGetFrameCount() override;
    bool onGetFrameInfo(int, FrameInfo*) const override;
    int onGetRepetitionCount() override;
    IsAnimated onIsAnimated() override;
    bool onRewind() override;
    const SkFrameHolder* getFrameHolder() const override { return &fFrameHolder; }

private:
    SkWebpCodec(SkEncodedInfo&&,
                std::unique_ptr<SkStream>,
                SkiaRsWebpDecoder*,
                sk_sp<SkData>,
                SkEncodedOrigin,
                bool);
    bool ensureAllData();

    // fData MUST precede fRustDecoder so fRustDecoder (which borrows fData) drops first.
    sk_sp<SkData> fData;
    SkAutoTCallVProc<SkiaRsWebpDecoder, skia_rs_webp_decoder_free> fRustDecoder;

    class Frame : public SkFrame {
    public:
        Frame(int i, SkEncodedInfo::Alpha alpha) : INHERITED(i), fReportedAlpha(alpha) {}
    protected:
        SkEncodedInfo::Alpha onReportedAlpha() const override { return fReportedAlpha; }
    private:
        const SkEncodedInfo::Alpha fReportedAlpha;
        using INHERITED = SkFrame;
    };

    class FrameHolder : public SkFrameHolder {
    public:
        ~FrameHolder() override {}
        void setScreenSize(int w, int h) { fScreenWidth = w; fScreenHeight = h; }
        Frame* appendNewFrame(bool hasAlpha);
        const Frame* frame(int i) const;
        int size() const { return static_cast<int>(fFrames.size()); }
        void reserve(int size) { fFrames.reserve(size); }
    protected:
        const SkFrame* onGetFrame(int i) const override;
    private:
        std::vector<Frame> fFrames;
    };

    FrameHolder fFrameHolder;
    bool fOnlyHeaderParsed;

    using INHERITED = SkScalingCodec;
};
#endif  // SkWebpCodec_DEFINED
