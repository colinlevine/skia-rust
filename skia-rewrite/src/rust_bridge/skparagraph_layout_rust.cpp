/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `modules/skparagraph/src/` layout files delegating all
// layout, wrapping, justification, ellipsis, hit-testing, rect queries,
// decorations, builder, and painter logic to Rust (`skia-rs-paragraph-layout`)
// via a persistent Rust-owned `SkiaRsParagraphState` handle on `ParagraphImpl`.

#include "include/core/SkBlurTypes.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTextBlob.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/effects/SkDiscretePathEffect.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/skparagraph/include/DartTypes.h"
#include "modules/skparagraph/include/FontCollection.h"
#include "modules/skparagraph/include/Metrics.h"
#include "modules/skparagraph/include/Paragraph.h"
#include "modules/skparagraph/include/ParagraphBuilder.h"
#include "modules/skparagraph/include/ParagraphPainter.h"
#include "modules/skparagraph/include/ParagraphStyle.h"
#include "modules/skparagraph/include/TextShadow.h"
#include "modules/skparagraph/include/TextStyle.h"
#include "modules/skparagraph/src/Decorations.h"
#include "modules/skparagraph/src/OneLineShaper.h"
#include "modules/skparagraph/src/ParagraphBuilderImpl.h"
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "modules/skparagraph/src/ParagraphPainterImpl.h"
#include "modules/skparagraph/src/Run.h"
#include "modules/skparagraph/src/TextLine.h"
#include "modules/skparagraph/src/TextWrapper.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#include "modules/skshaper/include/SkShaper_skunicode.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/core/SkTextBlobPriv.h"
#include "src/core/SkUTF.h"
#include "src/rust_bridge/gen/skia_rs_paragraph_layout.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <new>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

using namespace skia_private;

static_assert(sizeof(SkPoint) == sizeof(SkiaRsParaLayoutPoint), "SkPoint layout mismatch");
static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t), "CodeUnitFlags mismatch");

