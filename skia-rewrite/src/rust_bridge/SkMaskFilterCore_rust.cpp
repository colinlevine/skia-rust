/*
 * Safe Rust bridge for:
 *   src/core/SkMaskFilter.cpp, SkMaskFilterBase.cpp, SkBlurMaskFilterImpl.cpp,
 *   SkMaskBlurFilter.cpp
 * (Phase 1 Layer 4.3 skia-rs-effects, GN target :core).
 */

#include "include/core/SkBlendMode.h"
#include "include/core/SkBlurTypes.h"
#include "include/core/SkFlattenable.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkImageFilters.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkBlitter_A8.h"
#include "src/core/SkBlurMask.h"
#include "src/core/SkBlurMaskFilterImpl.h"
#include "src/core/SkCachedData.h"
#include "src/core/SkDraw.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskBlurFilter.h"
#include "src/core/SkMaskCache.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkResourceCache.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkWriteBuffer.h"
#include "src/rust_bridge/gen/skia_rs_effects.h"

#include <algorithm>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

struct SkDeserialProcs;

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkIPoint) == sizeof(IPoint));
static_assert(sizeof(SkVector) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkV2) == sizeof(V2));
static_assert(sizeof(RRectNinePatchPlan) == 20);
static_assert(sizeof(RectsNinePatchPlan) == 44);
static_assert(sizeof(NinePatchLayout) == 176);

namespace {
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline const SkiaRsPoint* as_pt(const SkVector* v) { return reinterpret_cast<const SkiaRsPoint*>(v); }
#ifndef SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
#define SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
inline Rect to_rect(SkRect r) { return std::bit_cast<Rect>(r); }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rect_Rect_4a3c10
#define SKIA_RS_U_SkRect_anonymous_from_rect_Rect_4a3c10
inline SkRect from_rect(Rect r) { return std::bit_cast<SkRect>(r); }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_to_irect_SkIRect_c6f8b8
#define SKIA_RS_U_IRect_anonymous_to_irect_SkIRect_c6f8b8
inline IRect to_irect(SkIRect r) { return std::bit_cast<IRect>(r); }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
#define SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
inline SkIRect from_irect(IRect r) { return std::bit_cast<SkIRect>(r); }
#endif
inline IPoint to_ipt(SkIPoint p) { return std::bit_cast<IPoint>(p); }
inline SkIPoint from_ipt(IPoint p) { return std::bit_cast<SkIPoint>(p); }
inline SkV2 from_v2(V2 v) { return std::bit_cast<SkV2>(v); }
}  // namespace

// ============================================================================
// SkMaskFilter & SkMaskFilterBase
// ============================================================================

void SkMaskFilter::RegisterFlattenables() { sk_register_blur_maskfilter_createproc(); }

sk_sp<SkMaskFilter> SkMaskFilter::Deserialize(const void* data, size_t size,
                                              const SkDeserialProcs* procs) {
    return sk_sp<SkMaskFilter>(static_cast<SkMaskFilter*>(
            SkFlattenable::Deserialize(kSkMaskFilter_Type, data, size, procs).release()));
}

SkMaskFilterBase::NinePatch::NinePatch(const SkMask& mask, SkIRect outerRect, SkIPoint center,
                                       sk_sp<SkCachedData> cache)
        : fMask(mask), fOuterRect(outerRect), fCenter(center), fCache(std::move(cache)) {}
SkMaskFilterBase::NinePatch::NinePatch(NinePatch&&) = default;
SkMaskFilterBase::NinePatch::~NinePatch() {
    if (fCache) SkASSERT((const void*)fMask.fImage == fCache->data());
    else SkMaskBuilder::FreeImage(const_cast<uint8_t*>(fMask.fImage));
}

bool SkMaskFilterBase::asABlur(BlurRec*) const { return false; }
std::pair<sk_sp<SkImageFilter>, bool> SkMaskFilterBase::asImageFilter(const SkMatrix&,
                                                                      const SkPaint&) const {
    return {nullptr, false};
}

static SkMask extract_mask_subset(const SkMask& src, SkIRect bounds, int32_t newX, int32_t newY) {
    SkASSERT(src.fBounds.contains(bounds));
    const int dx = bounds.left() - src.fBounds.left();
    const int dy = bounds.top() - src.fBounds.top();
    bounds.offsetTo(newX, newY);
    return SkMask(src.fImage + dy * src.fRowBytes + dx, bounds, src.fRowBytes, src.fFormat);
}

