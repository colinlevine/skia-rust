/*
 * Thin C++ bridge delegating SkBidiSubsetFactory validation to safe Rust
 * (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - modules/skunicode/src/SkBidiFactory_icu_subset.cpp
 */

#include "include/private/SkAssert.h"
#include "modules/skunicode/src/SkBidiFactory_icu_subset.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include <unicode/umachine.h>

const char* SkBidiSubsetFactory::errorName(UErrorCode status) const {
    return u_errorName(status);
}

SkBidiFactory::BidiCloseCallback SkBidiSubsetFactory::bidi_close_callback() const {
    return ubidi_close;
}

UBiDiDirection SkBidiSubsetFactory::bidi_getDirection(const UBiDi* bidi) const {
    return ubidi_getDirection(bidi);
}

SkBidiIterator::Position SkBidiSubsetFactory::bidi_getLength(const UBiDi* bidi) const {
    return ubidi_getLength(bidi);
}

SkBidiIterator::Level SkBidiSubsetFactory::bidi_getLevelAt(const UBiDi* bidi, int pos) const {
    return ubidi_getLevelAt(bidi, pos);
}

UBiDi* SkBidiSubsetFactory::bidi_openSized(int32_t maxLength,
                                           int32_t maxRunCount,
                                           UErrorCode* pErrorCode) const {
    return ubidi_openSized(maxLength, maxRunCount, pErrorCode);
}

void SkBidiSubsetFactory::bidi_setPara(UBiDi* bidi,
                                       const UChar* text,
                                       int32_t length,
                                       UBiDiLevel paraLevel,
                                       UBiDiLevel* embeddingLevels,
                                       UErrorCode* status) const {
    ubidi_setPara(bidi, text, length, paraLevel, embeddingLevels, status);
}

void SkBidiSubsetFactory::bidi_reorderVisual(const SkUnicode::BidiLevel runLevels[],
                                             int levelsCount,
                                             int32_t logicalFromVisual[]) const {
    if (!skia_rs_opt_unicode_bidi_subset_should_reorder(levelsCount, runLevels != nullptr)) {
        return;
    }
    SkASSERT(runLevels != nullptr);
    ubidi_reorderVisual(runLevels, levelsCount, logicalFromVisual);
}