namespace skia::textlayout {

namespace {

inline SkiaRsParaLayoutRange to_ffi_range(const SkRange<size_t>& r) { return {r.start, r.end}; }
inline SkRange<size_t> from_ffi_range(SkiaRsParaLayoutRange r) { return {r.start, r.end}; }
inline SkiaRsParaLayoutPoint to_ffi_point(const SkPoint& p) { return {p.fX, p.fY}; }
inline SkPoint from_ffi_point(SkiaRsParaLayoutPoint p) { return SkPoint::Make(p.x, p.y); }
inline SkiaRsParaLayoutRect to_ffi_rect(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkRect from_ffi_rect(SkiaRsParaLayoutRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }

inline SkiaRsParaLayoutDecorMetrics to_ffi_decor_metrics(const SkFontMetrics& m) {
    return {m.fFlags, m.fXHeight, m.fUnderlineThickness, m.fUnderlinePosition,
            m.fStrikeoutThickness, m.fStrikeoutPosition};
}

inline ParagraphPainter::DecorationStyle make_decor_style(const SkiaRsParaLayoutDecorPaint& p) {
    std::optional<ParagraphPainter::DashPathEffect> dash;
    if (p.has_dash) dash.emplace(p.dash_on, p.dash_off);
    return ParagraphPainter::DecorationStyle(p.color, p.stroke_width, dash);
}

inline SkiaRsParaLayoutLineMetrics to_ffi_line_metrics(const InternalLineMetrics& m) {
    return {m.ascent(), m.descent(), m.leading(), m.rawAscent(), m.rawDescent(), m.leading(),
            m.getForceStrut()};
}

inline InternalLineMetrics from_ffi_line_metrics(const SkiaRsParaLayoutLineMetrics& m) {
    InternalLineMetrics res(m.ascent, m.descent, m.leading, m.raw_ascent, m.raw_descent, m.raw_leading);
    res.setForceStrut(m.force_strut);
    return res;
}

float measure_utf8_cb(void* ctx, size_t run_index, size_t start, size_t len) {
    auto* owner = static_cast<ParagraphImpl*>(ctx);
    return owner->run(run_index).font().measureText(
            owner->text().data() + start, len, SkTextEncoding::kUTF8);
}

bool is_single_bidi_run(SkUnicode* unicode, const SkString& text, SkUnicode::TextDirection dir) {
    std::vector<SkUnicode::BidiRegion> regions;
    return unicode->getBidiRegions(text.c_str(), SkToInt(text.size()), dir, &regions) &&
           regions.size() <= 1;
}

SkScalar soft_hyphen_width_for_cluster(ParagraphImpl* owner,
                                       const SkString* softHyphen,
                                       const Cluster* cluster) {
    if (!softHyphen || !cluster->isSoftHyphen() || cluster->textRange().end >= owner->text().size()) {
        return 0;
    }
    const SkFont& font = cluster->run(owner).font();
    AutoSTArray<8, SkGlyphID> glyphs(softHyphen->size());
    size_t glyphCount = font.textToGlyphs(softHyphen->c_str(), softHyphen->size(),
                                          SkTextEncoding::kUTF8, glyphs);
    bool resolved = glyphCount > 0;
    for (size_t i = 0; i < glyphCount; ++i) {
        if (glyphs[i] == 0) {
            resolved = false;
            break;
        }
    }
    if (resolved) {
        return font.measureText(softHyphen->c_str(), softHyphen->size(), SkTextEncoding::kUTF8);
    }
    auto hyphenRun = TextLine::ShapeString(
            owner, owner->findAllBlocks(cluster->textRange()), *softHyphen, cluster);
    return hyphenRun ? hyphenRun->advance().fX : 0;
}

}  // namespace

#define SKIA_RS_LM(m) \
    SkiaRsParaLayoutLineMetrics{(m).fAscent, (m).fDescent, (m).fLeading, \
                                (m).fRawAscent, (m).fRawDescent, (m).fRawLeading, (m).fForceStrut}

#define SKIA_RS_MAKE_RUN_SYNC(r)                                                                \
    ([&]() -> SkiaRsParaRunSync {                                                               \
        const PlaceholderStyle* _ps = (r).placeholderStyle();                                   \
        return SkiaRsParaRunSync{                                                               \
                (r).fIndex,                                                                     \
                to_ffi_range((r).fTextRange),                                                   \
                to_ffi_range((r).fClusterRange),                                                \
                (r).fUtf8Range.begin(),                                                         \
                (r).fUtf8Range.end(),                                                           \
                (r).fClusterStart,                                                              \
                (r).size(),                                                                     \
                to_ffi_point((r).advance()),                                                    \
                to_ffi_point((r).fOffset),                                                      \
                (r).fFontMetrics.fAscent,                                                       \
                (r).fFontMetrics.fDescent,                                                      \
                (r).fFontMetrics.fLeading,                                                      \
                (r).fCorrectAscent,                                                             \
                (r).fCorrectDescent,                                                            \
                (r).fCorrectLeading,                                                            \
                (r).fHeightMultiplier,                                                          \
                (r).fFont.getSize(),                                                            \
                (r).fUseHalfLeading,                                                            \
                (r).fBaselineShift,                                                             \
                (r).fBidiLevel,                                                                 \
                (r).fEllipsis,                                                                  \
                (r).isPlaceholder(),                                                            \
                (r).isCursiveScript(),                                                          \
                _ps ? static_cast<uint8_t>(_ps->fAlignment) : static_cast<uint8_t>(0),          \
                _ps ? static_cast<uint8_t>(_ps->fBaseline) : static_cast<uint8_t>(0),           \
                _ps ? _ps->fHeight : 0.0f,                                                      \
                _ps ? _ps->fBaselineOffset : 0.0f,                                              \
                reinterpret_cast<const SkiaRsParaLayoutPoint*>((r).fGlyphData->positions()),    \
                (r).size() + 1,                                                                 \
                reinterpret_cast<const SkiaRsParaLayoutPoint*>((r).fJustificationShifts.data()),\
                static_cast<size_t>((r).fJustificationShifts.size()),                           \
                (r).fGlyphData->clusterIndexes(),                                               \
                (r).size() + 1,                                                                 \
        };                                                                                      \
    }())

// ============================================================================
// 1. ParagraphPainterImpl
// ============================================================================

ParagraphPainter::DashPathEffect::DashPathEffect(SkScalar onLength, SkScalar offLength)
        : fOnLength(onLength), fOffLength(offLength) {}

ParagraphPainter::DecorationStyle::DecorationStyle()
        : ParagraphPainter::DecorationStyle(SK_ColorTRANSPARENT, 0, std::nullopt) {}

ParagraphPainter::DecorationStyle::DecorationStyle(SkColor color,
                                                   SkScalar strokeWidth,
                                                   std::optional<DashPathEffect> dashPathEffect)
        : fColor(color), fStrokeWidth(strokeWidth), fDashPathEffect(dashPathEffect) {
    auto p = skia_rs_para_layout_painter_decor_params(
            color, strokeWidth, dashPathEffect.has_value(),
            dashPathEffect ? dashPathEffect->fOnLength : 0.0f,
            dashPathEffect ? dashPathEffect->fOffLength : 0.0f);
    fPaint.setStyle(p.is_stroke ? SkPaint::kStroke_Style : SkPaint::kFill_Style);
    fPaint.setAntiAlias(p.anti_alias);
    fPaint.setColor(p.color);
    fPaint.setStrokeWidth(p.stroke_width);
    if (p.has_dash) {
        const std::array<SkScalar, 4> intervals = {
                p.dash_intervals[0], p.dash_intervals[1], p.dash_intervals[2], p.dash_intervals[3]};
        fPaint.setPathEffect(SkPathEffect::MakeCompose(
                SkDashPathEffect::Make(intervals, 0.0f), SkDiscretePathEffect::Make(0, 0)));
    }
}

CanvasParagraphPainter::CanvasParagraphPainter(SkCanvas* canvas) : fCanvas(canvas) {}
void CanvasParagraphPainter::drawTextBlob(const sk_sp<SkTextBlob>& blob, SkScalar x, SkScalar y,
                                          const SkPaintOrID& paint) {
    SkASSERT(std::holds_alternative<SkPaint>(paint));
    fCanvas->drawTextBlob(blob, x, y, std::get<SkPaint>(paint));
}
void CanvasParagraphPainter::drawTextShadow(const sk_sp<SkTextBlob>& blob, SkScalar x, SkScalar y,
                                            SkColor color, SkScalar blurSigma) {
    SkPaint paint;
    paint.setColor(color);
    if (skia_rs_para_layout_painter_shadow_needs_blur(blurSigma)) {
        paint.setMaskFilter(SkMaskFilter::MakeBlur(kNormal_SkBlurStyle, blurSigma, false));
    }
    fCanvas->drawTextBlob(blob, x, y, paint);
}
void CanvasParagraphPainter::drawRect(const SkRect& rect, const SkPaintOrID& paint) {
    SkASSERT(std::holds_alternative<SkPaint>(paint));
    fCanvas->drawRect(rect, std::get<SkPaint>(paint));
}
void CanvasParagraphPainter::drawFilledRect(const SkRect& rect, const DecorationStyle& decorStyle) {
    SkPaint p(decorStyle.skPaint());
    p.setStroke(false);
    fCanvas->drawRect(rect, p);
}
void CanvasParagraphPainter::drawPath(const SkPath& path, const DecorationStyle& ds) {
    fCanvas->drawPath(path, ds.skPaint());
}
void CanvasParagraphPainter::drawLine(SkScalar x0, SkScalar y0, SkScalar x1, SkScalar y1,
                                      const DecorationStyle& ds) {
    fCanvas->drawLine(x0, y0, x1, y1, ds.skPaint());
}
void CanvasParagraphPainter::clipRect(const SkRect& rect) { fCanvas->clipRect(rect); }
void CanvasParagraphPainter::translate(SkScalar dx, SkScalar dy) { fCanvas->translate(dx, dy); }
void CanvasParagraphPainter::save() { fCanvas->save(); }
void CanvasParagraphPainter::restore() { fCanvas->restore(); }

// ============================================================================
// 2. Decorations
// ============================================================================

void Decorations::paint(ParagraphPainter* painter,
                        const TextStyle& textStyle,
                        const TextLine::ClipContext& context,
                        SkScalar baseline) {
    if (textStyle.getDecorationType() == TextDecoration::kNoDecoration) return;
    TextStyle tempStyle = textStyle;
    tempStyle.setTypeface(context.run->font().refTypeface());
    tempStyle.getFontMetrics(&fFontMetrics);

    auto plan = skia_rs_para_layout_decor_plan(
            static_cast<uint32_t>(textStyle.getDecorationType()),
            static_cast<uint32_t>(textStyle.getDecorationMode()),
            static_cast<uint32_t>(textStyle.getDecorationStyle()),
            textStyle.getDecorationColor(),
            textStyle.getColor(),
            textStyle.getDecorationThicknessMultiplier(),
            textStyle.getFontSize(),
            to_ffi_decor_metrics(fFontMetrics),
            context.run->correctAscent(),
            context.run->ascent(),
            context.run->baselineShift(),
            to_ffi_rect(context.clip),
            context.fTextShift);
    fThickness = plan.thickness;
    fPosition = plan.last_position;

    for (size_t i = 0; i < plan.ops_len; ++i) {
        const auto& op = plan.ops_ptr[i];
        fDecorStyle = make_decor_style(op.paint);
        if (op.kind == 0) {
            calculateWaves(textStyle, context.clip);
            fPath = fPath.makeOffset(op.x, op.y);
            painter->drawPath(fPath, fDecorStyle);
        } else if (op.kind == 1) {
            painter->drawFilledRect(from_ffi_rect(op.rect1), fDecorStyle);
        } else if (op.kind == 2) {
            painter->drawLine(op.x, op.y, op.x1_or_width, op.y, fDecorStyle);
        } else if (op.kind == 3) {
            painter->translate(op.text_shift, 0);
            calculateGaps(context, from_ffi_rect(op.rect1), baseline, op.halo);
            painter->drawPath(fPath, fDecorStyle);
            if (op.has_rect2) {
                calculateGaps(context, from_ffi_rect(op.rect2), baseline, op.halo);
                painter->drawPath(fPath, fDecorStyle);
            }
        }
    }
    skia_rs_para_layout_free_decor_plan(plan);
}

void Decorations::calculateGaps(const TextLine::ClipContext& context,
                                const SkRect& rect,
                                SkScalar baseline,
                                SkScalar halo) {
    SkTextBlobBuilder builder;
    context.run->copyTo(builder, SkToU32(context.pos), context.size);
    sk_sp<SkTextBlob> blob = builder.make();
    if (!blob) return;

    SkScalar bounds[2];
    skia_rs_para_layout_decor_gap_bounds(to_ffi_rect(rect), baseline, bounds);
    const SkPaint& decorPaint = fDecorStyle.skPaint();
    int count = blob->getIntercepts(bounds, nullptr, &decorPaint);
    AutoSTArray<16, SkScalar> intersections(count);
    blob->getIntercepts(bounds, intersections.data(), &decorPaint);

    auto gaps = skia_rs_para_layout_decor_gaps(
            to_ffi_rect(rect), halo, intersections.data(), static_cast<size_t>(count));
    SkPathBuilder path;
    path.moveTo(gaps.initial_move_x, gaps.y);
    for (size_t i = 0; i < gaps.segs_len; ++i) {
        const auto& seg = gaps.segs_ptr[i];
        if (i > 0) path.moveTo(seg.x0, seg.y);
        path.lineTo(seg.x1, seg.y);
    }
    if (gaps.has_trailing_move) path.moveTo(gaps.trailing_move_x, gaps.y);
    fPath = path.detach();
    skia_rs_para_layout_free_gap_result(gaps);
}

void Decorations::calculateWaves(const TextStyle&, SkRect clip) {
    auto waves = skia_rs_para_layout_decor_waves(clip.width(), fThickness);
    SkPathBuilder builder;
    builder.moveTo(0, 0);
    for (size_t i = 0; i < waves.len; ++i) {
        builder.rQuadTo(waves.ptr[i].dx1, waves.ptr[i].dy1, waves.ptr[i].dx2, waves.ptr[i].dy2);
    }
    fPath = builder.detach();
    skia_rs_para_layout_free_wave_buf(waves);
}

// ============================================================================
// 3. ParagraphBuilderImpl
// ============================================================================

std::unique_ptr<ParagraphBuilder> ParagraphBuilder::make(const ParagraphStyle& style,
                                                         sk_sp<FontCollection> fontCollection,
                                                         sk_sp<SkUnicode> unicode) {
    return ParagraphBuilderImpl::make(style, std::move(fontCollection), std::move(unicode));
}

std::unique_ptr<ParagraphBuilder> ParagraphBuilderImpl::make(const ParagraphStyle& style,
                                                             sk_sp<FontCollection> fontCollection,
                                                             sk_sp<SkUnicode> unicode) {
    return std::make_unique<ParagraphBuilderImpl>(style, std::move(fontCollection), std::move(unicode));
}

ParagraphBuilderImpl::ParagraphBuilderImpl(const ParagraphStyle& style,
                                           sk_sp<FontCollection> fontCollection,
                                           sk_sp<SkUnicode> unicode)
        : ParagraphBuilder()
        , fUtf8()
        , fFontCollection(std::move(fontCollection))
        , fParagraphStyle(style)
        , fUnicode(std::move(unicode))
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
        , fTextIsFinalized(false)
        , fUsingClientInfo(false)
#endif
{
    SkASSERT(fFontCollection);
    startStyledBlock();
}

ParagraphBuilderImpl::~ParagraphBuilderImpl() = default;

void ParagraphBuilderImpl::pushStyle(const TextStyle& style) {
    fTextStyles.push_back(style);
    const bool same = !fStyledBlocks.empty() && fStyledBlocks.back().fStyle == style;
    const size_t lastEnd = fStyledBlocks.empty() ? 0 : fStyledBlocks.back().fRange.end;
    if (skia_rs_para_layout_builder_push_needs_new_block(
                fStyledBlocks.empty(), lastEnd, fUtf8.size(), same)) {
        startStyledBlock();
    }
}

void ParagraphBuilderImpl::pop() {
    if (!fTextStyles.empty()) {
        fTextStyles.pop_back();
    } else {
        SkDEBUGF("SkParagraphBuilder.Pop() called too many times.\n");
    }
    this->startStyledBlock();
}

const TextStyle& ParagraphBuilderImpl::internalPeekStyle() {
    return fTextStyles.empty() ? fParagraphStyle.getTextStyle() : fTextStyles.back();
}

TextStyle ParagraphBuilderImpl::peekStyle() { return this->internalPeekStyle(); }

void ParagraphBuilderImpl::addText(const std::u16string& text) {
    fUtf8.append(SkUnicode::convertUtf16ToUtf8(text));
}
void ParagraphBuilderImpl::addText(const char* text) { fUtf8.append(text); }
void ParagraphBuilderImpl::addText(const char* text, size_t len) { fUtf8.append(text, len); }
void ParagraphBuilderImpl::addPlaceholder(const PlaceholderStyle& ps) { addPlaceholder(ps, false); }

void ParagraphBuilderImpl::addPlaceholder(const PlaceholderStyle& placeholderStyle, bool lastOne) {
    if (skia_rs_para_layout_builder_placeholder_needs_end_run(fUtf8.size(), lastOne)) {
        this->endRunIfNeeded();
    }
    auto plan = skia_rs_para_layout_builder_plan_placeholder(
            fUtf8.size(), static_cast<size_t>(fStyledBlocks.size()), !fPlaceholders.empty(),
            fPlaceholders.empty() ? 0 : fPlaceholders.back().fBlocksBefore.end,
            fPlaceholders.empty() ? 0 : fPlaceholders.back().fRange.end, lastOne);
    auto topStyle = internalPeekStyle();
    if (plan.emit_placeholder_glyph) {
        pushStyle(topStyle.cloneForPlaceholder());
        addText(std::u16string(1ull, 0xFFFC));
        pop();
    }
    fPlaceholders.emplace_back(plan.placeholder_start, fUtf8.size(), placeholderStyle, topStyle,
                               from_ffi_range(plan.blocks_before), from_ffi_range(plan.text_before));
}

void ParagraphBuilderImpl::endRunIfNeeded() {
    uint8_t action = skia_rs_para_layout_builder_end_run_action(
            fStyledBlocks.empty(), fStyledBlocks.empty() ? 0 : fStyledBlocks.back().fRange.start,
            fUtf8.size());
    if (action == 1) fStyledBlocks.pop_back();
    else if (action == 2) fStyledBlocks.back().fRange.end = fUtf8.size();
}

void ParagraphBuilderImpl::startStyledBlock() {
    endRunIfNeeded();
    fStyledBlocks.emplace_back(fUtf8.size(), fUtf8.size(), internalPeekStyle());
}

void ParagraphBuilderImpl::finalize() {
    if (skia_rs_para_layout_builder_finalize_needs_end_run(fUtf8.size())) {
        this->endRunIfNeeded();
    }
}

std::unique_ptr<Paragraph> ParagraphBuilderImpl::Build() {
    this->finalize();
    this->addPlaceholder(PlaceholderStyle(), true);
    fUTF8IndexForUTF16Index.clear();
    fUTF16IndexForUTF8Index.clear();
    SkASSERT_RELEASE(fUnicode);
    return std::make_unique<ParagraphImpl>(
            fUtf8, fParagraphStyle, fStyledBlocks, fPlaceholders, fFontCollection, fUnicode);
}

SkSpan<char> ParagraphBuilderImpl::getText() {
    this->finalize();
    return SkSpan<char>(fUtf8.isEmpty() ? nullptr : fUtf8.data(), fUtf8.size());
}
const ParagraphStyle& ParagraphBuilderImpl::getParagraphStyle() const { return fParagraphStyle; }

void ParagraphBuilderImpl::ensureUTF16Mapping() {
    fillUTF16MappingOnce([&] {
        SkUnicode::extractUtfConversionMapping(
                this->getText(),
                [&](size_t i) { fUTF8IndexForUTF16Index.emplace_back(i); },
                [&](size_t i) { fUTF16IndexForUTF8Index.emplace_back(i); });
    });
}

void ParagraphBuilderImpl::Reset() {
    fTextStyles.clear();
    fUtf8.reset();
    fStyledBlocks.clear();
    fPlaceholders.clear();
    fUTF8IndexForUTF16Index.clear();
    fUTF16IndexForUTF8Index.clear();
    startStyledBlock();
}

bool ParagraphBuilderImpl::RequiresClientICU() {
#if defined(SK_UNICODE_CLIENT_IMPLEMENTATION)
    return true;
#else
    return false;
#endif
}

// ============================================================================
// 4. Run & Cluster
// ============================================================================

sk_sp<Run::GlyphData> Run::GlyphData::Make(size_t n, bool hasOffsets) {
    void* mem = sk_malloc_throw(sizeof(GlyphData) + (n + 1) * (sizeof(SkPoint) + sizeof(uint32_t)) +
                                (hasOffsets ? SkAlign2(n) : n) * sizeof(SkGlyphID) +
                                (hasOffsets ? n * sizeof(SkPoint) : 0));
    GlyphData* data = new (mem) GlyphData;
    data->fSize = n;
    data->fHasOffsets = hasOffsets;
    return sk_sp<GlyphData>(data);
}

Run::Run(ParagraphImpl* owner,
         const SkShaper::RunHandler::RunInfo& info,
         size_t firstChar,
         SkScalar heightMultiplier,
         bool useHalfLeading,
         SkScalar baselineShift,
         size_t index,
         SkScalar offsetX)
        : fOwner(owner)
        , fTextRange(firstChar + info.utf8Range.begin(), firstChar + info.utf8Range.end())
        , fClusterRange(EMPTY_CLUSTERS)
        , fFont(info.fFont)
        , fPlaceholderIndex(std::numeric_limits<size_t>::max())
        , fIndex(index)
        , fAdvance(info.fAdvance)
        , fOffset(SkVector::Make(offsetX, 0))
        , fClusterStart(firstChar)
        , fUtf8Range(info.utf8Range)
        , fHeightMultiplier(heightMultiplier)
        , fUseHalfLeading(useHalfLeading)
        , fBaselineShift(baselineShift)
        , fEllipsis(false)
        , fBidiLevel(info.fBidiLevel)
        , fScript(info.fScript)
        , fLanguage(info.fLanguage) {
    info.fFont.getMetrics(&fFontMetrics);
    this->calculateMetrics();
}

void Run::setEndOfRun() {
    fGlyphData->positions()[this->size()] = fOffset + fAdvance;
    fGlyphData->clusterIndexes()[this->size()] =
            this->leftToRight() ? fUtf8Range.end() : fUtf8Range.begin();
}

void Run::allocateGlyphData(size_t glyphCount, bool hasOffsets) {
    fGlyphData = GlyphData::Make(glyphCount, hasOffsets);
    this->setEndOfRun();
}

SkShaper::RunHandler::Buffer Run::newRunBuffer(ShapingBuffer* buffer, size_t glyphCount) {
    this->allocateGlyphData(glyphCount, false);
    if (buffer->fOffsets.size() < SkToInt(glyphCount)) {
        buffer->fOffsets.resize_back(SkToInt(glyphCount));
    }
    return {fGlyphData->glyphs(), fGlyphData->positions(), buffer->fOffsets.data(),
            fGlyphData->clusterIndexes(), fOffset};
}

void Run::commit(const ShapingBuffer& buffer) {
    const size_t n = this->size();
    const SkPoint* offsets = buffer.fOffsets.data();
    if (!skia_rs_para_layout_run_has_nonzero_offsets(
                reinterpret_cast<const SkiaRsParaLayoutPoint*>(offsets), n)) {
        return;
    }
    sk_sp<GlyphData> data = GlyphData::Make(n, true);
    memcpy(data->positions(), fGlyphData->positions(),
           (n + 1) * (sizeof(SkPoint) + sizeof(uint32_t)) + n * sizeof(SkGlyphID));
    memcpy(data->offsets(), offsets, n * sizeof(SkPoint));
    fGlyphData = std::move(data);
}

void Run::calculateMetrics() {
    auto m = skia_rs_para_layout_run_calc_metrics(
            fFontMetrics.fAscent, fFontMetrics.fDescent, fFontMetrics.fLeading,
            fHeightMultiplier, fFont.getSize(), fUseHalfLeading);
    fCorrectAscent = m.correct_ascent;
    fCorrectDescent = m.correct_descent;
    fCorrectLeading = m.correct_leading;
}

void Run::copyTo(SkTextBlobBuilder& builder, size_t pos, size_t size) const {
    SkASSERT(pos + size <= this->size());
    const auto& blobBuffer = builder.allocRunPos(fFont, SkToInt(size));
    sk_careful_memcpy(blobBuffer.glyphs, fGlyphData->glyphs() + pos, size * sizeof(SkGlyphID));
    const SkPoint* offsets = fGlyphData->offsets();
    skia_rs_para_layout_run_copy_positions(
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(offsets), offsets ? this->size() : 0,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fJustificationShifts.data()),
            static_cast<size_t>(fJustificationShifts.size()), pos, size,
            reinterpret_cast<SkiaRsParaLayoutPoint*>(blobBuffer.points()));
}

std::tuple<bool, ClusterIndex, ClusterIndex> Run::findLimitingClusters(TextRange text) const {
    if (text.width() == 0) {
        if (text.end > fTextRange.start) {
            ClusterIndex idx = fOwner->clusterIndex(text.end - 1);
            return {true, idx, idx};
        }
        return {false, 0, 0};
    }
    ClusterRange cr;
    bool found = true;
    if (leftToRight()) {
        found = cr.start != fClusterRange.end;
        cr.start = fOwner->clusterIndex(text.start);
        cr.end = fOwner->clusterIndex(text.end - 1);
    } else {
        cr.start = fOwner->clusterIndex(text.end);
        cr.end = fOwner->clusterIndex(text.start + 1);
        found = cr.end != fClusterRange.start;
    }
    return {found, cr.start, cr.end};
}

std::tuple<bool, TextIndex, TextIndex> Run::findLimitingGlyphClusters(TextRange text) const {
    return {true, fOwner->findPreviousGlyphClusterBoundary(text.start),
            fOwner->findNextGlyphClusterBoundary(text.end)};
}

std::tuple<bool, TextIndex, TextIndex> Run::findLimitingGraphemes(TextRange text) const {
    return {true, fOwner->findPreviousGraphemeBoundary(text.start),
            fOwner->findNextGraphemeBoundary(text.end)};
}

void Run::iterateThroughClusters(const ClusterVisitor& visitor) {
    for (size_t i = 0; i < fClusterRange.width(); ++i) {
        auto idx = leftToRight() ? fClusterRange.start + i : fClusterRange.end - i - 1;
        visitor(&fOwner->cluster(idx));
    }
}

void Run::addSpacesAtTheEnd(SkScalar space, Cluster* cluster) {
    fAdvance.fX += space;
    cluster->space(space);
}

SkScalar Run::addLetterSpacesEvenly(SkScalar space) {
    SkScalar shift = skia_rs_para_layout_run_add_letter_spaces(
            reinterpret_cast<SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size(), space);
    fAdvance.fX += shift;
    return shift;
}

SkScalar Run::addLetterSpacesEvenly(SkScalar space, Cluster* cluster) {
    SkScalar halfLs = 0;
    SkScalar shift = skia_rs_para_layout_run_add_letter_spaces_cluster(
            reinterpret_cast<SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size(),
            cluster->startPos(), cluster->endPos(), space, &halfLs);
    fAdvance.fX += shift;
    cluster->space(shift);
    cluster->setHalfLetterSpacing(halfLs);
    return shift;
}

bool Run::isCursiveScript() const { return skia_rs_para_layout_run_is_cursive(fScript); }

void Run::shift(const Cluster* cluster, SkScalar offset) {
    skia_rs_para_layout_run_shift_cluster(
            reinterpret_cast<SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size(),
            cluster->startPos(), cluster->endPos(), offset);
}

void Run::extend(const Cluster* cluster, SkScalar offset) { this->addX(cluster->endPos(), offset); }

void Run::updateMetrics(InternalLineMetrics* endlineMetrics) {
    SkASSERT(isPlaceholder());
    auto ps = this->placeholderStyle();
    SkiaRsParaLayoutLineMetrics lm = to_ffi_line_metrics(*endlineMetrics);
    auto res = skia_rs_para_layout_run_update_placeholder_metrics(
            static_cast<uint8_t>(ps->fAlignment), static_cast<uint8_t>(ps->fBaseline),
            ps->fHeight, ps->fBaselineOffset, fFontMetrics.fAscent, fFontMetrics.fDescent,
            fHeightMultiplier, fFont.getSize(), fUseHalfLeading, fBaselineShift, &lm);
    fFontMetrics.fAscent = res.ascent;
    fFontMetrics.fDescent = res.descent;
    fFontMetrics.fLeading = res.leading;
    fCorrectAscent = res.correct_ascent;
    fCorrectDescent = res.correct_descent;
    fCorrectLeading = res.correct_leading;
    endlineMetrics->add(this);
}

SkScalar Run::positionX(size_t pos) const {
    return skia_rs_para_layout_run_position_x(
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fJustificationShifts.data()),
            static_cast<size_t>(fJustificationShifts.size()), pos);
}