static void draw_nine_clipped(const SkMask& mask, const SkIRect& outerR, const SkIPoint& center,
                              bool fillCenter, const SkIRect& clipR, SkBlitter* blitter) {
    const NinePatchLayout layout =
            skia_rs_mask_filter_compute_nine_patch_layout(to_irect(mask.fBounds), to_irect(outerR), to_ipt(center));
    const int cx = center.x(), cy = center.y();

    for (int i = 0; i < 4; ++i) {
        SkIRect bounds = from_irect(layout.corners_src[i]);
        if (bounds.width() > 0 && bounds.height() > 0) {
            SkMask m = extract_mask_subset(mask, bounds, layout.corners_dst_xy[i].x, layout.corners_dst_xy[i].y);
            SkIRect r;
            if (r.intersect(m.fBounds, clipR)) blitter->blitMask(m, r);
        }
    }
    SkIRect innerR = from_irect(layout.inner_r);
    if (fillCenter) {
        SkIRect r;
        if (r.intersect(innerR, clipR)) blitter->blitRect(r.left(), r.top(), r.width(), r.height());
    }

    const int innerW = innerR.width();
    SkAutoSMalloc<4 * 1024> storage((innerW + 1) * (sizeof(int16_t) + sizeof(uint8_t)));
    int16_t* runs = (int16_t*)storage.get();
    uint8_t* alpha = (uint8_t*)(runs + innerW + 1);

    SkIRect r = from_irect(layout.top_r);
    if (r.intersect(clipR)) {
        const int startY = std::max(0, r.top() - outerR.top()), stopY = startY + r.height();
        runs[0] = r.width(); runs[r.width()] = 0;
        for (int y = startY; y < stopY; ++y) {
            alpha[0] = *mask.getAddr8(cx, mask.fBounds.top() + y);
            blitter->blitAntiH(r.left(), outerR.top() + y, alpha, runs);
        }
    }
    r = from_irect(layout.bottom_r);
    if (r.intersect(clipR)) {
        const int startY = outerR.bottom() - r.bottom(), stopY = startY + r.height();
        runs[0] = r.width(); runs[r.width()] = 0;
        for (int y = startY; y < stopY; ++y) {
            alpha[0] = *mask.getAddr8(cx, mask.fBounds.bottom() - y - 1);
            blitter->blitAntiH(r.left(), outerR.bottom() - y - 1, alpha, runs);
        }
    }
    r = from_irect(layout.left_r);
    if (r.intersect(clipR)) {
        SkMask lm(mask.getAddr8(mask.fBounds.left() + r.left() - outerR.left(), mask.fBounds.top() + cy),
                  r, 0, SkMask::kA8_Format);
        blitter->blitMask(lm, r);
    }
    r = from_irect(layout.right_r);
    if (r.intersect(clipR)) {
        SkMask rm(mask.getAddr8(mask.fBounds.right() - outerR.right() + r.left(), mask.fBounds.top() + cy),
                  r, 0, SkMask::kA8_Format);
        blitter->blitMask(rm, r);
    }
}

static void draw_nine(const SkMask& mask, const SkIRect& outerR, const SkIPoint& center,
                      bool fillCenter, const SkRasterClip& clip, SkBlitter* blitter) {
    SkAAClipBlitterWrapper wrapper(clip, blitter);
    blitter = wrapper.getBlitter();
    for (SkRegion::Cliperator clipper(wrapper.getRgn(), outerR); !clipper.done(); clipper.next()) {
        draw_nine_clipped(mask, outerR, center, fillCenter, clipper.rect(), blitter);
    }
}

static int countNestedRects(const SkPathRaw& raw, SkRect rects[2]) {
    if (SkPathPriv::IsNestedFillRects(raw, rects)) return 2;
    if (auto r = raw.isRect()) { rects[0] = *r; return 1; }
    return 0;
}

bool SkMaskFilterBase::filterRRect(const SkRRect& devRRect, const SkMatrix& matrix,
                                   const SkRasterClip& clip, SkBlitter* blitter,
                                   SkResourceCache* cache) const {
    auto patch = this->filterRRectToNine(devRRect, matrix, clip.getBounds(), cache);
    if (!patch.has_value()) return false;
    draw_nine(patch->fMask, patch->fOuterRect, patch->fCenter, true, clip, blitter);
    return true;
}

