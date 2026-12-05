/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.12 (`//modules/skplaintexteditor:word_boundaries`) delegating
// UTF-8 word-boundary mask construction to safe Rust (`skia-rs-editor` via
// `skia-rs-ffi/src/editor.rs`) while calling `SkUnicode::getWords` across the Skia API.

#include "include/core/SkTypes.h"
#include "modules/skplaintexteditor/src/word_boundaries.h"
#include "modules/skunicode/include/SkUnicode.h"

#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_icu.h"
#endif

#if defined(SK_UNICODE_LIBGRAPHEME_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_libgrapheme.h"
#endif

#if defined(SK_UNICODE_ICU4X_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_icu4x.h"
#endif

#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

extern "C" {

void skia_rs_editor_word_boundaries_fill_mask(const size_t* positions_ptr,
                                              size_t positions_len,
                                              uint8_t* out_mask_ptr,
                                              size_t byte_count);

}  // extern "C"

namespace {

sk_sp<SkUnicode> get_unicode() {
#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
    if (auto unicode = SkUnicodes::ICU::Make()) {
        return unicode;
    }
#endif  // defined(SK_UNICODE_ICU_IMPLEMENTATION)
#if defined(SK_UNICODE_LIBGRAPHEME_IMPLEMENTATION)
    if (auto unicode = SkUnicodes::Libgrapheme::Make()) {
        return unicode;
    }
#endif
#if defined(SK_UNICODE_ICU4X_IMPLEMENTATION)
    if (auto unicode = SkUnicodes::ICU4X::Make()) {
        return unicode;
    }
#endif
    SkDEBUGFAIL("Cannot make SkUnicode");
    return nullptr;
}

}  // namespace

std::vector<bool> GetUtf8WordBoundaries(const char* begin, size_t byteCount, const char* locale) {
    auto unicode = get_unicode();
    if (nullptr == unicode) {
        return {};
    }
    std::vector<SkUnicode::Position> positions;
    if (!unicode->getWords(begin, byteCount, locale, &positions) || byteCount == 0) {
        return {};
    }

    static_assert(sizeof(SkUnicode::Position) == sizeof(size_t),
                  "SkUnicode::Position must match size_t");
    std::vector<uint8_t> mask(byteCount, 0);
    skia_rs_editor_word_boundaries_fill_mask(
            positions.data(), positions.size(), mask.data(), byteCount);

    std::vector<bool> result(byteCount, false);
    for (size_t i = 0; i < byteCount; ++i) {
        if (mask[i] != 0) {
            result[i] = true;
        }
    }
    return result;
}