SkScalar Run::calculateWidth(size_t start, size_t end, bool) const {
    SkASSERT(start <= end);
    return skia_rs_para_layout_run_calc_width(
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fGlyphData->positions()), this->size() + 1,
            reinterpret_cast<const SkiaRsParaLayoutPoint*>(fJustificationShifts.data()),
            static_cast<size_t>(fJustificationShifts.size()), start, end);
}

PlaceholderStyle* Run::placeholderStyle() const {
    return isPlaceholder() ? &fOwner->placeholders()[fPlaceholderIndex].fStyle : nullptr;
}

bool Run::isResolved() const {
    return skia_rs_para_layout_run_is_resolved(this->glyphs().data(), this->size());
}

Cluster::Cluster(ParagraphImpl* owner, RunIndex runIndex, size_t start, size_t end,
                 SkSpan<const char> text, SkScalar width)
        : fRunIndex(runIndex)
        , fTextRange(text.begin() - owner->text().begin(), text.end() - owner->text().begin())
        , fStart(start)
        , fEnd(end)
        , fWidth(width)
        , fHalfLetterSpacing(0.0)
        , fIsIdeographic(false)
        , fIsSoftHyphen(false)
        , fIsZeroWidthDefaultIgnorable(false) {
    const size_t w = fTextRange.width();
    AutoSTArray<16, uint32_t> props(SkToInt(w + 1));
    for (size_t k = 0; k < w; ++k) {
        const size_t i = fTextRange.start + k;
        uint32_t f = 0;
        if (owner->codeUnitHasProperty(i, SkUnicode::CodeUnitFlags::kPartOfWhiteSpaceBreak))
            f |= SkUnicode::CodeUnitFlags::kPartOfWhiteSpaceBreak;
        if (owner->codeUnitHasProperty(i, SkUnicode::CodeUnitFlags::kPartOfIntraWordBreak))
            f |= SkUnicode::CodeUnitFlags::kPartOfIntraWordBreak;
        if (owner->codeUnitHasProperty(i, SkUnicode::CodeUnitFlags::kIdeographic))
            f |= SkUnicode::CodeUnitFlags::kIdeographic;
        props[k] = f;
    }
    props[w] = owner->codeUnitHasProperty(fTextRange.end, SkUnicode::CodeUnitFlags::kHardLineBreakBefore)
                       ? SkUnicode::CodeUnitFlags::kHardLineBreakBefore
                       : 0;
    auto flags = skia_rs_para_layout_cluster_classify(
            reinterpret_cast<const uint8_t*>(text.data()), text.size(), {0, w}, props.data(), w + 1);
    fIsWhiteSpaceBreak = flags.is_whitespace_break;
    fIsIntraWordBreak = flags.is_intra_word_break;
    fIsHardBreak = flags.is_hard_break;
    fIsIdeographic = flags.is_ideographic;
    fIsSoftHyphen = flags.is_soft_hyphen;
}

SkScalar Cluster::sizeToChar(ParagraphImpl* owner, TextIndex ch) const {
    if (ch <= fTextRange.start || ch >= fTextRange.end) return 0;
    const size_t w = fTextRange.width();
    AutoSTArray<16, uint32_t> props(SkToInt(w));
    for (size_t k = 0; k < w; ++k) {
        props[k] = owner->codeUnitHasProperty(fTextRange.start + k, SkUnicode::CodeUnitFlags::kGraphemeStart)
                           ? SkUnicode::CodeUnitFlags::kGraphemeStart : 0;
    }
    struct Ctx { ParagraphImpl* owner; size_t base; } mctx{owner, fTextRange.start};
    return skia_rs_para_layout_cluster_size_to_char(
            fRunIndex, reinterpret_cast<const uint8_t*>(owner->text().data() + fTextRange.start), w,
            props.data(), w, {0, w}, fWidth, ch - fTextRange.start,
            [](void* c, size_t ri, size_t s, size_t l) {
                auto* mc = static_cast<Ctx*>(c);
                return measure_utf8_cb(mc->owner, ri, mc->base + s, l);
            }, &mctx);
}

SkScalar Cluster::sizeFromChar(ParagraphImpl* owner, TextIndex ch) const {
    if (ch < fTextRange.start || ch + 1 >= fTextRange.end) return 0;
    const size_t w = fTextRange.width();
    AutoSTArray<16, uint32_t> props(SkToInt(w));
    for (size_t k = 0; k < w; ++k) {
        props[k] = owner->codeUnitHasProperty(fTextRange.start + k, SkUnicode::CodeUnitFlags::kGraphemeStart)
                           ? SkUnicode::CodeUnitFlags::kGraphemeStart : 0;
    }
    struct Ctx { ParagraphImpl* owner; size_t base; } mctx{owner, fTextRange.start};
    return skia_rs_para_layout_cluster_size_from_char(
            fRunIndex, reinterpret_cast<const uint8_t*>(owner->text().data() + fTextRange.start), w,
            props.data(), w, {0, w}, fWidth, ch - fTextRange.start,
            [](void* c, size_t ri, size_t s, size_t l) {
                auto* mc = static_cast<Ctx*>(c);
                return measure_utf8_cb(mc->owner, ri, mc->base + s, l);
            }, &mctx);
}

size_t Cluster::roundPos(SkScalar s) const {
    return skia_rs_para_layout_cluster_round_pos(s, fWidth, this->size());
}

SkScalar Cluster::trimmedWidth(ParagraphImpl* owner, size_t pos) const {
    auto& r = owner->run(fRunIndex);
    return skia_rs_para_layout_cluster_trimmed_width(r.positionX(pos), r.positionX(fStart), fWidth);
}

Run* Cluster::runOrNull(ParagraphImpl* owner) const {
    return fRunIndex < owner->runs().size() ? &owner->run(fRunIndex) : nullptr;
}
Run& Cluster::run(ParagraphImpl* owner) const {
    SkASSERT(fRunIndex < owner->runs().size());
    return owner->run(fRunIndex);
}
bool Cluster::isSoftBreak(const ParagraphImpl* owner) const {
    return owner->codeUnitHasProperty(fTextRange.end, SkUnicode::CodeUnitFlags::kSoftLineBreakBefore);
}

// ============================================================================
// 5. TextWrapper (zero repacking: runs directly on `ParagraphImpl::fRustState`)
// ============================================================================

void TextWrapper::breakTextIntoLines(ParagraphImpl* parent,
                                     SkScalar maxWidth,
                                     const AddLineToParagraph& addLine) {
    fHeight = 0;
    fMinIntrinsicWidth = std::numeric_limits<SkScalar>::min();
    fMaxIntrinsicWidth = std::numeric_limits<SkScalar>::min();
    if (parent->clusters().empty()) return;

    const SkString* softHyphen = nullptr;
    if (parent->paragraphStyle().getRenderSoftHyphens() &&
        !parent->paragraphStyle().getSoftHyphenString().isEmpty()) {
        softHyphen = &parent->paragraphStyle().getSoftHyphenString();
    }
    struct ShyCtx { ParagraphImpl* owner; const SkString* softHyphen; } shyCtx{parent, softHyphen};

    SkiaRsParaLayoutWrapConfig cfg = {
            maxWidth,
            parent->text().size(),
            parent->paragraphStyle().getMaxLines(),
            static_cast<uint8_t>(parent->paragraphStyle().effective_align()),
            parent->paragraphStyle().ellipsized(),
            softHyphen != nullptr,
            static_cast<uint32_t>(parent->paragraphStyle().getTextHeightBehavior()),
            parent->getApplyRoundingHack(),
            parent->strutEnabled(),
            parent->strutForceHeight(),
            SKIA_RS_LM(parent->fStrutMetrics),
            SKIA_RS_LM(parent->fEmptyMetrics),
#ifdef SK_IGNORE_SKPARAGRAPH_ELLIPSIS_FIX
            true,
#else
            false,
#endif
#ifdef SK_IGNORE_ELLIPSIZE_TRUNCATED_LINES
            true,
#else
            false,
#endif
    };

    auto res = skia_rs_para_state_wrap_lines(
            parent->fRustState, cfg,
            [](void* ctx, size_t ci) -> float {
                auto* sc = static_cast<ShyCtx*>(ctx);
                return soft_hyphen_width_for_cluster(
                        sc->owner, sc->softHyphen, &sc->owner->cluster(ci));
            },
            &shyCtx);

    for (size_t i = 0; i < res.placeholder_updates_len; ++i) {
        const auto& upd = res.placeholder_updates_ptr[i];
        auto& r = parent->run(upd.run_index);
        r.fFontMetrics.fAscent = upd.metrics.ascent;
        r.fFontMetrics.fDescent = upd.metrics.descent;
        r.fFontMetrics.fLeading = upd.metrics.leading;
        r.fCorrectAscent = upd.metrics.correct_ascent;
        r.fCorrectDescent = upd.metrics.correct_descent;
        r.fCorrectLeading = upd.metrics.correct_leading;
    }

    for (size_t i = 0; i < res.lines_len; ++i) {
        const auto& l = res.lines_ptr[i];
        addLine(from_ffi_range(l.text_excluding_spaces), from_ffi_range(l.text),
                from_ffi_range(l.text_including_newlines), from_ffi_range(l.clusters),
                from_ffi_range(l.clusters_with_ghosts), l.width_with_spaces, l.start_pos, l.end_pos,
                from_ffi_point(l.offset), from_ffi_point(l.advance), from_ffi_line_metrics(l.metrics),
                l.add_ellipsis);
        if (l.override_max_run_metrics) {
            parent->lines().back().setMaxRunMetrics(from_ffi_line_metrics(l.max_run_metrics));
        }
    }

    fHeight = res.height;
    fMinIntrinsicWidth = res.min_intrinsic_width;
    fMaxIntrinsicWidth = res.max_intrinsic_width;
    fExceededMaxLines = res.exceeded_max_lines;
    parent->fMaxWidthWithTrailingSpaces =
            std::max(parent->fMaxWidthWithTrailingSpaces, res.max_width_with_trailing_spaces);
    if (!parent->lines().empty()) {
        if (res.set_first_line_ascent_typographic) {
            parent->lines().front().setAscentStyle(LineMetricStyle::Typographic);
        }
        if (res.set_last_line_descent_typographic) {
            parent->lines().back().setDescentStyle(LineMetricStyle::Typographic);
        }
    }
    skia_rs_para_layout_free_wrap_result(res);
}

// ============================================================================
// 6. TextLine (zero repacking: queries `ParagraphImpl::fRustState` directly)
// ============================================================================

TextLine::TextLine(ParagraphImpl* owner,
                   SkVector offset,
                   SkVector advance,
                   BlockRange blocks,
                   TextRange textExcludingSpaces,
                   TextRange text,
                   TextRange textIncludingNewlines,
                   ClusterRange clusters,
                   ClusterRange clustersWithGhosts,
                   SkScalar widthWithSpaces,
                   InternalLineMetrics sizes)
        : fOwner(owner)
        , fBlockRange(blocks)
        , fTextExcludingSpaces(textExcludingSpaces)
        , fText(text)
        , fTextIncludingNewlines(textIncludingNewlines)
        , fClusterRange(clusters)
        , fGhostClusterRange(clustersWithGhosts)
        , fRunsInVisualOrder()
        , fAdvance(advance)
        , fOffset(offset)
        , fShift(0.0)
        , fWidthWithSpaces(widthWithSpaces)
        , fEllipsis(nullptr)
        , fSizes(sizes)
        , fHasBackground(false)
        , fHasShadows(false)
        , fHasDecorations(false)
        , fAscentStyle(LineMetricStyle::CSS)
        , fDescentStyle(LineMetricStyle::CSS)
        , fTextBlobCachePopulated(false) {
    auto& start = owner->cluster(fGhostClusterRange.start);
    auto& end = owner->cluster(fGhostClusterRange.end - 1);
    const size_t firstRunIdx = start.runIndex();
    const size_t numRuns = end.runIndex() - firstRunIdx + 1;
    this->updateStyleFlags();

    AutoSTArray<4, SkUnicode::BidiLevel> runLevels(numRuns);
    for (size_t k = 0; k < numRuns; ++k) runLevels[k] = fOwner->run(firstRunIdx + k).fBidiLevel;
    AutoSTArray<4, int32_t> logicalOrder(numRuns);
    fOwner->getUnicode()->reorderVisual(runLevels.data(), numRuns, logicalOrder.data());

    fRunsInVisualOrder.resize(SkToInt(numRuns));
    auto initRes = skia_rs_para_state_add_line(
            fOwner->fRustState, to_ffi_point(fOffset), to_ffi_point(fAdvance),
            to_ffi_range(fBlockRange), to_ffi_range(fTextExcludingSpaces), to_ffi_range(fText),
            to_ffi_range(fTextIncludingNewlines), to_ffi_range(fClusterRange),
            to_ffi_range(fGhostClusterRange), fWidthWithSpaces, SKIA_RS_LM(fSizes), firstRunIdx,
            numRuns, logicalOrder.data(), numRuns, fRunsInVisualOrder.data(), numRuns);
    fRunsInVisualOrder.resize(SkToInt(initRes.runs_visual_len));
    fMaxRunMetrics = from_ffi_line_metrics(initRes.max_run_metrics);
    fShift = initRes.shift;
}