SkMaskFilterBase::FilterReturn SkMaskFilterBase::filterRects(SkSpan<const SkRect> devRects,
                                                             const SkMatrix& matrix,
                                                             const SkRasterClip& clip,
                                                             SkBlitter* blitter,
                                                             SkResourceCache* cache) const {
    std::optional<NinePatch> patch;
    FilterReturn ret = this->filterRectsToNine(devRects, matrix, clip.getBounds(), &patch, cache);
    if (ret == FilterReturn::kTrue) {
        draw_nine(patch->fMask, patch->fOuterRect, patch->fCenter, 1 == devRects.size(), clip, blitter);
    } else {
        SkASSERT(!patch.has_value());
    }
    return ret;
}

bool SkMaskFilterBase::filterPath(const SkPathRaw& devRaw, const SkMatrix& matrix,
                                  const SkRasterClip& clip, SkBlitter* blitter,
                                  SkStrokeRec::InitStyle style, SkResourceCache* cache) const {
    SkRect rects[2];
    int rectCount = (SkStrokeRec::kFill_InitStyle == style) ? countNestedRects(devRaw, rects) : 0;
    if (rectCount > 0) {
        auto ret = this->filterRects(SkSpan(rects, rectCount), matrix, clip, blitter, cache);
        if (ret != FilterReturn::kUnimplemented) return ret == FilterReturn::kTrue;
    }
#if defined(SK_BUILD_FOR_FUZZER)
    if (devRaw.verbs().size() > 1000 || devRaw.points().size() > 1000) return false;
#endif
    SkMaskBuilder srcM, dstM;
    if (!skcpu::DrawToMask(devRaw, clip.getBounds(), this, &matrix, &srcM,
                           SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode, style)) {
        return false;
    }
    SkAutoMaskFreeImage autoSrc(srcM.image());
    if (!this->filterMask(&dstM, srcM, matrix, nullptr)) return false;
    SkAutoMaskFreeImage autoDst(dstM.image());

    SkAAClipBlitterWrapper wrapper(clip, blitter);
    blitter = wrapper.getBlitter();
    for (SkRegion::Cliperator clipper(wrapper.getRgn(), dstM.fBounds); !clipper.done(); clipper.next()) {
        blitter->blitMask(dstM, clipper.rect());
    }
    return true;
}

std::optional<SkMaskFilterBase::NinePatch> SkMaskFilterBase::filterRRectToNine(
        const SkRRect&, const SkMatrix&, const SkIRect&, SkResourceCache*) const { return std::nullopt; }
SkMaskFilterBase::FilterReturn SkMaskFilterBase::filterRectsToNine(
        SkSpan<const SkRect>, const SkMatrix&, const SkIRect&, std::optional<NinePatch>*,
        SkResourceCache*) const { return FilterReturn::kUnimplemented; }

void SkMaskFilterBase::computeFastBounds(const SkRect& src, SkRect* dst) const {
    SkMask srcM(nullptr, src.roundOut(), 0, SkMask::kA8_Format);
    SkMaskBuilder dstM;
    SkIPoint margin;
    dst->set(this->filterMask(&dstM, srcM, SkMatrix::I(), &margin) ? dstM.fBounds : srcM.fBounds);
}

// ============================================================================
// SkBlurMaskFilterImpl
// ============================================================================

SkBlurMaskFilterImpl::SkBlurMaskFilterImpl(SkScalar sigma, SkBlurStyle style, bool respectCTM)
    : fSigma(sigma), fBlurStyle(style), fRespectCTM(respectCTM) {
    SkASSERT(fSigma > 0 && (unsigned)style <= kLastEnum_SkBlurStyle);
}
SkMask::Format SkBlurMaskFilterImpl::getFormat() const { return SkMask::kA8_Format; }

bool SkBlurMaskFilterImpl::asABlur(BlurRec* rec) const {
    if (this->ignoreXform()) return false;
    if (rec) { rec->fSigma = fSigma; rec->fStyle = fBlurStyle; }
    return true;
}

