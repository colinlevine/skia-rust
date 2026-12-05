// Copyright 2019 Google LLC
// Use of this source code is governed by a BSD-style license that can be found in the LICENSE file.
#ifndef SkPDFGraphicStackState_DEFINED
#define SkPDFGraphicStackState_DEFINED

#include "include/core/SkColor.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkScalar.h"
#include "include/private/SkFloatingPoint.h"
#include "src/core/SkClipStack.h"
#include "src/partition_alloc/raw_ptr.h"

#include <cstdint>

class SkDynamicMemoryWStream;
struct SkIRect;
struct SkiaRsPdfDevStack;

// Rust-owned PDF graphic stack state facade.
struct SkPDFGraphicStackState {
    struct Entry {
        SkMatrix fMatrix = SkMatrix::I();
        uint32_t fClipStackGenID = SkClipStack::kWideOpenGenID;
        SkColor4f fColor = {SK_FloatNaN, SK_FloatNaN, SK_FloatNaN, SK_FloatNaN};
        SkScalar fTextScaleX = 1;
        int fShaderIndex = -1;
        int fGraphicStateIndex = -1;
    };
    raw_ptr<SkDynamicMemoryWStream> fContentStream = nullptr;
    SkiaRsPdfDevStack* fRust = nullptr;

    SkPDFGraphicStackState();
    ~SkPDFGraphicStackState();
    SkPDFGraphicStackState(const SkPDFGraphicStackState&) = delete;
    SkPDFGraphicStackState& operator=(const SkPDFGraphicStackState&) = delete;

    void reset(SkDynamicMemoryWStream* s = nullptr);
    void update(const SkClipStack* clipStack, const SkIRect& bounds, const Entry& state);
    void drainStack();
};

#endif  // SkPDFGraphicStackState_DEFINED