void TextLine::setMaxRunMetrics(const InternalLineMetrics& metrics) {
    fMaxRunMetrics = metrics;
    skia_rs_para_state_line_set_max_run_metrics(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            SKIA_RS_LM(fMaxRunMetrics));
}

void TextLine::shiftVertically(SkScalar shift) {
    fOffset.fY += shift;
    skia_rs_para_state_line_shift_vertically(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()), shift);
}

void TextLine::setAscentStyle(LineMetricStyle style) {
    fAscentStyle = style;
    skia_rs_para_state_line_set_styles(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            static_cast<uint8_t>(fAscentStyle), static_cast<uint8_t>(fDescentStyle));
}

void TextLine::setDescentStyle(LineMetricStyle style) {
    fDescentStyle = style;
    skia_rs_para_state_line_set_styles(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            static_cast<uint8_t>(fAscentStyle), static_cast<uint8_t>(fDescentStyle));
}

void TextLine::paint(ParagraphPainter* painter, SkScalar x, SkScalar y) {
    if (fHasBackground) {
        this->iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
            *w = this->iterateThroughSingleRunByStyles(
                    TextAdjustment::GlyphCluster, run, off, tr, StyleType::kBackground,
                    [&](TextRange r, const TextStyle& s, const ClipContext& c) {
                        this->paintBackground(painter, x, y, r, s, c);
                    });
            return true;
        });
    }
    if (fHasShadows) {
        this->iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
            *w = this->iterateThroughSingleRunByStyles(
                    TextAdjustment::GlyphCluster, run, off, tr, StyleType::kShadow,
                    [&](TextRange r, const TextStyle& s, const ClipContext& c) {
                        this->paintShadow(painter, x, y, r, s, c);
                    });
            return true;
        });
    }
    this->ensureTextBlobCachePopulated();
    for (auto& record : fTextBlobCache) record.paint(painter, x, y);
    if (fHasDecorations) {
        this->iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
            *w = this->iterateThroughSingleRunByStyles(
                    TextAdjustment::GlyphCluster, run, off, tr, StyleType::kDecorations,
                    [&](TextRange r, const TextStyle& s, const ClipContext& c) {
                        this->paintDecorations(painter, x, y, r, s, c);
                    });
            return true;
        });
    }
}

void TextLine::ensureTextBlobCachePopulated() {
    if (fTextBlobCachePopulated) return;
    if (fBlockRange.width() == 1 && fRunsInVisualOrder.size() == 1 && !fEllipsis && !fHyphen &&
        fOwner->run(fRunsInVisualOrder[0]).placeholderStyle() == nullptr) {
        if (fClusterRange.width() == 0) return;
        const auto& style = fOwner->block(fBlockRange.start).fStyle;
        const auto& run = fOwner->run(fRunsInVisualOrder[0]);
        auto ctxFfi = skia_rs_para_state_line_fast_blob_ctx(
                fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()));
        this->buildTextBlob(fTextExcludingSpaces, style,
                            {&run, ctxFfi.pos, ctxFfi.size, ctxFfi.text_shift,
                             from_ffi_rect(ctxFfi.clip), ctxFfi.excluded_trailing_spaces,
                             ctxFfi.clipping_needed});
    } else {
        this->iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
            if (run->placeholderStyle() != nullptr) {
                *w = run->advance().fX;
                return true;
            }
            *w = this->iterateThroughSingleRunByStyles(
                    TextAdjustment::GlyphCluster, run, off, tr, StyleType::kForeground,
                    [&](TextRange r, const TextStyle& s, const ClipContext& c) {
                        this->buildTextBlob(r, s, c);
                    });
            return true;
        });
    }
    fTextBlobCachePopulated = true;
}

void TextLine::format(TextAlign align, SkScalar maxWidth) {
    auto plan = skia_rs_para_layout_line_format_plan(
            static_cast<uint8_t>(align), maxWidth, this->width(), this->endsWithHardLineBreak(),
            static_cast<uint8_t>(fOwner->paragraphStyle().getTextDirection()));
    if (plan.action == 1) {
        fShift = plan.shift;
        skia_rs_para_state_line_set_shift(
                fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()), fShift);
    } else if (plan.action == 2) {
        this->justify(maxWidth);
    }
}

void TextLine::scanStyles(StyleType styleType, const RunStyleVisitor& visitor) {
    if (this->empty()) return;
    this->iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
        *w = this->iterateThroughSingleRunByStyles(
                TextAdjustment::GlyphCluster, run, off, tr, styleType, visitor);
        return true;
    });
}

SkRect TextLine::extendHeight(const ClipContext& context) const {
    return from_ffi_rect(skia_rs_para_layout_line_extend_height(
            to_ffi_rect(context.clip), fMaxRunMetrics.height(), this->height()));
}

void TextLine::buildTextBlob(TextRange, const TextStyle& style, const ClipContext& context) {
    if (context.run->placeholderStyle() != nullptr) return;
    fTextBlobCache.emplace_back();
    TextBlobRecord& record = fTextBlobCache.back();
    if (style.hasForeground()) {
        record.fPaint = style.getForegroundPaintOrID();
    } else {
        std::get<SkPaint>(record.fPaint).setColor(style.getColor());
    }
    record.fVisitor_Run = context.run;
    record.fVisitor_Pos = context.pos;
    SkTextBlobBuilder builder;
    context.run->copyTo(builder, SkToU32(context.pos), context.size);
    record.fClippingNeeded = context.clippingNeeded;
    record.fClipRect = (context.clippingNeeded ? extendHeight(context) : context.clip).makeOffset(this->offset());
    SkScalar correctedBaseline =
            skia_rs_para_layout_line_corrected_baseline(this->baseline(), style.getBaselineShift());
    record.fBlob = builder.make();
    if (record.fBlob) record.fBounds.joinPossiblyEmptyRect(record.fBlob->bounds());
    record.fOffset = SkPoint::Make(this->offset().fX + context.fTextShift,
                                   this->offset().fY + correctedBaseline);
}

void TextLine::TextBlobRecord::paint(ParagraphPainter* painter, SkScalar x, SkScalar y) {
    if (fClippingNeeded) {
        painter->save();
        painter->clipRect(fClipRect.makeOffset(x, y));
    }
    painter->drawTextBlob(fBlob, x + fOffset.x(), y + fOffset.y(), fPaint);
    if (fClippingNeeded) painter->restore();
}

void TextLine::paintBackground(ParagraphPainter* painter, SkScalar x, SkScalar y, TextRange,
                               const TextStyle& style, const ClipContext& context) const {
    if (style.hasBackground()) {
        painter->drawRect(context.clip.makeOffset(this->offset() + SkPoint::Make(x, y)),
                          style.getBackgroundPaintOrID());
    }
}

void TextLine::paintShadow(ParagraphPainter* painter, SkScalar x, SkScalar y, TextRange,
                           const TextStyle& style, const ClipContext& context) const {
    SkScalar correctedBaseline =
            skia_rs_para_layout_line_corrected_baseline(this->baseline(), style.getBaselineShift());
    for (TextShadow shadow : style.getShadows()) {
        if (!shadow.hasShadow()) continue;
        SkTextBlobBuilder builder;
        context.run->copyTo(builder, context.pos, context.size);
        if (context.clippingNeeded) {
            painter->save();
            SkRect clip = extendHeight(context);
            clip.offset(x, y);
            clip.offset(this->offset());
            painter->clipRect(clip);
        }
        painter->drawTextShadow(builder.make(),
                                x + this->offset().fX + shadow.fOffset.x() + context.fTextShift,
                                y + this->offset().fY + shadow.fOffset.y() + correctedBaseline,
                                shadow.fColor, SkDoubleToScalar(shadow.fBlurSigma));
        if (context.clippingNeeded) painter->restore();
    }
}

void TextLine::paintDecorations(ParagraphPainter* painter, SkScalar x, SkScalar y, TextRange,
                                const TextStyle& style, const ClipContext& context) const {
    ParagraphPainterAutoRestore ppar(painter);
    painter->translate(x + this->offset().fX, y + this->offset().fY + style.getBaselineShift());
    Decorations decorations;
    SkScalar correctedBaseline =
            skia_rs_para_layout_line_corrected_baseline(this->baseline(), style.getBaselineShift()) -
            style.getBaselineShift();
    decorations.paint(painter, style, context, correctedBaseline);
}

void TextLine::justify(SkScalar maxWidth) {
    auto res = skia_rs_para_state_line_justify(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()), maxWidth);
    if (res.has_new_shift) fShift = res.new_shift;
    if (res.did_justify) {
        for (size_t i = 0; i < res.ops_len; ++i) {
            const auto& op = res.ops_ptr[i];
            auto& run = fOwner->run(op.run_index);
            if (run.fJustificationShifts.empty()) {
                run.fJustificationShifts.reserve_exact(run.size() + 1);
                run.fJustificationShifts.push_back_n(run.size() + 1, {0, 0});
            }
            for (size_t pos = op.start_pos; pos < op.end_pos_inclusive_end; ++pos) {
                run.fJustificationShifts[pos] = {op.shift, op.prev_shift};
            }
        }
        fWidthWithSpaces = res.new_width_with_spaces;
        fAdvance.fX = res.new_advance_x;
    }
    skia_rs_para_layout_free_justify_result(res);
}

void TextLine::updateStyleFlags() {
    fHasBackground = fHasDecorations = fHasShadows = false;
    for (BlockIndex i = fBlockRange.start; i < fBlockRange.end; ++i) {
        const auto& s = fOwner->block(i).fStyle;
        if (s.hasBackground()) fHasBackground = true;
        if (s.getDecorationType() != TextDecoration::kNoDecoration) fHasDecorations = true;
        if (s.getShadowNumber() > 0) fHasShadows = true;
    }
}

void TextLine::createEllipsis(SkScalar maxWidth, const SkString& ellipsis, bool) {
    const size_t lineIdx = static_cast<size_t>(this - fOwner->lines().data());
#ifndef SK_IGNORE_ELLIPSIZE_TRUNCATED_LINES
    if (fGhostClusterRange.width() > 0 && fOwner->cluster(fGhostClusterRange.end - 1).isHardBreak()) {
        ClusterIndex lastIndex = fGhostClusterRange.end - 1;
        if (lastIndex > fClusterRange.end &&
            fOwner->text()[fOwner->cluster(lastIndex - 1).textRange().start] == '\r') {
            --lastIndex;
        }
        auto& last = fOwner->cluster(lastIndex > fGhostClusterRange.start ? lastIndex - 1 : lastIndex);
        fBlockRange = fOwner->findAllBlocks(TextRange(fTextExcludingSpaces.start, last.textRange().end));
        this->updateStyleFlags();
        skia_rs_para_state_line_set_block_range(fOwner->fRustState, lineIdx, to_ffi_range(fBlockRange));
    }
#endif

    struct EllCtx {
        TextLine* line;
        const SkString* ellipsis;
        size_t lastClusterIdx;
        std::unique_ptr<Run> lastEllipsisRun;
    } ellCtx{this, &ellipsis, EMPTY_INDEX, nullptr};

    auto plan = skia_rs_para_state_line_plan_ellipsis(
            fOwner->fRustState, lineIdx, maxWidth,
#ifdef SK_IGNORE_ELLIPSIZE_TRUNCATED_LINES
            true,
#else
            false,
#endif
            [](void* ctx, size_t ci) -> float {
                auto* ec = static_cast<EllCtx*>(ctx);
                ec->lastEllipsisRun = ec->line->shapeEllipsisOnce(*ec->ellipsis, &ec->line->fOwner->cluster(ci));
                ec->lastClusterIdx = ci;
                return ec->lastEllipsisRun->advance().fX;
            },
            &ellCtx);

    if (plan.found) {
        fEllipsis = (ellCtx.lastEllipsisRun && ellCtx.lastClusterIdx == plan.shaped_cluster_index)
                            ? std::move(ellCtx.lastEllipsisRun)
                            : this->shapeEllipsisOnce(ellipsis, &fOwner->cluster(plan.shaped_cluster_index));
        fEllipsis->setOwner(fOwner);
        fEllipsis->fClusterStart = plan.ellipsis_cluster_start;
        fAdvance.fX = plan.new_advance_x;
        fClusterRange.end = plan.new_cluster_end;
        fGhostClusterRange.end = plan.new_ghost_cluster_end;
        fText.end = plan.new_text_end;
        fTextIncludingNewlines.end = plan.new_text_including_newlines_end;
        fTextExcludingSpaces.end = plan.new_text_excluding_spaces_end;
        if (plan.set_width_with_spaces_to_line_width) fWidthWithSpaces = this->width();
    } else {
        fClusterRange.end = fGhostClusterRange.end = fClusterRange.start;
        fText.end = fText.start;
        fTextIncludingNewlines.end = fTextIncludingNewlines.start;
        fTextExcludingSpaces.end = fTextExcludingSpaces.start;
        fAdvance.fX = 0;
    }

    SkiaRsParaRunSync ellSync{};
    const SkiaRsParaRunSync* ellPtr = nullptr;
    if (fEllipsis) {
        ellSync = SKIA_RS_MAKE_RUN_SYNC(*fEllipsis);
        ellPtr = &ellSync;
    }
    skia_rs_para_state_line_apply_ellipsis(
            fOwner->fRustState, lineIdx, ellPtr, fAdvance.fX, to_ffi_range(fClusterRange),
            to_ffi_range(fGhostClusterRange), to_ffi_range(fText),
            to_ffi_range(fTextIncludingNewlines), to_ffi_range(fTextExcludingSpaces), fWidthWithSpaces);
}