std::pair<sk_sp<SkImageFilter>, bool> SkBlurMaskFilterImpl::asImageFilter(const SkMatrix& ctm,
                                                                          const SkPaint&) const {
    SkV2 sigma = from_v2(skia_rs_blur_mf_as_image_filter_sigma(fSigma, this->ignoreXform(), as_mat(&ctm)));
    sk_sp<SkImageFilter> filter = SkImageFilters::Blur(sigma.x, sigma.y, nullptr);
    switch (fBlurStyle) {
        case kInner_SkBlurStyle:  return {SkImageFilters::Blend(SkBlendMode::kDstIn, std::move(filter), nullptr), false};
        case kSolid_SkBlurStyle:  return {SkImageFilters::Blend(SkBlendMode::kSrcOver, std::move(filter), nullptr), false};
        case kOuter_SkBlurStyle:  return {SkImageFilters::Blend(SkBlendMode::kDstOut, std::move(filter), nullptr), false};
        case kNormal_SkBlurStyle: return {filter, false};
    }
    SkUNREACHABLE;
}

SkScalar SkBlurMaskFilterImpl::computeXformedDeviceSigma(const SkMatrix& ctm) const {
    return skia_rs_blur_mf_compute_device_sigma(fSigma, this->ignoreXform(), as_mat(&ctm));
}
SkV2 SkBlurMaskFilterImpl::computeXformedLocalSigma(const SkMatrix& ctm) const {
    return from_v2(skia_rs_blur_mf_compute_local_sigma(fSigma, this->ignoreXform(), as_mat(&ctm)));
}
bool SkBlurMaskFilterImpl::filterMask(SkMaskBuilder* dst, const SkMask& src,
                                      const SkMatrix& matrix, SkIPoint* margin) const {
    return SkBlurMask::BoxBlur(dst, src, this->computeXformedDeviceSigma(matrix), fBlurStyle, margin);
}
bool SkBlurMaskFilterImpl::filterRectMask(SkMaskBuilder* dst, const SkRect& r,
                                          const SkMatrix& matrix, SkIPoint* margin,
                                          SkMaskBuilder::CreateMode createMode) const {
    return SkBlurMask::BlurRect(this->computeXformedDeviceSigma(matrix), dst, r, fBlurStyle, margin, createMode);
}

template <typename Proc>
static bool draw_into_mask(SkMaskBuilder* mask, const SkRect& bounds, Proc proc) {
    SkASSERT(mask != nullptr);
    mask->bounds() = bounds.roundOut();
    mask->rowBytes() = SkAlign4(mask->fBounds.width());
    mask->format() = SkMask::kA8_Format;
    const size_t size = mask->computeImageSize();
    if (size == 0) return false;
    mask->image() = SkMaskBuilder::AllocImage(size, SkMaskBuilder::kZeroInit_Alloc);
    if (!mask->fImage) return false;

    const int dx = mask->fBounds.fLeft, dy = mask->fBounds.fTop;
    SkRasterClip rclip(mask->fBounds);
    rclip.setRect(mask->fBounds.makeOffset(-dx, -dy));
    SkMatrix ctm = SkMatrix::Translate(-SkIntToScalar(dx), -SkIntToScalar(dy));
    skcpu::Draw draw;
    draw.fBlitterChooser = SkA8Blitter_Choose;
    draw.fCTM = &ctm;
    draw.fDst = SkPixmap(SkImageInfo::MakeA8(mask->fBounds.width(), mask->fBounds.height()),
                         mask->fImage, mask->fRowBytes);
    draw.fRC = &rclip;
    SkPaint paint;
    paint.setAntiAlias(true);
    proc(draw, paint);
    return true;
}

static sk_sp<SkCachedData> copy_mask_to_cacheddata(SkMaskBuilder* mask, SkResourceCache* cache) {
    const size_t size = mask->computeTotalImageSize();
    sk_sp<SkCachedData> data = cache ? cache->newCachedData(size) : SkResourceCache::NewCachedData(size);
    if (data) {
        memcpy(data->writable_data(), mask->fImage, size);
        SkMaskBuilder::FreeImage(mask->image());
        mask->image() = (uint8_t*)data->writable_data();
    }
    return data;
}

