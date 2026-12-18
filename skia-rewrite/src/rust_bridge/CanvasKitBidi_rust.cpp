/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-wasm-canvaskit` (`P6B.8`):
//   - modules/canvaskit/bidi_bindings.cpp
//   - modules/canvaskit/bidi_bindings_gen.cpp
//   - modules/canvaskit/bidi_c_api.cpp

#include "modules/skunicode/include/SkUnicode.h"
#include "src/rust_bridge/gen/skia_rs_wasm_canvaskit.h"

#if defined(SK_UNICODE_BIDI_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_bidi.h"
#else
#error "SkUnicode bidi component is required but missing"
#endif

#include <cstdint>
#include <string>
#include <vector>

#include <emscripten.h>

#if !defined(CK_BIDI_C_API_ONLY)
#include <emscripten/bind.h>
#include "modules/canvaskit/WasmCommon.h"
#endif

namespace {

SkUnicode* get_bidi_unicode() {
    static SkUnicode* unicode = SkUnicodes::Bidi::Make().release();
    return unicode;
}

int rust_get_bidi_regions(const uint16_t* text, int textCount, int dir, int32_t* out_regions) {
    const SkBidiIterator::Direction direction = skia_rs_wasm_canvaskit_bidi_dir_is_ltr(dir)
                                                        ? SkBidiIterator::Direction::kLTR
                                                        : SkBidiIterator::Direction::kRTL;
    int regionCount = 0;
    get_bidi_unicode()->forEachBidiRegion(
            text,
            textCount,
            direction,
            [&](SkBidiIterator::Position start,
                SkBidiIterator::Position end,
                SkBidiIterator::Level level) {
                skia_rs_wasm_canvaskit_bidi_pack_region(
                        out_regions, static_cast<size_t>(regionCount), start, end, level);
                regionCount++;
            });
    return regionCount;
}

int rust_reorder_visual(const SkUnicode::BidiLevel* runLevels,
                        int levelsCount,
                        int32_t* logicalFromVisual) {
    if (levelsCount <= 0 || !runLevels || !logicalFromVisual) {
        return 0;
    }
    if (!skia_rs_wasm_canvaskit_bidi_validate_levels(runLevels, levelsCount)) {
        for (int i = 0; i < levelsCount; ++i) {
            logicalFromVisual[i] = 0;
        }
        return 0;
    }
    // Sentinel-initialize index 0 before invoking SkUnicode::reorderVisual and let Rust
    // detect early bailout and zero-fill if needed.
    logicalFromVisual[0] = -1;
    get_bidi_unicode()->reorderVisual(runLevels, levelsCount, logicalFromVisual);
    return skia_rs_wasm_canvaskit_bidi_finalize_reorder(logicalFromVisual, levelsCount) ? 1 : 0;
}

int rust_compute_code_unit_flags(const uint16_t* text, int textCount, uint16_t* out_flags) {
    if (textCount < 0) {
        return 0;
    }
    skia_private::TArray<SkUnicode::CodeUnitFlags, true> flags;
    flags.resize(textCount);
    char16_t* utf16 = reinterpret_cast<char16_t*>(const_cast<uint16_t*>(text));
    if (!get_bidi_unicode()->computeCodeUnitFlags(utf16, textCount, false, &flags)) {
        return 0;
    }
    std::vector<uint32_t> rawFlags(static_cast<size_t>(textCount));
    for (int i = 0; i < textCount; ++i) {
        rawFlags[static_cast<size_t>(i)] = static_cast<uint32_t>(flags[i]);
    }
    return skia_rs_wasm_canvaskit_bidi_pack_code_unit_flags(
                   rawFlags.data(), static_cast<size_t>(textCount), out_flags)
                   ? 1
                   : 0;
}

}  // namespace

// Exported C API (`bidi_c_api.cpp`) for standalone `skbidi` WASM library.
extern "C" {

EMSCRIPTEN_KEEPALIVE
int skbidi_getBidiRegions(const uint16_t* text, int textCount, int dir, int32_t* out_regions) {
    return rust_get_bidi_regions(text, textCount, dir, out_regions);
}

EMSCRIPTEN_KEEPALIVE
int skbidi_reorderVisual(const SkUnicode::BidiLevel* runLevels,
                         int levelsCount,
                         int32_t* logicalFromVisual) {
    return rust_reorder_visual(runLevels, levelsCount, logicalFromVisual);
}

EMSCRIPTEN_KEEPALIVE
int skbidi_computeCodeUnitFlags(const uint16_t* text, int textCount, uint16_t* out_flags) {
    return rust_compute_code_unit_flags(text, textCount, out_flags);
}

}  // extern "C"

#if !defined(CK_BIDI_C_API_ONLY)

using namespace emscripten;

class BidiPlaceholder {};
class CodeUnitsPlaceholder {};

// Embind bindings (`bidi_bindings.cpp`)
EMSCRIPTEN_BINDINGS(Bidi) {
    class_<BidiPlaceholder>("Bidi")
            .class_function("_getBidiRegions",
                            optional_override([](JSString jtext, int dir) -> JSArray {
                                std::u16string textStorage = jtext.as<std::u16string>();
                                const size_t bufLen =
                                        skia_rs_wasm_canvaskit_bidi_regions_buf_len(
                                                textStorage.size());
                                std::vector<int32_t> regions(bufLen);
                                const int regionCount = rust_get_bidi_regions(
                                        reinterpret_cast<const uint16_t*>(textStorage.data()),
                                        static_cast<int>(textStorage.size()),
                                        dir,
                                        regions.data());
                                JSArray result = emscripten::val::array();
                                for (int i = 0; i < regionCount * 3; ++i) {
                                    result.call<void>("push", regions[static_cast<size_t>(i)]);
                                }
                                return result;
                            }),
                            allow_raw_pointers())
            .class_function(
                    "_reorderVisual",
                    optional_override([](WASMPointerU8 runLevels, int levelsCount) -> JSArray {
                        const auto* data =
                                reinterpret_cast<const SkUnicode::BidiLevel*>(runLevels);
                        std::vector<int32_t> logicalFromVisual(
                                levelsCount > 0 ? static_cast<size_t>(levelsCount) : 0);
                        JSArray result = emscripten::val::array();
                        if (!rust_reorder_visual(data, levelsCount, logicalFromVisual.data())) {
                            return result;
                        }
                        for (int32_t logical : logicalFromVisual) {
                            result.call<void>("push", logical);
                        }
                        return result;
                    }),
                    allow_raw_pointers());

    class_<CodeUnitsPlaceholder>("CodeUnits")
            .class_function("_compute",
                            optional_override([](JSString jtext) -> JSArray {
                                std::u16string textStorage = jtext.as<std::u16string>();
                                std::vector<uint16_t> flags(textStorage.size());
                                JSArray result = emscripten::val::array();
                                if (!rust_compute_code_unit_flags(
                                            reinterpret_cast<const uint16_t*>(textStorage.data()),
                                            static_cast<int>(textStorage.size()),
                                            flags.data())) {
                                    return result;
                                }
                                for (uint16_t flag : flags) {
                                    result.call<void>("push", flag);
                                }
                                return result;
                            }),
                            allow_raw_pointers());
}

// Generated enum bindings (`bidi_bindings_gen.cpp`)
EMSCRIPTEN_BINDINGS(CodeUnitsGen) {
    enum_<SkUnicode::CodeUnitFlags>("CodeUnitFlags")
            .value("NoCodeUnitFlag", SkUnicode::CodeUnitFlags::kNoCodeUnitFlag)
            .value("Whitespace", SkUnicode::CodeUnitFlags::kPartOfWhiteSpaceBreak)
            .value("Space", SkUnicode::CodeUnitFlags::kPartOfIntraWordBreak)
            .value("Control", SkUnicode::CodeUnitFlags::kControl)
            .value("Ideographic", SkUnicode::CodeUnitFlags::kIdeographic);
}

#endif  // !defined(CK_BIDI_C_API_ONLY)