void TextLine::createSoftHyphen() {
    const SkString& hyphenStr = fOwner->paragraphStyle().getSoftHyphenString();
    const bool lastIsShy =
            fClusterRange.width() > 0 && fOwner->cluster(fClusterRange.end - 1).isSoftHyphen();
    if (!skia_rs_para_layout_line_should_create_soft_hyphen(
                fEllipsis != nullptr, to_ffi_range(fClusterRange), to_ffi_range(fGhostClusterRange),
                fTextIncludingNewlines.end, fOwner->text().size(), lastIsShy, hyphenStr.isEmpty())) {
        return;
    }
    auto& lastCluster = fOwner->cluster(fClusterRange.end - 1);
    fHyphen = this->shapeEllipsis(hyphenStr, &lastCluster);
    if (fHyphen) {
        fHyphen->fClusterStart = lastCluster.textRange().start;
        fHyphen->fTextRange = TextRange(0, lastCluster.textRange().width());
        auto hypSync = SKIA_RS_MAKE_RUN_SYNC(*fHyphen);
        skia_rs_para_state_line_set_hyphen(
                fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()), &hypSync);
    }
}

std::unique_ptr<Run> TextLine::shapeEllipsis(const SkString& ellipsis, const Cluster* cluster) {
    return ShapeString(fOwner, fBlockRange, ellipsis, cluster);
}

std::unique_ptr<Run> TextLine::shapeEllipsisOnce(const SkString& ellipsis, const Cluster* cluster) {
    const RunIndex runIndex = cluster->runIndex();
    const BlockIndex blockIndex = AffixBlock(fOwner, fBlockRange, cluster);
    for (const auto& shaped : fOwner->fShapedEllipses) {
        if (shaped.fRun == runIndex && shaped.fBlock == blockIndex) {
            return std::make_unique<Run>(shaped.fShaped);
        }
    }
    auto run = this->shapeEllipsis(ellipsis, cluster);
    fOwner->fShapedEllipses.push_back({runIndex, blockIndex, *run});
    return run;
}

BlockIndex TextLine::AffixBlock(ParagraphImpl* owner, BlockRange blockRange, const Cluster* cluster) {
    return skia_rs_para_state_affix_block(
            owner->fRustState, to_ffi_range(blockRange), to_ffi_range(cluster->textRange()),
            cluster->run(owner).leftToRight());
}

std::unique_ptr<Run> TextLine::ShapeString(ParagraphImpl* owner,
                                           BlockRange blockRange,
                                           const SkString& ellipsis,
                                           const Cluster* cluster) {
    class ShapeHandler final : public SkShaper::RunHandler {
    public:
        ShapeHandler(SkScalar lh, bool uhl, SkScalar bs)
                : fLineHeight(lh), fUseHalfLeading(uhl), fBaselineShift(bs) {}
        std::unique_ptr<Run> run() & { return std::move(fRun); }
    private:
        void beginLine() override {}
        void runInfo(const RunInfo&) override {}
        void commitRunInfo() override {}
        void commitLine() override {}
        Buffer runBuffer(const RunInfo& info) override {
            fRun = std::make_unique<Run>(nullptr, info, 0, fLineHeight, fUseHalfLeading, fBaselineShift, 0, 0);
            return fRun->newRunBuffer(&fBuffer, info.glyphCount);
        }
        void commitRunBuffer(const RunInfo& info) override {
            fRun->commit(fBuffer);
            fRun->fAdvance.fX = info.fAdvance.fX;
            fRun->fAdvance.fY = fRun->advance().fY;
            fRun->fPlaceholderIndex = std::numeric_limits<size_t>::max();
            fRun->fEllipsis = true;
        }
        std::unique_ptr<Run> fRun;
        Run::ShapingBuffer fBuffer;
        SkScalar fLineHeight;
        bool fUseHalfLeading;
        SkScalar fBaselineShift;
    };

    const Run& run = cluster->run(owner);
    const BlockIndex blockIndex = AffixBlock(owner, blockRange, cluster);
    const TextStyle& textStyle = blockIndex == EMPTY_INDEX ? owner->paragraphStyle().getTextStyle()
                                                           : owner->block(blockIndex).fStyle;
    SkBidiIterator::Level bidiLevel = run.bidiLevel();
    if (sk_sp<SkUnicode> unicode = owner->getUnicode()) {
        const bool ltr = run.leftToRight();
        const auto runDir = ltr ? SkUnicode::TextDirection::kLTR : SkUnicode::TextDirection::kRTL;
        const auto otherDir = ltr ? SkUnicode::TextDirection::kRTL : SkUnicode::TextDirection::kLTR;
        const bool singleInRun = is_single_bidi_run(unicode.get(), ellipsis, runDir);
        const bool singleInOther = !singleInRun && is_single_bidi_run(unicode.get(), ellipsis, otherDir);
        bidiLevel = skia_rs_para_layout_line_choose_affix_bidi_level(
                run.bidiLevel(), singleInRun, singleInOther);
    }

    auto shaped = [&](sk_sp<SkTypeface> typeface, sk_sp<SkFontMgr> fallback) -> std::unique_ptr<Run> {
        ShapeHandler handler(run.heightMultiplier(), run.useHalfLeading(), run.baselineShift());
        SkFont font(std::move(typeface), textStyle.getFontSize());
        font.setEdging(textStyle.getFontEdging());
        font.setHinting(textStyle.getFontHinting());
        font.setSubpixel(textStyle.getSubpixel());
        auto shaper = SkShapers::HB::ShapeDontWrapOrReorder(
                owner->getUnicode(), fallback ? fallback : SkFontMgr::RefEmpty());
        const char* utf8 = ellipsis.c_str();
        size_t utf8Bytes = ellipsis.size();
        auto bidi = SkShapers::unicode::BidiRunIterator(owner->getUnicode(), utf8, utf8Bytes, bidiLevel);
        auto language = SkShaper::MakeStdLanguageRunIterator(utf8, utf8Bytes);
        auto script = SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes);
        auto fontRuns = SkShaper::MakeFontMgrRunIterator(
                utf8, utf8Bytes, font, fallback ? fallback : SkFontMgr::RefEmpty());
        shaper->shape({utf8, utf8Bytes}, *fontRuns, *bidi, *script, *language, {}, {}, &handler);
        auto r = handler.run();
        r->fTextRange = TextRange(0, ellipsis.size());
        r->fOwner = owner;
        return r;
    };

    auto ellipsisRun = shaped(run.fFont.refTypeface(), nullptr);
    if (ellipsisRun->isResolved()) return ellipsisRun;
    for (const auto& tf : owner->fontCollection()->findTypefaces(
                 textStyle.getFontFamilies(), textStyle.getFontStyle(), textStyle.getFontArguments())) {
        ellipsisRun = shaped(tf, nullptr);
        if (ellipsisRun->isResolved()) return ellipsisRun;
    }
    if (owner->fontCollection()->fontFallbackEnabled()) {
        const char* ch = ellipsis.c_str();
        SkUnichar u = SkUTF::NextUTF8WithReplacement(&ch, ellipsis.c_str() + ellipsis.size());
        if (auto tf = owner->fontCollection()->defaultFallback(
                    u, textStyle.getFontFamilies(), textStyle.getFontStyle(), textStyle.getLocale(),
                    textStyle.getFontArguments())) {
            ellipsisRun = shaped(tf, owner->fontCollection()->getFallbackManager());
            if (ellipsisRun->isResolved()) return ellipsisRun;
        }
    }
    return ellipsisRun;
}

TextLine::ClipContext TextLine::measureTextInsideOneRun(TextRange textRange,
                                                        const Run* run,
                                                        SkScalar runOffsetInLine,
                                                        SkScalar textOffsetInRunInLine,
                                                        bool includeGhostSpaces,
                                                        TextAdjustment textAdjustment) const {
    const uint8_t affixKind = (run == fEllipsis.get()) ? 1 : (run == fHyphen.get() ? 2 : 0);
    auto res = skia_rs_para_state_line_measure_run(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            to_ffi_range(textRange), run->index(), affixKind, runOffsetInLine,
            textOffsetInRunInLine, includeGhostSpaces, static_cast<uint32_t>(textAdjustment),
            measure_utf8_cb, fOwner);
    return {run, res.pos, res.size, res.text_shift, from_ffi_rect(res.clip),
            res.excluded_trailing_spaces, res.clipping_needed};
}

void TextLine::iterateThroughClustersInGlyphsOrder(bool reversed, bool includeGhosts,
                                                   const ClustersVisitor& visitor) const {
    struct Ctx { ParagraphImpl* owner; const ClustersVisitor* visitor; } vctx{fOwner, &visitor};
    skia_rs_para_state_line_iterate_clusters_order(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()), reversed,
            includeGhosts,
            [](void* c, size_t ci, size_t seq, bool g) {
                auto* vc = static_cast<Ctx*>(c);
                return (*vc->visitor)(&vc->owner->cluster(ci), seq, g);
            },
            &vctx);
}

SkScalar TextLine::iterateThroughSingleRunByStyles(TextAdjustment textAdjustment,
                                                   const Run* run,
                                                   SkScalar runOffset,
                                                   TextRange textRange,
                                                   StyleType styleType,
                                                   const RunStyleVisitor& visitor) const {
    const uint8_t affixKind = (run == fEllipsis.get()) ? 1 : (run == fHyphen.get() ? 2 : 0);
    struct MatchCtx { ParagraphImpl* owner; StyleType styleType; } mctx{fOwner, styleType};
    struct SegCtx { ParagraphImpl* owner; const Run* run; const RunStyleVisitor* visitor; } sctx{fOwner, run, &visitor};
    return skia_rs_para_state_line_iterate_run_by_styles(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            static_cast<uint32_t>(textAdjustment), run->index(), affixKind, runOffset,
            to_ffi_range(textRange), static_cast<uint32_t>(styleType), measure_utf8_cb, fOwner,
            [](void* c, size_t a, size_t b) {
                auto* mc = static_cast<MatchCtx*>(c);
                return mc->owner->block(a).fStyle.matchOneAttribute(mc->styleType, mc->owner->block(b).fStyle);
            },
            &mctx,
            [](void* c, SkiaRsParaLayoutRange tr, size_t bi, SkiaRsParaLayoutClipContext cc) {
                auto* sc = static_cast<SegCtx*>(c);
                ClipContext clipCtx{sc->run, cc.pos, cc.size, cc.text_shift, from_ffi_rect(cc.clip),
                                    cc.excluded_trailing_spaces, cc.clipping_needed};
                if (bi == EMPTY_INDEX) (*sc->visitor)(from_ffi_range(tr), TextStyle(), clipCtx);
                else (*sc->visitor)(from_ffi_range(tr), sc->owner->block(bi).fStyle, clipCtx);
            },
            &sctx);
}

void TextLine::iterateThroughVisualRuns(bool includingGhostSpaces, const RunVisitor& visitor) const {
    struct Ctx { const TextLine* line; const RunVisitor* visitor; } vctx{this, &visitor};
    skia_rs_para_state_line_iterate_visual_runs(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            includingGhostSpaces, measure_utf8_cb, fOwner,
            [](void* c, size_t ri, uint8_t affix, float off, SkiaRsParaLayoutRange tr, float* w) {
                auto* vc = static_cast<Ctx*>(c);
                const Run* r = (affix == 1) ? vc->line->ellipsis()
                                            : (affix == 2 ? vc->line->hyphen()
                                                          : &vc->line->fOwner->run(ri));
                return (*vc->visitor)(r, off, from_ffi_range(tr), w);
            },
            &vctx);
}

SkVector TextLine::offset() const { return fOffset + SkVector::Make(fShift, 0); }

LineMetrics TextLine::getMetrics() const {
    LineMetrics result;
    fOwner->ensureUTF16Mapping();
    auto sum = skia_rs_para_state_line_metrics_summary(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            endsWithHardLineBreak());
    result.fStartIndex = sum.start_index;
    result.fEndExcludingWhitespaces = sum.end_excluding_whitespaces;
    result.fEndIndex = sum.end_index;
    result.fEndIncludingNewline = sum.end_including_newline;
    result.fHardBreak = sum.hard_break;
    result.fAscent = sum.ascent;
    result.fDescent = sum.descent;
    result.fUnscaledAscent = sum.unscaled_ascent;
    result.fHeight = sum.height;
    result.fWidth = sum.width;
    result.fLeft = sum.left;
    result.fBaseline = sum.baseline;
    result.fLineNumber = sum.line_number;

    this->iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
        if (run->placeholderStyle() != nullptr) {
            *w = run->advance().fX;
            return true;
        }
        *w = this->iterateThroughSingleRunByStyles(
                TextAdjustment::GlyphCluster, run, off, tr, StyleType::kForeground,
                [&](TextRange r, const TextStyle& style, const ClipContext&) {
                    SkFontMetrics fm;
                    run->fFont.getMetrics(&fm);
                    result.fLineMetrics.emplace(r.start, StyleMetrics(&style, fm));
                });
        return true;
    });
    return result;
}

bool TextLine::isFirstLine() const { return this == &fOwner->lines().front(); }
bool TextLine::isLastLine() const { return this == &fOwner->lines().back(); }

bool TextLine::endsWithHardLineBreak() const {
    const bool lastHard = fGhostClusterRange.width() > 0 &&
                          fOwner->cluster(fGhostClusterRange.end - 1).isHardBreak();
    return skia_rs_para_layout_line_ends_with_hard_break(
            to_ffi_range(fGhostClusterRange), lastHard, fEllipsis != nullptr, fOwner->clusters().size());
}