std::optional<SkMaskFilterBase::NinePatch> SkBlurMaskFilterImpl::filterRRectToNine(
        const SkRRect& rrect, const SkMatrix& matrix, const SkIRect&, SkResourceCache* cache) const {
    switch (rrect.getType()) {
        case SkRRect::kEmpty_Type:
        case SkRRect::kOval_Type: return std::nullopt;
        case SkRRect::kRect_Type: SkDEBUGFAIL("Should use a different special case"); return std::nullopt;
        default: break;
    }
    if (kInner_SkBlurStyle == fBlurStyle ||
        skia_rs_blur_mf_rect_exceeds(to_rect(rrect.rect()), SkIntToScalar(32767))) {
        return std::nullopt;
    }
    SkIVector margin;
    SkMaskBuilder srcM(nullptr, rrect.rect().roundOut(), 0, SkMask::kA8_Format), dstM;
    if (!this->filterMask(&dstM, srcM, matrix, &margin)) return std::nullopt;
    auto plan = skia_rs_blur_mf_plan_rrect_nine_patch(
            to_rect(rrect.rect()), as_pt(rrect.radii().data()), to_ipt(margin));
    if (!plan.valid) return std::nullopt;

    SkRRect smallRR;
    smallRR.setRectRadii(SkRect::MakeWH(plan.total_small_width, plan.total_small_height),
                         rrect.radii().data());
    const float sigma = this->computeXformedDeviceSigma(matrix);
    SkTLazy<SkMask> cachedMask;
    sk_sp<SkCachedData> cached = SkMaskCache::Find(sigma, fBlurStyle, smallRR, &cachedMask, cache);
    if (!cached) {
        bool ok = draw_into_mask(&srcM, smallRR.rect(), [&](skcpu::Draw& d, const SkPaint& p) {
            d.drawRRect(smallRR, p);
        });
        if (!ok) return std::nullopt;
        SkAutoMaskFreeImage amf(srcM.image());
        SkMaskBuilder filterM;
        if (!this->filterMask(&filterM, srcM, matrix, nullptr)) return std::nullopt;
        SkASSERT(filterM.fBounds.width() == (srcM.fBounds.width() + 2 * margin.fX));
        SkASSERT(filterM.fBounds.height() == (srcM.fBounds.height() + 2 * margin.fY));
        cached = copy_mask_to_cacheddata(&filterM, cache);
        if (cached) SkMaskCache::Add(sigma, fBlurStyle, smallRR, filterM, cached, cache);
        cachedMask.init(filterM);
    }
    SkIRect bounds = cachedMask->fBounds;
    bounds.offsetTo(0, 0);
    return std::optional<NinePatch>(
            std::in_place, SkMask{cachedMask->fImage, bounds, cachedMask->fRowBytes, cachedMask->fFormat},
            dstM.fBounds, from_ipt(plan.center), std::move(cached));
}

SkMaskFilterBase::FilterReturn SkBlurMaskFilterImpl::filterRectsToNine(
        SkSpan<const SkRect> rects, const SkMatrix& matrix, const SkIRect&,
        std::optional<NinePatch>* patch, SkResourceCache* cache) const {
    SkASSERT(patch != nullptr && (rects.size() == 1 || rects.size() == 2));
    if (kInner_SkBlurStyle == fBlurStyle || kOuter_SkBlurStyle == fBlurStyle ||
        skia_rs_blur_mf_rect_exceeds(to_rect(rects[0]), SkIntToScalar(32767))) {
        return FilterReturn::kUnimplemented;
    }
    SkIPoint margin;
    SkMaskBuilder srcM(nullptr, rects[0].roundOut(), 0, SkMask::kA8_Format), dstM;
    bool ok = (rects.size() == 1)
            ? this->filterRectMask(&dstM, rects[0], matrix, &margin, SkMaskBuilder::kJustComputeBounds_CreateMode)
            : this->filterMask(&dstM, srcM, matrix, &margin);
    if (!ok) return FilterReturn::kFalse;

    const bool hasSecond = (rects.size() == 2);
    auto plan = skia_rs_blur_mf_plan_rects_nine_patch(
            to_rect(rects[0]), hasSecond, to_rect(hasSecond ? rects[1] : SkRect::MakeEmpty()),
            to_irect(srcM.fBounds), to_irect(dstM.fBounds));
    if (!plan.valid) return FilterReturn::kUnimplemented;

    SkRect smallR[2] = {from_rect(plan.small_r0), from_rect(plan.small_r1)};
    int rectCount = hasSecond ? 2 : 1;
    SkASSERT(rectCount != 2 || !smallR[1].isEmpty());

    const SkScalar sigma = this->computeXformedDeviceSigma(matrix);
    SkTLazy<SkMask> cachedMask;
    SkSpan<const SkRect> smallRects(smallR, rectCount);
    sk_sp<SkCachedData> cached = SkMaskCache::Find(sigma, fBlurStyle, smallRects, &cachedMask, cache);
    if (!cached) {
        SkMaskBuilder filterM;
        if (rectCount == 2) {
            bool drawn = draw_into_mask(&srcM, smallRects[0], [&](skcpu::Draw& d, const SkPaint& p) {
                SkPath path = SkPathBuilder().addRect(smallRects[0]).addRect(smallRects[1])
                                             .setFillType(SkPathFillType::kEvenOdd).detach();
                d.drawPath(path, p, nullptr);
            });
            if (!drawn) return FilterReturn::kFalse;
            SkAutoMaskFreeImage amf(srcM.image());
            if (!this->filterMask(&filterM, srcM, matrix, nullptr)) return FilterReturn::kFalse;
        } else if (!this->filterRectMask(&filterM, smallR[0], matrix, nullptr,
                                         SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode)) {
            return FilterReturn::kFalse;
        }
        cached = copy_mask_to_cacheddata(&filterM, cache);
        if (cached) SkMaskCache::Add(sigma, fBlurStyle, smallRects, filterM, cached, cache);
        cachedMask.init(filterM);
    }
    SkIRect bounds = cachedMask->fBounds;
    bounds.offsetTo(0, 0);
    patch->emplace(SkMask{cachedMask->fImage, bounds, cachedMask->fRowBytes, cachedMask->fFormat},
                   dstM.fBounds, from_ipt(plan.center), std::move(cached));
    return FilterReturn::kTrue;
}

