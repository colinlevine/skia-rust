/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-wasm-canvaskit` (`P6B.8`):
//   - modules/canvaskit/paragraph_bindings.cpp
//   - modules/canvaskit/paragraph_bindings_gen.cpp

#include "include/core/SkColor.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkString.h"
#include "modules/canvaskit/WasmCommon.h"
#include "modules/skparagraph/include/DartTypes.h"
#include "modules/skparagraph/include/Paragraph.h"
#include "modules/skparagraph/include/TextStyle.h"
#include "modules/skparagraph/include/TypefaceFontProvider.h"
#include "modules/skparagraph/src/ParagraphBuilderImpl.h"
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/rust_bridge/gen/skia_rs_wasm_canvaskit.h"

#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_icu.h"
#endif
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_client.h"
#endif

#include <cstring>
#include <string>
#include <vector>

#include <emscripten.h>
#include <emscripten/bind.h>

using namespace emscripten;
using namespace skia_private;

namespace para = skia::textlayout;

namespace {

SkColor4f toSkColor4f(WASMPointerF32 cPtr) {
    const float* fourFloats = reinterpret_cast<const float*>(cPtr);
    return {fourFloats[0], fourFloats[1], fourFloats[2], fourFloats[3]};
}

SkColor ptrToSkColor(WASMPointerF32 cPtr) {
    const float* fourFloats = reinterpret_cast<const float*>(cPtr);
    WasmCanvasKitColor4f c{fourFloats[0], fourFloats[1], fourFloats[2], fourFloats[3]};
    return skia_rs_wasm_canvaskit_color4f_to_sk_color(&c);
}

struct SimpleFontStyle {
    SkFontStyle::Slant slant;
    SkFontStyle::Weight weight;
    SkFontStyle::Width width;
};

sk_sp<SkUnicode> get_unicode() {
#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
    return SkUnicodes::ICU::Make();
#else
    return nullptr;
#endif
}

struct SimpleTextStyle {
    WASMPointerF32 colorPtr;
    WASMPointerF32 foregroundColorPtr;
    WASMPointerF32 backgroundColorPtr;
    uint8_t decoration;
    SkScalar decorationThickness;
    WASMPointerF32 decorationColorPtr;
    para::TextDecorationStyle decorationStyle;
    para::TextBaseline textBaseline;
    SkScalar fontSize;
    SkScalar letterSpacing;
    SkScalar wordSpacing;
    SkScalar heightMultiplier;
    bool halfLeading;
    WASMPointerU8 localePtr;
    int localeLen;
    SimpleFontStyle fontStyle;

    WASMPointerU8 fontFamiliesPtr;
    int fontFamiliesLen;

    int shadowLen;
    WASMPointerF32 shadowColorsPtr;
    WASMPointerF32 shadowOffsetsPtr;
    WASMPointerF32 shadowBlurRadiiPtr;

    int fontFeatureLen;
    WASMPointerF32 fontFeatureNamesPtr;
    WASMPointerF32 fontFeatureValuesPtr;

    int fontVariationLen;
    WASMPointerF32 fontVariationAxesPtr;
    WASMPointerF32 fontVariationValuesPtr;
};

struct SimpleStrutStyle {
    WASMPointerU32 fontFamiliesPtr;
    int fontFamiliesLen;
    SimpleFontStyle fontStyle;
    SkScalar fontSize;
    SkScalar heightMultiplier;
    bool halfLeading;
    SkScalar leading;
    bool strutEnabled;
    bool forceStrutHeight;
};

para::StrutStyle toStrutStyle(const SimpleStrutStyle& s) {
    para::StrutStyle ss;
    const char** fontFamilies = reinterpret_cast<const char**>(s.fontFamiliesPtr);
    if (fontFamilies != nullptr) {
        std::vector<SkString> ff;
        for (int i = 0; i < s.fontFamiliesLen; i++) {
            ff.emplace_back(fontFamilies[i]);
        }
        ss.setFontFamilies(ff);
    }

    SkFontStyle fs(s.fontStyle.weight, s.fontStyle.width, s.fontStyle.slant);
    ss.setFontStyle(fs);

    WasmCanvasKitStrutStyleResolved resolved{};
    skia_rs_wasm_canvaskit_resolve_strut_style(s.fontSize,
                                               s.heightMultiplier,
                                               s.halfLeading,
                                               s.leading,
                                               s.strutEnabled,
                                               s.forceStrutHeight,
                                               &resolved);
    if (resolved.has_font_size) {
        ss.setFontSize(resolved.font_size);
    }
    if (resolved.has_height) {
        ss.setHeight(resolved.height);
        ss.setHeightOverride(resolved.height_override);
    }
    ss.setHalfLeading(resolved.half_leading);
    if (resolved.has_leading) {
        ss.setLeading(resolved.leading);
    }
    ss.setStrutEnabled(resolved.strut_enabled);
    ss.setForceStrutHeight(resolved.force_strut_height);
    return ss;
}

para::TextStyle toTextStyle(const SimpleTextStyle& s) {
    para::TextStyle ts;

    ts.setColor(ptrToSkColor(s.colorPtr));
    if (s.foregroundColorPtr) {
        SkPaint p1;
        p1.setColor4f(toSkColor4f(s.foregroundColorPtr));
        ts.setForegroundColor(p1);
    }
    if (s.backgroundColorPtr) {
        SkPaint p2;
        p2.setColor4f(toSkColor4f(s.backgroundColorPtr));
        ts.setBackgroundColor(p2);
    }

    WasmCanvasKitTextStyleFlags flags{};
    skia_rs_wasm_canvaskit_resolve_text_style_flags(s.fontSize,
                                                    s.letterSpacing,
                                                    s.wordSpacing,
                                                    s.heightMultiplier,
                                                    s.decorationThickness,
                                                    &flags);
    if (flags.has_font_size) {
        ts.setFontSize(s.fontSize);
    }
    if (flags.has_letter_spacing) {
        ts.setLetterSpacing(s.letterSpacing);
    }
    if (flags.has_word_spacing) {
        ts.setWordSpacing(s.wordSpacing);
    }
    if (flags.has_height) {
        ts.setHeight(s.heightMultiplier);
        ts.setHeightOverride(true);
    }
    ts.setHalfLeading(s.halfLeading);

    ts.setDecoration(para::TextDecoration(s.decoration));
    ts.setDecorationStyle(s.decorationStyle);
    if (flags.has_decoration_thickness) {
        ts.setDecorationThicknessMultiplier(s.decorationThickness);
    }
    if (s.decorationColorPtr) {
        ts.setDecorationColor(ptrToSkColor(s.decorationColorPtr));
    }

    if (s.localeLen > 0) {
        const char* localePtr = reinterpret_cast<const char*>(s.localePtr);
        ts.setLocale(SkString(localePtr, s.localeLen));
    }

    const char** fontFamilies = reinterpret_cast<const char**>(s.fontFamiliesPtr);
    if (fontFamilies != nullptr) {
        std::vector<SkString> ff;
        for (int i = 0; i < s.fontFamiliesLen; i++) {
            ff.emplace_back(fontFamilies[i]);
        }
        ts.setFontFamilies(ff);
    }

    ts.setTextBaseline(s.textBaseline);
    ts.setFontStyle(SkFontStyle(s.fontStyle.weight, s.fontStyle.width, s.fontStyle.slant));

    if (s.shadowLen > 0) {
        const SkColor4f* colors = reinterpret_cast<const SkColor4f*>(s.shadowColorsPtr);
        const SkPoint* offsets = reinterpret_cast<const SkPoint*>(s.shadowOffsetsPtr);
        const float* blurRadii = reinterpret_cast<const float*>(s.shadowBlurRadiiPtr);
        for (int i = 0; i < s.shadowLen; i++) {
            WasmCanvasKitColor4f c{colors[i].fR, colors[i].fG, colors[i].fB, colors[i].fA};
            para::TextShadow shadow(
                    skia_rs_wasm_canvaskit_color4f_to_sk_color(&c), offsets[i], blurRadii[i]);
            ts.addShadow(shadow);
        }
    }

    if (s.fontFeatureLen > 0) {
        const char** fontFeatureNames = reinterpret_cast<const char**>(s.fontFeatureNamesPtr);
        const int* fontFeatureValues = reinterpret_cast<const int*>(s.fontFeatureValuesPtr);
        for (int i = 0; i < s.fontFeatureLen; i++) {
            SkString name(fontFeatureNames[i], 4);
            ts.addFontFeature(name, fontFeatureValues[i]);
        }
    }

    if (s.fontVariationLen > 0) {
        const char** fontVariationAxes = reinterpret_cast<const char**>(s.fontVariationAxesPtr);
        const float* fontVariationValues = reinterpret_cast<const float*>(s.fontVariationValuesPtr);
        std::vector<SkFontArguments::VariationPosition::Coordinate> coordinates;
        for (int i = 0; i < s.fontVariationLen; i++) {
            const char* axisStr = fontVariationAxes[i];
            uint32_t tag = 0;
            if (!axisStr ||
                !skia_rs_wasm_canvaskit_pack_four_byte_tag(axisStr, std::strlen(axisStr), &tag)) {
                continue;
            }
            coordinates.push_back({tag, fontVariationValues[i]});
        }
        SkFontArguments::VariationPosition position = {
                coordinates.data(),
                static_cast<int>(coordinates.size()),
        };
        ts.setFontArguments(SkFontArguments().setVariationDesignPosition(position));
    }

    return ts;
}

struct SimpleParagraphStyle {
    bool disableHinting;
    WASMPointerU8 ellipsisPtr;
    size_t ellipsisLen;
    SkScalar heightMultiplier;
    size_t maxLines;
    bool replaceTabCharacters;
    para::TextAlign textAlign;
    para::TextDirection textDirection;
    para::TextHeightBehavior textHeightBehavior;
    SimpleTextStyle textStyle;
    SimpleStrutStyle strutStyle;
    bool applyRoundingHack;
    bool renderSoftHyphens;
    WASMPointerU8 softHyphenStringPtr;
    size_t softHyphenStringLen;
};

para::ParagraphStyle toParagraphStyle(const SimpleParagraphStyle& s) {
    para::ParagraphStyle ps;
    if (s.disableHinting) {
        ps.turnHintingOff();
    }

    WasmCanvasKitParagraphStyleFlags flags{};
    skia_rs_wasm_canvaskit_resolve_paragraph_style_flags(
            s.ellipsisLen, s.heightMultiplier, s.maxLines, s.softHyphenStringPtr != 0, &flags);

    if (flags.has_ellipsis) {
        const char* ellipsisPtr = reinterpret_cast<const char*>(s.ellipsisPtr);
        ps.setEllipsis(SkString(ellipsisPtr, s.ellipsisLen));
    }
    ps.setTextAlign(s.textAlign);
    ps.setTextDirection(s.textDirection);
    ps.setTextStyle(toTextStyle(s.textStyle));
    ps.setStrutStyle(toStrutStyle(s.strutStyle));
    if (flags.has_height) {
        ps.setHeight(s.heightMultiplier);
    }
    if (flags.has_max_lines) {
        ps.setMaxLines(s.maxLines);
    }
    ps.setApplyRoundingHack(s.applyRoundingHack);
    ps.setTextHeightBehavior(s.textHeightBehavior);
    ps.setReplaceTabCharacters(s.replaceTabCharacters);
    ps.setRenderSoftHyphens(s.renderSoftHyphens);
    if (flags.has_soft_hyphen_string) {
        const char* softHyphenPtr = reinterpret_cast<const char*>(s.softHyphenStringPtr);
        ps.setSoftHyphenString(SkString(softHyphenPtr, s.softHyphenStringLen));
    }
    return ps;
}

Float32Array TextBoxesToFloat32Array(const std::vector<para::TextBox>& boxes) {
    if (boxes.empty()) {
        return emscripten::val::null();
    }
    std::vector<WasmCanvasKitTextBoxIn> inputs(boxes.size());
    for (size_t i = 0; i < boxes.size(); ++i) {
        inputs[i] = {
                boxes[i].rect.fLeft,
                boxes[i].rect.fTop,
                boxes[i].rect.fRight,
                boxes[i].rect.fBottom,
                boxes[i].direction == para::TextDirection::kRtl,
        };
    }
    const size_t totalFloats = boxes.size() * 5;
    float* fPtr = new float[totalFloats];
    skia_rs_wasm_canvaskit_pack_text_boxes(inputs.data(), inputs.size(), fPtr, totalFloats);
    return Float32Array(typed_memory_view(totalFloats, fPtr));
}

Float32Array GetRectsForRange(para::Paragraph& self,
                              unsigned start,
                              unsigned end,
                              para::RectHeightStyle heightStyle,
                              para::RectWidthStyle widthStyle) {
    return TextBoxesToFloat32Array(self.getRectsForRange(start, end, heightStyle, widthStyle));
}

Float32Array GetRectsForPlaceholders(para::Paragraph& self) {
    return TextBoxesToFloat32Array(self.getRectsForPlaceholders());
}

JSObject JSObjectFromLineMetrics(const skia::textlayout::LineMetrics& metrics) {
    JSObject m = emscripten::val::object();
    m.set("startIndex", metrics.fStartIndex);
    m.set("endIndex", metrics.fEndIndex);
    m.set("endExcludingWhitespaces", metrics.fEndExcludingWhitespaces);
    m.set("endIncludingNewline", metrics.fEndIncludingNewline);
    m.set("isHardBreak", metrics.fHardBreak);
    m.set("ascent", metrics.fAscent);
    m.set("descent", metrics.fDescent);
    m.set("height", metrics.fHeight);
    m.set("width", metrics.fWidth);
    m.set("left", metrics.fLeft);
    m.set("baseline", metrics.fBaseline);
    m.set("lineNumber", metrics.fLineNumber);
    return m;
}

JSObject JSObjectFromGlyphInfo(const skia::textlayout::Paragraph::GlyphInfo& glyphInfo) {
    JSObject object = emscripten::val::object();
    JSObject range = emscripten::val::object();
    range.set("start", glyphInfo.fGraphemeClusterTextRange.start);
    range.set("end", glyphInfo.fGraphemeClusterTextRange.end);
    object.set("graphemeClusterTextRange", range);

    JSArray rect = emscripten::val::array();
    rect.call<void>("push", glyphInfo.fGraphemeLayoutBounds.left());
    rect.call<void>("push", glyphInfo.fGraphemeLayoutBounds.top());
    rect.call<void>("push", glyphInfo.fGraphemeLayoutBounds.right());
    rect.call<void>("push", glyphInfo.fGraphemeLayoutBounds.bottom());
    object.set("graphemeLayoutBounds", rect);

    object.set("dir",
               skia_rs_wasm_canvaskit_text_dir_to_js(glyphInfo.fDirection ==
                                                     skia::textlayout::TextDirection::kRtl));
    object.set("isEllipsis", glyphInfo.fIsEllipsis);
    return object;
}

JSArray GetLineMetrics(para::Paragraph& self) {
    std::vector<skia::textlayout::LineMetrics> metrics;
    self.getLineMetrics(metrics);
    JSArray result = emscripten::val::array();
    for (const auto& metric : metrics) {
        result.call<void>("push", JSObjectFromLineMetrics(metric));
    }
    return result;
}

JSObject GetLineMetricsAt(para::Paragraph& self, size_t lineNumber) {
    skia::textlayout::LineMetrics metrics;
    return self.getLineMetricsAt(lineNumber, &metrics) ? JSObjectFromLineMetrics(metrics)
                                                       : emscripten::val::null();
}

JSObject GetGlyphInfoAt(para::Paragraph& self, size_t index) {
    skia::textlayout::Paragraph::GlyphInfo glyphInfo;
    return self.getGlyphInfoAtUTF16Offset(index, &glyphInfo) ? JSObjectFromGlyphInfo(glyphInfo)
                                                             : emscripten::val::null();
}

JSObject GetClosestGlyphInfoAtCoordinate(para::Paragraph& self, SkScalar dx, SkScalar dy) {
    skia::textlayout::Paragraph::GlyphInfo glyphInfo;
    return self.getClosestUTF16GlyphInfoAt(dx, dy, &glyphInfo) ? JSObjectFromGlyphInfo(glyphInfo)
                                                              : emscripten::val::null();
}

JSArray GetShapedLines(para::Paragraph& self) {
    JSArray jlines = emscripten::val::array();
    JSObject jline = emscripten::val::null();
    JSArray jruns = emscripten::val::null();
    WasmCanvasKitShapedLineAcc* accum = skia_rs_wasm_canvaskit_shaped_line_acc_create();

    self.visit([&](int lineNumber, const para::Paragraph::VisitorInfo* info) {
        if (!info) {
            if (!jline) {
                return;
            }
            WasmCanvasKitShapedLineSummary summary{};
            if (skia_rs_wasm_canvaskit_shaped_line_acc_finish(accum, &summary)) {
                JSObject range = emscripten::val::object();
                range.set("first", summary.first_offset);
                range.set("last", summary.last_offset);
                jline.set("textRange", range);
                jline.set("top", summary.top);
                jline.set("bottom", summary.bottom);
                jline.set("baseline", summary.baseline);
            }
            return;
        }

        if (skia_rs_wasm_canvaskit_shaped_line_acc_begin_if_changed(accum, lineNumber)) {
            jruns = emscripten::val::array();
            jline = emscripten::val::object();
            jline.set("runs", jruns);
            jlines.call<void>("push", jline);
        }

        const int N = info->count;
        const int N1 = N + 1;

        JSObject jrun = emscripten::val::object();
        jrun.set("flags", info->flags);
        jrun.set("typeface", info->font.refTypeface());
        jrun.set("size", info->font.getSize());
        if (info->font.getScaleX()) {
            jrun.set("scaleX", info->font.getScaleX());
        }
        jrun.set("glyphs", MakeTypedArray(N, info->glyphs));
        jrun.set("offsets", MakeTypedArray(N1, info->utf8Starts));

        AutoSTMalloc<64, float> positions(static_cast<size_t>(N1) * 2);
        skia_rs_wasm_canvaskit_translate_run_positions(
                reinterpret_cast<const float*>(info->positions),
                static_cast<size_t>(N),
                info->origin.fX,
                info->origin.fY,
                info->advanceX,
                positions.get(),
                static_cast<size_t>(N1) * 2);
        jrun.set("positions", MakeTypedArray(N1 * 2, static_cast<const float*>(positions.get())));

        jruns.call<void>("push", jrun);

        SkFontMetrics fm;
        info->font.getMetrics(&fm);
        skia_rs_wasm_canvaskit_shaped_line_acc_record_run(
                accum, fm.fAscent, fm.fDescent, info->origin.fY, info->utf8Starts[0],
                info->utf8Starts[N]);
    });

    skia_rs_wasm_canvaskit_shaped_line_acc_destroy(accum);
    return jlines;
}

#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
std::vector<SkUnicode::Position> convertArrayU32(WASMPointerU32 array, size_t count) {
    std::vector<size_t> vec(count);
    const SkUnicode::Position* data = reinterpret_cast<const SkUnicode::Position*>(array);
    std::memcpy(vec.data(), data, count * sizeof(size_t));
    return vec;
}

std::vector<SkUnicode::LineBreakBefore> unpackClientLineBreaks(WASMPointerU32 clientLineBreaks,
                                                               size_t lineBreaksNum) {
    const size_t pairCount = lineBreaksNum / 2;
    std::vector<WasmCanvasKitClientLineBreak> entries(pairCount);
    const size_t n = skia_rs_wasm_canvaskit_unpack_client_line_breaks(
            reinterpret_cast<const size_t*>(clientLineBreaks),
            lineBreaksNum,
            entries.data(),
            entries.size());
    std::vector<SkUnicode::LineBreakBefore> out;
    out.reserve(n);
    for (size_t i = 0; i < n; ++i) {
        out.emplace_back(entries[i].position,
                         entries[i].is_hard ? SkUnicode::LineBreakType::kHardLineBreak
                                            : SkUnicode::LineBreakType::kSoftLineBreak);
    }
    return out;
}
#endif

JSArray UnresolvedCodepoints(para::Paragraph& self) {
    JSArray result = emscripten::val::array();
    for (auto cp : self.unresolvedCodepoints()) {
        result.call<void>("push", cp);
    }
    return result;
}

}  // namespace

EMSCRIPTEN_BINDINGS(Paragraph) {
    class_<para::Paragraph>("Paragraph")
            .function("didExceedMaxLines", &para::Paragraph::didExceedMaxLines)
            .function("getAlphabeticBaseline", &para::Paragraph::getAlphabeticBaseline)
            .function("getGlyphPositionAtCoordinate",
                      &para::Paragraph::getGlyphPositionAtCoordinate)
            .function("getHeight", &para::Paragraph::getHeight)
            .function("getIdeographicBaseline", &para::Paragraph::getIdeographicBaseline)
            .function("getLineMetrics", &GetLineMetrics)
            .function("getLineMetricsAt", &GetLineMetricsAt)
            .function("getLineNumberAt", &para::Paragraph::getLineNumberAt)
            .function("getLongestLine", &para::Paragraph::getLongestLine)
            .function("getMaxIntrinsicWidth", &para::Paragraph::getMaxIntrinsicWidth)
            .function("getMaxWidth", &para::Paragraph::getMaxWidth)
            .function("getMinIntrinsicWidth", &para::Paragraph::getMinIntrinsicWidth)
            .function("getNumberOfLines", &para::Paragraph::lineNumber)
            .function("_getClosestGlyphInfoAtCoordinate", &GetClosestGlyphInfoAtCoordinate)
            .function("_getGlyphInfoAt", &GetGlyphInfoAt)
            .function("_getRectsForPlaceholders", &GetRectsForPlaceholders)
            .function("_getRectsForRange", &GetRectsForRange)
            .function("getShapedLines", &GetShapedLines)
            .function("getWordBoundary", &para::Paragraph::getWordBoundary)
            .function("layout", &para::Paragraph::layout)
            .function("unresolvedCodepoints", &UnresolvedCodepoints);

    class_<para::ParagraphBuilderImpl>("ParagraphBuilder")
            .class_function(
                    "_Make",
                    optional_override([](SimpleParagraphStyle style, sk_sp<SkFontMgr> fontMgr)
                                              -> std::unique_ptr<para::ParagraphBuilderImpl> {
                        auto fc = sk_make_sp<para::FontCollection>();
                        fc->setDefaultFontManager(fontMgr);
                        fc->enableFontFallback();
                        auto ps = toParagraphStyle(style);
                        auto pb = para::ParagraphBuilderImpl::make(ps, fc, get_unicode());
                        return std::unique_ptr<para::ParagraphBuilderImpl>(
                                static_cast<para::ParagraphBuilderImpl*>(pb.release()));
                    }),
                    allow_raw_pointers())
            .class_function(
                    "_MakeFromFontProvider",
                    optional_override([](SimpleParagraphStyle style,
                                         sk_sp<para::TypefaceFontProvider> fontProvider)
                                              -> std::unique_ptr<para::ParagraphBuilderImpl> {
                        auto fc = sk_make_sp<para::FontCollection>();
                        fc->setDefaultFontManager(fontProvider);
                        fc->enableFontFallback();
                        auto ps = toParagraphStyle(style);
                        auto pb = para::ParagraphBuilderImpl::make(ps, fc, get_unicode());
                        return std::unique_ptr<para::ParagraphBuilderImpl>(
                                static_cast<para::ParagraphBuilderImpl*>(pb.release()));
                    }),
                    allow_raw_pointers())
            .class_function(
                    "_MakeFromFontCollection",
                    optional_override([](SimpleParagraphStyle style,
                                         sk_sp<para::FontCollection> fontCollection)
                                              -> std::unique_ptr<para::ParagraphBuilderImpl> {
                        auto ps = toParagraphStyle(style);
                        auto pb =
                                para::ParagraphBuilderImpl::make(ps, fontCollection, get_unicode());
                        return std::unique_ptr<para::ParagraphBuilderImpl>(
                                static_cast<para::ParagraphBuilderImpl*>(pb.release()));
                    }),
                    allow_raw_pointers())
            .class_function(
                    "_ShapeText",
                    optional_override([](JSString jtext, JSArray jruns, float width) -> JSArray {
                        std::string textStorage = jtext.as<std::string>();
                        const char* text = textStorage.data();
                        size_t textCount = textStorage.size();

                        const size_t runCount = jruns["length"].as<size_t>();
                        std::vector<size_t> runLengths(runCount);
                        for (size_t i = 0; i < runCount; ++i) {
                            runLengths[i] = jruns[i]["length"].as<size_t>();
                        }
                        const int32_t runStatus = skia_rs_wasm_canvaskit_validate_shape_text_runs(
                                textCount, runLengths.data(), runLengths.size());
                        if (runStatus == 1) {
                            return emscripten::val("block runs exceed text length!");
                        }
                        if (runStatus == 2) {
                            return emscripten::val("Didn't have enough block runs to cover text");
                        }

                        auto fc = sk_make_sp<para::FontCollection>();
                        fc->setDefaultFontManager(SkFontMgr::RefEmpty());
                        fc->enableFontFallback();

                        para::ParagraphStyle pstyle;
                        {
                            para::TextStyle style;
                            style.setFontFamilies({SkString("sans-serif")});
                            style.setFontSize(32);
                            pstyle.setTextStyle(style);
                        }

                        auto pb = para::ParagraphBuilder::make(pstyle, fc, get_unicode());
                        for (size_t i = 0; i < runCount; ++i) {
                            emscripten::val r = jruns[i];
                            para::TextStyle style;
                            style.setTypeface(r["typeface"].as<sk_sp<SkTypeface>>());
                            style.setFontSize(r["size"].as<float>());
                            const size_t subTextCount = runLengths[i];
                            pb->pushStyle(style);
                            pb->addText(text, subTextCount);
                            pb->pop();
                            text += subTextCount;
                        }

                        auto pa = pb->Build();
                        pa->layout(width);
                        {
                            SkPictureRecorder rec;
                            pa->paint(rec.beginRecording({0, 0, 9999, 9999}), 0, 0);
                        }
                        return GetShapedLines(*pa);
                    }),
                    allow_raw_pointers())
            .class_function("RequiresClientICU", &para::ParagraphBuilderImpl::RequiresClientICU)
            .function("addText",
                      optional_override([](para::ParagraphBuilderImpl& self, std::string text) {
                          return self.addText(text.c_str(), text.length());
                      }))
            .function("build", &para::ParagraphBuilderImpl::Build, allow_raw_pointers())
            .function("build",
                      optional_override([](para::ParagraphBuilderImpl& self) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          auto [words, graphemeBreaks, lineBreaks] = self.getClientICUData();
                          auto text = self.getText();
                          sk_sp<SkUnicode> clientICU =
                                  SkUnicodes::Client::Make(text, words, graphemeBreaks, lineBreaks);
                          self.SetUnicode(clientICU);
#endif
                          return self.Build();
                      }),
                      allow_raw_pointers())
            .function("pop", &para::ParagraphBuilderImpl::pop)
            .function("reset", &para::ParagraphBuilderImpl::Reset, allow_raw_pointers())
            .function("_pushStyle",
                      optional_override(
                              [](para::ParagraphBuilderImpl& self, SimpleTextStyle textStyle) {
                                  self.pushStyle(toTextStyle(textStyle));
                              }))
            .function("_pushPaintStyle",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           SimpleTextStyle textStyle,
                                           SkPaint foreground,
                                           SkPaint background) {
                          auto ts = toTextStyle(textStyle);
                          ts.setForegroundColor(foreground);
                          ts.setBackgroundColor(background);
                          self.pushStyle(ts);
                      }))
            .function("_addPlaceholder",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           SkScalar width,
                                           SkScalar height,
                                           para::PlaceholderAlignment alignment,
                                           para::TextBaseline baseline,
                                           SkScalar offset) {
                          para::PlaceholderStyle ps(width, height, alignment, baseline, offset);
                          self.addPlaceholder(ps);
                      }))
            .function("getText",
                      optional_override([](para::ParagraphBuilderImpl& self) -> JSString {
                          auto text = self.getText();
                          return emscripten::val(std::string(text.data(), text.size()).c_str());
                      }))
            .function("_setWordsUtf8",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           WASMPointerU32 clientWords,
                                           size_t wordsNum) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          self.setWordsUtf8(convertArrayU32(clientWords, wordsNum));
#endif
                      }))
            .function("_setWordsUtf16",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           WASMPointerU32 clientWords,
                                           size_t wordsNum) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          self.setWordsUtf16(convertArrayU32(clientWords, wordsNum));
#endif
                      }))
            .function("_setGraphemeBreaksUtf8",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           WASMPointerU32 clientGraphemes,
                                           size_t graphemesNum) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          self.setGraphemeBreaksUtf8(
                                  convertArrayU32(clientGraphemes, graphemesNum));
#endif
                      }))
            .function("_setGraphemeBreaksUtf16",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           WASMPointerU32 clientGraphemes,
                                           size_t graphemesNum) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          self.setGraphemeBreaksUtf16(
                                  convertArrayU32(clientGraphemes, graphemesNum));
#endif
                      }))
            .function("_setLineBreaksUtf8",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           WASMPointerU32 clientLineBreaks,
                                           size_t lineBreaksNum) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          self.setLineBreaksUtf8(
                                  unpackClientLineBreaks(clientLineBreaks, lineBreaksNum));
#endif
                      }))
            .function("_setLineBreaksUtf16",
                      optional_override([](para::ParagraphBuilderImpl& self,
                                           WASMPointerU32 clientLineBreaks,
                                           size_t lineBreaksNum) {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
                          self.setLineBreaksUtf16(
                                  unpackClientLineBreaks(clientLineBreaks, lineBreaksNum));
#endif
                      }));

    class_<para::TypefaceFontProvider, base<SkFontMgr>>("TypefaceFontProvider")
            .smart_ptr<sk_sp<para::TypefaceFontProvider>>("sk_sp<TypefaceFontProvider>")
            .class_function("Make",
                            optional_override([]() -> sk_sp<para::TypefaceFontProvider> {
                                return sk_make_sp<para::TypefaceFontProvider>();
                            }))
            .function("_registerFont",
                      optional_override([](para::TypefaceFontProvider& self,
                                           sk_sp<SkTypeface> typeface,
                                           WASMPointerU8 familyPtr) {
                          const char* fPtr = reinterpret_cast<const char*>(familyPtr);
                          self.registerTypeface(typeface, SkString(fPtr));
                      }),
                      allow_raw_pointers());

    class_<para::FontCollection>("FontCollection")
            .smart_ptr<sk_sp<para::FontCollection>>("sk_sp<FontCollection>")
            .class_function("Make",
                            optional_override([]() -> sk_sp<para::FontCollection> {
                                return sk_make_sp<para::FontCollection>();
                            }))
            .function("setDefaultFontManager",
                      optional_override([](para::FontCollection& self,
                                           const sk_sp<para::TypefaceFontProvider>& fontManager) {
                          self.setDefaultFontManager(fontManager);
                      }),
                      allow_raw_pointers())
            .function("enableFontFallback", &para::FontCollection::enableFontFallback);

    value_object<para::PositionWithAffinity>("PositionWithAffinity")
            .field("pos", &para::PositionWithAffinity::position)
            .field("affinity", &para::PositionWithAffinity::affinity);

    value_object<SimpleFontStyle>("FontStyle")
            .field("slant", &SimpleFontStyle::slant)
            .field("weight", &SimpleFontStyle::weight)
            .field("width", &SimpleFontStyle::width);

    value_object<SimpleParagraphStyle>("ParagraphStyle")
            .field("disableHinting", &SimpleParagraphStyle::disableHinting)
            .field("_ellipsisPtr", &SimpleParagraphStyle::ellipsisPtr)
            .field("_ellipsisLen", &SimpleParagraphStyle::ellipsisLen)
            .field("heightMultiplier", &SimpleParagraphStyle::heightMultiplier)
            .field("maxLines", &SimpleParagraphStyle::maxLines)
            .field("replaceTabCharacters", &SimpleParagraphStyle::replaceTabCharacters)
            .field("textAlign", &SimpleParagraphStyle::textAlign)
            .field("textDirection", &SimpleParagraphStyle::textDirection)
            .field("textHeightBehavior", &SimpleParagraphStyle::textHeightBehavior)
            .field("textStyle", &SimpleParagraphStyle::textStyle)
            .field("strutStyle", &SimpleParagraphStyle::strutStyle)
            .field("applyRoundingHack", &SimpleParagraphStyle::applyRoundingHack)
            .field("renderSoftHyphens", &SimpleParagraphStyle::renderSoftHyphens)
            .field("_softHyphenStringPtr", &SimpleParagraphStyle::softHyphenStringPtr)
            .field("_softHyphenStringLen", &SimpleParagraphStyle::softHyphenStringLen);

    value_object<SimpleStrutStyle>("StrutStyle")
            .field("_fontFamiliesPtr", &SimpleStrutStyle::fontFamiliesPtr)
            .field("_fontFamiliesLen", &SimpleStrutStyle::fontFamiliesLen)
            .field("strutEnabled", &SimpleStrutStyle::strutEnabled)
            .field("fontSize", &SimpleStrutStyle::fontSize)
            .field("fontStyle", &SimpleStrutStyle::fontStyle)
            .field("heightMultiplier", &SimpleStrutStyle::heightMultiplier)
            .field("halfLeading", &SimpleStrutStyle::halfLeading)
            .field("leading", &SimpleStrutStyle::leading)
            .field("forceStrutHeight", &SimpleStrutStyle::forceStrutHeight);

    value_object<SimpleTextStyle>("TextStyle")
            .field("_colorPtr", &SimpleTextStyle::colorPtr)
            .field("_foregroundColorPtr", &SimpleTextStyle::foregroundColorPtr)
            .field("_backgroundColorPtr", &SimpleTextStyle::backgroundColorPtr)
            .field("decoration", &SimpleTextStyle::decoration)
            .field("decorationThickness", &SimpleTextStyle::decorationThickness)
            .field("_decorationColorPtr", &SimpleTextStyle::decorationColorPtr)
            .field("decorationStyle", &SimpleTextStyle::decorationStyle)
            .field("_fontFamiliesPtr", &SimpleTextStyle::fontFamiliesPtr)
            .field("_fontFamiliesLen", &SimpleTextStyle::fontFamiliesLen)
            .field("fontSize", &SimpleTextStyle::fontSize)
            .field("letterSpacing", &SimpleTextStyle::letterSpacing)
            .field("wordSpacing", &SimpleTextStyle::wordSpacing)
            .field("heightMultiplier", &SimpleTextStyle::heightMultiplier)
            .field("halfLeading", &SimpleTextStyle::halfLeading)
            .field("_localePtr", &SimpleTextStyle::localePtr)
            .field("_localeLen", &SimpleTextStyle::localeLen)
            .field("fontStyle", &SimpleTextStyle::fontStyle)
            .field("_shadowLen", &SimpleTextStyle::shadowLen)
            .field("_shadowColorsPtr", &SimpleTextStyle::shadowColorsPtr)
            .field("_shadowOffsetsPtr", &SimpleTextStyle::shadowOffsetsPtr)
            .field("_shadowBlurRadiiPtr", &SimpleTextStyle::shadowBlurRadiiPtr)
            .field("_fontFeatureLen", &SimpleTextStyle::fontFeatureLen)
            .field("_fontFeatureNamesPtr", &SimpleTextStyle::fontFeatureNamesPtr)
            .field("_fontFeatureValuesPtr", &SimpleTextStyle::fontFeatureValuesPtr)
            .field("_fontVariationLen", &SimpleTextStyle::fontVariationLen)
            .field("_fontVariationAxesPtr", &SimpleTextStyle::fontVariationAxesPtr)
            .field("_fontVariationValuesPtr", &SimpleTextStyle::fontVariationValuesPtr);

    value_object<para::SkRange<size_t>>("URange")
            .field("start", &para::SkRange<size_t>::start)
            .field("end", &para::SkRange<size_t>::end);

    constant("NoDecoration", int(para::TextDecoration::kNoDecoration));
    constant("UnderlineDecoration", int(para::TextDecoration::kUnderline));
    constant("OverlineDecoration", int(para::TextDecoration::kOverline));
    constant("LineThroughDecoration", int(para::TextDecoration::kLineThrough));
}

// Enum bindings (`paragraph_bindings_gen.cpp`)
EMSCRIPTEN_BINDINGS(ParagraphGen) {
    enum_<para::Affinity>("Affinity")
            .value("Upstream", para::Affinity::kUpstream)
            .value("Downstream", para::Affinity::kDownstream);

    enum_<para::TextDecorationStyle>("DecorationStyle")
            .value("Solid", para::TextDecorationStyle::kSolid)
            .value("Double", para::TextDecorationStyle::kDouble)
            .value("Dotted", para::TextDecorationStyle::kDotted)
            .value("Dashed", para::TextDecorationStyle::kDashed)
            .value("Wavy", para::TextDecorationStyle::kWavy);

    enum_<SkFontStyle::Slant>("FontSlant")
            .value("Upright", SkFontStyle::Slant::kUpright_Slant)
            .value("Italic", SkFontStyle::Slant::kItalic_Slant)
            .value("Oblique", SkFontStyle::Slant::kOblique_Slant);

    enum_<SkFontStyle::Weight>("FontWeight")
            .value("Invisible", SkFontStyle::Weight::kInvisible_Weight)
            .value("Thin", SkFontStyle::Weight::kThin_Weight)
            .value("ExtraLight", SkFontStyle::Weight::kExtraLight_Weight)
            .value("Light", SkFontStyle::Weight::kLight_Weight)
            .value("Normal", SkFontStyle::Weight::kNormal_Weight)
            .value("Medium", SkFontStyle::Weight::kMedium_Weight)
            .value("SemiBold", SkFontStyle::Weight::kSemiBold_Weight)
            .value("Bold", SkFontStyle::Weight::kBold_Weight)
            .value("ExtraBold", SkFontStyle::Weight::kExtraBold_Weight)
            .value("Black", SkFontStyle::Weight::kBlack_Weight)
            .value("ExtraBlack", SkFontStyle::Weight::kExtraBlack_Weight);

    enum_<SkFontStyle::Width>("FontWidth")
            .value("UltraCondensed", SkFontStyle::Width::kUltraCondensed_Width)
            .value("ExtraCondensed", SkFontStyle::Width::kExtraCondensed_Width)
            .value("Condensed", SkFontStyle::Width::kCondensed_Width)
            .value("SemiCondensed", SkFontStyle::Width::kSemiCondensed_Width)
            .value("Normal", SkFontStyle::Width::kNormal_Width)
            .value("SemiExpanded", SkFontStyle::Width::kSemiExpanded_Width)
            .value("Expanded", SkFontStyle::Width::kExpanded_Width)
            .value("ExtraExpanded", SkFontStyle::Width::kExtraExpanded_Width)
            .value("UltraExpanded", SkFontStyle::Width::kUltraExpanded_Width);

    enum_<para::PlaceholderAlignment>("PlaceholderAlignment")
            .value("Baseline", para::PlaceholderAlignment::kBaseline)
            .value("AboveBaseline", para::PlaceholderAlignment::kAboveBaseline)
            .value("BelowBaseline", para::PlaceholderAlignment::kBelowBaseline)
            .value("Top", para::PlaceholderAlignment::kTop)
            .value("Bottom", para::PlaceholderAlignment::kBottom)
            .value("Middle", para::PlaceholderAlignment::kMiddle);

    enum_<para::RectHeightStyle>("RectHeightStyle")
            .value("Tight", para::RectHeightStyle::kTight)
            .value("Max", para::RectHeightStyle::kMax)
            .value("IncludeLineSpacingMiddle", para::RectHeightStyle::kIncludeLineSpacingMiddle)
            .value("IncludeLineSpacingTop", para::RectHeightStyle::kIncludeLineSpacingTop)
            .value("IncludeLineSpacingBottom", para::RectHeightStyle::kIncludeLineSpacingBottom)
            .value("Strut", para::RectHeightStyle::kStrut);

    enum_<para::RectWidthStyle>("RectWidthStyle")
            .value("Tight", para::RectWidthStyle::kTight)
            .value("Max", para::RectWidthStyle::kMax);

    enum_<para::TextAlign>("TextAlign")
            .value("Left", para::TextAlign::kLeft)
            .value("Right", para::TextAlign::kRight)
            .value("Center", para::TextAlign::kCenter)
            .value("Justify", para::TextAlign::kJustify)
            .value("Start", para::TextAlign::kStart)
            .value("End", para::TextAlign::kEnd);

    enum_<para::TextBaseline>("TextBaseline")
            .value("Alphabetic", para::TextBaseline::kAlphabetic)
            .value("Ideographic", para::TextBaseline::kIdeographic);

    enum_<para::TextDirection>("TextDirection")
            .value("LTR", para::TextDirection::kLtr)
            .value("RTL", para::TextDirection::kRtl);

    enum_<para::TextHeightBehavior>("TextHeightBehavior")
            .value("All", para::TextHeightBehavior::kAll)
            .value("DisableFirstAscent", para::TextHeightBehavior::kDisableFirstAscent)
            .value("DisableLastDescent", para::TextHeightBehavior::kDisableLastDescent)
            .value("DisableAll", para::TextHeightBehavior::kDisableAll);

    enum_<SkUnicode::LineBreakType>("LineBreakType")
            .value("SoftLineBreak", SkUnicode::LineBreakType::kSoftLineBreak)
            .value("HardLineBreak", SkUnicode::LineBreakType::kHardLineBreak);
}