void TextLine::getRectsForRange(TextRange textRange0, RectHeightStyle hStyle,
                                RectWidthStyle wStyle, std::vector<TextBox>& boxes) const {
    skia_rs_para_state_line_get_rects_for_range_cb(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            to_ffi_range(textRange0), static_cast<uint8_t>(hStyle), static_cast<uint8_t>(wStyle),
            measure_utf8_cb, fOwner,
            [](void* ctx, size_t ra, bool aAff, size_t rb, bool bAff) -> bool {
                auto* line = static_cast<const TextLine*>(ctx);
                const Run* a = aAff ? (line->ellipsis() ? line->ellipsis() : line->hyphen())
                                    : &line->fOwner->run(ra);
                const Run* b = bAff ? (line->ellipsis() ? line->ellipsis() : line->hyphen())
                                    : &line->fOwner->run(rb);
                return a->font() == b->font();
            },
            const_cast<TextLine*>(this),
            [](void* ctx, SkiaRsParaLayoutRect rect, uint8_t dir) {
                static_cast<std::vector<TextBox>*>(ctx)->emplace_back(
                        from_ffi_rect(rect), static_cast<TextDirection>(dir));
            },
            &boxes);
}

PositionWithAffinity TextLine::getGlyphPositionAtCoordinate(SkScalar dx) {
    fOwner->ensureUTF16Mapping();
    auto res = skia_rs_para_state_line_get_glyph_pos(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()), dx,
            measure_utf8_cb, fOwner);
    return {res.position, static_cast<Affinity>(res.affinity)};
}

void TextLine::getRectsForPlaceholders(std::vector<TextBox>& boxes) {
    skia_rs_para_state_line_get_rects_for_placeholders_cb(
            fOwner->fRustState, static_cast<size_t>(this - fOwner->lines().data()),
            measure_utf8_cb, fOwner,
            [](void* ctx, SkiaRsParaLayoutRect rect, uint8_t dir) {
                static_cast<std::vector<TextBox>*>(ctx)->emplace_back(
                        from_ffi_rect(rect), static_cast<TextDirection>(dir));
            },
            &boxes);
}

// ============================================================================
// 7. Paragraph & ParagraphImpl
// ============================================================================

TextRange operator*(const TextRange& a, const TextRange& b) {
    return from_ffi_range(skia_rs_para_layout_text_range_mul(to_ffi_range(a), to_ffi_range(b)));
}

Paragraph::Paragraph(ParagraphStyle style, sk_sp<FontCollection> fonts)
        : fFontCollection(std::move(fonts))
        , fParagraphStyle(std::move(style))
        , fAlphabeticBaseline(0)
        , fIdeographicBaseline(0)
        , fHeight(0)
        , fWidth(0)
        , fMaxIntrinsicWidth(0)
        , fMinIntrinsicWidth(0)
        , fLongestLine(0)
        , fExceededMaxLines(0) {
    SkASSERT(fFontCollection);
}

ParagraphImpl::ParagraphImpl(const SkString& text,
                             ParagraphStyle style,
                             TArray<Block> blocks,
                             TArray<Placeholder> placeholders,
                             sk_sp<FontCollection> fonts,
                             sk_sp<SkUnicode> unicode)
        : Paragraph(std::move(style), std::move(fonts))
        , fTextStyles(std::move(blocks))
        , fPlaceholders(std::move(placeholders))
        , fText(text)
        , fState(kUnknown)
        , fUnresolvedGlyphs(0)
        , fPicture(nullptr)
        , fStrutMetrics(false)
        , fOldWidth(0)
        , fOldHeight(0)
        , fUnicode(std::move(unicode))
        , fHasLineBreaks(false)
        , fHasWhitespacesInside(false)
        , fHasDefaultIgnorables(false)
        , fTrailingSpaces(0)
        , fRustState(nullptr) {
    SkASSERT(fUnicode);
    STArray<8, SkiaRsParaLayoutRange, true> blockRanges;
    blockRanges.reserve_exact(fTextStyles.size());
    for (const auto& b : fTextStyles) blockRanges.push_back(to_ffi_range(b.fRange));
    fRustState = skia_rs_para_state_new(
            blockRanges.data(), static_cast<size_t>(blockRanges.size()),
            static_cast<uint8_t>(fParagraphStyle.getTextDirection()),
            static_cast<uint8_t>(fParagraphStyle.getTextAlign()),
            fParagraphStyle.getApplyRoundingHack(),
            fParagraphStyle.getStrutStyle().getStrutEnabled(),
            fParagraphStyle.getStrutStyle().getFontSize());
}

ParagraphImpl::ParagraphImpl(const std::u16string& utf16text,
                             ParagraphStyle style,
                             TArray<Block> blocks,
                             TArray<Placeholder> placeholders,
                             sk_sp<FontCollection> fonts,
                             sk_sp<SkUnicode> unicode)
        : ParagraphImpl(SkUnicode::convertUtf16ToUtf8(utf16text),
                        std::move(style), std::move(blocks), std::move(placeholders),
                        std::move(fonts), std::move(unicode)) {}

ParagraphImpl::~ParagraphImpl() { skia_rs_para_state_free(fRustState); }

void ParagraphImpl::resetShifts() {
    for (auto& run : fRuns) run.resetJustificationShifts();
    skia_rs_para_state_reset_shifts(fRustState);
}

void ParagraphImpl::syncRustShapedState() {
    STArray<8, SkiaRsParaRunSync, true> runSyncs;
    runSyncs.reserve_exact(fRuns.size());
    for (const auto& r : fRuns) runSyncs.push_back(SKIA_RS_MAKE_RUN_SYNC(r));
    STArray<32, SkiaRsParaClusterSync, true> clSyncs;
    clSyncs.reserve_exact(fClusters.size());
    for (const auto& c : fClusters) {
        clSyncs.push_back({c.fRunIndex, to_ffi_range(c.fTextRange), c.fStart, c.fEnd, c.fWidth,
                           c.fHalfLetterSpacing, c.fIsWhiteSpaceBreak, c.fIsIntraWordBreak,
                           c.fIsHardBreak, c.fIsIdeographic, c.fIsSoftHyphen,
                           c.fIsZeroWidthDefaultIgnorable});
    }
    skia_rs_para_state_sync_shaped(
            fRustState, reinterpret_cast<const uint8_t*>(fText.c_str()), fText.size(),
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()), runSyncs.data(),
            static_cast<size_t>(runSyncs.size()), clSyncs.data(),
            static_cast<size_t>(clSyncs.size()), fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fClustersIndexFromCodeUnit.size()));
}

int32_t ParagraphImpl::unresolvedGlyphs() { return fState < kShaped ? -1 : fUnresolvedGlyphs; }

std::unordered_set<SkUnichar> ParagraphImpl::unresolvedCodepoints() {
    return fUnresolvedCodepoints ? *fUnresolvedCodepoints : std::unordered_set<SkUnichar>();
}

void ParagraphImpl::addUnresolvedCodepoints(TextRange textRange) {
    if (!fUnresolvedCodepoints) {
        fUnresolvedCodepoints = std::make_shared<std::unordered_set<SkUnichar>>();
    }
    fUnicode->forEachCodepoint(&fText[textRange.start], textRange.width(),
                               [&](SkUnichar u, int32_t, int32_t, int32_t) {
                                   fUnresolvedCodepoints->emplace(u);
                               });
}

void ParagraphImpl::layout(SkScalar rawWidth) {
    auto statePlan = skia_rs_para_layout_plan_layout_state(
            rawWidth, getApplyRoundingHack(), static_cast<uint32_t>(fState),
            static_cast<size_t>(fLines.size()),
            !fLines.empty() && fLines.front().ellipsis() != nullptr, fLongestLine, fOldWidth);
    const SkScalar floorWidth = statePlan.floor_width;
    if (statePlan.has_set_width) fWidth = statePlan.set_width;
    fState = static_cast<InternalState>(statePlan.new_state);

    if (fState < kShaped) {
        fShapedEllipses.clear();
        if (!fFontCollection->getParagraphCache()->findParagraph(this)) {
            if (fState < kIndexed && this->computeCodeUnitProperties()) fState = kIndexed;
            fRuns.clear();
            fClusters.clear();
            fClustersIndexFromCodeUnit.clear();
            fClustersIndexFromCodeUnit.push_back_n(fText.size() + 1, EMPTY_INDEX);
            skia_rs_para_state_clear_shaped(fRustState);
            if (!this->shapeTextIntoEndlessLine()) {
                this->resetContext();
                this->resolveStrut();
                this->computeEmptyMetrics();
                fLines.clear();
                skia_rs_para_state_clear_lines(fRustState);
                auto emptyRes = skia_rs_para_layout_empty_layout_result(
                        floorWidth, SKIA_RS_LM(fEmptyMetrics), SKIA_RS_LM(fStrutMetrics),
                        fParagraphStyle.getStrutStyle().getStrutEnabled(),
                        fParagraphStyle.getStrutStyle().getForceStrutHeight());
                fWidth = emptyRes.width;
                fHeight = emptyRes.height;
                fAlphabeticBaseline = emptyRes.alphabetic_baseline;
                fIdeographicBaseline = emptyRes.ideographic_baseline;
                fLongestLine = emptyRes.longest_line;
                fMinIntrinsicWidth = fMaxIntrinsicWidth = 0;
                fOldWidth = floorWidth;
                fOldHeight = fHeight;
                return;
            }
            fFontCollection->getParagraphCache()->updateParagraph(this);
        }
        fState = kShaped;
    }

    if (fState == kShaped) {
        this->resetContext();
        this->resolveStrut();
        this->computeEmptyMetrics();
        fLines.clear();
        skia_rs_para_state_clear_lines(fRustState);
        this->breakShapedTextIntoLines(floorWidth);
        fState = kLineBroken;
    }

    if (fState == kLineBroken) {
        this->resetShifts();
        this->formatLines(fWidth);
        fState = kFormatted;
    }

    fOldWidth = floorWidth;
    fOldHeight = fHeight;
    skia_rs_para_layout_finalize_intrinsic_widths(
            &fMinIntrinsicWidth, &fMaxIntrinsicWidth, getApplyRoundingHack(),
            fParagraphStyle.getMaxLines(), fParagraphStyle.unlimited_lines(),
            fParagraphStyle.ellipsized());
}

void ParagraphImpl::paint(SkCanvas* canvas, SkScalar x, SkScalar y) {
    CanvasParagraphPainter painter(canvas);
    paint(&painter, x, y);
}

void ParagraphImpl::paint(ParagraphPainter* painter, SkScalar x, SkScalar y) {
    for (auto& line : fLines) line.paint(painter, x, y);
}

void ParagraphImpl::resetContext() {
    fAlphabeticBaseline = fHeight = fWidth = fIdeographicBaseline = 0;
    fMaxIntrinsicWidth = fMinIntrinsicWidth = fLongestLine = fMaxWidthWithTrailingSpaces = 0;
    fExceededMaxLines = false;
    skia_rs_para_state_set_max_width_with_trailing_spaces(fRustState, 0.0f);
}

bool ParagraphImpl::computeCodeUnitProperties() {
    if (!fUnicode) return false;
    auto dir = fParagraphStyle.getTextDirection() == TextDirection::kLtr
                       ? SkUnicode::TextDirection::kLTR
                       : SkUnicode::TextDirection::kRTL;
    if (!fUnicode->getBidiRegions(fText.c_str(), fText.size(), dir, &fBidiRegions)) return false;
    if (!fUnicode->computeCodeUnitFlags(&fText[0], fText.size(),
                                        fParagraphStyle.getReplaceTabCharacters(),
                                        &fCodeUnitProperties)) {
        return false;
    }
    auto scan = skia_rs_para_state_set_text_and_props(
            fRustState, reinterpret_cast<const uint8_t*>(fText.c_str()), fText.size(),
            reinterpret_cast<const uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()));
    fTrailingSpaces = scan.trailing_spaces;
    if (scan.has_line_breaks) fHasLineBreaks = true;
    if (scan.has_whitespaces_inside) fHasWhitespacesInside = true;
    if (scan.has_default_ignorables) fHasDefaultIgnorables = true;
    return true;
}

void ParagraphImpl::applySpacingAndBuildClusterTable() {
    STArray<8, SkiaRsParaLayoutSpacingBlock, true> ffiBlocks;
    ffiBlocks.reserve_exact(fTextStyles.size());
    for (const auto& block : fTextStyles) {
        ffiBlocks.push_back({to_ffi_range(block.fRange), block.fStyle.getLetterSpacing(),
                             block.fStyle.getWordSpacing()});
    }
    auto mode = skia_rs_para_layout_classify_spacing(
            ffiBlocks.data(), static_cast<size_t>(ffiBlocks.size()), fText.size(),
            static_cast<size_t>(fRuns.size()), fHasWhitespacesInside,
            fParagraphStyle.getLetterSpacingByCSSSpec(), fHasDefaultIgnorables);
    if (mode.mode == 0) {
        this->buildClusterTable();
        return;
    }
    if (mode.mode == 1) {
        auto& run = fRuns[0];
        if (!run.isCursiveScript()) run.addLetterSpacesEvenly(mode.letter_spacing);
        this->buildClusterTable();
        const float half = mode.letter_spacing / 2;
        for (auto& cluster : fClusters) cluster.setHalfLetterSpacing(half);
        skia_rs_para_state_set_all_half_letter_spacing(fRustState, half);
        return;
    }
    this->buildClusterTable();
    skia_rs_para_state_apply_complex_spacing(
            fRustState, ffiBlocks.data(), static_cast<size_t>(ffiBlocks.size()),
            fParagraphStyle.getLetterSpacingByCSSSpec(),
            [](void* ctx, size_t ri, float advX, const SkiaRsParaLayoutPoint* pts, size_t n) {
                auto* self = static_cast<ParagraphImpl*>(ctx);
                self->fRuns[ri].fAdvance.fX = advX;
                memcpy(self->fRuns[ri].fGlyphData->positions(), pts, n * sizeof(SkPoint));
            },
            [](void* ctx, size_t ci, float w, float hls) {
                auto* self = static_cast<ParagraphImpl*>(ctx);
                self->fClusters[ci].fWidth = w;
                self->fClusters[ci].fHalfLetterSpacing = hls;
            },
            this);
}