void SkBlurMaskFilterImpl::computeFastBounds(const SkRect& src, SkRect* dst) const {
    *dst = from_rect(skia_rs_blur_mf_compute_fast_bounds(to_rect(src), fSigma));
}

sk_sp<SkFlattenable> SkBlurMaskFilterImpl::CreateProc(SkReadBuffer& buffer) {
    const SkScalar sigma = buffer.readScalar();
    SkBlurStyle style = buffer.read32LE(kLastEnum_SkBlurStyle);
    uint32_t flags = buffer.read32LE(0x3);
    return SkMaskFilter::MakeBlur(style, sigma, !(flags & 1));
}

void SkBlurMaskFilterImpl::flatten(SkWriteBuffer& buffer) const {
    buffer.writeScalar(fSigma);
    buffer.writeUInt(fBlurStyle);
    buffer.writeUInt(!fRespectCTM);
}

void sk_register_blur_maskfilter_createproc() { SK_REGISTER_FLATTENABLE(SkBlurMaskFilterImpl); }

sk_sp<SkMaskFilter> SkMaskFilter::MakeBlur(SkBlurStyle style, SkScalar sigma, bool respectCTM) {
    return skia_rs_blur_mf_is_valid_sigma(sigma)
                   ? sk_sp<SkMaskFilter>(new SkBlurMaskFilterImpl(sigma, style, respectCTM))
                   : nullptr;
}

// ============================================================================
// SkMaskBlurFilter
// ============================================================================

SkMaskBlurFilter::SkMaskBlurFilter(double sigmaW, double sigmaH)
    : fSigmaW{skia_rs_mask_blur_pin_sigma(sigmaW)}, fSigmaH{skia_rs_mask_blur_pin_sigma(sigmaH)} {
    SkASSERT(sigmaW >= 0 && sigmaH >= 0);
}
bool SkMaskBlurFilter::hasNoBlur() const { return skia_rs_mask_blur_has_no_blur(fSigmaW, fSigmaH); }

SkIPoint SkMaskBlurFilter::blur(const SkMask& src, SkMaskBuilder* dst) const {
    const SkIPoint border = from_ipt(skia_rs_mask_blur_compute_border(fSigmaW, fSigmaH));
    SkASSERT(border.x() >= 0 && border.y() >= 0);
    *dst = SkMaskBuilder::PrepareDestination(border.x(), border.y(), src);
    if (!src.fImage) return border;
    if (!dst->fImage) { dst->bounds().setEmpty(); return {0, 0}; }
    const int srcW = src.fBounds.width(), srcH = src.fBounds.height();
    const int dstW = dst->fBounds.width(), dstH = dst->fBounds.height();
    if (srcW <= 0 || srcH <= 0 || dstW <= 0 || dstH <= 0) return {0, 0};
    return from_ipt(skia_rs_mask_blur_pixels(
            fSigmaW, fSigmaH, static_cast<uint8_t>(src.fFormat),
            src.fImage, src.computeImageSize(), src.fRowBytes,
            static_cast<size_t>(srcW), static_cast<size_t>(srcH),
            dst->image(), dst->computeImageSize(), dst->fRowBytes,
            static_cast<size_t>(dstW), static_cast<size_t>(dstH)));
}