void ParagraphImpl::buildClusterTable() {
    STArray<8, SkiaRsParaRunSync, true> runSyncs;
    runSyncs.reserve_exact(fRuns.size());
    for (const auto& r : fRuns) runSyncs.push_back(SKIA_RS_MAKE_RUN_SYNC(r));
    AutoSTArray<8, SkiaRsParaLayoutRange> runRanges(fRuns.size());
    const size_t ccuNeeded = fText.size() + 1;
    if (static_cast<size_t>(fClustersIndexFromCodeUnit.size()) < ccuNeeded) {
        fClustersIndexFromCodeUnit.resize(SkToInt(ccuNeeded));
    }
    size_t ccuLen = 0;

    float maxDelta = skia_rs_para_state_build_cluster_table(
            fRustState, runSyncs.data(), static_cast<size_t>(runSyncs.size()),
            reinterpret_cast<uint32_t*>(fCodeUnitProperties.data()),
            static_cast<size_t>(fCodeUnitProperties.size()),
            runRanges.data(),
            fClustersIndexFromCodeUnit.data(),
            static_cast<size_t>(fClustersIndexFromCodeUnit.size()),
            &ccuLen,
            [](void* ctx, int32_t u) -> bool {
                return static_cast<SkUnicode*>(ctx)->isDefaultIgnorable(static_cast<SkUnichar>(u));
            },
            fUnicode.get(),
            [](void* ctx, size_t n) {
                auto* cls = static_cast<TArray<Cluster>*>(ctx);
                cls->reserve_exact(cls->size() + SkToInt(n));
            },
            [](void* ctx, const SkiaRsParaClusterSync* ptr, size_t n) {
                auto* cls = static_cast<TArray<Cluster>*>(ctx);
                for (size_t i = 0; i < n; ++i) {
                    const auto& bc = ptr[i];
                    cls->emplace_back(bc.run_index, from_ffi_range(bc.text_range), bc.start_pos,
                                      bc.end_pos, bc.width, bc.half_letter_spacing,
                                      bc.is_whitespace_break, bc.is_intra_word_break,
                                      bc.is_hard_break, bc.is_ideographic, bc.is_soft_hyphen,
                                      bc.is_zero_width_default_ignorable);
                }
            },
            &fClusters);

    for (int i = 0; i < fRuns.size(); ++i) {
        fRuns[i].setClusterRange(runRanges[i].start, runRanges[i].end);
    }
    fClustersIndexFromCodeUnit.resize(SkToInt(ccuLen));
    fMaxIntrinsicWidth += maxDelta;
}

bool ParagraphImpl::shapeTextIntoEndlessLine() {
    if (fText.size() == 0) return false;
    fUnresolvedCodepoints.reset();
    fFontSwitches.clear();
    OneLineShaper oneLineShaper(this);
    auto result = oneLineShaper.shape();
    fUnresolvedGlyphs = oneLineShaper.unresolvedGlyphs();
    fRuns.shrink_to_fit();
    this->applySpacingAndBuildClusterTable();
    return result;
}

void ParagraphImpl::breakShapedTextIntoLines(SkScalar maxWidth) {
    if (!fHasLineBreaks && !fHasWhitespacesInside && fPlaceholders.size() == 1 &&
        fRuns.size() == 1 && fRuns[0].fAdvance.fX <= maxWidth) {
        auto fp = skia_rs_para_state_single_run_fast_path(
                fRustState, fTrailingSpaces,
                static_cast<uint32_t>(fParagraphStyle.getTextHeightBehavior()),
                this->strutEnabled(), this->strutForceHeight(), SKIA_RS_LM(fStrutMetrics));
        this->addLine({0, 0}, from_ffi_point(fp.advance), from_ffi_range(fp.text_excluding_spaces),
                      from_ffi_range(fp.text_range), from_ffi_range(fp.text_range),
                      from_ffi_range(fp.cluster_range), from_ffi_range(fp.cluster_range_with_ghosts),
                      fp.width_with_spaces, from_ffi_line_metrics(fp.metrics));
        fLongestLine = fp.longest_line;
        fHeight = fp.advance.y;
        fWidth = maxWidth;
        fMaxIntrinsicWidth = fp.max_intrinsic_width;
        fMinIntrinsicWidth = fp.min_intrinsic_width;
        fAlphabeticBaseline = fLines.empty() ? fEmptyMetrics.alphabeticBaseline()
                                             : fLines.front().alphabeticBaseline();
        fIdeographicBaseline = fLines.empty() ? fEmptyMetrics.ideographicBaseline()
                                              : fLines.front().ideographicBaseline();
        fExceededMaxLines = false;
        return;
    }

    TextWrapper textWrapper;
    textWrapper.breakTextIntoLines(
            this, maxWidth,
            [&](TextRange textExcludingSpaces, TextRange text, TextRange textWithNewlines,
                ClusterRange clusters, ClusterRange clustersWithGhosts, SkScalar widthWithSpaces,
                size_t, size_t, SkVector offset, SkVector advance, InternalLineMetrics metrics,
                bool addEllipsis) {
                auto& line = this->addLine(offset, advance, textExcludingSpaces, text,
                                           textWithNewlines, clusters, clustersWithGhosts,
                                           widthWithSpaces, metrics);
                if (addEllipsis) line.createEllipsis(maxWidth, this->getEllipsis(), true);
                if (fParagraphStyle.getRenderSoftHyphens()) line.createSoftHyphen();
                fLongestLine = std::max(fLongestLine,
                                        nearlyZero(line.width()) ? widthWithSpaces : line.width());
            });
    fHeight = textWrapper.height();
    fWidth = maxWidth;
    fMaxIntrinsicWidth = textWrapper.maxIntrinsicWidth();
    fMinIntrinsicWidth = textWrapper.minIntrinsicWidth();
    fAlphabeticBaseline = fLines.empty() ? fEmptyMetrics.alphabeticBaseline()
                                         : fLines.front().alphabeticBaseline();
    fIdeographicBaseline = fLines.empty() ? fEmptyMetrics.ideographicBaseline()
                                          : fLines.front().ideographicBaseline();
    fExceededMaxLines = textWrapper.exceededMaxLines();
}

void ParagraphImpl::formatLines(SkScalar maxWidth) {
    auto effectiveAlign = fParagraphStyle.effective_align();
    if (skia_rs_para_layout_format_lines_should_clear(
                maxWidth, static_cast<uint8_t>(effectiveAlign),
                static_cast<uint8_t>(fParagraphStyle.getTextDirection()))) {
        fLines.clear();
        skia_rs_para_state_clear_lines(fRustState);
        return;
    }
    for (auto& line : fLines) line.format(effectiveAlign, maxWidth);
}

void ParagraphImpl::resolveStrut() {
    auto strutStyle = fParagraphStyle.getStrutStyle();
    if (!strutStyle.getStrutEnabled() || strutStyle.getFontSize() < 0) return;
    auto typefaces = fFontCollection->findTypefaces(
            strutStyle.getFontFamilies(), strutStyle.getFontStyle(), std::nullopt);
    if (typefaces.empty()) return;
    SkFont font(typefaces.front(), strutStyle.getFontSize());
    SkFontMetrics fm;
    font.getMetrics(&fm);
    auto res = skia_rs_para_layout_resolve_strut(
            fm.fAscent, fm.fDescent, fm.fLeading, strutStyle.getFontSize(), strutStyle.getHeight(),
            strutStyle.getLeading(), strutStyle.getHeightOverride(), strutStyle.getHalfLeading(),
            strutStyle.getForceStrutHeight());
    fStrutMetrics = from_ffi_line_metrics(res);
    skia_rs_para_state_set_strut(fRustState, res);
}

BlockRange ParagraphImpl::findAllBlocks(TextRange textRange) {
    return from_ffi_range(skia_rs_para_state_find_all_blocks(fRustState, to_ffi_range(textRange)));
}

TextLine& ParagraphImpl::addLine(SkVector offset, SkVector advance, TextRange textExcludingSpaces,
                                 TextRange text, TextRange textIncludingNewLines,
                                 ClusterRange clusters, ClusterRange clustersWithGhosts,
                                 SkScalar widthWithSpaces, InternalLineMetrics sizes) {
    auto blocks = findAllBlocks(textExcludingSpaces);
    return fLines.emplace_back(this, offset, advance, blocks, textExcludingSpaces, text,
                               textIncludingNewLines, clusters, clustersWithGhosts,
                               widthWithSpaces, sizes);
}

std::vector<TextBox> ParagraphImpl::getRectsForRange(unsigned start, unsigned end,
                                                     RectHeightStyle rectHeightStyle,
                                                     RectWidthStyle rectWidthStyle) {
    std::vector<TextBox> results;
    if (fText.isEmpty()) {
        if (start == 0 && end > 0) {
            results.emplace_back(SkRect::MakeXYWH(0, 0, 0, fHeight),
                                 fParagraphStyle.getTextDirection());
        }
        return results;
    }
    this->ensureUTF16Mapping();
    skia_rs_para_state_get_rects_for_range_cb(
            fRustState, start, end, static_cast<uint8_t>(rectHeightStyle),
            static_cast<uint8_t>(rectWidthStyle), measure_utf8_cb, this,
            [](void* ctx, size_t li, size_t ra, bool aAff, size_t rb, bool bAff) -> bool {
                auto* self = static_cast<ParagraphImpl*>(ctx);
                const TextLine& line = self->fLines[li];
                const Run* a = aAff ? (line.ellipsis() ? line.ellipsis() : line.hyphen())
                                    : &self->run(ra);
                const Run* b = bAff ? (line.ellipsis() ? line.ellipsis() : line.hyphen())
                                    : &self->run(rb);
                return a->font() == b->font();
            },
            this,
            [](void* ctx, SkiaRsParaLayoutRect rect, uint8_t dir) {
                static_cast<std::vector<TextBox>*>(ctx)->emplace_back(
                        from_ffi_rect(rect), static_cast<TextDirection>(dir));
            },
            &results);
    return results;
}

std::vector<TextBox> ParagraphImpl::getRectsForPlaceholders() {
    std::vector<TextBox> boxes;
    if (fText.isEmpty() || fPlaceholders.size() == 1) return boxes;
    skia_rs_para_state_get_rects_for_placeholders_cb(
            fRustState, measure_utf8_cb, this,
            [](void* ctx, SkiaRsParaLayoutRect rect, uint8_t dir) {
                static_cast<std::vector<TextBox>*>(ctx)->emplace_back(
                        from_ffi_rect(rect), static_cast<TextDirection>(dir));
            },
            &boxes);
    return boxes;
}

PositionWithAffinity ParagraphImpl::getGlyphPositionAtCoordinate(SkScalar dx, SkScalar dy) {
    if (fText.isEmpty()) return {0, Affinity::kDownstream};
    this->ensureUTF16Mapping();
    auto res = skia_rs_para_state_get_glyph_pos_at_coord(fRustState, dx, dy, measure_utf8_cb, this);
    return {res.position, static_cast<Affinity>(res.affinity)};
}

SkRange<size_t> ParagraphImpl::getWordBoundary(unsigned offset) {
    if (fWords.empty() && !fUnicode->getWords(fText.c_str(), fText.size(), nullptr, &fWords)) {
        return {0, 0};
    }
    return from_ffi_range(skia_rs_para_layout_find_word_boundary(fWords.data(), fWords.size(), offset));
}

void ParagraphImpl::getLineMetrics(std::vector<LineMetrics>& metrics) {
    metrics.clear();
    for (auto& line : fLines) metrics.emplace_back(line.getMetrics());
}

SkSpan<const char> ParagraphImpl::text(TextRange tr) {
    SkASSERT(tr.start <= fText.size() && tr.end <= fText.size());
    return {fText.c_str() + tr.start, tr.width()};
}
SkSpan<Cluster> ParagraphImpl::clusters(ClusterRange cr) {
    return {&fClusters[cr.start], cr.width()};
}
Cluster& ParagraphImpl::cluster(ClusterIndex ci) { return fClusters[ci]; }
Run& ParagraphImpl::runByCluster(ClusterIndex ci) { return this->run(cluster(ci).fRunIndex); }
SkSpan<Block> ParagraphImpl::blocks(BlockRange br) { return {&fTextStyles[br.start], br.width()}; }
Block& ParagraphImpl::block(BlockIndex bi) { return fTextStyles[bi]; }

void ParagraphImpl::setState(InternalState state) {
    auto inv = skia_rs_para_layout_plan_set_state(static_cast<uint32_t>(fState),
                                                  static_cast<uint32_t>(state));
    if (fState <= state) {
        fState = state;
        return;
    }
    fState = state;
    SkASSERT(fState != kUnknown);
    if (inv.clear_runs_and_clusters) {
        fRuns.clear();
        fClusters.clear();
        skia_rs_para_state_clear_shaped(fRustState);
    }
    if (inv.clear_lines) {
        fLines.clear();
        skia_rs_para_state_clear_lines(fRustState);
    }
    if (inv.clear_picture) fPicture = nullptr;
}

void ParagraphImpl::computeEmptyMetrics() {
    bool emptyParagraph = fRuns.empty();
    TextStyle ts = (emptyParagraph && !fTextStyles.empty()) ? fTextStyles.back().fStyle
                                                            : fParagraphStyle.getTextStyle();
    auto typefaces = fontCollection()->findTypefaces(
            ts.getFontFamilies(), ts.getFontStyle(), ts.getFontArguments());
    SkFont font(typefaces.empty() ? nullptr : typefaces.front(), ts.getFontSize());
    SkFontMetrics fm;
    font.getMetrics(&fm);
    fEmptyMetrics = from_ffi_line_metrics(skia_rs_para_layout_compute_empty_metrics(
            fm.fAscent, fm.fDescent, fm.fLeading, emptyParagraph, ts.getFontSize(), ts.getHeight(),
            ts.getHeightOverride(), ts.getHalfLeading(),
            static_cast<uint32_t>(fParagraphStyle.getTextHeightBehavior()),
            fParagraphStyle.getStrutStyle().getStrutEnabled(),
            fParagraphStyle.getStrutStyle().getForceStrutHeight(), SKIA_RS_LM(fStrutMetrics)));
}

SkString ParagraphImpl::getEllipsis() const {
    auto e8 = fParagraphStyle.getEllipsis();
    return !e8.isEmpty() ? e8 : SkUnicode::convertUtf16ToUtf8(fParagraphStyle.getEllipsisUtf16());
}

void ParagraphImpl::updateFontSize(size_t from, size_t to, SkScalar fontSize) {
    SkASSERT(from == 0 && to == fText.size());
    auto ds = fParagraphStyle.getTextStyle();
    ds.setFontSize(fontSize);
    fParagraphStyle.setTextStyle(ds);
    for (auto& ts : fTextStyles) ts.fStyle.setFontSize(fontSize);
    fState = std::min(fState, kIndexed);
    fOldWidth = fOldHeight = 0;
}

void ParagraphImpl::updateTextAlign(TextAlign textAlign) {
    fParagraphStyle.setTextAlign(textAlign);
    skia_rs_para_state_set_para_align(fRustState, static_cast<uint8_t>(textAlign));
    if (fState >= kLineBroken) fState = kLineBroken;
}

void ParagraphImpl::updateForegroundPaint(size_t from, size_t to, SkPaint paint) {
    SkASSERT(from == 0 && to == fText.size());
    auto ds = fParagraphStyle.getTextStyle();
    ds.setForegroundColor(paint);
    fParagraphStyle.setTextStyle(ds);
    for (auto& ts : fTextStyles) ts.fStyle.setForegroundColor(paint);
}

void ParagraphImpl::updateBackgroundPaint(size_t from, size_t to, SkPaint paint) {
    SkASSERT(from == 0 && to == fText.size());
    auto ds = fParagraphStyle.getTextStyle();
    ds.setBackgroundColor(paint);
    fParagraphStyle.setTextStyle(ds);
    for (auto& ts : fTextStyles) ts.fStyle.setBackgroundColor(paint);
}

TArray<TextIndex> ParagraphImpl::countSurroundingGraphemes(TextRange textRange) const {
    auto buf = skia_rs_para_state_count_surrounding_graphemes(fRustState, to_ffi_range(textRange));
    TArray<TextIndex> graphemes;
    graphemes.reserve_exact(SkToInt(buf.len));
    for (size_t i = 0; i < buf.len; ++i) graphemes.emplace_back(buf.ptr[i]);
    skia_rs_para_layout_free_usize_buf(buf);
    return graphemes;
}

TextIndex ParagraphImpl::findPreviousGraphemeBoundary(TextIndex utf8) const {
    return skia_rs_para_state_find_prev_grapheme(fRustState, utf8);
}
TextIndex ParagraphImpl::findNextGraphemeBoundary(TextIndex utf8) const {
    return skia_rs_para_state_find_next_grapheme(fRustState, utf8);
}
TextIndex ParagraphImpl::findNextGlyphClusterBoundary(TextIndex utf8) const {
    return skia_rs_para_state_find_next_glyph_cluster(fRustState, utf8);
}
TextIndex ParagraphImpl::findPreviousGlyphClusterBoundary(TextIndex utf8) const {
    return skia_rs_para_state_find_prev_glyph_cluster(fRustState, utf8);
}

void ParagraphImpl::ensureUTF16Mapping() {
    fillUTF16MappingOnce([&] {
        SkUnicode::extractUtfConversionMapping(
                this->text(),
                [&](size_t i) { fUTF8IndexForUTF16Index.emplace_back(i); },
                [&](size_t i) { fUTF16IndexForUTF8Index.emplace_back(i); });
        skia_rs_para_state_set_utf16_mapping(
                fRustState, fUTF8IndexForUTF16Index.data(),
                static_cast<size_t>(fUTF8IndexForUTF16Index.size()),
                fUTF16IndexForUTF8Index.data(),
                static_cast<size_t>(fUTF16IndexForUTF8Index.size()));
    });
}

void ParagraphImpl::visit(const Visitor& visitor) {
    int lineNumber = 0;
    for (auto& line : fLines) {
        line.ensureTextBlobCachePopulated();
        for (auto& rec : line.fTextBlobCache) {
            if (!rec.fBlob) continue;
            SkTextBlob::Iter iter(*rec.fBlob);
            SkTextBlob::Iter::ExperimentalRun run;
            STArray<128, uint32_t> clusterStorage;
            const Run* R = rec.fVisitor_Run;
            const uint32_t* clusterPtr = R->clusterIndexes().data();
            if (R->fClusterStart > 0) {
                int count = R->clusterIndexes().size();
                clusterStorage.reset(count);
                for (int i = 0; i < count; ++i) clusterStorage[i] = R->globalClusterIndex(i);
                clusterPtr = clusterStorage.data();
            }
            clusterPtr += rec.fVisitor_Pos;
            while (iter.experimentalNext(&run)) {
                const Paragraph::VisitorInfo info = {
                        run.font, rec.fOffset, rec.fClipRect.fRight, run.count,
                        run.glyphs, run.positions, clusterPtr, 0};
                visitor(lineNumber, &info);
                clusterPtr += run.count;
            }
        }
        visitor(lineNumber++, nullptr);
    }
}

int ParagraphImpl::getLineNumberAt(TextIndex codeUnitIndex) const {
    return skia_rs_para_state_find_line_number_at(fRustState, codeUnitIndex);
}

int ParagraphImpl::getLineNumberAtUTF16Offset(size_t codeUnitIndex) {
    this->ensureUTF16Mapping();
    return codeUnitIndex < SkToSizeT(fUTF8IndexForUTF16Index.size())
                   ? getLineNumberAt(fUTF8IndexForUTF16Index[codeUnitIndex]) : -1;
}

bool ParagraphImpl::getLineMetricsAt(int lineNumber, LineMetrics* lineMetrics) const {
    if (lineNumber < 0 || lineNumber >= fLines.size()) return false;
    if (lineMetrics) *lineMetrics = fLines[lineNumber].getMetrics();
    return true;
}

TextRange ParagraphImpl::getActualTextRange(int lineNumber, bool includeSpaces) const {
    if (lineNumber < 0 || lineNumber >= fLines.size()) return EMPTY_TEXT;
    return includeSpaces ? fLines[lineNumber].text() : fLines[lineNumber].trimmedText();
}

bool ParagraphImpl::getGlyphClusterAt(TextIndex codeUnitIndex, GlyphClusterInfo* glyphInfo) {
    const int lineNumber = getLineNumberAt(codeUnitIndex);
    if (lineNumber == -1) return false;
    auto& line = fLines[lineNumber];
    for (auto c = line.clustersWithSpaces().start; c < line.clustersWithSpaces().end; ++c) {
        auto& cl = fClusters[c];
        if (cl.contains(codeUnitIndex)) {
            std::vector<TextBox> boxes;
            line.getRectsForRange(cl.textRange(), RectHeightStyle::kTight, RectWidthStyle::kTight, boxes);
            if (!boxes.empty()) {
                if (glyphInfo) *glyphInfo = {boxes[0].rect, cl.textRange(), boxes[0].direction};
                return true;
            }
        }
    }
    return false;
}

bool ParagraphImpl::getClosestGlyphClusterAt(SkScalar dx, SkScalar dy, GlyphClusterInfo* glyphInfo) {
    const auto res = this->getGlyphPositionAtCoordinate(dx, dy);
    const size_t utf16Off = res.position + (res.affinity == Affinity::kDownstream ? 0 : -1);
    this->ensureUTF16Mapping();
    return this->getGlyphClusterAt(fUTF8IndexForUTF16Index[utf16Off], glyphInfo);
}

bool ParagraphImpl::getGlyphInfoAtUTF16Offset(size_t codeUnitIndex, GlyphInfo* glyphInfo) {
    this->ensureUTF16Mapping();
    if (codeUnitIndex >= SkToSizeT(fUTF8IndexForUTF16Index.size())) return false;
    const TextIndex utf8 = fUTF8IndexForUTF16Index[codeUnitIndex];
    const int lineNumber = getLineNumberAt(utf8);
    if (lineNumber == -1) return false;
    if (!glyphInfo) return true;
    const TextLine& line = fLines[lineNumber];
    const TextIndex startIndex = findPreviousGraphemeBoundary(utf8);
    const TextIndex endIndex = findNextGraphemeBoundary(utf8 + 1);
    const Cluster& glyphCluster = cluster(clusterIndex(utf8));
    std::vector<TextBox> boxes;
    line.getRectsForRange({startIndex, endIndex}, RectHeightStyle::kTight, RectWidthStyle::kTight, boxes);
    if (!boxes.empty()) {
        *glyphInfo = {boxes[0].rect,
                      {fUTF16IndexForUTF8Index[startIndex], fUTF16IndexForUTF8Index[endIndex]},
                      boxes[0].direction, glyphCluster.run(this).isEllipsis()};
    }
    return true;
}

bool ParagraphImpl::getClosestUTF16GlyphInfoAt(SkScalar dx, SkScalar dy, GlyphInfo* glyphInfo) {
    const auto res = this->getGlyphPositionAtCoordinate(dx, dy);
    const size_t utf16Off = res.position + (res.affinity == Affinity::kDownstream ? 0 : -1);
    return getGlyphInfoAtUTF16Offset(utf16Off, glyphInfo);
}

SkFont ParagraphImpl::getFontAt(TextIndex codeUnitIndex) const {
    size_t idx = skia_rs_para_state_find_font_run_at(fRustState, codeUnitIndex);
    return idx != EMPTY_INDEX ? fRuns[idx].font() : SkFont();
}

SkFont ParagraphImpl::getFontAtUTF16Offset(size_t codeUnitIndex) {
    ensureUTF16Mapping();
    return codeUnitIndex < SkToSizeT(fUTF8IndexForUTF16Index.size())
                   ? getFontAt(fUTF8IndexForUTF16Index[codeUnitIndex]) : SkFont();
}

std::vector<Paragraph::FontInfo> ParagraphImpl::getFonts() const {
    std::vector<FontInfo> results;
    results.reserve(fRuns.size());
    for (const auto& run : fRuns) results.emplace_back(run.font(), run.textRange());
    return results;
}

void ParagraphImpl::extendedVisit(const ExtendedVisitor& visitor) {
    int lineNumber = 0;
    for (auto& line : fLines) {
        line.iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
            *w = line.iterateThroughSingleRunByStyles(
                    TextLine::TextAdjustment::GlyphCluster, run, off, tr, StyleType::kNone,
                    [&](TextRange, const TextStyle& style, const TextLine::ClipContext& context) {
                        if (context.size == 0) return;
                        SkScalar cb = skia_rs_para_layout_line_corrected_baseline(
                                line.baseline(), style.getBaselineShift());
                        SkPoint offset = {line.offset().fX + context.fTextShift, line.offset().fY + cb};
                        SkRect rect = context.clip.makeOffset(line.offset());
                        AutoSTArray<16, SkRect> glyphBounds(SkToInt(run->size()));
                        run->font().getBounds(run->glyphs(), glyphBounds, nullptr);
                        STArray<128, uint32_t> clusterStorage;
                        const uint32_t* clusterPtr = run->clusterIndexes().data();
                        if (run->fClusterStart > 0) {
                            clusterStorage.reset(context.size);
                            for (size_t i = 0; i < context.size; ++i) {
                                clusterStorage[i] = run->globalClusterIndex(i);
                            }
                            clusterPtr = clusterStorage.data();
                        }
                        const Paragraph::ExtendedVisitorInfo info = {
                                run->font(), offset, {rect.width(), rect.height()},
                                SkToS16(context.size), &run->glyphs()[context.pos],
                                &run->fGlyphData->positions()[context.pos],
                                &glyphBounds[context.pos], clusterPtr, 0};
                        visitor(lineNumber, &info);
                    });
            return true;
        });
        visitor(lineNumber++, nullptr);
    }
}

int ParagraphImpl::getPath(int lineNumber, SkPath* dest) {
    SkPathBuilder builder;
    int notConverted = 0;
    auto& line = fLines[lineNumber];
    line.iterateThroughVisualRuns(false, [&](const Run* run, SkScalar off, TextRange tr, SkScalar* w) {
        *w = line.iterateThroughSingleRunByStyles(
                TextLine::TextAdjustment::GlyphCluster, run, off, tr, StyleType::kNone,
                [&](TextRange, const TextStyle& style, const TextLine::ClipContext& context) {
                    if (context.size == 0) return;
                    SkScalar cb = skia_rs_para_layout_line_corrected_baseline(
                            line.baseline(), style.getBaselineShift());
                    SkRect rect = context.clip.makeOffset(
                            {line.offset().fX + context.fTextShift, line.offset().fY + cb});
                    struct Rec { SkPathBuilder* b; SkPoint off; const SkPoint* pos; int notConv; }
                            rec{&builder, {rect.left(), rect.top()}, &run->positions()[context.pos], 0};
                    run->font().getPaths(
                            {&run->glyphs()[context.pos], context.size},
                            [](const SkPath* path, const SkMatrix& mx, void* ctx) {
                                auto* r = static_cast<Rec*>(ctx);
                                if (path) {
                                    SkMatrix total = mx;
                                    total.postTranslate(r->pos->fX + r->off.fX, r->pos->fY + r->off.fY);
                                    r->b->addPath(*path, total);
                                } else {
                                    r->notConv++;
                                }
                                r->pos += 1;
                            },
                            &rec);
                    notConverted += rec.notConv;
                });
        *dest = builder.detach();
        return true;
    });
    return notConverted;
}

SkPath Paragraph::GetPath(SkTextBlob* textBlob) {
    SkPathBuilder builder;
    for (SkTextBlobRunIterator iter(textBlob); !iter.done(); iter.next()) {
        struct Rec { SkPathBuilder* b; SkPoint off; const SkPoint* pos; }
                rec{&builder, {textBlob->bounds().left(), textBlob->bounds().top()}, iter.points()};
        iter.font().getPaths(
                {iter.glyphs(), iter.glyphCount()},
                [](const SkPath* src, const SkMatrix& mx, void* ctx) {
                    auto* r = static_cast<Rec*>(ctx);
                    if (src) {
                        SkMatrix tmp(mx);
                        tmp.postTranslate(r->pos->fX - r->off.fX, r->pos->fY - r->off.fY);
                        r->b->addPath(*src, tmp);
                    }
                    r->pos += 1;
                },
                &rec);
    }
    return builder.detach();
}

bool ParagraphImpl::containsEmoji(SkTextBlob* textBlob) {
    bool result = false;
    for (SkTextBlobRunIterator iter(textBlob); !iter.done() && !result; iter.next()) {
        this->getUnicode()->forEachCodepoint(
                iter.text(), iter.textSize(),
                [&](SkUnichar u, int32_t, int32_t, int32_t) {
                    if (this->getUnicode()->isEmoji(u)) result = true;
                });
    }
    return result;
}

bool ParagraphImpl::containsColorFontOrBitmap(SkTextBlob* textBlob) {
    bool flag = false;
    for (SkTextBlobRunIterator iter(textBlob); !iter.done() && !flag; iter.next()) {
        iter.font().getPaths(
                {reinterpret_cast<const SkGlyphID*>(iter.glyphs()), iter.glyphCount()},
                [](const SkPath* path, const SkMatrix&, void* ctx) {
                    if (!path) *static_cast<bool*>(ctx) = true;
                },
                &flag);
    }
    return flag;
}

}  // namespace skia::textlayout
